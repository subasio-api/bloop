//! Pairing two devices once, ending in a shared 256-bit pair secret and each other's identity.
//!
//! Two ways in, one way out:
//! - **Short code**: both run symmetric SPAKE2 with the code's words, which gives both the same
//!   session key only if the words match. A relay in the middle gets one guess per exchange.
//! - **QR code**: the shown code holds the shower's identity key and a one-time secret, which is
//!   the session key; the scanner then proves it saw the code.
//!
//! Then each side sends its identity key and a signature over this session, sealed with
//! AES-256-GCM under a key for its own direction. Opening the other side's message proves it
//! holds the same session key: with a wrong code it fails. The pair secret comes from the
//! session key and both identity keys.
//!
//! Everything here is sans-IO: it returns the bytes to send and takes the bytes received, so the
//! same code runs over any relay (Nostr, an iroh relay, or a test mailbox).

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use data_encoding::BASE32_NOPAD;
use hkdf::Hkdf;
use iroh::{PublicKey, Signature};
use sha2::Sha256;
use spake2::{Ed25519Group, Identity, Password, Spake2};
use zeroize::Zeroizing;

use crate::identity::IdentityKey;
use crate::pair_code::PairCode;

const CONTEXT: &str = "bloop/pair/v1";
/// What a shown QR code starts with; base32 keeps it in the QR alphanumeric mode.
const QR_PREFIX: &str = "BLOOP1";
const SHOW: &[u8] = b"show";
const SCAN: &[u8] = b"scan";
/// AES-GCM nonce length; each sealed message starts with its own random nonce.
const NONCE: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairError {
    /// The other side used a different short code, or a message came from someone who has
    /// neither that code nor the QR code.
    WrongCode,
    /// The QR code is not one of ours, or a message is malformed.
    BadMessage,
    /// Our own message came back, or the other side claims our identity.
    Reflected,
    /// The QR code was answered by a device other than the one that showed it.
    WrongDevice,
    /// The system's random number source failed.
    Random,
}

/// The result of pairing: what both devices now share.
pub struct Paired {
    pub pair_secret: Zeroizing<[u8; 32]>,
    pub peer: PublicKey,
}

/// Short-code pairing, step 1: send [`CodePairing::message`] on [`PairCode::topic`].
pub struct CodePairing {
    spake: Spake2<Ed25519Group>,
    message: Vec<u8>,
}

impl CodePairing {
    pub fn start(code: &PairCode) -> Self {
        let context = format!("{CONTEXT}/code/{}", code.nameplate());
        let (spake, message) = Spake2::<Ed25519Group>::start_symmetric(
            &Password::new(code.password()),
            &Identity::new(context.as_bytes()),
        );
        Self { spake, message }
    }

    pub fn message(&self) -> &[u8] {
        &self.message
    }

    /// Step 2: with the other side's SPAKE2 message, returns the sealed identity to send.
    pub fn receive(self, theirs: &[u8], identity: &IdentityKey) -> Result<Exchange, PairError> {
        if theirs == self.message.as_slice() {
            return Err(PairError::Reflected);
        }
        let key = Zeroizing::new(self.spake.finish(theirs).map_err(bad)?);
        let key: [u8; 32] = key.as_slice().try_into().map_err(bad)?;
        Exchange::new(Zeroizing::new(key), &self.message, theirs, identity, None)
    }
}

/// Step 3 of either way: send [`Exchange::message`], then [`Exchange::finish`] with theirs.
pub struct Exchange {
    key: Zeroizing<[u8; 32]>,
    their_label: Vec<u8>,
    own: PublicKey,
    message: Vec<u8>,
    expected: Option<PublicKey>,
}

impl Exchange {
    fn new(
        key: Zeroizing<[u8; 32]>,
        own_label: &[u8],
        their_label: &[u8],
        identity: &IdentityKey,
        expected: Option<PublicKey>,
    ) -> Result<Self, PairError> {
        let mut plain = Zeroizing::new(identity.public().as_bytes().to_vec());
        plain.extend_from_slice(&identity.sign(&signed_part(&key, own_label)).to_bytes());
        // A random nonce, because two devices may scan the same QR code (same key, same label).
        let mut message = vec![0u8; NONCE];
        getrandom::fill(&mut message).map_err(|_| PairError::Random)?;
        let sealed = seal_key(&key, own_label)
            .encrypt(Nonce::from_slice(&message), plain.as_slice())
            .expect("AES-GCM seals any short message");
        message.extend_from_slice(&sealed);
        let their_label = their_label.to_vec();
        Ok(Self { key, their_label, own: identity.public(), message, expected })
    }

    pub fn message(&self) -> &[u8] {
        &self.message
    }

