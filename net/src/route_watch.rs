//! Watching one iroh connection's paths with the path racer (item 42).
//!
//! iroh itself does the racing between the relay and the direct internet: a connection starts
//! on a relay (a home relay or n0's public relays, or none in tests and Private mode), hole punches over IPv6
//! and IPv4 at the same time, and moves the open QUIC connection onto the direct path once it
//! works, without starting the transfer over. What iroh cannot do is start a route outside it:
//! Tor. So this watches which kinds of path the connection has open, tells the [`Racer`], and
//! hands its answers to the caller, whose hook starts Tor when the racer says so (after
//! [`RacerConfig::tor_after`] without a direct-class path) and stops it once one opens.

use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use iroh::{RelayUrl, TransportAddr};
use iroh::endpoint::{Connection, PathList};
use n0_future::StreamExt;
use tokio::time::Instant;

use crate::racer::{Action, Racer, RacerConfig, Route};
use crate::tor_transport::TOR_TRANSPORT_ID;

/// How often time passes for the racer (Tor's turn, retries) when no path changes.
const TICK: Duration = Duration::from_millis(250);

/// What sets some paths apart from plain IP and relay paths: Beam home relays (from the contact's
/// record or the app's own) and the addresses on a Nearby link (item 61a: the other device's
/// addresses on the Nearby network, which iroh sees as any other local address).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownPaths {
    pub homes: Vec<RelayUrl>,
    pub nearby: Vec<IpAddr>,
}

impl KnownPaths {
    /// Only home relays.
    pub fn homes(homes: Vec<RelayUrl>) -> Self {
        Self { homes, nearby: Vec::new() }
    }

    fn is_nearby(&self, socket: &SocketAddr) -> bool {
        self.nearby.iter().any(|ip| canonical(*ip) == canonical(socket.ip()))
    }
}

/// An IPv4 address mapped into IPv6 (as a dual-stack socket reports it) as plain IPv4.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

/// The kind of route a path is: an IP path to one of `known`'s Nearby addresses is Nearby, to
/// any other local network address Local, any other IP path is Direct, a relay path through one
/// of `known`'s home relays is HomeRelay, any other relay path is PublicRelay, and a path over
/// Bloop's Tor transport is Tor. Any other transport is not counted.
pub fn route_of(addr: &TransportAddr, known: &KnownPaths) -> Option<Route> {
    match addr {
        TransportAddr::Relay(url) if known.homes.contains(url) => Some(Route::HomeRelay),
        TransportAddr::Relay(_) => Some(Route::PublicRelay),
        TransportAddr::Ip(socket) if known.is_nearby(socket) => Some(Route::Nearby),
        TransportAddr::Ip(socket) if is_local(socket.ip()) => Some(Route::Local),
        TransportAddr::Ip(_) => Some(Route::Direct),
        TransportAddr::Custom(custom) if custom.id() == TOR_TRANSPORT_ID => Some(Route::Tor),
        _ => None,
    }
}

/// Loopback, private (RFC 1918, IPv6 unique local) or link-local.
fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            v6.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}

/// The kinds of route among a connection's open paths.
fn routes_in(paths: &PathList<'_>, known: &KnownPaths) -> BTreeSet<Route> {
    paths.iter().filter_map(|path| route_of(path.remote_addr(), known)).collect()
}

