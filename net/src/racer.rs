//! The path racer (`docs/connectivity.md`, "the path ladder"), as pure logic: no sockets, no
//! clock. The caller tells it what happened (a route came up, went down, time passed) and does
//! what it answers ([`Action`]): start a route, carry the transfer on another, stop one.
//!
//! Every allowed route starts at once, except Tor, which starts only if no direct-class route
//! (Nearby, local network, direct internet) is up after [`RacerConfig::tor_after`], so a
//! fallback is warm when relays are slow or blocked. The transfer always rides the best route
//! that is up, by rank ([`Route`]'s order): when a better one opens it moves up, and when the
//! one in use fails it moves down to the next, without starting over (the file layer checks each
//! chunk on its own, so the receiver just carries on from its next chunk). A route that fails is
//! started again after a backoff that doubles up to [`RacerConfig::retry_max`].
//!
//! When no route at all has been up for [`RacerConfig::capsule_after`] (Tor included, whose turn
//! comes first), the racer says to offer a Capsule ([`Action::OfferCapsule`]): an encrypted file
//! the person can carry to the contact by hand. Routes keep being retried meanwhile.

use std::collections::BTreeMap;
use std::time::Duration;

/// A way to reach the contact, best first: the order is the racer's preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Route {
    /// A radio link made for the two devices (Wi-Fi Aware, Wi-Fi Direct, a hotspot).
    Nearby,
    /// The same local network, found over mDNS.
    Local,
    /// Hole punched (or port mapped) over the internet, IPv6 or IPv4.
    Direct,
    /// A Beam desktop relaying only for its owner's contacts.
    HomeRelay,
    /// n0's public relays over HTTPS.
    PublicRelay,
    /// A Beam onion service through Tor.
    Tor,
}

impl Route {
    /// Every live route, best first (a Capsule is not live: it is made by hand).
    pub const ALL: [Route; 6] = [Route::Nearby, Route::Local, Route::Direct, Route::HomeRelay, Route::PublicRelay, Route::Tor];

    /// No third machine carries the bytes.
    pub fn is_direct(self) -> bool {
        self <= Route::Direct
    }
}

/// What the caller should do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Try to open this route.
    Start(Route),
    /// Carry the transfer on this route from now on, from the receiver's next chunk.
    Use(Route),
    /// Close this route: it isn't needed any more.
    Stop(Route),
    /// Nothing is up: the transfer waits (it is not over; routes are being started again).
    Stalled,
    /// Nothing has been up for [`RacerConfig::capsule_after`]: offer to make a Capsule. Said once
    /// for each time every route is down.
    OfferCapsule,
}

/// Which routes may be raced, and how patient to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RacerConfig {
    pub routes: Vec<Route>,
    /// Tor starts once no direct-class route has come up for this long (at once if zero).
    pub tor_after: Duration,
    /// A failed route is started again after this, doubling each time...
    pub retry_first: Duration,
    /// ...up to this.
    pub retry_max: Duration,
    /// A Capsule is offered once no route has been up for this long. Longer than `tor_after` plus
    /// the time Tor takes to reach an onion service (about 15 s), so Tor has had its turn.
    pub capsule_after: Duration,
}

impl RacerConfig {
    /// A Trusted contact: every route, Tor after 5 seconds without a direct path, a Capsule after
    /// a minute with nothing up.
    pub fn trusted() -> Self {
        Self {
            routes: Route::ALL.to_vec(),
            tor_after: Duration::from_secs(5),
            retry_first: Duration::from_secs(1),
            retry_max: Duration::from_secs(30),
            capsule_after: Duration::from_secs(60),
        }
    }

