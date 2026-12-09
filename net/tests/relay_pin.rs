//! The home relay (items 46 and 47): trusted by a pinned certificate, and started and stopped
//! cleanly.
//!
//! Each test runs a real home relay ([`HomeRelay`]) on a loopback address, as a home relay is
//! reached by address, and an endpoint whose only way out is that relay (no UDP, no port mapping).
//! Port mapping is left off: on this machine it would open a port on the real router. Who the
//! relay admits is tested in `tests/home_relay.rs`.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, TcpListener};
use std::time::Duration;

use bloop_net::{Admitted, HomeRelay, MemoryStore, RELAY_CERT_NAME, RelayCert, RelayPin, Vault, builder, relay_trust};
use iroh::endpoint::PortmapperConfig;
use iroh::tls::CaTlsConfig;
use iroh::{Endpoint, RelayMode, RelayUrl, SecretKey};

/// Long enough for a relay on loopback to answer many times over.
const ONLINE: Duration = Duration::from_secs(5);

const V4: &str = "127.0.0.1";

/// Who the relays in these tests admit: every endpoint [`reaches`] makes.
fn admitted() -> &'static Admitted {
    static ADMITTED: std::sync::OnceLock<Admitted> = std::sync::OnceLock::new();
    ADMITTED.get_or_init(Admitted::default)
}

async fn start(cert: &RelayCert, ip: &str) -> HomeRelay {
    let ip: IpAddr = ip.parse().expect("address");
    HomeRelay::start(cert, SocketAddr::new(ip, 0), false, admitted().clone()).await.expect("relay starts")
}

fn url_of(relay: &HomeRelay) -> RelayUrl {
    format!("https://{}/", relay.local_addr()).parse().expect("relay url")
}

fn memory_vault() -> Vault {
    Vault::new(MemoryStore::default(), MemoryStore::default())
}

fn pins(ip: &str, pin: RelayPin) -> HashMap<IpAddr, RelayPin> {
    HashMap::from([(ip.parse().expect("address"), pin)])
}

/// An endpoint the relay admits, whose only way out is `relay`, trusting relays by `tls`:
/// whether it gets online.
async fn reaches(relay: &RelayUrl, tls: CaTlsConfig) -> bool {
    let key = SecretKey::generate();
    admitted().insert(key.public());
    let endpoint: Endpoint = builder(RelayMode::custom([relay.clone()]))
        .secret_key(key)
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
    let cert = RelayCert::generate().unwrap();
    let relay = start(&cert, V4).await;
    assert!(reaches(&url_of(&relay), relay_trust(pins(V4, relay.pin()))).await, "the pinned relay carries the endpoint");
    relay.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_different_certificate_at_the_pinned_address_is_refused() {
    let relay = start(&RelayCert::generate().unwrap(), V4).await;
    let other = RelayCert::generate().unwrap();
    assert_ne!(other.pin(), relay.pin());
    assert!(!reaches(&url_of(&relay), relay_trust(pins(V4, other.pin()))).await, "a swapped certificate is not the home relay");
    relay.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn relays_without_a_pin_still_need_a_public_certificate() {
    let relay = start(&RelayCert::generate().unwrap(), V4).await;
    // Pinned for another address: this one goes to the Mozilla roots, which refuse it.
    let elsewhere = relay_trust(pins("127.0.0.2", relay.pin()));
    assert!(!reaches(&url_of(&relay), elsewhere).await, "no pin, no public certificate");
    assert!(!reaches(&url_of(&relay), relay_trust(HashMap::new())).await, "no pins at all");
    assert!(!reaches(&url_of(&relay), CaTlsConfig::embedded()).await, "the app's present setting refuses it too");
    relay.stop().await.unwrap();
}

/// iroh 1.6's relay client names the server from the URL's host as written, so an IPv6 address
/// keeps its brackets (`[::1]`), which rustls does not take as a name: no TLS name, no connection,
/// whatever the pin. A home relay is published by IPv4 address (or a name) until iroh changes
/// this; if this test starts failing, it has, and IPv6 home relays work.
#[tokio::test(flavor = "multi_thread")]
async fn an_ipv6_address_relay_cannot_be_reached_in_iroh_1_6() {
    let relay = start(&RelayCert::generate().unwrap(), "::1").await;
    let url = url_of(&relay);
    assert_eq!(url.host_str(), Some("[::1]"));
    assert!(!reaches(&url, relay_trust(pins("::1", relay.pin()))).await, "iroh fixed IPv6 relay addresses");
    relay.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_frees_the_port_and_ends_service() {
    let relay = start(&RelayCert::generate().unwrap(), V4).await;
    let (addr, url, pin) = (relay.local_addr(), url_of(&relay), relay.pin());
    assert!(TcpListener::bind(addr).is_err(), "the relay holds its port while running");
    assert_eq!(*relay.mapped_addr().borrow(), None, "no port mapping asked for");

    relay.stop().await.unwrap();
    drop(TcpListener::bind(addr).expect("the port is free again"));
    assert!(!reaches(&url, relay_trust(pins(V4, pin))).await, "nothing answers once stopped");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pin_survives_a_restart() {
    let vault = memory_vault();
    let first = RelayCert::load_or_create(&vault).unwrap();
    let relay = start(&first, V4).await;
    let pin = relay.pin();
    relay.stop().await.unwrap();

    // The app starts again: same certificate from the store, so contacts' pins still hold.
    let again = RelayCert::load_or_create(&vault).unwrap();
    assert_eq!(again.pin(), pin);
    let relay = start(&again, V4).await;
    assert!(reaches(&url_of(&relay), relay_trust(pins(V4, pin))).await, "the old pin still trusts it");
    relay.stop().await.unwrap();

    assert_ne!(RelayCert::load_or_create(&memory_vault()).unwrap().pin(), pin, "each install has its own");
}

#[test]
fn a_damaged_stored_certificate_is_an_error_not_a_new_one() {
    for damaged in [&b"x"[..], &[0, 0], &[0, 5, 1, 2, 3], &[0, 3, 1, 2, 3], &[0, 2, 9, 9, 9, 9]] {
        let vault = memory_vault();
        vault.write(RELAY_CERT_NAME, damaged).unwrap();
        assert!(RelayCert::load_or_create(&vault).is_err(), "{damaged:?}");
        let kept = vault.read(RELAY_CERT_NAME).unwrap().expect("still there").secret;
        assert_eq!(&kept[..], damaged, "left as it was");
    }
}
