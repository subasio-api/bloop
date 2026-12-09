//! Tor, through Arti (C10): the last fallback path and Private mode (`docs/connectivity.md`).
//!
//! One [`Tor`] client per app runs inside the process; no Tor program is needed. Its state (the
//! guards it picked, the onion service's identity key) and its directory cache live in a folder
//! of the app's own. Contacts reach the owner's [`OnionService`] by its `.onion` address and
//! their [`DiscoverySecret`]; strangers who learn the address alone cannot (restricted discovery).

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use arti_client::config::{BoolOrAuto, TorClientConfigBuilder};
use arti_client::{DataStream, HsId, KeystoreSelector, StreamPrefs, TorClient};
use tor_rtcompat::PreferredRuntime;

use crate::onion::{DiscoverySecret, OnionService};

/// The port Bloop's streams use inside the onion service (never a port on the computer).
pub const ONION_PORT: u16 = 443;

/// Why Tor could not do what was asked.
#[derive(Debug)]
pub enum TorError {
    /// Arti itself: bootstrapping, a circuit, the descriptor, the stream.
    Arti(arti_client::Error),
    /// The settings were refused.
    Config(String),
    /// The onion service could not start or stopped.
    Service(String),
    /// Not a v3 `.onion` address.
    BadAddress,
}

impl fmt::Display for TorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Arti(error) => error.fmt(f),
            Self::Config(why) => write!(f, "tor settings: {why}"),
            Self::Service(why) => write!(f, "onion service: {why}"),
            Self::BadAddress => f.write_str("not an onion address"),
        }
    }
}

impl std::error::Error for TorError {}

/// A Tor client inside the app.
#[derive(Clone)]
pub struct Tor {
    client: Arc<TorClient<PreferredRuntime>>,
}

impl Tor {
    /// Starts Tor with its state and cache under `dir`, and waits until it has a working view of
    /// the network. Call from inside a tokio runtime.
    pub async fn start(dir: &Path) -> Result<Self, TorError> {
        let client = TorClient::create_bootstrapped(config(dir)?).await.map_err(TorError::Arti)?;
        Ok(Self { client })
    }

    /// Starts the onion service named `nickname` (its identity key is kept under that name, so
    /// the address survives restarts), findable only with one of `contacts`' secrets.
    pub fn serve(
        &self,
        nickname: &str,
        contacts: &[crate::onion::DiscoveryKey],
    ) -> Result<OnionService, TorError> {
        OnionService::launch(&self.client, nickname, contacts)
    }

    /// Opens a stream to Bloop's port on the onion service at `address`, finding it with
    /// `secret`. The stream is end-to-end encrypted by Tor to that service's key.
    pub async fn connect(
        &self,
        address: &str,
        secret: &DiscoverySecret,
    ) -> Result<DataStream, TorError> {
        let id: HsId = address.parse().map_err(|_| TorError::BadAddress)?;
        self.hold_secret(id, secret)?;
        let mut prefs = StreamPrefs::new();
        prefs.connect_to_onion_services(BoolOrAuto::Explicit(true));
        self.client
            .connect_with_prefs((address, ONION_PORT), &prefs)
            .await
            .map_err(TorError::Arti)
    }

    /// Puts `secret` in Arti's key store for `id`, in place of any older one.
    fn hold_secret(&self, id: HsId, secret: &DiscoverySecret) -> Result<(), TorError> {
        let client = &self.client;
        client
            .remove_service_discovery_key(KeystoreSelector::Primary, id)
            .map_err(TorError::Arti)?;
        client
            .insert_service_discovery_key(KeystoreSelector::Primary, id, secret.secret())
            .map_err(TorError::Arti)?;
        Ok(())
    }
}

/// Arti's settings with state and cache under `dir`.
fn config(dir: &Path) -> Result<arti_client::TorClientConfig, TorError> {
    // Arti's links use rustls' process default; make it Bloop's provider (if the app has not
    // already: a default once chosen stays).
    let _ = crate::install_crypto_provider();
    TorClientConfigBuilder::from_directories(dir.join("state"), dir.join("cache"))
        .build()
        .map_err(|error| TorError::Config(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_v3_onion_addresses_are_accepted() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let dir = std::env::temp_dir().join(format!("bloop-tor-unit-{}", std::process::id()));
        let result = rt.block_on(async {
            // Not started: an address is checked before Tor is needed, so a bad one fails the
            // same way on a client that never bootstrapped.
            let config = config(&dir).unwrap();
            let client = TorClient::builder()
                .config(config)
                .bootstrap_behavior(arti_client::BootstrapBehavior::Manual)
                .create_unbootstrapped()
                .unwrap();
            let tor = Tor { client };
            let secret = DiscoverySecret::random();
            let a = tor.connect("example.com", &secret).await.err();
            let b = tor.connect("abc.onion", &secret).await.err();
            (a, b)
        });
        drop(rt); // Arti's tasks hold files in `dir` until the runtime stops.
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(result.0, Some(TorError::BadAddress)));
        assert!(matches!(result.1, Some(TorError::BadAddress)));
    }
}
