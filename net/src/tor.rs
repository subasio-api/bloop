//! Tor, through Arti (C10): the last fallback path and Private mode (`docs/connectivity.md`).
//!
//! One [`Tor`] client per app runs inside the process; no Tor program is needed. Its state (the
//! guards it picked, the onion service's identity key) and its directory cache live in a folder
//! of the app's own. Contacts reach the owner's [`OnionService`] by its `.onion` address and
//! their [`DiscoverySecret`]; strangers who learn the address alone cannot (restricted discovery).

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::io;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use arti_client::config::{BoolOrAuto, TorClientConfigBuilder};
use arti_client::{DataStream, HsId, KeystoreSelector, StreamPrefs, TorClient};
use tor_rtcompat::PreferredRuntime;

use crate::nostr_relays::OutDialer;
use crate::onion::{DiscoverySecret, OnionService, onion_name};
use crate::tor_transport::{OnionDialer, OnionLink, TorPaths};
use crate::transfer::lock;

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

    /// Opens a stream through a Tor exit to `host:port` on the open internet (Nostr relays in
    /// Private mode), so the host sees the exit's address, not this computer's.
    pub async fn connect_out(&self, host: &str, port: u16) -> Result<DataStream, TorError> {
        self.client.connect((host, port)).await.map_err(TorError::Arti)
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

/// Dials contacts' onion services for the Tor transport, each with its discovery secret.
pub struct TorDialer {
    tor: Tor,
    secrets: Mutex<HashMap<[u8; 32], Arc<DiscoverySecret>>>,
}

impl TorDialer {
    pub fn new(tor: Tor) -> Self {
        Self { tor, secrets: Mutex::default() }
    }

    /// Learns a contact's onion address (from its record) and the secret that finds it. Returns
    /// the onion id, for [`crate::tor_addr`].
    pub fn add_contact(&self, address: &str, secret: DiscoverySecret) -> Result<[u8; 32], TorError> {
        let id: HsId = address.parse().map_err(|_| TorError::BadAddress)?;
        let onion: [u8; 32] = *id.as_ref();
        lock(&self.secrets).insert(onion, Arc::new(secret));
        Ok(onion)
    }
}

impl OnionDialer for TorDialer {
    fn dial(&self, onion: [u8; 32]) -> Pin<Box<dyn Future<Output = io::Result<Box<dyn OnionLink>>> + Send>> {
        let secret = lock(&self.secrets).get(&onion).cloned();
        let tor = self.tor.clone();
        Box::pin(async move {
            let secret = secret.ok_or_else(|| io::Error::other("no secret for this onion service"))?;
            let address = onion_name(&HsId::from(onion));
            let stream = tor.connect(&address, &secret).await.map_err(io::Error::other)?;
            Ok(Box::new(stream) as Box<dyn OnionLink>)
        })
    }
}

/// Nostr relays in Private mode are reached through Tor's exits.
impl OutDialer for Tor {
    fn connect_out(&self, host: String, port: u16) -> Pin<Box<dyn Future<Output = io::Result<Box<dyn OnionLink>>> + Send>> {
        let tor = self.clone();
        Box::pin(async move {
            let stream = tor.connect_out(&host, port).await.map_err(io::Error::other)?;
            Ok(Box::new(stream) as Box<dyn OnionLink>)
        })
    }
}

/// Hands every stream `service` accepts to the Tor transport, until the service stops.
pub fn serve_paths(mut service: OnionService, paths: TorPaths) {
    tokio::spawn(async move {
        while let Some(stream) = service.accept().await {
            paths.accept(Box::new(stream));
        }
    });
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