    /// Opens the other side's sealed identity, checks its signature over this session, and
    /// derives the pair secret.
    pub fn finish(self, theirs: &[u8]) -> Result<Paired, PairError> {
        let (nonce, sealed) = theirs.split_at_checked(NONCE).ok_or(PairError::WrongCode)?;
        let plain = Zeroizing::new(
            seal_key(&self.key, &self.their_label)
                .decrypt(Nonce::from_slice(nonce), sealed)
                .map_err(|_| PairError::WrongCode)?,
        );
        let (key, signature) = plain.split_at_checked(32).ok_or(PairError::BadMessage)?;
        let peer = PublicKey::try_from(key).map_err(bad)?;
        let signature = Signature::from_bytes(signature.try_into().map_err(bad)?);
        peer.verify(&signed_part(&self.key, &self.their_label), &signature).map_err(bad)?;
        if peer == self.own {
            return Err(PairError::Reflected);
        }
        if self.expected.is_some_and(|expected| expected != peer) {
            return Err(PairError::WrongDevice);
        }
        let (low, high) = if self.own < peer { (self.own, peer) } else { (peer, self.own) };
        let mut pair_secret = Zeroizing::new([0u8; 32]);
        let info =
            [format!("{CONTEXT}/secret/").as_bytes(), low.as_bytes(), high.as_bytes()].concat();
        expand(self.key.as_slice(), &info, pair_secret.as_mut());
        Ok(Paired { pair_secret, peer })
    }
}

/// QR pairing, the device that shows the code.
pub struct ShowQr {
    secret: Zeroizing<[u8; 32]>,
    bytes: Zeroizing<Vec<u8>>,
    payload: String,
}

/// The bytes a QR code carries: the shower's identity key, then the one-time secret.
pub(crate) const QR_BYTES: usize = 64;

impl ShowQr {
    pub fn new(identity: &IdentityKey) -> Result<Self, PairError> {
        let mut secret = Zeroizing::new([0u8; 32]);
        getrandom::fill(secret.as_mut()).map_err(|_| PairError::Random)?;
        let public = identity.public();
        let bytes = Zeroizing::new([public.as_bytes().as_slice(), secret.as_slice()].concat());
        let payload = format!("{QR_PREFIX}{}", BASE32_NOPAD.encode(&bytes));
        Ok(Self { secret, bytes, payload })
    }

    /// The code's [`QR_BYTES`], for a code that carries more (the Nearby join code).
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The text to put in the QR code. It holds a secret: show it, never send it.
    pub fn payload(&self) -> &str {
        &self.payload
    }

    pub fn topic(&self) -> [u8; 32] {
        qr_topic(&self.secret)
    }

    /// The exchange for whoever scans it. Its message can be sent right away.
    pub fn exchange(&self, identity: &IdentityKey) -> Result<Exchange, PairError> {
        Exchange::new(self.secret.clone(), SHOW, SCAN, identity, None)
    }
}

/// QR pairing, the device that scans the code.
pub struct ScannedQr {
    shower: PublicKey,
    secret: Zeroizing<[u8; 32]>,
}

impl ScannedQr {
    pub fn parse(payload: &str) -> Result<Self, PairError> {
        let body = payload.trim().strip_prefix(QR_PREFIX).ok_or(PairError::BadMessage)?;
        let bytes = Zeroizing::new(BASE32_NOPAD.decode(body.as_bytes()).map_err(bad)?);
        Self::from_bytes(&bytes)
    }

    /// Reads a code's [`QR_BYTES`] (see [`ShowQr::bytes`]).
    pub(crate) fn from_bytes(bytes: &[u8]) -> Result<Self, PairError> {
        let (key, secret) = bytes.split_at_checked(32).ok_or(PairError::BadMessage)?;
        let shower = PublicKey::try_from(key).map_err(bad)?;
        let secret: [u8; 32] = secret.try_into().map_err(bad)?;
        Ok(Self { shower, secret: Zeroizing::new(secret) })
    }

    pub fn topic(&self) -> [u8; 32] {
        qr_topic(&self.secret)
    }

    /// The exchange with the shower; pairing fails unless the answer is signed by the identity
    /// key in the QR code.
    pub fn exchange(&self, identity: &IdentityKey) -> Result<Exchange, PairError> {
        Exchange::new(self.secret.clone(), SCAN, SHOW, identity, Some(self.shower))
    }
}

fn qr_topic(secret: &[u8; 32]) -> [u8; 32] {
    let mut topic = [0u8; 32];
    expand(secret, format!("{CONTEXT}/qr-topic").as_bytes(), &mut topic);
    topic
}

/// What a side signs: a value only the two session holders can compute, and its direction.
fn signed_part(key: &[u8; 32], label: &[u8]) -> Vec<u8> {
    let mut bound = [0u8; 32];
    expand(key, format!("{CONTEXT}/bind").as_bytes(), &mut bound);
    [format!("{CONTEXT}/identity/").as_bytes(), &bound, label].concat()
}

/// The one-use key that seals the identity sent by the side with this label.
fn seal_key(key: &[u8; 32], label: &[u8]) -> Aes256Gcm {
    let mut seal = Zeroizing::new([0u8; 32]);
    let info = [format!("{CONTEXT}/seal/").as_bytes(), label].concat();
    expand(key, &info, seal.as_mut());
    Aes256Gcm::new_from_slice(seal.as_slice()).expect("32-byte key")
}

fn bad<E>(_: E) -> PairError {
    PairError::BadMessage
}

fn expand(key: &[u8], info: &[u8], out: &mut [u8]) {
    Hkdf::<Sha256>::new(None, key).expand(info, out).expect("HKDF-SHA256 gives 32 bytes");
}
