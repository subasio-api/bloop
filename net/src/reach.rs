//! Reaching a contact, or offering a Capsule when nothing gets through (C13).
//!
//! [`connect_or_capsule`] connects with the path racer in charge ([`connect_racing`]) and keeps
//! the racer's clock while it waits. If the racer says to offer a Capsule (no route up for
//! [`RacerConfig::capsule_after`], Tor's turn included), or the attempt fails by itself, the
//! attempt is given up (Tor closed again) and the caller offers the person a Capsule
//! ([`crate::export_capsule`]) to carry to the contact by hand.

use std::pin::pin;
use std::time::Duration;

use iroh::endpoint::{ConnectError, Connection};
use iroh::{Endpoint, EndpointAddr};
use tokio::time::Instant;

use crate::racer::{Action, Racer, RacerConfig};
use crate::route_watch::KnownPaths;
use crate::tor_route::connect_racing;
use crate::tor_transport::TorPaths;

/// How often the racer's clock moves while the connection is being made.
const TICK: Duration = Duration::from_millis(250);

/// What came of trying to reach a contact.
#[derive(Debug)]
pub enum Reached {
    /// A live connection, its routes raced from here on.
    Connected(Connection),
    /// No live path got through: offer a Capsule. `error` says why the attempt ended, if it ended
    /// by itself rather than the racer giving up on it.
    Capsule { error: Option<ConnectError> },
}

/// Connects to `addr` as [`connect_racing`] does, or answers [`Reached::Capsule`] once nothing has
/// got through (see the module notes).
pub async fn connect_or_capsule(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    tor: &TorPaths,
    config: RacerConfig,
    known: KnownPaths,
) -> Reached {
    let mut racer = Racer::new(config.clone());
    // iroh and `connect_racing` start the routes themselves; the racer only keeps the time here.
    racer.start(Duration::ZERO);
    let start = Instant::now();
    let mut connecting = pin!(connect_racing(endpoint, addr, tor, config, known));
    loop {
        match tokio::time::timeout(TICK, connecting.as_mut()).await {
            Ok(Ok(connection)) => return Reached::Connected(connection),
            Ok(Err(error)) => return Reached::Capsule { error: Some(error) },
            Err(_) if racer.tick(start.elapsed()).contains(&Action::OfferCapsule) => {
                return Reached::Capsule { error: None };
            }
            Err(_) => {}
        }
    }
}
