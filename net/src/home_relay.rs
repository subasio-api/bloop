//! The home relay (C9): an iroh relay inside the desktop app, off unless the person turns it on.
//!
//! It carries QUIC packets it cannot read for endpoints that cannot reach each other directly,
//! over HTTPS on one TCP port, which it asks the router to forward (UPnP, PCP or NAT-PMP) so
//! contacts outside the home network can reach it. It keeps one self-signed certificate in the
//! key store, so its pin ([`RelayCert::pin`]) stays the same across restarts and contacts can
//! trust it by that pin ([`crate::relay_trust`]); no certificate authority is involved (C8
//! finding). Plain HTTP (iroh's captive portal probe) is served on loopback only, and the relay
//! runs no QUIC address discovery, so it opens no UDP port. It serves only the endpoints in its
//! [`Admitted`] set; a path through it counts as [`crate::Route::HomeRelay`], ahead of n0's
//! relays, once the watcher is told its URL ([`crate::watch_routes`]).

use std::collections::HashSet;
use std::io;
use std::net::{SocketAddr, SocketAddrV4};
use std::num::NonZeroU16;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use iroh::EndpointId;
use iroh_relay::server::{Access, AccessControl, CertConfig, ClientRequest, RelayConfig, Server, ServerConfig, TlsConfig};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::sync::watch;
use zeroize::Zeroizing;

use crate::keystore::StoreError;
use crate::vault::Vault;
use crate::relay_trust::{RelayPin, pin_of};
use crate::tls::crypto_provider;

/// The key store name of the home relay's certificate and key.
pub const RELAY_CERT_NAME: &str = "home-relay-certificate";

/// The name in the certificate. Contacts check the pin, never the name; `.invalid` can never be
/// a real host.
const CERT_NAME: &str = "home-relay.bloop.invalid";

/// How long stopping waits for the router to take its port back.
const RELEASE_WAIT: Duration = Duration::from_secs(2);

/// The home relay's self-signed certificate and its private key.
pub struct RelayCert {
    cert: Vec<u8>,
    key: Zeroizing<Vec<u8>>,
}

impl RelayCert {
    /// A new certificate with a new P-256 key.
    pub fn generate() -> Result<Self, StoreError> {
        let made = rcgen::generate_simple_self_signed(vec![CERT_NAME.to_owned()]).map_err(|e| StoreError(format!("certificate: {e}")))?;
        Ok(Self { cert: made.cert.der().to_vec(), key: Zeroizing::new(made.signing_key.serialize_der()) })
    }

    /// The certificate kept in `vault`, or a new one kept there, so the pin outlives the app. A
    /// damaged one is an error and stays as it is: replacing it would break every contact's pin.
    pub fn load_or_create(vault: &Vault) -> Result<Self, StoreError> {
        if let Some(found) = vault.read(RELAY_CERT_NAME)? {
            let kept = Self::from_secret(&found.secret)?;
            kept.server_config().map_err(|e| StoreError(format!("home relay certificate: {e}")))?;
            return Ok(kept);
        }
        let made = Self::generate()?;
        vault.write(RELAY_CERT_NAME, &made.to_secret())?;
        Ok(made)
    }

    /// What contacts check the relay by: the SHA-256 of the certificate.
    pub fn pin(&self) -> RelayPin {
        pin_of(&self.cert)
    }

    /// Certificate length (2 bytes, big-endian), certificate, key.
    fn to_secret(&self) -> Zeroizing<Vec<u8>> {
        let len = u16::try_from(self.cert.len()).expect("a self-signed certificate is small");
        let mut out = Zeroizing::new(Vec::with_capacity(2 + self.cert.len() + self.key.len()));
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&self.cert);
        out.extend_from_slice(&self.key);
        out
    }

    fn from_secret(secret: &[u8]) -> Result<Self, StoreError> {
        let bad = || StoreError("home relay certificate: damaged".to_owned());
        let (len, rest) = secret.split_first_chunk::<2>().ok_or_else(bad)?;
        let len = usize::from(u16::from_be_bytes(*len));
        if len == 0 || rest.len() <= len {
            return Err(bad());
        }
        let (cert, key) = rest.split_at(len);
        Ok(Self { cert: cert.to_vec(), key: Zeroizing::new(key.to_vec()) })
    }

    fn server_config(&self) -> io::Result<rustls::ServerConfig> {
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key.to_vec()));
        rustls::ServerConfig::builder_with_provider(crypto_provider())
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_no_client_auth()
            .with_single_cert(vec![self.cert.clone().into()], key)
            .map_err(io::Error::other)
    }
}

