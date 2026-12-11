//! Connecting to a contact with the path racer in charge of Tor (C10).
//!
//! The contact's address carries every way to reach it, its onion service included. Routes the
//! racer's settings leave out are taken out of the address first (Private mode keeps only Tor),
//! so the endpoint never even tries them. Tor itself opens when the racer says so: at once in
//! Private mode, otherwise only once no direct path has come up for [`RacerConfig::tor_after`],
//! whether the connection is still being made (UDP blocked, relays unreachable) or already runs
//! on a relay. It closes again once a direct path carries the connection.

use std::collections::BTreeSet;

use iroh::endpoint::{ConnectError, Connection};
use iroh::{Endpoint, EndpointAddr, TransportAddr};

use crate::endpoint::ALPN;
use crate::racer::{Action, RacerConfig, Route};
use crate::route_watch::{KnownPaths, route_of, watch_routes};
use crate::tor_transport::{TOR_TRANSPORT_ID, TorPaths};

/// The contact's onion id in `addr`, if it has one.
pub(crate) fn onion_in(addr: &EndpointAddr) -> Option<[u8; 32]> {
    addr.addrs.iter().find_map(|a| match a {
        TransportAddr::Custom(custom) if custom.id() == TOR_TRANSPORT_ID => custom.data().try_into().ok(),
        _ => None,
    })
}

/// `addr` with only the routes `config` allows (a path not on the racer's list is never tried).
pub(crate) fn allowed_only(addr: EndpointAddr, config: &RacerConfig, known: &KnownPaths) -> EndpointAddr {
    let allowed: BTreeSet<Route> = config.routes.iter().copied().collect();
    let keep = |a: &TransportAddr| route_of(a, known).is_some_and(|route| allowed.contains(&route));
    EndpointAddr::from_parts(addr.id, addr.addrs.into_iter().filter(keep))
}

/// Connects to `addr` and races its routes until the connection closes (see the module notes).
pub async fn connect_racing(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    tor: &TorPaths,
    config: RacerConfig,
    known: KnownPaths,
) -> Result<Connection, ConnectError> {
    let addr = allowed_only(addr, &config, &known);
    let onion = onion_in(&addr);
    // While the connection is being made: Tor's turn comes after `tor_after`.
    let mut early = onion.map(|onion| {
        let (tor, wait) = (tor.clone(), config.tor_after);
        let task = tokio::spawn({
            let tor = tor.clone();
            async move {
                tokio::time::sleep(wait).await;
                tor.open(onion);
            }
        });
        EarlyTor { task, tor, onion, connected: false }
    });
    let connection = endpoint.connect(addr, ALPN).await?;
    if let Some(early) = &mut early {
        early.connected = true;
    }
    drop(early);
    if let Some(onion) = onion {
        let (watched, tor) = (connection.clone(), tor.clone());
        tokio::spawn(async move {
            watch_routes(&watched, config, &known, |action| match action {
                Action::Start(Route::Tor) => tor.open(onion),
                Action::Stop(Route::Tor) => tor.close(onion),
                Action::Use(route) if route.is_direct() => tor.close(onion),
                _ => {}
            })
            .await;
            tor.close(onion);
        });
    }
    Ok(connection)
}

/// Tor's turn while a connection is being made. Ends with the attempt, also when it fails or is
/// given up (a Capsule offered instead): Tor is then closed again, so no stream to the contact's
/// onion service stays open for nothing. Once connected, the route watcher takes Tor over.
struct EarlyTor {
    task: tokio::task::JoinHandle<()>,
    tor: TorPaths,
    onion: [u8; 32],
    connected: bool,
}

impl Drop for EarlyTor {
    fn drop(&mut self) {
        self.task.abort();
        if !self.connected {
            self.tor.close(self.onion);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tor_transport::tor_addr;

    #[test]
    fn private_mode_dials_only_the_onion_service() {
        let id = iroh::SecretKey::from_bytes(&[1; 32]).public();
        let relay: iroh::RelayUrl = "https://relay.example".parse().unwrap();
        let none = KnownPaths::default();
        let addr = EndpointAddr::from_parts(
            id,
            [
                TransportAddr::Ip("203.0.113.9:4000".parse().unwrap()),
                TransportAddr::Ip("192.168.1.2:4000".parse().unwrap()),
                TransportAddr::Relay(relay.clone()),
                TransportAddr::Custom(tor_addr([5; 32])),
            ],
        );
        let private = allowed_only(addr.clone(), &RacerConfig::private(), &none);
        assert_eq!(private.addrs.iter().cloned().collect::<Vec<_>>(), [TransportAddr::Custom(tor_addr([5; 32]))]);
        assert_eq!(onion_in(&private), Some([5; 32]));
        let trusted = allowed_only(addr.clone(), &RacerConfig::trusted(), &none);
        assert_eq!(trusted.addrs.len(), 4, "a Trusted contact keeps every route");
        let no_tor = RacerConfig { routes: vec![Route::Direct, Route::PublicRelay], ..RacerConfig::trusted() };
        assert_eq!(onion_in(&allowed_only(addr, &no_tor, &none)), None);
    }
}
