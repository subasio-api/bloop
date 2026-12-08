//! Mutual authentication inside every connection to a contact.
//!
//! An endpoint key changes daily and says nothing about who is behind it, so once a connection
//! is up each side proves it holds the identity key of the contact it claims to be by signing
//! the other side's fresh random challenge. What it signs is tied to:
//! - **this connection**, through 32 bytes both ends export from its TLS session, so a challenge
//!   relayed into a second connection (a man in the middle with his own endpoint keys) fails;
//! - **the pair secret**, so only the two paired devices can make or check it, and the signature
//!   means nothing outside this pair;
//! - **the signer's role** (dialer or acceptor), so a side's own proof never passes as the other's.
//!
//! [`Challenge`] and [`Answer`] are sans-IO like pairing; [`authenticate`] runs them over one
//! stream of an iroh connection.

use hkdf::Hkdf;
use iroh::endpoint::Connection;
use iroh::{PublicKey, Signature};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::identity::IdentityKey;

const CONTEXT: &str = "bloop/connection/v1";
/// The TLS exporter label (RFC 5705 asks for the `EXPORTER` prefix).
const EXPORTER_LABEL: &[u8] = b"EXPORTER-bloop-connection-v1";
pub const CHALLENGE_LEN: usize = 32;
pub const PROOF_LEN: usize = 64;
/// QUIC close code sent when a contact fails to prove who it is.
const REFUSED: u32 = 0x4155;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The side that opened the connection.
    Dialer,
    /// The side that accepted it.
    Acceptor,
}

impl Role {
    fn label(self) -> &'static [u8] {
        match self {
            Role::Dialer => b"dialer",
            Role::Acceptor => b"acceptor",
        }
    }

    fn other(self) -> Self {
        match self {
            Role::Dialer => Role::Acceptor,
            Role::Acceptor => Role::Dialer,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthError {
    /// The proof is not signed by the contact's identity key for this connection and pair.
    WrongIdentity,
    /// A message has the wrong length.
    BadMessage,
    /// Our own challenge came back, or the contact is ourselves.
    Reflected,
    /// The connection failed or closed before both proofs were exchanged.
    Connection,
    /// The system's random number source failed.
    Random,
}

/// Step 1: send [`Challenge::message`], a fresh random challenge.
pub struct Challenge {
    role: Role,
    binding: [u8; 32],
    nonce: [u8; CHALLENGE_LEN],
}

impl Challenge {
    /// `binding` is [`channel_binding`] of the connection, the same on both ends.
    pub fn new(role: Role, binding: [u8; 32]) -> Result<Self, AuthError> {
        let mut nonce = [0u8; CHALLENGE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| AuthError::Random)?;
        Ok(Self { role, binding, nonce })
    }

    pub fn message(&self) -> &[u8] {
        &self.nonce
    }

    /// Step 2: with the other side's challenge, signs the answer to send.
    pub fn answer(
        self,
        theirs: &[u8],
        identity: &IdentityKey,
        pair_secret: &[u8; 32],
    ) -> Result<Answer, AuthError> {
        let theirs: [u8; CHALLENGE_LEN] = theirs.try_into().map_err(|_| AuthError::BadMessage)?;
        if theirs == self.nonce {
            return Err(AuthError::Reflected);
        }
        let (dialer, acceptor) = match self.role {
            Role::Dialer => (&self.nonce, &theirs),
            Role::Acceptor => (&theirs, &self.nonce),
        };
        let bound = bound(pair_secret, &self.binding, dialer, acceptor);
        let proof = identity.sign(&signed_part(self.role, &bound)).to_bytes();
        Ok(Answer { own: identity.public(), expected: signed_part(self.role.other(), &bound), proof })
    }
}

/// Step 3: send [`Answer::message`], then [`Answer::verify`] the other side's.
pub struct Answer {
    own: PublicKey,
    expected: Vec<u8>,
    proof: [u8; PROOF_LEN],
}

impl Answer {
    pub fn message(&self) -> &[u8] {
        &self.proof
    }

    /// Checks the other side signed our challenge, on this connection, with `contact`'s key.
    pub fn verify(self, theirs: &[u8], contact: &PublicKey) -> Result<(), AuthError> {
        if *contact == self.own {
            return Err(AuthError::Reflected);
        }
        let theirs: [u8; PROOF_LEN] = theirs.try_into().map_err(|_| AuthError::BadMessage)?;
        let signature = Signature::from_bytes(&theirs);
        contact.verify(&self.expected, &signature).map_err(|_| AuthError::WrongIdentity)
    }
}

/// 32 bytes drawn from the connection's TLS session: the same on both ends of one connection,
/// unrelated on any other.
pub fn channel_binding(connection: &Connection) -> Result<[u8; 32], AuthError> {
    let mut binding = [0u8; 32];
    connection
        .export_keying_material(&mut binding, EXPORTER_LABEL, CONTEXT.as_bytes())
        .map_err(|_| AuthError::Connection)?;
    Ok(binding)
}

/// Proves who we are to `contact` and checks the same of them, on a new stream that the dialer
/// opens. A failure closes the connection, so nothing else is sent to an impostor.
pub async fn authenticate(
    connection: &Connection,
    role: Role,
    identity: &IdentityKey,
    pair_secret: &[u8; 32],
    contact: &PublicKey,
) -> Result<(), AuthError> {
    let outcome = exchange(connection, role, identity, pair_secret, contact).await;
    if outcome.is_err() {
        connection.close(REFUSED.into(), b"not your contact");
    }
    outcome
}

async fn exchange(
    connection: &Connection,
    role: Role,
    identity: &IdentityKey,
    pair_secret: &[u8; 32],
    contact: &PublicKey,
) -> Result<(), AuthError> {
    let challenge = Challenge::new(role, channel_binding(connection)?)?;
    let (mut send, mut recv) = match role {
        Role::Dialer => connection.open_bi().await,
        Role::Acceptor => connection.accept_bi().await,
    }
    .map_err(|_| AuthError::Connection)?;
    send.write_all(challenge.message()).await.map_err(|_| AuthError::Connection)?;
    let mut theirs = [0u8; CHALLENGE_LEN];
    recv.read_exact(&mut theirs).await.map_err(|_| AuthError::Connection)?;
    let answer = challenge.answer(&theirs, identity, pair_secret)?;
    send.write_all(answer.message()).await.map_err(|_| AuthError::Connection)?;
    send.finish().map_err(|_| AuthError::Connection)?;
    let mut proof = [0u8; PROOF_LEN];
    recv.read_exact(&mut proof).await.map_err(|_| AuthError::Connection)?;
    answer.verify(&proof, contact)
}

/// A value only the pair can compute, unique to this connection and these two challenges.
fn bound(
    pair_secret: &[u8; 32],
    binding: &[u8; 32],
    dialer: &[u8; CHALLENGE_LEN],
    acceptor: &[u8; CHALLENGE_LEN],
) -> Zeroizing<[u8; 32]> {
    let mut out = Zeroizing::new([0u8; 32]);
    let info = [format!("{CONTEXT}/bind").as_bytes(), binding, dialer, acceptor].concat();
    Hkdf::<Sha256>::new(None, pair_secret)
        .expand(&info, out.as_mut())
        .expect("HKDF-SHA256 gives 32 bytes");
    out
}

/// What the side with `role` signs; the prefix keeps it apart from pairing signatures.
fn signed_part(role: Role, bound: &[u8; 32]) -> Vec<u8> {
    [format!("{CONTEXT}/proof/").as_bytes(), role.label(), b"/", bound].concat()
}
