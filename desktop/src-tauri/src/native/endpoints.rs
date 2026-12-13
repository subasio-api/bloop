//! The app's two endpoints, each started on first use: the open one and the shielded one.

use std::sync::Arc;

use bloop_net::{Outbox, RelayPins, builder, relay_trust_shared};
use iroh::RelayMode;
use iroh::endpoint::PortmapperConfig;

use super::shield::Shielded;
use super::{Listen, Native, RELAY_WAIT};

impl Native {
    /// The open endpoint's outbox, binding the endpoint the first time. On the network it uses
    /// n0's public relays first (item 42): it waits up to [`RELAY_WAIT`] to reach its home relay
    /// so the first ticket carries it, and if none answers, tickets carry only its IP addresses.
    /// The home relay serves this endpoint (the owner's own). Home relays are trusted by the pins
    /// the app learns (`home.rs`).
    pub(super) async fn outbox(&self) -> Result<&Arc<Outbox>, String> {
        let (listen, contacts, pins) = (self.listen, self.contacts.clone(), self.pins.clone());
        self.outbox
            .get_or_try_init(|| async move {
                let endpoint = match listen {
                    Listen::Network => {
                        let trust = relay_trust_shared(pins);
                        let endpoint = builder(RelayMode::Default).ca_tls_config(trust).bind().await.map_err(|e| e.to_string())?;
                        let _ = tokio::time::timeout(RELAY_WAIT, endpoint.online()).await;
                        endpoint
                    }
                    Listen::Loopback => loopback(pins).await?,
                };
                contacts.own(endpoint.id());
                Ok(Arc::new(Outbox::new(endpoint)))
            })
            .await
    }

    /// The shielded endpoint, started the first time (see `shield.rs`).
    pub(super) async fn shielded(&self) -> Result<&Shielded, String> {
        self.shielded.get_or_try_init(|| (self.bind_shielded)(self.contacts.clone())).await
    }
}

/// An endpoint on 127.0.0.1 only, with nothing else: two apps on one computer. A home relay it is
/// given later is trusted by `pins`.
pub(super) async fn loopback(pins: RelayPins) -> Result<iroh::Endpoint, String> {
    let builder = builder(RelayMode::Disabled).portmapper_config(PortmapperConfig::Disabled).clear_ip_transports();
    let builder = builder.ca_tls_config(relay_trust_shared(pins));
    builder.bind_addr("127.0.0.1:0").map_err(|e| e.to_string())?.bind().await.map_err(|e| e.to_string())
}
