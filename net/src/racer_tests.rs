//! The racer's decisions, step by step on a made-up clock.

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
fn a_capsule_is_offered_once_nothing_has_been_up_for_long_enough() {
    let mut racer = Racer::new(RacerConfig::trusted());
    racer.start(Duration::ZERO);
    assert_eq!(racer.tick(5 * S), [Action::Start(Route::Tor)], "Tor has its turn first");
    assert!(racer.tick(59 * S).is_empty(), "not yet");
    assert_eq!(racer.tick(60 * S), [Action::OfferCapsule], "nothing came up in a minute");
    assert!(racer.tick(61 * S).is_empty(), "offered once");
    assert!(racer.tick(200 * S).iter().all(|a| *a != Action::OfferCapsule), "still once while nothing is up");
    // A route comes up and goes down again: a new wait, and a new offer after it.
    assert_eq!(racer.up(Route::PublicRelay, 210 * S), [Action::Use(Route::PublicRelay)]);
    assert!(!racer.tick(300 * S).contains(&Action::OfferCapsule), "a route is up");
    assert_eq!(racer.down(Route::PublicRelay, 300 * S), [Action::Stalled]);
    assert!(!racer.tick(359 * S).contains(&Action::OfferCapsule));
    assert!(racer.tick(360 * S).contains(&Action::OfferCapsule));
    // A route that comes up in time means no offer.
    let mut racer = Racer::new(RacerConfig::trusted());
    racer.start(Duration::ZERO);
    racer.up(Route::Tor, 30 * S);
    assert!((0..100).all(|s| !racer.tick(s * S).contains(&Action::OfferCapsule)));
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
