//! An in-process stand-in for the Tor network: a dial to an onion id hands one end of an
//! in-memory pipe to the endpoint whose onion service has that id. With it the tests check
//! Bloop's side (the Tor transport, the path ladder, the racer, the way Tor is reached); the real
//! Tor network is tested in `tests/tor.rs`.

use std::collections::HashMap;
use std::fs;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use bloop_net::{Action, Meter, OnionDialer, OnionLink, Outbox, Route, SendStatus, TorPaths, builder, fetch, tor_addr, with_tor};
use iroh::endpoint::PortmapperConfig;
use iroh::{Endpoint, EndpointAddr, RelayMode, RelayUrl, SecretKey, TransportAddr};

use super::TempDir;

/// Onion services by id, and how many streams were dialed in all.
#[derive(Default)]
pub struct FakeTor {
    services: Mutex<HashMap<[u8; 32], TorPaths>>,
    pub dials: Mutex<usize>,
}

/// Dials onion services on a [`FakeTor`].
pub struct Dialer(pub Arc<FakeTor>);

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
    pub fn paths(self: &Arc<Self>, own: Option<[u8; 32]>) -> TorPaths {
        let paths = TorPaths::new(Arc::new(Dialer(Arc::clone(self))), own);
        if let Some(id) = own {
            self.publish(id, paths.clone());
        }
        paths
    }

    /// Makes the onion service `id` reachable, its streams going to `paths`.
    pub fn publish(&self, id: [u8; 32], paths: TorPaths) {
        self.services.lock().unwrap().insert(id, paths);
    }
}

/// A relay nobody runs: connecting to it always fails.
pub fn dead_relay() -> RelayUrl {
    "https://127.0.0.1:9/".parse().unwrap()
}

/// UDP off, its only relay unreachable, Tor added as the last rung.
pub async fn cut_off(tor: TorPaths) -> Endpoint {
    let builder = builder(RelayMode::custom([dead_relay()])).clear_ip_transports().portmapper_config(PortmapperConfig::Disabled);
    with_tor(builder, tor).secret_key(SecretKey::generate()).bind().await.expect("binds")
}

/// The endpoint's address as a contact learns it from a record: its own addresses (none here:
/// iroh 1.6's `Endpoint::addr` leaves out custom-transport addresses) and its onion service.
pub fn addr_of(endpoint: &Endpoint, onion: [u8; 32]) -> EndpointAddr {
    let mut addr = endpoint.addr();
    addr.addrs.insert(TransportAddr::Custom(tor_addr(onion)));
    addr
}

fn data(len: u32) -> Vec<u8> {
    (0..len).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect()
}

/// The routes the racer put the connection on, in order.
pub fn used(seen: &Mutex<Vec<Action>>) -> Vec<Route> {
    seen.lock().unwrap().iter().filter_map(|action| if let Action::Use(route) = action { Some(*route) } else { None }).collect()
}

/// Offers one file from `outbox`, fetches it on `contact` at `addr` (the owner's address as a
/// record gives it), and checks it.
pub async fn send_one(outbox: &Outbox, contact: &Endpoint, addr: &EndpointAddr, name: &str, len: u32) {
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
