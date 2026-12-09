//! Which of a connection's open paths carries it: the path ladder (`docs/connectivity.md`) as an
//! iroh path selector. IP paths (local network and direct internet) first, then relays, then
//! Tor; the lowest round trip within a rung. iroh's own selector would put any added transport
//! level with IP, so a slow Tor path could win over a relay.

use std::time::Duration;

use iroh::endpoint::transports::{AddrKind, FourTuple, PathSelection, PathSelectionContext, PathSelector};

use crate::tor_transport::TOR_TRANSPORT_ID;

/// Within one rung, switch only for a round trip at least this much shorter (no flapping).
const STICKY: Duration = Duration::from_millis(5);

/// Bloop's path selector.
#[derive(Debug, Default, Clone, Copy)]
pub struct PathLadder;

/// The rung of a path: lower is better.
pub(crate) fn rung(kind: AddrKind) -> u8 {
    match kind {
        AddrKind::IpV4 | AddrKind::IpV6 => 0,
        AddrKind::Relay => 1,
        AddrKind::Custom(TOR_TRANSPORT_ID) => 2,
        _ => 3,
    }
}

fn key(path: &FourTuple, rtt: Duration) -> (u8, Duration) {
    (rung(path.addr_kind()), rtt)
}

impl PathSelector for PathLadder {
    fn select(&self, ctx: &PathSelectionContext<'_>) -> PathSelection {
        let current = ctx.current();
        let mut best = None;
        let mut current_key = None;
        for data in ctx.paths() {
            let Some(stats) = data.stats() else { continue };
            let path = data.network_path();
            let k = key(path, stats.rtt);
            if Some(path) == current && current_key.is_none_or(|c| k < c) {
                current_key = Some(k);
            }
            if best.as_ref().is_none_or(|(_, b)| k < *b) {
                best = Some((data, k));
            }
        }
        let mut selection = PathSelection::none();
        let Some((data, (rung, rtt))) = best else { return selection };
        let switch = match current_key {
            None => true,
            Some((current_rung, _)) if current_rung != rung => true,
            Some((_, current_rtt)) => rtt + STICKY <= current_rtt,
        };
        if switch {
            selection.set(&data);
        }
        selection
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ip_then_relays_then_tor() {
        let ladder = [AddrKind::IpV6, AddrKind::IpV4, AddrKind::Relay, AddrKind::Custom(TOR_TRANSPORT_ID)].map(rung);
        assert_eq!(ladder, [0, 0, 1, 2]);
        assert!(rung(AddrKind::Custom(0x20)) > rung(AddrKind::Custom(TOR_TRANSPORT_ID)), "an unknown transport comes last");
    }
}