/// Races `connection`'s paths until it closes, calling `hook` with each of the racer's actions.
/// iroh opens and closes the relay and direct paths itself, so for those the actions only report
/// (`Use` says which kind of path carries the connection now); `Start(Route::Tor)` and
/// `Stop(Route::Tor)` are the ones the hook must act on. Routes not in `config` are ignored.
/// Relay paths through `known`'s home relays are home relay paths, which the racer prefers to
/// n0's; IP paths to its Nearby addresses are Nearby paths, which it prefers to everything.
pub async fn watch_routes(connection: &Connection, config: RacerConfig, known: &KnownPaths, mut hook: impl FnMut(Action)) {
    let allowed: BTreeSet<Route> = config.routes.iter().copied().collect();
    let mut racer = Racer::new(config);
    let start = Instant::now();
    // Every route iroh has is being tried from the start; Tor waits.
    for action in racer.start(Duration::ZERO) {
        hook(action);
    }
    let mut open = BTreeSet::new();
    let mut snapshots = connection.paths_stream();
    let mut next = Some(routes_in(&connection.paths(), known));
    loop {
        if let Some(now_open) = next.take() {
            let now_open: BTreeSet<Route> = now_open.intersection(&allowed).copied().collect();
            let at = start.elapsed();
            for route in now_open.difference(&open) {
                racer.up(*route, at).into_iter().for_each(&mut hook);
            }
            for route in open.difference(&now_open) {
                racer.down(*route, at).into_iter().for_each(&mut hook);
            }
            open = now_open;
        }
        racer.tick(start.elapsed()).into_iter().for_each(&mut hook);
        if connection.close_reason().is_some() {
            return;
        }
        match tokio::time::timeout(TICK, snapshots.next()).await {
            Ok(Some(paths)) => next = Some(routes_in(&paths, known)),
            Ok(None) => return,
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_sorted_into_routes() {
        let ip = |text: &str| TransportAddr::Ip(text.parse().unwrap());
        let home: RelayUrl = "https://203.0.113.7:4443".parse().unwrap();
        let homes = KnownPaths::homes(vec![home.clone()]);
        let none = KnownPaths::default();
        assert_eq!(route_of(&ip("192.168.1.20:4000"), &homes), Some(Route::Local));
        assert_eq!(route_of(&ip("127.0.0.1:4000"), &homes), Some(Route::Local));
        assert_eq!(route_of(&ip("[fe80::1]:4000"), &homes), Some(Route::Local));
        assert_eq!(route_of(&ip("[fd12::1]:4000"), &homes), Some(Route::Local));
        assert_eq!(route_of(&ip("203.0.113.9:4000"), &homes), Some(Route::Direct));
        assert_eq!(route_of(&ip("[2001:db8::1]:4000"), &homes), Some(Route::Direct));
        let public = TransportAddr::Relay("https://relay.example.com".parse().unwrap());
        assert_eq!(route_of(&public, &homes), Some(Route::PublicRelay));
        assert_eq!(route_of(&TransportAddr::Relay(home.clone()), &homes), Some(Route::HomeRelay));
        assert_eq!(route_of(&TransportAddr::Relay(home), &none), Some(Route::PublicRelay), "only a known home relay counts");
        assert_eq!(route_of(&TransportAddr::Custom(crate::tor_addr([3; 32])), &homes), Some(Route::Tor));
        let other = TransportAddr::Custom(iroh_base::CustomAddr::from_parts(0x20, &[3; 32]));
        assert_eq!(route_of(&other, &homes), None);
    }

    #[test]
    fn paths_on_the_nearby_link_are_nearby_not_local() {
        let ip = |text: &str| TransportAddr::Ip(text.parse().unwrap());
        let known = KnownPaths { homes: Vec::new(), nearby: vec!["192.168.137.1".parse().unwrap(), "fe80::7".parse().unwrap()] };
        assert_eq!(route_of(&ip("192.168.137.1:5000"), &known), Some(Route::Nearby));
        assert_eq!(route_of(&ip("[::ffff:192.168.137.1]:5000"), &known), Some(Route::Nearby), "as a dual-stack socket reports it");
        assert_eq!(route_of(&ip("[fe80::7]:5000"), &known), Some(Route::Nearby));
        assert_eq!(route_of(&ip("192.168.137.2:5000"), &known), Some(Route::Local), "another device on a local network");
        assert_eq!(route_of(&ip("192.168.137.1:5000"), &KnownPaths::default()), Some(Route::Local), "unknown, it is just local");
    }
}
