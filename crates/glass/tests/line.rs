//! Both sides together over a simulated line, with an encoder that only pretends.
mod lab;
use glass::{Mode, input::Touch};
use lab::{MS, Pretend, Report, Setup, Way, run};

fn go(way: Way, mode: Mode, seconds: u64) -> (Report, u32) {
    seeded(way, mode, seconds, 3)
}
fn seeded(way: Way, mode: Mode, seconds: u64, seed: u64) -> (Report, u32) {
    let mut codec = Pretend::default();
    let setup = Setup {
        way,
        mode,
        size: (2560, 1440),
        per_second: 120,
        time: seconds * 1000 * MS,
        settle: 1000 * MS,
        seed,
    };
    let report = run(&setup, &mut codec);
    (report, codec.full)
}

/// Encoding takes 3.5 ms and decoding 2.5 here.
#[test]
fn on_a_cable_nearly_nothing_is_added_to_encoding_and_decoding() {
    let (r, full) = go(Way::CABLE, Mode::Game, 10);
    println!("{:?} {:.1}/s {:.0} Mbit/s", r.added, r.per_second, r.mbps);
    assert!(r.added[1] < 7.5, "{:?}", r.added);
    assert!(
        r.per_second > 119. && r.stutters == 0,
        "{} {}",
        r.per_second,
        r.stutters
    );
    assert_eq!(full, 1);
}
fn heals(trip: u64, loss: f64) {
    let way = Way {
        trip: trip * MS,
        loss,
        kbps: 300_000.,
        ..Way::CABLE
    };
    for seed in 1..=4 {
        let (r, full) = seeded(way, Mode::Game, 20, seed);
        println!(
            "{trip} ms {loss} %: {:?} {:.1}/s {} stutters, longest gap {:.0} ms, {:.0} Mbit/s, {full} full",
            r.added, r.per_second, r.stutters, r.gap, r.mbps
        );
        assert!(r.added[1] < 10., "{:?}", r.added);
        assert!(r.per_second > 115., "{}", r.per_second);
        assert!(r.stutters <= 4, "{}", r.stutters);
        assert!(r.gap < (trip + 60) as f64, "{}", r.gap);
        assert!(full <= 2, "{full} full pictures");
    }
}
#[test]
fn one_percent_lost_heals_without_a_full_picture() {
    heals(20, 1.);
}
#[test]
fn five_percent_lost_heals_without_a_full_picture() {
    heals(60, 5.);
}
#[test]
fn ten_percent_lost_heals_without_a_full_picture() {
    heals(20, 10.);
}
#[test]
fn ten_percent_lost_far_away_heals_without_a_full_picture() {
    heals(150, 10.);
}
#[test]
fn a_line_that_becomes_narrow_is_noticed_before_it_fills_up() {
    let narrow = Some((3000 * MS, 15_000.));
    let way = Way {
        trip: 20 * MS,
        kbps: 300_000.,
        then: narrow,
        ..Way::CABLE
    };
    let (r, _) = go(way, Mode::Game, 12);
    let later: Vec<_> = r.shown.iter().filter(|s| s.0 > 5_000 * MS).collect();
    let long = later.windows(2).map(|w| w[1].0 - w[0].0).max();
    println!("later {}, longest {long:?}", later.len());
    println!("{:?} {:.1}/s, gap {:.0} ms", r.added, r.per_second, r.gap);
    assert!(later.len() > 100 * 7, "{}", later.len());
    assert!(r.added[0] < 14. && r.gap < 400., "{:?} {}", r.added, r.gap);
}
#[test]
fn wifi_that_holds_everything_up_now_and_then_builds_no_queue() {
    let way = Way {
        trip: 6 * MS,
        loss: 1.,
        burst: 3.,
        jitter: 12 * MS,
        overtake: 1.,
        kbps: 200_000.,
        ..Way::CABLE
    };
    let (r, full) = go(way, Mode::Automatic, 20);
    println!(
        "{:?} {:.1}/s {} stutters, {:.0} Mbit/s, {full} full",
        r.added, r.per_second, r.stutters, r.mbps
    );
    assert!(r.added[0] < 9.5, "{:?}", r.added);
    assert!(r.per_second > 105., "{}", r.per_second);
    assert!(r.mbps > 30., "{}", r.mbps);
}
#[test]
fn the_mouse_arrives_whole_however_much_is_lost() {
    let way = Way {
        trip: 60 * MS,
        loss: 10.,
        overtake: 5.,
        kbps: 100_000.,
        ..Way::CABLE
    };
    let (r, _) = go(way, Mode::Game, 5);
    let moved: i32 = (r.touches.iter())
        .map(|t| if let Touch::Move { x, .. } = t { *x } else { 0 })
        .sum();
    // The last ones are still on their way.
    assert!((580..600).contains(&moved), "{moved}");
    assert!(
        r.hand > 60. && r.hand < 85.,
        "{} ms from hand to eye",
        r.hand
    );
}
/// The first pictures are on their way longer than anything known so far.
#[test]
fn far_away_it_does_not_stop_at_the_beginning() {
    let way = Way {
        trip: 150 * MS,
        kbps: 300_000.,
        ..Way::CABLE
    };
    let (r, _) = go(way, Mode::Game, 2);
    let gaps: Vec<_> = r.shown.windows(2).map(|w| w[1].0 - w[0].0).collect();
    println!("{:?}", gaps.iter().max());
    assert!(gaps.iter().all(|g| *g < 40 * MS), "{:?}", gaps.iter().max());
}
#[test]
fn a_steady_loss_does_not_make_the_picture_coarse() {
    for loss in [5., 10.] {
        let way = Way {
            trip: 20 * MS,
            loss,
            kbps: 300_000.,
            ..Way::CABLE
        };
        let (r, _) = go(way, Mode::Game, 3);
        println!("{loss}: {:.0} Mbit/s", r.mbps);
        assert!(r.mbps > 45., "{loss} %: {:.0} Mbit/s", r.mbps);
    }
}
#[test]
fn on_bad_wifi_it_never_stands_still_for_long() {
    for seed in 1..=8 {
        let way = Way {
            trip: 40 * MS,
            loss: 2.,
            burst: 4.,
            jitter: 25 * MS,
            overtake: 1.,
            kbps: 200_000.,
            ..Way::CABLE
        };
        let (r, full) = seeded(way, Mode::Game, 20, seed);
        println!(
            "{:?} {:.1}/s {} stutters, gap {:.0} ms, {:.0} Mbit/s, {full} full",
            r.added, r.per_second, r.stutters, r.gap, r.mbps
        );
        assert!(
            r.gap < 170. && r.per_second > 100.,
            "{} {}",
            r.gap,
            r.per_second
        );
    }
}
/// The larger the picture, the further the rate has to climb from where it
/// begins, also on a line that loses some.
#[test]
fn a_large_picture_gets_its_rate_on_a_lossy_line_too() {
    for loss in [0., 5., 10.] {
        let setup = Setup {
            way: Way {
                trip: 20 * MS,
                loss,
                ..Way::CABLE
            },
            mode: Mode::Game,
            size: (3840, 2160),
            per_second: 120,
            time: 2_500 * MS,
            settle: 1_500 * MS,
            seed: 7,
        };
        let r = run(&setup, &mut Pretend::default());
        println!("{loss}: {:.0} Mbit/s", r.mbps);
        assert!(r.mbps > 100., "{loss} %: {:.0} Mbit/s", r.mbps);
        assert_eq!(r.wrong, 0);
    }
}
