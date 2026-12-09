//! Spike for item 46 (C8): how the iroh relay client can trust a home relay.
//!
//! A home relay has no name, only its public IP address, and no certificate a browser or the
//! Mozilla roots would accept unless it gets a Let's Encrypt IP certificate. Between apps it can
//! instead keep one self-signed certificate and have its hash handed over at pairing. iroh takes
//! one TLS setting for every relay an endpoint uses (`CaTlsConfig`), so the pin goes into a
//! verifier of our own (`CaTlsConfig::custom_server_cert_verifier`): a pinned address is checked
//! against its pin and nothing else, every other relay (n0's) against the Mozilla roots as now.
//!
//! These tests run a real iroh relay on `127.0.0.1` (an address, as a home relay is reached) with
//! a self-signed certificate for that address, and an endpoint whose only way out is that relay.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bloop_net::{builder, crypto_provider};
use iroh::endpoint::PortmapperConfig;
use iroh::tls::CaTlsConfig;
use iroh::{Endpoint, RelayMode, RelayUrl};
use iroh_relay::server::{CertConfig, RelayConfig, Server, ServerConfig, TlsConfig};
use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, Error, SignatureScheme};
use sha2::{Digest, Sha256};

/// Long enough for a relay on loopback to answer many times over.
const ONLINE: Duration = Duration::from_secs(5);

/// Pinned relays by address (as the TLS server name: `127.0.0.1`), SHA-256 of the certificate.
/// Any other relay goes to the Mozilla roots.
#[derive(Debug)]
struct PinnedRelays {
    pins: HashMap<String, [u8; 32]>,
    roots: Arc<WebPkiServerVerifier>,
    provider: Arc<CryptoProvider>,
}

impl PinnedRelays {
    fn config(pins: HashMap<String, [u8; 32]>) -> CaTlsConfig {
        CaTlsConfig::custom_server_cert_verifier(Arc::new(move |provider: Arc<CryptoProvider>| {
            let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
            let roots = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone())
                .build()
                .map_err(std::io::Error::other)?;
            Ok(Arc::new(PinnedRelays { pins: pins.clone(), roots, provider }) as Arc<dyn ServerCertVerifier>)
        }))
    }
}

impl ServerCertVerifier for PinnedRelays {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        match self.pins.get(server_name.to_str().as_ref()) {
            Some(pin) if Sha256::digest(end_entity.as_ref()).as_slice() == pin => Ok(ServerCertVerified::assertion()),
            Some(_) => Err(Error::General("not the pinned home relay certificate".into())),
            None => self.roots.verify_server_cert(end_entity, intermediates, server_name, ocsp, now),
        }
    }

    // The handshake is still signed with the pinned certificate's key.
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// A relay on `host` with a fresh self-signed certificate for that address: its URL, and the
/// SHA-256 of the certificate (what pairing would hand over).
async fn home_relay(host: &str) -> (Server, RelayUrl, [u8; 32]) {
    let cert = rcgen::generate_simple_self_signed(vec![host.to_string()]).expect("certificate");
    let der = cert.cert.der().clone();
    let pin: [u8; 32] = Sha256::digest(der.as_ref()).into();
    let key = PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der());
    let server_config = rustls::ServerConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()
        .expect("TLS 1.3")
        .with_no_client_auth()
        .with_single_cert(vec![der], key.into())
        .expect("certificate fits its key");

    let any: SocketAddr = format!("{}:0", if host.contains(':') { format!("[{host}]") } else { host.into() })
        .parse()
        .expect("address");
    let mut relay = RelayConfig::new(any);
    relay.tls = Some(TlsConfig::new(any, CertConfig::Manual { server_config }));
    let mut config = ServerConfig::default();
    config.relay = Some(relay);
    let server = Server::spawn(config).await.expect("relay starts");
    let url = format!("https://{}/", server.https_addr().expect("https")).parse().expect("relay url");
    (server, url, pin)
}

/// An endpoint whose only way out is `relay`, trusting relays by `tls`: whether it gets online.
async fn reaches(relay: &RelayUrl, tls: CaTlsConfig) -> bool {
    let endpoint: Endpoint = builder(RelayMode::custom([relay.clone()]))
        .ca_tls_config(tls)
        .portmapper_config(PortmapperConfig::Disabled)
        .clear_ip_transports()
        .bind()
        .await
        .expect("endpoint binds");
    let online = tokio::time::timeout(ONLINE, endpoint.online()).await.is_ok();
    endpoint.close().await;
    online
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pinned_home_relay_is_trusted_by_address() {
    let (_server, url, pin) = home_relay("127.0.0.1").await;
    let pins = HashMap::from([("127.0.0.1".to_string(), pin)]);
    assert!(reaches(&url, PinnedRelays::config(pins)).await, "the pinned relay carries the endpoint");
}

/// iroh 1.6's relay client names the server from the URL's host as written, so an IPv6 address
/// keeps its brackets (`[::1]`), which rustls does not take as a name: no TLS name, no connection,
/// whatever the pin. A home relay is published by IPv4 address (or a name) until iroh changes
/// this; if this test starts failing, it has, and IPv6 home relays work.
#[tokio::test(flavor = "multi_thread")]
async fn an_ipv6_address_relay_cannot_be_reached_in_iroh_1_6() {
    let (_server, url, pin) = home_relay("::1").await;
    assert_eq!(url.host_str(), Some("[::1]"));
    let pins = HashMap::from([("::1".to_string(), pin)]);
    assert!(!reaches(&url, PinnedRelays::config(pins)).await, "iroh fixed IPv6 relay addresses");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_different_certificate_at_the_pinned_address_is_refused() {
    let (_server, url, mut pin) = home_relay("127.0.0.1").await;
    pin[0] ^= 1;
    let pins = HashMap::from([("127.0.0.1".to_string(), pin)]);
    assert!(!reaches(&url, PinnedRelays::config(pins)).await, "a swapped certificate is not the home relay");
}

#[tokio::test(flavor = "multi_thread")]
async fn relays_without_a_pin_still_need_a_public_certificate() {
    let (_server, url, pin) = home_relay("127.0.0.1").await;
    // Pinned for another address: this one goes to the Mozilla roots, which refuse it.
    let pins = HashMap::from([("127.0.0.2".to_string(), pin)]);
    assert!(!reaches(&url, PinnedRelays::config(pins)).await, "no pin, no public certificate");
    assert!(!reaches(&url, CaTlsConfig::embedded()).await, "the app's present setting refuses it too");
}
