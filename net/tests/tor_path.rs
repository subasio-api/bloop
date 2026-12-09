//! Tor as a path (item 50), with an in-process stand-in for the Tor network: a dial to an onion
//! id hands one end of an in-memory pipe to the endpoint whose onion service has that id. What is
//! tested is Bloop's side: the Tor transport, the path ladder and the racer deciding when Tor
//! opens. The real Tor network is tested in `tests/tor.rs`.

mod common;

use std::collections::HashMap;
use std::fs;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{
    Action, Meter, OnionDialer, OnionLink, Outbox, RacerConfig, Route, SendStatus, TOR_TRANSPORT_ID, TorPaths, builder,
    connect_racing, fetch, private_builder, tor_addr, watch_routes, with_tor,
};
use common::TempDir;
use iroh::endpoint::PortmapperConfig;
use iroh::{Endpoint, EndpointAddr, RelayMode, RelayUrl, SecretKey, TransportAddr};

const LIMIT: Duration = Duration::from_secs(60);

/// Onion services by id, and how many streams were dialed in all.
#[derive(Default)]
struct FakeTor {
    services: Mutex<HashMap<[u8; 32], TorPaths>>,
    dials: Mutex<usize>,
}

struct Dialer(Arc<FakeTor>);

impl OnionDialer for Dialer {
    fn dial(&self, onion: [u8; 32]) -> Pin<Box<dyn Future<Output = io::Result<Box<dyn OnionLink>>> + Send>> {
        let net = Arc::clone(&self.0);
        Box::pin(async move {
            *net.dials.lock().unwrap() += 1;
            let service = net.services.lock().unwrap().get(&onion).cloned();
            let service = service.ok_or_else(|| io::Error::other("no such onion service"))?;
            let (near, far) = tokio::io::duplex(256 * 1024);
            service.accept(Box::new(far));
            Ok(Box::new(near) as Box<dyn OnionLink>)
        })
    }
}

impl FakeTor {
    /// Tor paths for an endpoint, with an onion service of id `own` if given.
    fn paths(self: &Arc<Self>, own: Option<[u8; 32]>) -> TorPaths {
        let paths = TorPaths::new(Arc::new(Dialer(Arc::clone(self))), own);
        if let Some(id) = own {
            self.services.lock().unwrap().insert(id, paths.clone());
        }
        paths
    }
}

/// A relay nobody runs: connecting to it always fails.
fn dead_relay() -> RelayUrl {
    "https://127.0.0.1:9/".parse().unwrap()
}

/// UDP off, its only relay unreachable, Tor added as the last rung.
async fn cut_off(tor: TorPaths) -> Endpoint {
    let builder = builder(RelayMode::custom([dead_relay()])).clear_ip_transports().portmapper_config(PortmapperConfig::Disabled);
    with_tor(builder, tor).secret_key(SecretKey::generate()).bind().await.expect("binds")
}

/// The endpoint's address as a contact learns it from a record: its own addresses (none here:
/// iroh 1.6's `Endpoint::addr` leaves out custom-transport addresses) and its onion service.
fn addr_of(endpoint: &Endpoint, onion: [u8; 32]) -> EndpointAddr {
    let mut addr = endpoint.addr();
    addr.addrs.insert(TransportAddr::Custom(tor_addr(onion)));
    addr
}

fn data(len: u32) -> Vec<u8> {
    (0..len).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect()
}

fn used(seen: &Mutex<Vec<Action>>) -> Vec<Route> {
    seen.lock().unwrap().iter().filter_map(|action| if let Action::Use(route) = action { Some(*route) } else { None }).collect()
}

