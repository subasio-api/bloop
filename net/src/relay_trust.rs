//! How an endpoint trusts its relays (item 46, C8 finding in PROGRESS.md).
//!
//! A home relay is reached by its IP address and keeps one self-signed certificate, whose
//! SHA-256 ([`crate::RelayCert::pin`]) reaches its contacts at pairing. iroh takes one TLS
//! setting for all of an endpoint's relays, so this verifier holds the pins: a pinned address is
//! checked against its pin and nothing else, and every other relay (n0's) against the Mozilla
//! roots compiled in, as [`crate::builder`] does without pins. The handshake is still signed with
//! the certificate's key either way.

use std::collections::HashMap;
use std::io;
use std::net::IpAddr;
use std::sync::Arc;

use iroh::tls::CaTlsConfig;
use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, Error, RootCertStore, SignatureScheme};
use sha2::{Digest, Sha256};

/// The SHA-256 of a relay's certificate (DER).
pub type RelayPin = [u8; 32];

/// The pin of certificate `der`.
pub fn pin_of(der: &[u8]) -> RelayPin {
    Sha256::digest(der).into()
}

/// Relay trust with `pins` (home relays by IP address); every other relay needs a certificate
/// from the Mozilla roots. With no pins this is the same as `CaTlsConfig::embedded()`.
///
/// iroh 1.6 cannot reach a relay by IPv6 address at all (C8 finding), so only IPv4 pins can be
/// used for now; IPv6 ones are kept for when it can.
pub fn relay_trust(pins: HashMap<IpAddr, RelayPin>) -> CaTlsConfig {
    let pins: Arc<HashMap<String, RelayPin>> = Arc::new(pins.into_iter().map(|(ip, pin)| (ip.to_string(), pin)).collect());
    CaTlsConfig::custom_server_cert_verifier(Arc::new(move |provider: Arc<CryptoProvider>| {
        let roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        let roots = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone()).build().map_err(io::Error::other)?;
        Ok(Arc::new(PinnedRelays { pins: pins.clone(), roots, provider }) as Arc<dyn ServerCertVerifier>)
    }))
}

#[derive(Debug)]
struct PinnedRelays {
    /// By the TLS server name iroh gives for an address URL (`ServerName::to_str`).
    pins: Arc<HashMap<String, RelayPin>>,
    roots: Arc<WebPkiServerVerifier>,
    provider: Arc<CryptoProvider>,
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
            Some(pin) if pin_of(end_entity) == *pin => Ok(ServerCertVerified::assertion()),
            Some(_) => Err(Error::General("not the pinned home relay certificate".into())),
            None => self.roots.verify_server_cert(end_entity, intermediates, server_name, ocsp, now),
        }
    }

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
