//! Capsules (C13, `docs/connectivity.md`): a transfer as one encrypted `.beam` file, carried to a
//! paired contact by hand (a USB stick, any app) when no live path exists.
//!
//! This is a Capsule's outer layer, standing where the connection's TLS stands for a live
//! transfer: the file layer inside it (`capsule_files.rs`) is the second. A Capsule is a random
//! 32-byte salt, then records of one size: each holds 64 KiB of plain bytes (a 4-byte count of
//! the ones used, then those bytes, then zeros) sealed with the file layer's ciphers under a key
//! made with HKDF-SHA256 from the pair secret, the salt and the two identity keys (sender, then
//! receiver). Each record's nonce is its number; its associated data is the salt, its number and
//! whether it is the last, so records can't be dropped, repeated, reordered or cut off.
//!
//! Nothing in it is readable without the pair secret: no magic bytes, no names, no identity keys,
//! no sizes beyond the total rounded up to a record. So the reader tries the keys of every
//! contact it has (and both ciphers) on the first record: the one that opens it says who it is
//! from. Any other key fails.

use std::io::{self, ErrorKind, Read, Write};

use hkdf::Hkdf;
use iroh::PublicKey;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::capsule_error::CapsuleError;
use bloop_file_layer::{Cipher, FileKey, Stream, Suite, TAG_LEN};

/// Length of the salt that starts every Capsule.
pub const CAPSULE_SALT_LEN: usize = 32;
/// Plain bytes in every record, its 4-byte count included.
pub const CAPSULE_RECORD_LEN: usize = 64 * 1024;
const COUNT_LEN: usize = 4;
const RECORD_DATA: usize = CAPSULE_RECORD_LEN - COUNT_LEN;
const SEALED_RECORD: usize = CAPSULE_RECORD_LEN + TAG_LEN;
const CONTEXT: &[u8] = b"bloop capsule v1";

/// The key of Capsules from one side of a pair to the other.
pub struct CapsuleKey {
    pair_secret: Zeroizing<[u8; 32]>,
    from: PublicKey,
    to: PublicKey,
}

impl CapsuleKey {
    /// For Capsules made by `from` for `to` (identity keys), who paired with `pair_secret`. The
    /// maker gives its own identity as `from`; the reader gives each contact as `from` and its own
    /// as `to`, so a Capsule never opens as one going the other way.
    pub fn new(pair_secret: &[u8; 32], from: PublicKey, to: PublicKey) -> Self {
        Self { pair_secret: Zeroizing::new(*pair_secret), from, to }
    }

    /// Who the Capsules are from.
    pub fn from(&self) -> PublicKey {
        self.from
    }

    fn records(&self, salt: &[u8; CAPSULE_SALT_LEN], suite: Suite) -> Records {
        let mut info = Vec::with_capacity(CONTEXT.len() + 64);
        info.extend_from_slice(CONTEXT);
        info.extend_from_slice(self.from.as_bytes());
        info.extend_from_slice(self.to.as_bytes());
        let mut key = Zeroizing::new([0u8; 32]);
        Hkdf::<Sha256>::new(Some(salt), self.pair_secret.as_slice()).expand(&info, key.as_mut_slice()).expect("32 bytes");
        let cipher = FileKey::from_bytes(*key).cipher(suite, Stream::Capsule);
        Records { cipher, suite, salt: *salt, next: 0 }
    }
}

/// One Capsule's record cipher, and the number of the next record.
struct Records {
    cipher: Cipher,
    suite: Suite,
    salt: [u8; CAPSULE_SALT_LEN],
    next: u64,
}

impl Records {
    fn nonce(&self) -> Vec<u8> {
        let mut nonce = vec![0u8; self.suite.nonce_len()];
        let at = nonce.len() - 8;
        nonce[at..].copy_from_slice(&self.next.to_be_bytes());
        nonce
    }

    fn aad(&self, last: bool) -> [u8; CAPSULE_SALT_LEN + 9] {
        let mut aad = [0u8; CAPSULE_SALT_LEN + 9];
        aad[..CAPSULE_SALT_LEN].copy_from_slice(&self.salt);
        aad[CAPSULE_SALT_LEN..CAPSULE_SALT_LEN + 8].copy_from_slice(&self.next.to_be_bytes());
        aad[CAPSULE_SALT_LEN + 8] = u8::from(last);
        aad
    }

    fn seal(&mut self, record: &mut [u8], last: bool) -> [u8; TAG_LEN] {
        let tag = self.cipher.seal(&self.nonce(), &self.aad(last), record);
        self.next += 1;
        tag
    }

    /// Opens the next record (`sealed`, tag last) into `plain` if it is the last one or not, as
    /// `last` says; false if it doesn't open that way.
    fn open(&mut self, sealed: &[u8], plain: &mut Vec<u8>, last: bool) -> bool {
        plain.clear();
        plain.extend_from_slice(&sealed[..CAPSULE_RECORD_LEN]);
        let opened = self.cipher.open(&self.nonce(), &self.aad(last), plain, &sealed[CAPSULE_RECORD_LEN..]);
        if opened {
            self.next += 1;
        }
        opened
    }
}

/// Writes a Capsule: everything written goes into sealed records.
pub(crate) struct CapsuleWriter<W: Write> {
    out: W,
    records: Records,
    data: Vec<u8>,
    record: Zeroizing<Vec<u8>>,
}

impl<W: Write> CapsuleWriter<W> {
    /// Starts a Capsule under `key` on `out`.
    pub(crate) fn new(out: W, key: &CapsuleKey) -> Result<Self, CapsuleError> {
        Self::with_suite(out, key, Suite::for_this_cpu())
    }

