//! The TLS settings under every iroh connection.

use std::sync::Arc;

use iroh::endpoint::Connection;
use rustls::NamedGroup;
use rustls::crypto::{CryptoProvider, aws_lc_rs};

/// The hybrid post-quantum key exchange: X25519 together with ML-KEM-768.
pub const POST_QUANTUM: NamedGroup = NamedGroup::X25519MLKEM768;

/// aws-lc-rs with [`POST_QUANTUM`] as the first choice.
///
/// Two Bloop endpoints always agree on it. The classical groups stay after it because the
/// same provider also makes HTTPS connections to relays, which may not offer it yet; TLS 1.3
/// signs the whole handshake, so nobody in the middle can push two Bloop ends down to them.
pub fn crypto_provider() -> Arc<CryptoProvider> {
    let mut provider = aws_lc_rs::default_provider();
    provider.kx_groups.sort_by_key(|group| group.name() != POST_QUANTUM);
    Arc::new(provider)
}

/// The key exchange group this connection's handshake settled on.
pub fn key_exchange(connection: &Connection) -> Option<NamedGroup> {
    connection
        .handshake_data()?
        .downcast::<noq::crypto::rustls::HandshakeData>()
        .ok()?
        .negotiated_key_exchange_group
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_quantum_comes_first() {
        let groups: Vec<_> = crypto_provider().kx_groups.iter().map(|g| g.name()).collect();
        assert_eq!(groups.first(), Some(&POST_QUANTUM));
        assert!(groups.contains(&NamedGroup::X25519), "classical fallback kept: {groups:?}");
    }
}
