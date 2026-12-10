//! The file layer's keys and ciphers (`docs/connectivity.md`, "File layer").
//!
//! Every transfer gets a random 256-bit [`FileKey`]. Each file in it gets its own key, made with
//! HKDF-SHA256 from the transfer key, the file's number and the cipher, so no two files (and no
//! two ciphers) ever share a key. Chunks are sealed with AES-256-GCM on CPUs with AES
//! instructions and with XChaCha20-Poly1305 elsewhere, where software AES would be slow and
//! could leak timing. Both sides can open both: the sender picks, and every frame says which.

use std::fmt;

use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{AeadInPlace, KeyInit};
use chacha20poly1305::XChaCha20Poly1305;
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

/// Length of a [`FileKey`] in bytes.
pub const FILE_KEY_LEN: usize = 32;
/// Length of the authentication tag on every sealed frame.
pub const TAG_LEN: usize = 16;
/// Bound into every key and frame, so nothing from another protocol or version opens.
pub(crate) const CONTEXT: &[u8] = b"bloop file layer v1";

/// The cipher a file's chunks are sealed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Suite {
    /// AES-256-GCM with a random 96-bit nonce per frame.
    Aes256Gcm,
    /// XChaCha20-Poly1305 with a random 192-bit nonce per frame.
    XChaCha20Poly1305,
}

impl Suite {
    /// AES-256-GCM when this CPU has AES and carry-less multiply instructions, else
    /// XChaCha20-Poly1305.
    pub fn for_this_cpu() -> Self {
        if has_aes_instructions() { Self::Aes256Gcm } else { Self::XChaCha20Poly1305 }
    }

    pub(crate) fn byte(self) -> u8 {
        match self {
            Self::Aes256Gcm => 1,
            Self::XChaCha20Poly1305 => 2,
        }
    }

    /// The cipher a frame's second byte names, if any.
    pub fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            1 => Some(Self::Aes256Gcm),
            2 => Some(Self::XChaCha20Poly1305),
            _ => None,
        }
    }

    /// Length of this cipher's random nonce in every frame.
    pub fn nonce_len(self) -> usize {
        match self {
            Self::Aes256Gcm => 12,
            Self::XChaCha20Poly1305 => 24,
        }
    }
}

/// What a run of sealed chunks carries: one file of the transfer, or its manifest. Each gets
/// its own key and associated data, so a frame of one never opens as part of another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    /// File number `n` of a transfer.
    File(u64),
    /// The transfer's manifest.
    Manifest,
    /// A Capsule's outer records (`net/src/capsule.rs`), under a key of their own.
    Capsule,
}

impl Stream {
    /// Bound into the stream's key and every frame's associated data.
    pub(crate) fn label(self) -> [u8; 9] {
        let (tag, number) = match self {
            Self::File(file) => (0, file),
            Self::Manifest => (1, 0),
            Self::Capsule => (2, 0),
        };
        let mut label = [tag; 9];
        label[1..].copy_from_slice(&number.to_be_bytes());
        label
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn has_aes_instructions() -> bool {
    std::arch::is_x86_feature_detected!("aes") && std::arch::is_x86_feature_detected!("pclmulqdq")
}

// On AArch64 the "aes" feature covers both AES and PMULL (the carry-less multiply GCM uses).
#[cfg(target_arch = "aarch64")]
fn has_aes_instructions() -> bool {
    std::arch::is_aarch64_feature_detected!("aes")
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")))]
fn has_aes_instructions() -> bool {
    false
}

/// The random key of one transfer. It travels to the other side only inside an encrypted,
/// authenticated channel (the connection, or a sealed manifest), never on its own.
#[derive(Clone)]
pub struct FileKey(Zeroizing<[u8; FILE_KEY_LEN]>);

impl FileKey {
    /// A new key from the OS random source, or `None` if it can't be read.
    pub fn random() -> Option<Self> {
        let mut key = Zeroizing::new([0u8; FILE_KEY_LEN]);
        getrandom::fill(key.as_mut_slice()).ok()?;
        Some(Self(key))
    }

    /// The key received from the other side.
    pub fn from_bytes(bytes: [u8; FILE_KEY_LEN]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// The key's bytes, to send inside an encrypted channel.
    pub fn as_bytes(&self) -> &[u8; FILE_KEY_LEN] {
        &self.0
    }

    /// The cipher for one stream of this transfer (a file, or the manifest) under `suite`.
    pub fn cipher(&self, suite: Suite, stream: Stream) -> Cipher {
        let mut info = Vec::with_capacity(CONTEXT.len() + 20);
        info.extend_from_slice(CONTEXT);
        info.extend_from_slice(b" chunk key");
        info.push(suite.byte());
        info.extend_from_slice(&stream.label());
        let mut key = Zeroizing::new([0u8; 32]);
        Hkdf::<Sha256>::new(None, self.0.as_slice()).expand(&info, key.as_mut_slice()).expect("32 bytes");
        match suite {
            Suite::Aes256Gcm => {
                Cipher::Aes(Box::new(Aes256Gcm::new_from_slice(key.as_slice()).expect("32-byte key")))
            }
            Suite::XChaCha20Poly1305 => Cipher::XChaCha(Box::new(
                XChaCha20Poly1305::new_from_slice(key.as_slice()).expect("32-byte key"),
            )),
        }
    }
}

impl fmt::Debug for FileKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FileKey(..)")
    }
}

/// One file's key, ready to seal and open. The derived key bytes are wiped once the cipher is
/// built; the AES key schedule is not wiped on drop (`aes-gcm` is built without its `zeroize`
/// feature). Public for records sealed outside the chunk format (a Capsule's).
pub enum Cipher {
    /// AES-256-GCM.
    Aes(Box<Aes256Gcm>),
    /// XChaCha20-Poly1305.
    XChaCha(Box<XChaCha20Poly1305>),
}

impl Cipher {
    /// Seals `buffer` in place and returns its tag.
    pub fn seal(&self, nonce: &[u8], aad: &[u8], buffer: &mut [u8]) -> [u8; TAG_LEN] {
        let tag = match self {
            Self::Aes(c) => c.encrypt_in_place_detached(nonce.into(), aad, buffer),
            Self::XChaCha(c) => c.encrypt_in_place_detached(nonce.into(), aad, buffer),
        };
        // Sealing fails only for a message over the cipher's limit (64 GiB), far above a chunk.
        tag.expect("chunk within the cipher's limit").into()
    }

    /// Opens `buffer` in place; false if it, the tag, the nonce or `aad` was changed.
    pub fn open(&self, nonce: &[u8], aad: &[u8], buffer: &mut [u8], tag: &[u8]) -> bool {
        match self {
            Self::Aes(c) => c.decrypt_in_place_detached(nonce.into(), aad, buffer, tag.into()),
            Self::XChaCha(c) => c.decrypt_in_place_detached(nonce.into(), aad, buffer, tag.into()),
        }
        .is_ok()
    }
}
