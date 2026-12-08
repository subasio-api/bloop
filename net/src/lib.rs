//! Account-free connectivity for Bloop (`docs/connectivity.md`).
//!
//! An iroh endpoint runs QUIC over TLS 1.3 between endpoint keys. Bloop builds it on
//! aws-lc-rs with the hybrid X25519MLKEM768 key exchange preferred, so recorded traffic
//! stays safe against a future quantum computer.

mod endpoint;
mod tls;

pub use endpoint::{ALPN, builder};
pub use tls::{POST_QUANTUM, crypto_provider, install_crypto_provider, key_exchange};
