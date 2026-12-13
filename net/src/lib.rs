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
//! sealed one by one and checked with BLAKE3 ([`Sealer`], [`Opener`]), resumable from any chunk,
//! with names, sizes and folders in an encrypted manifest ([`ManifestSealer`], [`ManifestOpener`]).
//! That layer is its own crate (`filelayer/`, re-exported here), so browsers run the same code as
//! WebAssembly (`filelayer/wasm/`). They stream from and to disk ([`FileSource`], [`FileSink`]): a received file keeps a hidden
//! partial name until it checks out, its name is cleaned, and nothing is written over. Over one or
//! more iroh connections, [`send_files`] and [`receive_files`] carry a whole transfer of any
//! size, its files cut into [`Part`]s that the connections share.
//!
//! Between the desktop apps a transfer is offered and fetched: [`Outbox::offer`] lists the files
//! and gives a [`Ticket`] for the receiver; nothing is sent until the receiver, once its person
//! has accepted, comes for it with [`fetch`]. A [`Meter`] counts the bytes for progress.
//!
//! When no live path gets through ([`connect_or_capsule`]), a transfer can go as a Capsule: one
//! encrypted file only the paired contact can open ([`export_capsule`], [`import_capsule`]).

mod auth;
mod board;
mod bridges;
mod capsule;
mod capsule_error;
mod capsule_files;
mod contact_book;
mod diagnose;
mod disk_error;
mod endpoint;
mod fetch;
mod home_relay;
mod file_sink;
mod file_source;
mod identity;
mod incoming;
mod keystore;
mod listing;
mod local;
mod lookup;
mod meter;
mod nearby;
mod nearby_code;
mod nostr;
mod nostr_relays;
mod onion;
mod outbox;
mod send_end;
mod outgoing;
mod pair_code;
mod pairing;
mod part;
mod part_sink;
mod path_rank;
mod placement;
mod racer;
mod reach;
mod receive;
mod record;
mod relay_trust;
mod rendezvous;
mod resume;
mod route_watch;
mod safe_name;
mod safety;
mod send;
mod shield;
mod ticket;
mod tls;
mod tor;
mod tor_access;
mod tor_route;
mod tor_transport;
mod transfer;
mod transfer_error;
mod vault;

pub use auth::{
    Answer, AuthError, CHALLENGE_LEN, Challenge, PROOF_LEN, Role, authenticate, channel_binding,
};
pub use board::Board;
pub use bridges::{BridgeLines, Bridges, Helpers};
pub use capsule::{CAPSULE_RECORD_LEN, CAPSULE_SALT_LEN, CapsuleKey};
pub use capsule_error::CapsuleError;
pub use capsule_files::{Imported, export_capsule, import_capsule};
pub use bloop_file_layer::{
    CHUNK_LEN, Chunk, Entry, EntryKind, FILE_KEY_LEN, FileError, FileKey, Frame, MANIFEST_PAD, MAX_CHUNKS, MAX_DEPTH,
    MAX_FRAME_LEN, MAX_NAME_LEN, ManifestOpener, ManifestSealer, Opener, Sealer, Suite, Summary, chunk_hash,
};
pub use diagnose::{Nat, PUBLIC_RELAY_HOSTS, PUBLIC_STUN, Report, TOR_AUTHORITIES, Targets, run as run_connection_test};
pub use disk_error::DiskError;
pub use endpoint::{ALPN, builder, nearby_builder, private_builder, with_tor};
pub use fetch::{Fetch, FetchControl, Fetched, fetch};
pub use home_relay::{Admitted, HomeRelay, RELAY_CERT_NAME, RelayCert};
pub use file_sink::FileSink;
pub use file_source::FileSource;
pub use identity::{ENDPOINT_KEY_LIFETIME, EndpointKey, IdentityKey, KeyError, Origin};
pub use incoming::IncomingFiles;
pub use keystore::{FileStore, MemoryStore, OsKeyStore, Secret, SecretStore, StoreError};
pub use listing::{Totals, list_paths};
pub use local::{LocalNetwork, MAX_TAGS};
pub use lookup::{LookupError, REPUBLISH, RendezvousLookup};
pub use meter::Meter;
pub use nearby::{NEARBY_ALPN, NearbyError, NearbyHost, NearbyJoin, NearbyLink};
pub use nearby_code::{BadNearbyCode, MAX_NEARBY_ADDRS};
pub use nostr::{KIND as NOSTR_KIND, LIFETIME as NOSTR_LIFETIME};
pub use nostr_relays::{NostrError, NostrRelays, OutDialer, PUBLIC_RELAYS};
pub use outbox::{Offered, Outbox, SendStatus};
pub use outgoing::{NextPart, Outgoing, OutgoingFiles};
pub use pair_code::{MAX_NAMEPLATE, PairCode};
pub use pairing::{CodePairing, Exchange, PairError, Paired, ScannedQr, ShowQr};
pub use part::{PART_CHUNKS, PART_HEAD_LEN, Part, Span, part_count};
pub use part_sink::PartSink;
pub use placement::{Placement, Placer};
pub use racer::{Action, Racer, RacerConfig, Route};
pub use reach::{Reached, connect_or_capsule};
pub use receive::{receive_files, receive_files_metered};
pub use record::{Record, RecordError, Trust};
pub use relay_trust::{RelayPin, RelayPins, pin_of, relay_trust, relay_trust_shared};
pub use rendezvous::{SEALED_LEN, Slot, day_of};
pub use resume::{Have, Kept, MAX_HAVE};
pub use route_watch::{KnownPaths, route_of, watch_routes};
pub use safe_name::{MAX_SAVED_NAME, clean_name};
pub use safety::SafetyNumber;
pub use send::{send_files, send_files_metered};
pub use shield::{Face, Shield, face_for, racer_for, seal_for};
pub use ticket::{BadTicket, TOKEN_LEN, Ticket, Token};
pub use onion::{DiscoveryKey, DiscoverySecret, Listing, MAX_DISCOVERY_KEYS, OnionService, onion_address, onion_id};
pub use tls::{POST_QUANTUM, crypto_provider, install_crypto_provider, key_exchange};
pub use path_rank::PathLadder;
pub use tor::{ONION_PORT, Tor, TorDialer, TorError, serve_paths};
pub use tor_access::{TorAccess, TorReady, TorStarting, Tried, ladder, start_first, tor_starting};
pub use tor_route::connect_racing;
pub use tor_transport::{OnionDialer, OnionLink, TOR_TRANSPORT_ID, TorPaths, tor_addr};
pub use transfer::MAX_LANES;
pub use transfer_error::TransferError;
pub use vault::{Found, Place, Vault};
