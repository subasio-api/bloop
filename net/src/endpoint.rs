//! Building Bloop's iroh endpoints.

use iroh::endpoint::{Builder, presets};
use iroh::{Endpoint, RelayMode};

use crate::tls::crypto_provider;

/// The protocol name both ends announce. The number changes when the wire format does.
pub const ALPN: &[u8] = b"bloop/1";

/// An endpoint builder with Bloop's TLS settings and no address lookup.
///
/// Nothing is published or looked up (contacts are found through Bloop's own encrypted
/// records), and the caller chooses the relays.
pub fn builder(relay_mode: RelayMode) -> Builder {
    Endpoint::builder(presets::Empty)
        .crypto_provider(crypto_provider())
        .relay_mode(relay_mode)
        .alpns(vec![ALPN.to_vec()])
}
