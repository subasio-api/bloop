//! Lines as they are between two homes: slow, with room for seconds of pictures to
//! stand in line, throttled by somebody in between, or gone for a moment.
mod lab;
use glass::Mode;
use lab::{MS, Pretend, Setup, Way, run};

const SIZE: (u32, u32) = (1920, 1080);

struct Seen {
    /// From the screen there to the one here in ms, without the way itself: middle, 95 of 100.
    late: [f64; 2],
    per_second: f64,
    gap: f64,
    mbps: f64,
    full: u32,
}
fn measure(way: Way, mode: Mode, seconds: u64) -> Seen {
    let (mut codec, settle) = (
        Pretend {
            // As small as real encoders get with a moving picture of this size.
            least: (3_000, 60_000),
            ..Pretend::default()
        },
        2_000 * MS,
    );
    let setup = Setup {
        way,
        mode,
        size: SIZE,
        per_second: 60,
        time: seconds * 1000 * MS,
        settle,
        seed: 5,
    };
    let r = run(&setup, &mut codec);
    assert_eq!(r.wrong, 0);
    Seen {
        late: [r.added[0], r.added[1]],
        per_second: r.per_second,
        gap: r.gap,
        mbps: r.mbps,
        full: codec.full,
    }
}
fn see(name: &str, way: Way, mode: Mode, seconds: u64) -> Seen {
    let s = measure(way, mode, seconds);
    println!(
        "{name} {mode:?}: {:.0} / {:.0} ms late, {:.1}/s, longest gap {:.0} ms, {:.1} Mbit/s, {} full",
        s.late[0], s.late[1], s.per_second, s.gap, s.mbps, s.full
    );
    s
}
const HOME: Way = Way {
    trip: 40 * MS,
    ..Way::CABLE
};
fn good(name: &str, way: Way, late: f64, gap: f64, least: f64) {
    let mut bad = vec![];
    for mode in [Mode::Game, Mode::Automatic, Mode::Sharp] {
        let s = see(name, way, mode, 20);
        let least = if mode == Mode::Sharp { 12. } else { least };
        // Sharp pictures are larger, so each of them needs longer.
        let late = if mode == Mode::Sharp { late * 2. } else { late };
        if s.late[1] > late || s.gap > gap || s.per_second < least || s.full > 3 {
            bad.push(mode);
        }
    }
    assert!(bad.is_empty(), "{name}: {bad:?}");
}
/// The one that was unusable: fine for a moment, then a picture every few seconds.
#[test]
fn a_relay_that_allows_only_so_much() {
    let way = Way {
        kbps: 4_000.,
        free: 2e6,
        holds: 20_000 * MS,
        ..HOME
    };
    good("relay", way, 130., 250., 25.);
}
#[test]
fn a_home_that_sends_slowly_through_a_router_that_holds_a_lot() {
    let way = Way {
        kbps: 10_000.,
        holds: 1_000 * MS,
        ..HOME
    };
    good("bloated", way, 70., 250., 25.);
}
#[test]
fn a_router_that_holds_hardly_anything() {
    let way = Way {
        kbps: 20_000.,
        holds: 15 * MS,
        ..HOME
    };
    good("shallow", way, 50., 250., 50.);
}
#[test]
fn a_very_slow_line_still_shows_something() {
    let way = Way {
        kbps: 2_000.,
        holds: 2_000 * MS,
        ..HOME
    };
    good("very slow", way, 150., 400., 15.);
}
#[test]
fn wifi_far_from_the_router() {
    let way = Way {
        trip: 25 * MS,
        kbps: 40_000.,
        holds: 200 * MS,
        loss: 2.,
        burst: 5.,
        jitter: 40 * MS,
        ..HOME
    };
    good("wifi", way, 60., 250., 45.);
}
#[test]
fn a_line_that_falls_to_a_tenth() {
    let way = Way {
        kbps: 50_000.,
        holds: 800 * MS,
        then: Some((6_000 * MS, 5_000.)),
        ..HOME
    };
    good("falls", way, 100., 300., 25.);
}
#[test]
fn a_line_that_is_gone_now_and_then() {
    let way = Way {
        kbps: 30_000.,
        holds: 2_000 * MS,
        gone: Some((5_000 * MS, 700 * MS)),
        ..HOME
    };
    good("gone", way, 100., 850., 45.);
}