    pub(crate) fn with_suite(mut out: W, key: &CapsuleKey, suite: Suite) -> Result<Self, CapsuleError> {
        let mut salt = [0u8; CAPSULE_SALT_LEN];
        getrandom::fill(&mut salt).map_err(|_| CapsuleError::Random)?;
        out.write_all(&salt)?;
        let records = key.records(&salt, suite);
        Ok(Self { out, records, data: Vec::with_capacity(RECORD_DATA), record: Zeroizing::new(vec![0u8; CAPSULE_RECORD_LEN]) })
    }

    pub(crate) fn write(&mut self, mut bytes: &[u8]) -> Result<(), CapsuleError> {
        while !bytes.is_empty() {
            // A full record goes out only once more comes, so the last one is always marked.
            if self.data.len() == RECORD_DATA {
                self.put(false)?;
            }
            let take = (RECORD_DATA - self.data.len()).min(bytes.len());
            self.data.extend_from_slice(&bytes[..take]);
            bytes = &bytes[take..];
        }
        Ok(())
    }

    /// Writes the last record and hands back the output, flushed.
    pub(crate) fn finish(mut self) -> Result<W, CapsuleError> {
        self.put(true)?;
        self.out.flush()?;
        Ok(self.out)
    }

    fn put(&mut self, last: bool) -> Result<(), CapsuleError> {
        let used = self.data.len();
        self.record[..COUNT_LEN].copy_from_slice(&(used as u32).to_be_bytes());
        self.record[COUNT_LEN..COUNT_LEN + used].copy_from_slice(&self.data);
        self.record[COUNT_LEN + used..].fill(0);
        let tag = self.records.seal(&mut self.record, last);
        self.out.write_all(&self.record)?;
        self.out.write_all(&tag)?;
        self.data.clear();
        Ok(())
    }
}

/// Reads a Capsule's contents back, record by record.
pub(crate) struct CapsuleReader<R: Read> {
    input: R,
    records: Records,
    from: PublicKey,
    sealed: Vec<u8>,
    plain: Zeroizing<Vec<u8>>,
    /// The unread contents of the current record: `plain[at..end]`.
    at: usize,
    end: usize,
    last: bool,
}

impl<R: Read> CapsuleReader<R> {
    /// Opens the Capsule on `input` with whichever of `keys` opens its first record.
    pub(crate) fn open(mut input: R, keys: &[CapsuleKey]) -> Result<Self, CapsuleError> {
        let mut salt = [0u8; CAPSULE_SALT_LEN];
        let mut sealed = vec![0u8; SEALED_RECORD];
        if read_full(&mut input, &mut salt)? < salt.len() || read_full(&mut input, &mut sealed)? < sealed.len() {
            return Err(CapsuleError::NotForYou);
        }
        let mut plain = Zeroizing::new(Vec::with_capacity(CAPSULE_RECORD_LEN));
        for key in keys {
            for suite in [Suite::Aes256Gcm, Suite::XChaCha20Poly1305] {
                for last in [false, true] {
                    let mut records = key.records(&salt, suite);
                    if records.open(&sealed, &mut plain, last) {
                        let mut reader = Self { input, records, from: key.from, sealed, plain, at: 0, end: 0, last };
                        reader.take_record()?;
                        return Ok(reader);
                    }
                }
            }
        }
        Err(CapsuleError::NotForYou)
    }

    /// Who the Capsule is from: the contact whose key opened it.
    pub(crate) fn from(&self) -> PublicKey {
        self.from
    }

    /// Fills `out` from the contents.
    pub(crate) fn read_exact(&mut self, mut out: &mut [u8]) -> Result<(), CapsuleError> {
        while !out.is_empty() {
            if self.at == self.end && !self.next_record()? {
                return Err(CapsuleError::Truncated);
            }
            let take = (self.end - self.at).min(out.len());
            out[..take].copy_from_slice(&self.plain[self.at..self.at + take]);
            self.at += take;
            out = &mut out[take..];
        }
        Ok(())
    }

    /// Checks that the contents and the Capsule end here.
    pub(crate) fn finish(mut self) -> Result<(), CapsuleError> {
        loop {
            if self.at != self.end {
                return Err(CapsuleError::Extra);
            }
            if !self.next_record()? {
                break;
            }
        }
        let mut more = [0u8; 1];
        if read_full(&mut self.input, &mut more)? != 0 {
            return Err(CapsuleError::Extra);
        }
        Ok(())
    }

    /// Opens the next record; false after the last one.
    fn next_record(&mut self) -> Result<bool, CapsuleError> {
        if self.last {
            return Ok(false);
        }
        if read_full(&mut self.input, &mut self.sealed)? < SEALED_RECORD {
            return Err(CapsuleError::Truncated);
        }
        self.last = if self.records.open(&self.sealed, &mut self.plain, false) {
            false
        } else if self.records.open(&self.sealed, &mut self.plain, true) {
            true
        } else {
            return Err(CapsuleError::Damaged);
        };
        self.take_record()?;
        Ok(true)
    }

    /// Reads the opened record's count. Every record but the last is full.
    fn take_record(&mut self) -> Result<(), CapsuleError> {
        let used = u32::from_be_bytes(self.plain[..COUNT_LEN].try_into().expect("4 bytes")) as usize;
        if used > RECORD_DATA || (!self.last && used != RECORD_DATA) {
            return Err(CapsuleError::Damaged);
        }
        (self.at, self.end) = (COUNT_LEN, COUNT_LEN + used);
        Ok(())
    }
}

/// Reads until `buf` is full or the input ends; returns how many bytes were read.
fn read_full(input: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        match input.read(&mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(got)
}

#[cfg(test)]
#[path = "capsule_tests.rs"]
mod tests;
