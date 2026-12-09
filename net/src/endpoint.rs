//! Building Bloop's iroh endpoints.

use iroh::endpoint::{Builder, presets};
use iroh::tls::CaTlsConfig;
use iroh::{Endpoint, RelayMode};

use crate::tls::crypto_provider;

/// The protocol name both ends announce. The number changes when the wire format does.
pub const ALPN: &[u8] = b"bloop/1";

/// An endpoint builder with Bloop's TLS settings, the given relays, and no address lookup.
///
/// It starts from iroh's `Minimal` preset, which sets only what an endpoint needs to bind and
/// never adds n0's DNS publisher or resolver; Bloop's post-quantum provider then replaces the
/// preset's. `Minimal` leaves relays off, so the caller always says which relays to use.
///
/// Nothing is published or looked up: contacts are found through Bloop's own encrypted records.
/// iroh's own defaults stay for the rest: it listens on IPv4 and IPv6, and asks the router to
/// forward its port (UPnP, PCP, NAT-PMP).
///
/// With relays (the app uses n0's public ones, [`RelayMode::Default`]), a connection given the
/// other side's relay starts there at once and iroh hole punches over IPv6 and IPv4 meanwhile,
/// moving the same connection to the direct path when one works (item 42; see
/// [`crate::watch_routes`]). A relay only ever carries QUIC packets it cannot read. Relays are
/// checked against the Mozilla roots compiled in (`webpki-roots`, already in the tree), so no
/// system store is read.
pub fn builder(relay_mode: RelayMode) -> Builder {
    Endpoint::builder(presets::Minimal)
        .crypto_provider(crypto_provider())
        .ca_tls_config(CaTlsConfig::embedded())
        .clear_address_lookup()
        .relay_mode(relay_mode)
        .alpns(vec![ALPN.to_vec()])
}
