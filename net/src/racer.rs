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
}

impl RacerConfig {
    /// A Trusted contact: every route, Tor after 5 seconds without a direct path.
    pub fn trusted() -> Self {
        Self { routes: Route::ALL.to_vec(), tor_after: Duration::from_secs(5), retry_first: Duration::from_secs(1), retry_max: Duration::from_secs(30) }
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
}

impl Racer {
    pub fn new(config: RacerConfig) -> Self {
        let routes = config.routes.iter().map(|route| (*route, State::Idle)).collect();
        Self { config, routes, using: None, started: Duration::ZERO }
    }

    /// The route the transfer rides now, if any.
    pub fn using(&self) -> Option<Route> {
        self.using
    }

    /// Starts every allowed route (Tor too if it isn't kept waiting). `now` is any clock that
    /// only goes forward, the same for every call.
    pub fn start(&mut self, now: Duration) -> Vec<Action> {
        self.started = now;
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
        out
    }

    /// Moves the transfer to the best route that is up, if that changed; stops Tor once a
    /// direct-class route carries it.
    fn choose(&mut self, _now: Duration) -> Vec<Action> {
        let best = self.routes.iter().find(|(_, state)| **state == State::Up).map(|(route, _)| *route);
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
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    #[test]
    fn everything_starts_but_tor_which_waits_for_a_direct_path() {
        let mut racer = Racer::new(RacerConfig::trusted());
        let started = racer.start(Duration::ZERO);
        assert_eq!(started, [Route::Nearby, Route::Local, Route::Direct, Route::HomeRelay, Route::PublicRelay].map(Action::Start));
        assert_eq!(racer.up(Route::PublicRelay, S), [Action::Use(Route::PublicRelay)]);
        assert!(racer.tick(4 * S).is_empty(), "not yet");
        assert_eq!(racer.tick(5 * S), [Action::Start(Route::Tor)], "no direct path after 5 s");
        assert!(racer.tick(6 * S).is_empty(), "once");
        // A direct path opens: the transfer moves up, and Tor isn't needed any more.
        assert_eq!(racer.up(Route::Direct, 7 * S), [Action::Use(Route::Direct), Action::Stop(Route::Tor)]);
        assert_eq!(racer.up(Route::Tor, 8 * S), [Action::Stop(Route::Tor)], "Tor opening late is closed again");
        assert_eq!(racer.up(Route::HomeRelay, 8 * S), [], "a worse route coming up changes nothing");
        assert_eq!(racer.using(), Some(Route::Direct));
    }

    #[test]
    fn with_a_direct_path_in_time_tor_never_starts() {
        let mut racer = Racer::new(RacerConfig::trusted());
        racer.start(Duration::ZERO);
        assert_eq!(racer.up(Route::Local, S), [Action::Use(Route::Local)]);
        assert!(racer.tick(60 * S).is_empty());
    }

    #[test]
    fn moves_down_when_the_route_in_use_fails_and_up_when_it_is_back() {
        let mut racer = Racer::new(RacerConfig { tor_after: 60 * S, ..RacerConfig::trusted() });
        racer.start(Duration::ZERO);
        racer.up(Route::PublicRelay, S);
        racer.up(Route::HomeRelay, S);
        assert_eq!(racer.using(), Some(Route::HomeRelay));
        assert_eq!(racer.up(Route::Direct, 2 * S), [Action::Use(Route::Direct)]);
        assert_eq!(racer.down(Route::Direct, 3 * S), [Action::Use(Route::HomeRelay)]);
        assert_eq!(racer.down(Route::HomeRelay, 3 * S), [Action::Use(Route::PublicRelay)]);
        // Retries come after 1 s, then 2, 4... up to 30.
        assert_eq!(racer.tick(4 * S), [Action::Start(Route::Direct), Action::Start(Route::HomeRelay)]);
        assert!(racer.tick(5 * S).is_empty(), "started once per retry");
        assert_eq!(racer.down(Route::Direct, 5 * S), []);
        assert!(racer.tick(6 * S).is_empty());
        assert_eq!(racer.tick(7 * S), [Action::Start(Route::Direct)], "2 s later this time");
        assert_eq!(racer.up(Route::Direct, 8 * S), [Action::Use(Route::Direct)]);
        // Nothing left up: stalled, not over.
        let mut racer = Racer::new(RacerConfig::trusted());
        racer.start(Duration::ZERO);
        racer.up(Route::Direct, S);
        assert_eq!(racer.down(Route::Direct, 2 * S), [Action::Stalled]);
        assert_eq!(racer.using(), None);
    }

    #[test]
    fn the_backoff_stops_doubling_at_its_most() {
        let config = RacerConfig::trusted();
        let mut racer = Racer::new(config.clone());
        racer.start(Duration::ZERO);
        let mut now = Duration::ZERO;
        let mut gaps = Vec::new();
        for _ in 0..8 {
            racer.down(Route::Direct, now);
            let failed = now;
            while !racer.tick(now).contains(&Action::Start(Route::Direct)) {
                now += Duration::from_millis(500);
            }
            gaps.push((now - failed).as_secs());
        }
        assert_eq!(gaps, [1, 2, 4, 8, 16, 30, 30, 30]);
    }

    #[test]
    fn private_mode_races_only_nearby_and_tor_from_the_start() {
        let mut racer = Racer::new(RacerConfig::private());
        assert_eq!(racer.start(Duration::ZERO), [Action::Start(Route::Nearby), Action::Start(Route::Tor)]);
        assert_eq!(racer.up(Route::Direct, S), [Action::Stop(Route::Direct)], "a route not allowed is closed");
        assert_eq!(racer.using(), None);
        assert_eq!(racer.up(Route::Tor, S), [Action::Use(Route::Tor)]);
        assert_eq!(racer.up(Route::Nearby, S), [Action::Use(Route::Nearby), Action::Stop(Route::Tor)]);
    }
}
