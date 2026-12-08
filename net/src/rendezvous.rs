//! Rendezvous: how two paired devices find each other with no server and no fixed address.
//!
//! Each day, for each direction (from one device to the other), both devices derive the same
//! two keys from their pair secret with HKDF-SHA256:
//! - a **slot key**, an Ed25519 key pair whose public half is where the sender publishes its
//!   record (the Mainline DHT and Nostr, C4 and C5) and where the receiver looks it up;
//! - a **seal key**, for AES-256-GCM, so only the receiver can read the record;
//! - a **Nostr key**, the secp256k1 secret the record's Nostr event is signed with (Nostr has no
//!   Ed25519), so the event's author is a key as unlinkable as the slot key;
//! - a **local key**, which makes the short tag a device puts in its local network announcement
//!   for a Trusted contact (`local.rs`), so only that contact can tell the announcement is its.
//!
//! Anyone without the pair secret sees a key that looks random, changes every day and differs per
//! direction, so slots of one pair cannot be linked to each other or to the two devices. Every
//! sealed record has the same size ([`SEALED_LEN`]) whatever it holds. The day, the slot and the
//! direction are bound into the seal, so a record copied to another slot or day does not open.

use std::time::{SystemTime, UNIX_EPOCH};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use hkdf::Hkdf;
use iroh::{PublicKey, SecretKey};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::record::{PLAIN_LEN, Record, RecordError};

const CONTEXT: &str = "bloop/rendezvous/v1";
const NONCE: usize = 12;
const TAG: usize = 16;
/// Bytes of every sealed record. With the few bytes of a DNS packet or Nostr event around it, it
/// stays under the 1,000 bytes a Mainline DHT value may hold.
pub const SEALED_LEN: usize = NONCE + PLAIN_LEN + TAG;
const DAY_SECS: u64 = 86_400;

/// Days since 1970 (UTC): the slot a record is published under. Lookups also try the day before
/// and after, for devices whose clocks or time zones straddle midnight.
pub fn day_of(time: SystemTime) -> u32 {
    let secs = time.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    u32::try_from(secs / DAY_SECS).unwrap_or(u32::MAX)
}

/// The two keys of one day and one direction.
pub struct Slot {
    day: u32,
    signing: SecretKey,
    seal: Zeroizing<[u8; 32]>,
    nostr: Zeroizing<[u8; 32]>,
    local: Zeroizing<[u8; 32]>,
}

/// Bytes of a local network tag.
pub(crate) const TAG_LEN: usize = 8;

impl Slot {
    /// The slot this device publishes in, for `them` to read.
    pub fn outgoing(pair_secret: &[u8; 32], me: &PublicKey, them: &PublicKey, day: u32) -> Self {
        Self::derive(pair_secret, me, them, day)
    }

    /// The slot `them` publishes in, for this device to read.
    pub fn incoming(pair_secret: &[u8; 32], me: &PublicKey, them: &PublicKey, day: u32) -> Self {
        Self::derive(pair_secret, them, me, day)
    }

    fn derive(pair_secret: &[u8; 32], from: &PublicKey, to: &PublicKey, day: u32) -> Self {
        let info = |what: &str| {
            [format!("{CONTEXT}/{what}/").as_bytes(), &day.to_be_bytes(), from.as_bytes(), to.as_bytes()]
                .concat()
        };
        let hkdf = Hkdf::<Sha256>::new(None, pair_secret);
        let mut signing = Zeroizing::new([0u8; 32]);
        let mut seal = Zeroizing::new([0u8; 32]);
        hkdf.expand(&info("slot"), signing.as_mut()).expect("32 bytes");
        hkdf.expand(&info("seal"), seal.as_mut()).expect("32 bytes");
        let mut nostr = Zeroizing::new([0u8; 32]);
        hkdf.expand(&info("nostr"), nostr.as_mut()).expect("32 bytes");
        let mut local = Zeroizing::new([0u8; 32]);
        hkdf.expand(&info("local"), local.as_mut()).expect("32 bytes");
        Self { day, signing: SecretKey::from_bytes(&signing), seal, nostr, local }
    }

    /// The tag that marks a local network announcement from the endpoint `endpoint` as meant for
    /// this slot's receiver. Bound to the endpoint id, so a tag copied onto another endpoint's
    /// announcement does not match; it looks random to everyone else and changes daily.
    pub(crate) fn local_tag(&self, endpoint: &PublicKey) -> [u8; TAG_LEN] {
        let mut tag = [0u8; TAG_LEN];
        let info = [format!("{CONTEXT}/local-tag/").as_bytes(), endpoint.as_bytes()].concat();
        Hkdf::<Sha256>::new(None, self.local.as_slice()).expand(&info, &mut tag).expect("8 bytes");
        tag
    }

    /// Seed of the secp256k1 key that signs this slot's Nostr event (see `nostr.rs`).
    pub(crate) fn nostr_seed(&self) -> &[u8; 32] {
        &self.nostr
    }

    /// Where the record lives: the public key it is published and looked up under.
    pub fn public(&self) -> PublicKey {
        self.signing.public()
    }

    /// The key that signs what is published under [`Slot::public`] (DHT values must be signed).
    pub fn signing_key(&self) -> &SecretKey {
        &self.signing
    }

    pub fn day(&self) -> u32 {
        self.day
    }

    /// Seals a record; the result is always [`SEALED_LEN`] bytes.
    pub fn seal(&self, record: &Record) -> Result<Vec<u8>, RecordError> {
        let plain = Zeroizing::new(record.encode()?);
        let mut sealed = vec![0u8; NONCE];
        // A random nonce: a record is republished many times a day under the same key.
        getrandom::fill(&mut sealed).map_err(|_| RecordError::Random)?;
        let aad = self.aad();
        let ciphertext = self
            .cipher()
            .encrypt(Nonce::from_slice(&sealed), Payload { msg: &plain, aad: &aad })
            .expect("AES-GCM seals any short message");
        sealed.extend_from_slice(&ciphertext);
        debug_assert_eq!(sealed.len(), SEALED_LEN);
        Ok(sealed)
    }

    /// Opens a record found in this slot; anything not sealed for it is refused.
    pub fn open(&self, sealed: &[u8]) -> Result<Record, RecordError> {
        if sealed.len() != SEALED_LEN {
            return Err(RecordError::BadRecord);
        }
        let (nonce, ciphertext) = sealed.split_at(NONCE);
        let aad = self.aad();
        let plain = Zeroizing::new(
            self.cipher()
                .decrypt(Nonce::from_slice(nonce), Payload { msg: ciphertext, aad: &aad })
                .map_err(|_| RecordError::BadRecord)?,
        );
        Record::decode(&plain)
    }

    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new_from_slice(self.seal.as_slice()).expect("32-byte key")
    }

    /// Binds the seal to this day and this slot.
    fn aad(&self) -> Vec<u8> {
        [format!("{CONTEXT}/record/").as_bytes(), &self.day.to_be_bytes(), self.public().as_bytes()].concat()
    }
}
