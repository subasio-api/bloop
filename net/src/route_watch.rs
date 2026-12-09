//! Watching one iroh connection's paths with the path racer (item 42).
//!
//! iroh itself does the racing between the relay and the direct internet: a connection starts
//! on the relay (n0's public relays, or none in tests and Private mode), hole punches over IPv6
//! and IPv4 at the same time, and moves the open QUIC connection onto the direct path once it
//! works, without starting the transfer over. What iroh cannot do is start a route outside it:
//! Tor. So this watches which kinds of path the connection has open, tells the [`Racer`], and
//! hands its answers to the caller, whose hook starts Tor when the racer says so (after
//! [`RacerConfig::tor_after`] without a direct-class path) and stops it once one opens.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::time::Duration;

use iroh::TransportAddr;
use iroh::endpoint::{Connection, PathList};
use n0_future::StreamExt;
use tokio::time::Instant;

use crate::racer::{Action, Racer, RacerConfig, Route};

/// How often time passes for the racer (Tor's turn, retries) when no path changes.
const TICK: Duration = Duration::from_millis(250);

/// The kind of route a path is: an IP path to a local network address is Local, any other IP
/// path is Direct, and a relay path is PublicRelay (Beam's home relays are not built yet). A
/// transport iroh adds later is not counted.
pub fn route_of(addr: &TransportAddr) -> Option<Route> {
    match addr {
        TransportAddr::Relay(_) => Some(Route::PublicRelay),
        TransportAddr::Ip(socket) if is_local(socket.ip()) => Some(Route::Local),
        TransportAddr::Ip(_) => Some(Route::Direct),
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
fn routes_in(paths: &PathList<'_>) -> BTreeSet<Route> {
    paths.iter().filter_map(|path| route_of(path.remote_addr())).collect()
}

/// Races `connection`'s paths until it closes, calling `hook` with each of the racer's actions.
/// iroh opens and closes the relay and direct paths itself, so for those the actions only report
/// (`Use` says which kind of path carries the connection now); `Start(Route::Tor)` and
/// `Stop(Route::Tor)` are the ones the hook must act on. Routes not in `config` are ignored.
pub async fn watch_routes(connection: &Connection, config: RacerConfig, mut hook: impl FnMut(Action)) {
    let allowed: BTreeSet<Route> = config.routes.iter().copied().collect();
    let mut racer = Racer::new(config);
    let start = Instant::now();
    // Every route iroh has is being tried from the start; Tor waits.
    for action in racer.start(Duration::ZERO) {
        hook(action);
    }
    let mut open = BTreeSet::new();
    let mut snapshots = connection.paths_stream();
    let mut next = Some(routes_in(&connection.paths()));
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
            Ok(Some(paths)) => next = Some(routes_in(&paths)),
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
        assert_eq!(route_of(&ip("192.168.1.20:4000")), Some(Route::Local));
        assert_eq!(route_of(&ip("127.0.0.1:4000")), Some(Route::Local));
        assert_eq!(route_of(&ip("[fe80::1]:4000")), Some(Route::Local));
        assert_eq!(route_of(&ip("[fd12::1]:4000")), Some(Route::Local));
        assert_eq!(route_of(&ip("203.0.113.9:4000")), Some(Route::Direct));
        assert_eq!(route_of(&ip("[2001:db8::1]:4000")), Some(Route::Direct));
        let relay = TransportAddr::Relay("https://relay.example.com".parse().unwrap());
        assert_eq!(route_of(&relay), Some(Route::PublicRelay));
    }
}
