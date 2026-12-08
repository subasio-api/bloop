//! Account-free connectivity for Bloop (`docs/connectivity.md`).
//!
//! An iroh endpoint runs QUIC over TLS 1.3 between endpoint keys. Bloop builds it on
//! aws-lc-rs with the hybrid X25519MLKEM768 key exchange preferred, so recorded traffic
//! stays safe against a future quantum computer.
//!
//! Each install has a long-term Ed25519 identity key in the OS key store (with a file fallback)
//! and a separate endpoint key for the network, replaced daily so relays cannot link sessions.
//!
//! Files get a second layer inside the connection: a random key per transfer, 1 MiB chunks
//! sealed one by one and checked with BLAKE3 ([`Sealer`], [`Opener`]).

mod auth;
mod board;
mod chunks;
mod contact_book;
mod endpoint;
mod file_error;
mod file_key;
mod identity;
mod keystore;
mod local;
mod lookup;
mod nostr;
mod nostr_relays;
mod pair_code;
mod pairing;
mod record;
mod rendezvous;
mod safety;
mod tls;
mod vault;

pub use auth::{
    Answer, AuthError, CHALLENGE_LEN, Challenge, PROOF_LEN, Role, authenticate, channel_binding,
};
pub use board::Board;
pub use chunks::{CHUNK_LEN, Chunk, Frame, MAX_CHUNKS, MAX_FRAME_LEN, Opener, Sealer, Summary};
pub use endpoint::{ALPN, builder};
pub use file_error::FileError;
pub use file_key::{FILE_KEY_LEN, FileKey, Suite};
pub use identity::{ENDPOINT_KEY_LIFETIME, EndpointKey, IdentityKey, KeyError, Origin};
pub use keystore::{FileStore, MemoryStore, OsKeyStore, Secret, SecretStore, StoreError};
pub use local::{LocalNetwork, MAX_TAGS};
pub use lookup::{LookupError, REPUBLISH, RendezvousLookup};
pub use nostr::{KIND as NOSTR_KIND, LIFETIME as NOSTR_LIFETIME};
pub use nostr_relays::{NostrError, NostrRelays, PUBLIC_RELAYS};
pub use pair_code::{MAX_NAMEPLATE, PairCode};
pub use pairing::{CodePairing, Exchange, PairError, Paired, ScannedQr, ShowQr};
pub use record::{Record, RecordError, Trust};
pub use rendezvous::{SEALED_LEN, Slot, day_of};
pub use safety::SafetyNumber;
pub use tls::{POST_QUANTUM, crypto_provider, install_crypto_provider, key_exchange};
pub use vault::{Found, Place, Vault};
