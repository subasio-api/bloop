//! Bloop's endpoints publish nothing and look nothing up, but still use their relay.
//!
//! iroh sends every HTTP request (relay, relay probes, n0 DNS publishing and lookup) through
//! the endpoint's proxy, so a local proxy that writes down each request it gets sees them all.
//! It answers none of them, so nothing leaves this machine. A control endpoint with n0's
//! publisher added shows the proxy does catch a publish.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{ALPN, builder};
use iroh::address_lookup::PkarrPublisher;
use iroh::endpoint::{Builder, PortmapperConfig};
use iroh::{Endpoint, RelayMode, RelayUrl, SecretKey};
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;
use url::Url;

const RELAY_HOST: &str = "relay.bloop.test";
const RELAY: &str = "https://relay.bloop.test";
const RELAY_REQUEST: &str = "CONNECT relay.bloop.test:443 ";
const N0_PUBLISH_REQUEST: &str = "CONNECT dns.iroh.link:443 ";
const LIMIT: Duration = Duration::from_secs(15);
/// How long the endpoint under test keeps running after its relay was dialled. iroh publishes
/// as soon as it knows its addresses, so a publisher would have spoken long before this ends.
const SETTLE: Duration = Duration::from_secs(5);

/// The first line of each request the proxy got, in order.
#[derive(Clone, Default)]
struct Requests(Arc<Mutex<Vec<String>>>);

impl Requests {
    fn lines(&self) -> Vec<String> {
        self.0.lock().expect("not poisoned").clone()
    }

    fn any(&self, start: &str) -> bool {
        self.lines().iter().any(|line| line.starts_with(start))
    }

    async fn wait_for(&self, start: &str) {
        tokio::time::timeout(LIMIT, async {
            while !self.any(start) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no {start:?} within {LIMIT:?}; got {:?}", self.lines()));
    }
}

/// A proxy on loopback that records the first line of every connection and hangs up.
async fn recording_proxy() -> (Url, Requests) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("loopback port");
    let url = format!("http://{}", listener.local_addr().expect("address")).parse().expect("url");
    let requests = Requests::default();
    let record = requests.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let record = record.clone();
            tokio::spawn(async move {
                let mut line = Vec::new();
                let mut byte = [0u8; 1];
                while let Ok(1) = stream.read(&mut byte).await {
                    if byte[0] == b'\n' {
                        break;
                    }
                    line.push(byte[0]);
                }
                let line = String::from_utf8_lossy(&line).trim().to_string();
                record.0.lock().expect("not poisoned").push(line);
            });
        }
    });
    (url, requests)
}

/// The host a proxy request line asks for: `CONNECT host:port …` (HTTPS) or
/// `GET http://host/path …` (plain HTTP, such as the relay's captive-portal probe).
fn target_host(line: &str) -> Option<&str> {
    let mut parts = line.split(' ');
    let (method, target) = (parts.next()?, parts.next()?);
    if method == "CONNECT" {
        return target.rsplit_once(':').map(|(host, _port)| host);
    }
    let rest = target.strip_prefix("http://")?;
    let authority = rest.split('/').next()?;
    Some(authority.rsplit_once(':').map_or(authority, |(host, _port)| host))
}

#[test]
fn reads_the_host_from_both_kinds_of_request() {
    assert_eq!(target_host("CONNECT dns.iroh.link:443 HTTP/1.1"), Some("dns.iroh.link"));
    assert_eq!(target_host("GET http://relay.bloop.test/generate_204 HTTP/1.1"), Some(RELAY_HOST));
    assert_eq!(target_host("GET http://relay.bloop.test:80/x HTTP/1.1"), Some(RELAY_HOST));
    assert_eq!(target_host("garbage"), None);
}

fn relay_mode() -> RelayMode {
    RelayMode::custom([RELAY.parse::<RelayUrl>().expect("relay url")])
}

async fn bind(builder: Builder, proxy: Url) -> Endpoint {
    builder
        .proxy_url(proxy)
        .portmapper_config(PortmapperConfig::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .expect("loopback address")
        .bind()
        .await
        .expect("endpoint binds")
}

#[tokio::test]
async fn nothing_is_published_or_looked_up_and_the_relay_stays() {
    let (proxy, requests) = recording_proxy().await;
    let endpoint = bind(builder(relay_mode()), proxy).await;
    assert!(endpoint.address_lookup().expect("open").is_empty(), "no lookup service at all");

    // The relay is configured and dialled.
    requests.wait_for(RELAY_REQUEST).await;

    // Dialling an id with no address would ask every lookup service; there is none to ask.
    let stranger = SecretKey::generate().public();
    let dial = tokio::time::timeout(LIMIT, endpoint.connect(stranger, ALPN)).await;
    assert!(matches!(dial, Ok(Err(_))), "fails at once with nothing to look up");

    tokio::time::sleep(SETTLE).await;
    let lines = requests.lines();
    assert!(
        lines.iter().all(|line| target_host(line) == Some(RELAY_HOST)),
        "only the relay was contacted: {lines:?}"
    );
    endpoint.close().await;
}

#[tokio::test]
async fn the_proxy_catches_a_publish_when_one_is_added() {
    let (proxy, requests) = recording_proxy().await;
    let publishing = builder(relay_mode()).address_lookup(PkarrPublisher::n0_dns());
    let endpoint = bind(publishing, proxy).await;
    assert_eq!(endpoint.address_lookup().expect("open").len(), 1);
    requests.wait_for(N0_PUBLISH_REQUEST).await;
    endpoint.close().await;
}