/// Offers one file from `outbox`, fetches it on `contact` at `addr` (the owner's address as a
/// record gives it), and checks it.
async fn send_one(outbox: &Outbox, contact: &Endpoint, addr: &EndpointAddr, name: &str, len: u32) {
    let (src, dst) = (TempDir::new("tor-path-src"), TempDir::new("tor-path-dst"));
    let file = src.path().join(name);
    let bytes = data(len);
    fs::write(&file, &bytes).unwrap();
    let mut offered = outbox.offer(&[file], 1).unwrap();
    offered.ticket.addr = addr.clone();
    let saved = fetch(contact, &offered.ticket, dst.path(), &Meter::new()).await.expect("fetched");
    assert_eq!(saved.len(), 1);
    assert_eq!(fs::read(dst.path().join(name)).unwrap(), bytes, "the file arrives whole");
    offered.status.wait_for(|now| *now == SendStatus::Sent { files: 1 }).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn with_udp_off_and_relays_unreachable_a_file_goes_over_tor_by_itself() {
    tokio::time::timeout(LIMIT, async {
        let net = Arc::new(FakeTor::default());
        let owner_tor = net.paths(Some([7; 32]));
        let owner = cut_off(owner_tor).await;
        let outbox = Outbox::new(owner.clone());
        let contact_tor = net.paths(None);
        let contact = cut_off(contact_tor.clone()).await;

        let addr = addr_of(&owner, [7; 32]);
        assert!(addr.ip_addrs().next().is_none(), "no IP path to take instead: {addr:?}");

        // A Trusted contact's settings: every route allowed, Tor after a short wait. No route is
        // chosen here; the racer opens Tor once nothing else has come up.
        let config = RacerConfig { tor_after: Duration::from_millis(500), ..RacerConfig::trusted() };
        let started = tokio::time::Instant::now();
        let probe = connect_racing(&contact, addr.clone(), &contact_tor, config.clone(), Vec::new()).await.expect("connects over Tor");
        assert!(started.elapsed() >= config.tor_after, "Tor waited for its turn");
        assert!(contact_tor.is_linked([7; 32]));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let watch = tokio::spawn({
            let (probe, seen) = (probe.clone(), seen.clone());
            async move { watch_routes(&probe, config, &[], |action| seen.lock().unwrap().push(action)).await }
        });

        send_one(&outbox, &contact, &addr, "over tor.bin", 2_000_000).await;
        while used(&seen).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(used(&seen).last(), Some(&Route::Tor), "the racer carries it on Tor");

        probe.close(0u32.into(), b"done");
        watch.await.unwrap();
        tokio::join!(owner.close(), contact.close());
    })
    .await
    .expect("in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn tor_is_not_dialed_while_its_turn_has_not_come() {
    tokio::time::timeout(LIMIT, async {
        let net = Arc::new(FakeTor::default());
        let owner = cut_off(net.paths(Some([8; 32]))).await;
        let contact_tor = net.paths(None);
        let contact = cut_off(contact_tor.clone()).await;
        let config = RacerConfig { tor_after: Duration::from_secs(30), ..RacerConfig::trusted() };
        let addr = addr_of(&owner, [8; 32]);
        let tried = tokio::time::timeout(Duration::from_secs(3), connect_racing(&contact, addr, &contact_tor, config, Vec::new())).await;
        assert!(tried.is_err(), "nothing else is up, and Tor waits its turn");
        assert_eq!(*net.dials.lock().unwrap(), 0, "no onion service was dialed early");
        tokio::join!(owner.close(), contact.close());
    })
    .await
    .expect("in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn private_mode_uses_tor_and_nothing_else() {
    tokio::time::timeout(LIMIT, async {
        let net = Arc::new(FakeTor::default());
        let owner = private_builder(net.paths(Some([9; 32]))).secret_key(SecretKey::generate()).bind().await.unwrap();
        let outbox = Outbox::new(owner.clone());
        let contact_tor = net.paths(None);
        let contact = private_builder(contact_tor.clone()).secret_key(SecretKey::generate()).bind().await.unwrap();

        for endpoint in [&owner, &contact] {
            assert!(endpoint.bound_sockets().is_empty(), "no UDP socket: {:?}", endpoint.bound_sockets());
        }
        assert!(owner.addr().addrs.is_empty(), "no IP address or relay to give out: {:?}", owner.addr());
        let addr = addr_of(&owner, [9; 32]);

        // Even given an IP address and a relay for the owner, Private mode never tries them.
        let mut rich = addr.clone();
        rich.addrs.insert(TransportAddr::Ip("127.0.0.1:9".parse().unwrap()));
        rich.addrs.insert(TransportAddr::Relay(dead_relay()));
        let probe = connect_racing(&contact, rich, &contact_tor, RacerConfig::private(), Vec::new()).await.expect("connects over Tor");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let watch = tokio::spawn({
            let (probe, seen) = (probe.clone(), seen.clone());
            async move { watch_routes(&probe, RacerConfig::private(), &[], |action| seen.lock().unwrap().push(action)).await }
        });

        send_one(&outbox, &contact, &addr, "private.bin", 500_000).await;
        for path in probe.paths().iter() {
            let kind = path.remote_addr();
            assert!(matches!(kind, TransportAddr::Custom(c) if c.id() == TOR_TRANSPORT_ID), "only Tor paths: {kind:?}");
        }
        while used(&seen).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let actions = seen.lock().unwrap().clone();
        for action in &actions {
            if let Action::Start(route) | Action::Use(route) = action {
                assert!(matches!(route, Route::Tor | Route::Nearby), "Private mode starts only Tor (and Nearby): {actions:?}");
            }
        }
        assert_eq!(used(&seen).last(), Some(&Route::Tor));

        probe.close(0u32.into(), b"done");
        watch.await.unwrap();
        tokio::join!(owner.close(), contact.close());
    })
    .await
    .expect("in time");
}