/// The way becomes three times as long, as when a phone network takes over. That is no
/// line, so nothing may be given up for it.
#[test]
fn a_way_that_becomes_longer_is_no_line() {
    let way = Way {
        kbps: 100_000.,
        farther: Some((4_000 * MS, 80 * MS)),
        ..HOME
    };
    for mode in [Mode::Game, Mode::Automatic, Mode::Sharp] {
        let s = see("longer", way, mode, 20);
        assert!(s.per_second > 50. && s.mbps > 12., "{mode:?}");
    }
}
/// Two homes over a phone's network, as measured on 29 December: 50 ms there and back, 55
/// to 73 Mbit/s wide, some ms of unrest, nothing lost, a desktop that mostly stands still.
/// It fell to 150 kbit/s and 5 pictures a second for good.
#[test]
fn a_phone_network_is_no_full_line() {
    let mut bad = vec![];
    for sways in [6, 15, 30] {
        for calm in [
            None,
            Some((1_000 * MS, 200 * MS)),
            Some((3_000 * MS, 700 * MS)),
        ] {
            let way = Way {
                trip: 45 * MS,
                kbps: 60_000.,
                holds: 300 * MS,
                sways: sways * MS,
                calm,
                ..Way::CABLE
            };
            for mode in [Mode::Game, Mode::Automatic, Mode::Sharp] {
                let s = see(&format!("sways {sways} {calm:?}"), way, mode, 20);
                let busy = calm.map_or(1., |(every, busy)| busy as f64 / every as f64);
                let late = 25. + sways as f64 + if mode == Mode::Sharp { 25. } else { 0. };
                if s.per_second < 50. * busy || s.mbps < 6. * busy || s.late[1] > late {
                    bad.push(format!("{sways} {calm:?} {mode:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Not only by luck: whichever way the dice fall, also at 120 a second.
#[test]
fn a_phone_network_is_used_every_time() {
    let mut bad = vec![];
    for seed in 1..=12 {
        for (mode, sways) in [(Mode::Game, 15), (Mode::Automatic, 15), (Mode::Game, 25)] {
            let way = Way {
                trip: 45 * MS,
                kbps: 60_000.,
                holds: 300 * MS,
                sways: sways * MS,
                ..Way::CABLE
            };
            let setup = Setup {
                way,
                mode,
                size: SIZE,
                per_second: 120,
                time: 8_000 * MS,
                settle: 1_500 * MS,
                seed,
            };
            let r = run(&setup, &mut Pretend::default());
            println!(
                "seed {seed} {mode:?} {sways}: {:.0}/s, {:.1} Mbit/s, {:.0} / {:.0} ms",
                r.per_second, r.mbps, r.added[0], r.added[1]
            );
            if r.per_second < 110. || r.mbps < 20. {
                bad.push(format!(
                    "{seed} {mode:?} {sways}: {:.0}/s {:.1}",
                    r.per_second, r.mbps
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Now and then such a network holds everything up for longer.
#[test]
fn a_phone_network_that_stops_for_a_moment_goes_on_as_before() {
    let mut bad = vec![];
    for (every, long) in [(3_000, 150), (1_500, 120), (4_000, 400)] {
        let way = Way {
            trip: 45 * MS,
            kbps: 60_000.,
            holds: 1_000 * MS,
            sways: 15 * MS,
            gone: Some((every * MS, long * MS)),
            ..Way::CABLE
        };
        for mode in [Mode::Game, Mode::Automatic, Mode::Sharp] {
            let s = see(&format!("stops {every}/{long}"), way, mode, 20);
            let there = 60. * (1. - long as f64 / every as f64);
            if s.per_second < there * 0.8 || s.mbps < 6. || s.gap > long as f64 + 100. {
                bad.push(format!("{every}/{long} {mode:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Many lines, to find the ones nobody thought of. Whatever the line is like, pictures
/// keep coming, and they aren't old.
#[test]
fn no_line_makes_it_collapse() {
    let mut ways = vec![];
    for kbps in [3_000., 6_000., 12_000., 25_000., 60_000., 150_000.] {
        for holds in [10, 40, 200, 1_000, 5_000] {
            for (loss, burst, jitter) in [(0., 1., 0), (2., 4., 20)] {
                for trip in [5, 40, 120] {
                    ways.push(Way {
                        trip: trip * MS,
                        loss,
                        burst,
                        jitter: jitter * MS,
                        kbps,
                        holds: holds * MS,
                        ..Way::CABLE
                    });
                }
            }
        }
    }
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2));
    let each = ways.len().div_ceil(threads);
    let bad: Vec<String> = std::thread::scope(|s| {
        let all: Vec<_> = (ways.chunks(each))
            .map(|ways| s.spawn(move || ways.iter().flat_map(|w| wrong(*w)).collect::<Vec<_>>()))
            .collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
}
fn wrong(way: Way) -> Vec<String> {
    let mut bad = vec![];
    for mode in [Mode::Game, Mode::Automatic, Mode::Sharp] {
        let s = measure(way, mode, 8);
        // A picture can't be smaller than some, so a slow line takes longer for one.
        let one = 60_000. * 8. / way.kbps;
        let late = 60. + one + if mode == Mode::Sharp { 80. } else { 0. };
        let least = (way.kbps / 400.).min(if mode == Mode::Sharp { 12. } else { 40. });
        let gap = 250. + one * 2. + way.trip as f64 / 500.;
        if s.late[1] > late || s.per_second < least || s.gap > gap || s.full > 6 {
            bad.push(format!(
                "{:>6} kbit/s {:>4} ms {:>3} trip {} lost, {mode:?}: {:.0}/{:.0} ms, {:.0}/s, gap {:.0}, {:.1} Mbit/s, {} full",
                way.kbps, way.holds / MS, way.trip / MS, way.loss, s.late[0], s.late[1], s.per_second, s.gap, s.mbps, s.full
            ));
        }
    }
    bad
}
/// As measured on a public relay: some 230 KB at once, then 400 kbit/s, and seconds of
/// it wait there. It can't be good, but what is seen must be of now and not of long ago.
const PUBLIC: Way = Way {
    kbps: 400.,
    free: 230e3,
    holds: 4_000 * MS,
    ..HOME
};
fn poor(name: &str, way: Way) {
    let mut bad = vec![];
    for mode in [Mode::Game, Mode::Automatic, Mode::Sharp] {
        let s = see(name, way, mode, 30);
        // What was on its way when the line changed, some 120 KB, needs 2.4 s alone.
        let bad_now = s.late[0] > 300. || s.late[1] > 900.;
        if bad_now || s.gap > 3_600. || s.per_second < 4. || s.full > 3 {
            bad.push(mode);
        }
    }
    assert!(bad.is_empty(), "{name}: {bad:?}");
}
#[test]
fn a_public_relay_shows_what_is_now() {
    poor("public relay", PUBLIC);
}
/// On the same Wi-Fi at first, and then one of the two goes into another one.
#[test]
fn from_the_same_wifi_to_a_public_relay() {
    let way = Way {
        trip: 5 * MS,
        kbps: 300_000.,
        free: 0.,
        then: Some((6_000 * MS, 400.)),
        farther: Some((6_000 * MS, 17 * MS)),
        ..PUBLIC
    };
    poor("changes", way);
}