/// Who may use the home relay: the owner's own endpoints and their contacts' (item 48). Endpoint
/// ids change every day, so the app keeps this up to date from its contacts' records. The relay
/// asks it once per connection, after the client has proven its endpoint id; a change applies to
/// connections made after it. Everyone else is refused, so the relay carries nothing for
/// strangers.
#[derive(Clone, Debug, Default)]
pub struct Admitted(Arc<RwLock<HashSet<EndpointId>>>);

impl Admitted {
    /// Admits exactly `ids` from now on.
    pub fn set(&self, ids: impl IntoIterator<Item = EndpointId>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = ids.into_iter().collect();
    }

    pub fn insert(&self, id: EndpointId) {
        self.0.write().unwrap_or_else(PoisonError::into_inner).insert(id);
    }

    pub fn contains(&self, id: &EndpointId) -> bool {
        self.0.read().unwrap_or_else(PoisonError::into_inner).contains(id)
    }
}

impl AccessControl for Admitted {
    fn on_connect(&self, request: &ClientRequest) -> impl Future<Output = Access> + Send {
        let admitted = self.contains(&request.endpoint_id());
        async move { if admitted { Access::Allow } else { Access::Deny { reason: None } } }
    }
}

/// A running home relay. [`HomeRelay::stop`] ends it and releases the router's port.
pub struct HomeRelay {
    server: Server,
    addr: SocketAddr,
    pin: RelayPin,
    mapper: Option<portmapper::Client>,
}

impl HomeRelay {
    /// Starts serving HTTPS on `bind` (port 0 picks one) with `cert` for the endpoints in
    /// `admitted` only, and with `port_map` asks the router to forward that TCP port.
    pub async fn start(cert: &RelayCert, bind: SocketAddr, port_map: bool, admitted: Admitted) -> io::Result<Self> {
        let loopback: SocketAddr = if bind.is_ipv6() { "[::1]:0" } else { "127.0.0.1:0" }.parse().expect("loopback address");
        let mut relay = RelayConfig::new(loopback);
        relay.tls = Some(TlsConfig::new(bind, CertConfig::Manual { server_config: cert.server_config()? }));
        relay.access = Arc::new(admitted);
        let mut config = ServerConfig::default();
        config.relay = Some(relay);
        let server = Server::spawn(config).await.map_err(io::Error::other)?;
        let addr = server.https_addr().ok_or_else(|| io::Error::other("the relay serves no HTTPS"))?;

        let mapper = port_map.then(|| {
            let mapper = portmapper::Client::new(portmapper::Config { protocol: portmapper::Protocol::Tcp, ..Default::default() });
            if let Some(port) = NonZeroU16::new(addr.port()) {
                mapper.update_local_port(port);
            }
            mapper
        });
        Ok(Self { server, addr, pin: cert.pin(), mapper })
    }

    /// Where it listens on this device.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Its certificate's pin.
    pub fn pin(&self) -> RelayPin {
        self.pin
    }

    /// The router's public address forwarding to it, once a mapping holds; always `None`
    /// without port mapping.
    pub fn mapped_addr(&self) -> watch::Receiver<Option<SocketAddrV4>> {
        match &self.mapper {
            Some(mapper) => mapper.watch_external_address(),
            None => watch::channel(None).1,
        }
    }

    /// Releases the router's port and stops serving; returns once every connection is closed.
    /// Dropping the mapper ends its task, so it first gets [`RELEASE_WAIT`] to give the mapping
    /// back; one that is not given back ends with its lease.
    pub async fn stop(self) -> io::Result<()> {
        if let Some(mapper) = self.mapper {
            let mut mapped = mapper.watch_external_address();
            mapper.deactivate();
            let _ = tokio::time::timeout(RELEASE_WAIT, mapped.wait_for(Option::is_none)).await;
        }
        self.server.shutdown().await.map_err(io::Error::other)
    }
}
