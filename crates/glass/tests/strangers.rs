//! Damaged, cut and foreign packets never crash it and never use much memory.
mod lab;
use glass::{
    Encoded, Host, Mode, View,
    wire::{Act, Codec, Datagram, End, Feel, Got, Held, Input, Say, Screen, Shut, Sound},
};
use lab::Dice;

fn some() -> Vec<Vec<u8>> {
    let mut host = Host::new(Mode::Game, (1920, 1080), 120, 2, 1200);
    let how = host.how();
    let picture = Encoded {
        bytes: vec![5; 9_000],
        full: true,
    };
    host.send(9, 8, how, &picture);
    let mut all = host.out(1_000_000).0;
    let held = Held {
        moved: (5, -6),
        wheel: (0, 120),
        buttons: 5,
        keys: vec![4, 0xE0],
    };
    let acts = vec![
        (90, Act::Move { x: 5, y: -6 }),
        (91, Act::At { x: 9, y: 65535 }),
        (95, Act::Wheel { x: 0, y: 120 }),
        (
            96,
            Act::Button {
                button: 2,
                down: true,
            },
        ),
        (
            97,
            Act::Key {
                key: 4,
                down: false,
            },
        ),
        (99, Act::Key { key: 4, down: true }),
    ];
    for d in [
        Datagram::Input(Input {
            last: 99,
            held,
            acts,
        }),
        Datagram::Feel(Feel {
            sent: 1,
            decoded: 1,
            kbps: 9,
            worst: 3,
            ..Default::default()
        }),
        Datagram::Got(Got {
            echo: 1,
            came: 2,
            now: 3,
            hand: 4,
        }),
        Datagram::Sound(Sound {
            number: 1,
            captured: 2,
            bytes: &[1, 2, 3],
        }),
    ] {
        let bytes = d.write();
        assert_eq!(Datagram::read(&bytes), Some(d), "comes back as it was");
        all.push(bytes);
    }
    all
}
#[test]
fn damaged_and_cut_packets_do_no_harm() {
    let (mut host, mut view) = (
        Host::new(Mode::Game, (64, 64), 60, 2, 1200),
        View::default(),
    );
    let (mut dice, all) = (Dice::new(4), some());
    let mut pick = |n: usize| (dice.roll() * n as f64) as usize;
    for i in 0..200_000u64 {
        let mut p = all[pick(all.len())].clone();
        for _ in 0..pick(4) {
            let at = pick(p.len());
            p[at] = pick(256) as u8;
        }
        if pick(3) == 0 {
            p.truncate(pick(p.len()));
        }
        host.read(i * 10, &p);
        view.read(i * 10, &p);
        if let Some(w) = view.take() {
            assert!(w.bytes.len() <= glass::wire::LONGEST);
            if pick(2) == 0 {
                view.decoded(i * 10, i * 10, &w);
            } else {
                view.failed(&w);
            }
        }
        view.due(i * 10);
        host.how();
        host.due(i * 10);
    }
}
#[test]
fn what_a_later_version_adds_is_skipped() {
    let mut feel = Datagram::Feel(Feel::default()).write();
    feel.extend([1, 2, 3]);
    assert!(Datagram::read(&feel).is_some());
    assert_eq!(Datagram::read(&[200, 1, 2, 3]), None);
    let screen = Screen {
        id: 1,
        name: "Main".into(),
        w: 3840,
        h: 2160,
        refresh: 120,
    };
    for say in [
        Say::Hello {
            codecs: vec![Codec::Hevc, Codec::H264],
            mode: Mode::Game,
            w: 1,
            h: 2,
            refresh: 120,
        },
        Say::Welcome {
            codec: Codec::H264,
            screens: vec![screen],
        },
        Say::Pointer {
            w: 1,
            h: 1,
            x: 0,
            y: 0,
            rgba: vec![1, 2, 3, 4],
        },
        Say::End(End::Busy),
        Say::Kind {
            codec: Codec::Hevc,
            w: 1,
            h: 2,
        },
        Say::Shut(Some(Shut::Administrator)),
        Say::Person(true),
        Say::Pictures,
    ] {
        let mut all = say.write().unwrap();
        assert_eq!(all[..4], (all.len() as u32 - 4).to_be_bytes());
        all.push(9);
        assert_eq!(Say::read(&all[4..]), Some(say));
    }
    assert_eq!(Say::read(&[99, 1]), None);
    assert_eq!(Say::read(&[]), None);
    let long = Say::Clipboard("a".repeat(2 << 20));
    assert!(long.write().is_err());
}
/// The first frame of this version, byte for byte, so that no later one moves
/// a field by accident.
#[test]
fn the_bytes_on_the_line_stay_as_they_are() {
    let got = Datagram::Got(Got {
        echo: 1,
        came: 2,
        now: 3,
        hand: 4,
    })
    .write();
    assert_eq!(got, [5, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4]);
    let head = glass::fec::Head {
        picture: 1,
        captured: 8,
        sent: 9,
        ..Default::default()
    };
    let part = &glass::fec::cut(head, &[5; 9_000], 1200, 4)[1];
    let head = [
        1, 0, 0, 0, 1, 0, 1, 0, 8, 0, 4, 4, 142, 0, 0, 35, 40, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0, 9,
        0, 0, 0, 0,
    ];
    assert_eq!(part[..33], head);
}
#[test]
fn when_the_viewer_is_gone_nothing_stays_pressed() {
    let (mut host, mut view) = (
        Host::new(Mode::Game, (64, 64), 60, 2, 1200),
        View::default(),
    );
    view.hand.key(1_000, 0x1A, true);
    let mut touches = vec![];
    for p in view.due(1_000) {
        touches.extend(host.read(1_000, &p).1);
    }
    assert_eq!(touches.len(), 1);
    assert!(host.due(400_000).is_empty());
    assert_eq!(host.due(502_000).len(), 1, "W is let go");
}