    /// Private mode (and Untrusted contacts): Nearby and Tor only, Tor at once.
    pub fn private() -> Self {
        Self { routes: vec![Route::Nearby, Route::Tor], tor_after: Duration::ZERO, ..Self::trusted() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Not started yet (Tor waiting for its turn).
    Idle,
    Starting,
    Up,
    /// Failed; started again at `at`, then after `backoff` doubled.
    Retry { at: Duration, backoff: Duration },
}

/// Races one contact's routes for one transfer (or connection).
pub struct Racer {
    config: RacerConfig,
    routes: BTreeMap<Route, State>,
    using: Option<Route>,
    started: Duration,
    /// Since when nothing has been up, and whether a Capsule was offered for it.
    down_since: Option<Duration>,
    offered: bool,
}

impl Racer {
    pub fn new(config: RacerConfig) -> Self {
        let routes = config.routes.iter().map(|route| (*route, State::Idle)).collect();
        Self { config, routes, using: None, started: Duration::ZERO, down_since: None, offered: false }
    }

    /// The route the transfer rides now, if any.
    pub fn using(&self) -> Option<Route> {
        self.using
    }

    /// Starts every allowed route (Tor too if it isn't kept waiting). `now` is any clock that
    /// only goes forward, the same for every call.
    pub fn start(&mut self, now: Duration) -> Vec<Action> {
        self.started = now;
        self.down_since = Some(now);
        let tor_waits = self.config.tor_after > Duration::ZERO;
        let mut out = Vec::new();
        for (route, state) in &mut self.routes {
            if *route == Route::Tor && tor_waits {
                continue;
            }
            *state = State::Starting;
            out.push(Action::Start(*route));
        }
        out
    }

    /// `route` opened.
    pub fn up(&mut self, route: Route, now: Duration) -> Vec<Action> {
        let Some(state) = self.routes.get_mut(&route) else { return vec![Action::Stop(route)] };
        *state = State::Up;
        self.choose(now)
    }

    /// `route` failed or closed. It is started again after a backoff.
    pub fn down(&mut self, route: Route, now: Duration) -> Vec<Action> {
        let Some(state) = self.routes.get_mut(&route) else { return Vec::new() };
        let backoff = match *state {
            State::Retry { backoff, .. } => (backoff * 2).min(self.config.retry_max),
            _ => self.config.retry_first,
        };
        *state = State::Retry { at: now + backoff, backoff };
        self.choose(now)
    }

    /// Time passed: starts Tor if its turn has come, and routes whose retry is due.
    pub fn tick(&mut self, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        let direct_up = self.routes.iter().any(|(route, state)| route.is_direct() && *state == State::Up);
        let tor_due = now >= self.started + self.config.tor_after && !direct_up;
        for (route, state) in &mut self.routes {
            let due = match *state {
                State::Idle => *route == Route::Tor && tor_due,
                State::Retry { at, .. } => now >= at && !(*route == Route::Tor && direct_up),
                _ => false,
            };
            if due {
                // A retried route keeps its backoff until it comes up.
                if let State::Retry { backoff, .. } = *state {
                    *state = State::Retry { at: Duration::MAX, backoff };
                } else {
                    *state = State::Starting;
                }
                out.push(Action::Start(*route));
            }
        }
        let capsule_due = self.down_since.is_some_and(|since| now >= since + self.config.capsule_after);
        if capsule_due && !self.offered {
            self.offered = true;
            out.push(Action::OfferCapsule);
        }
        out
    }

    /// Moves the transfer to the best route that is up, if that changed; stops Tor once a
    /// direct-class route carries it.
    fn choose(&mut self, now: Duration) -> Vec<Action> {
        let best = self.routes.iter().find(|(_, state)| **state == State::Up).map(|(route, _)| *route);
        if best.is_some() {
            (self.down_since, self.offered) = (None, false);
        } else if self.down_since.is_none() {
            self.down_since = Some(now);
        }
        let mut out = Vec::new();
        if best != self.using {
            self.using = best;
            out.push(best.map_or(Action::Stalled, Action::Use));
        }
        if best.is_some_and(Route::is_direct) && self.routes.get(&Route::Tor).is_some_and(|tor| *tor != State::Idle) {
            self.routes.insert(Route::Tor, State::Idle);
            out.push(Action::Stop(Route::Tor));
        }
        out
    }
}

#[cfg(test)]
#[path = "racer_tests.rs"]
mod tests;
