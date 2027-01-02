//! The headers of real pictures from a graphics chip, whole and damaged. A viewer
//! reads them from another computer, so nothing in them may stop it.
use glass::{h264, hevc};

/// Pictures 1, 3, 4, 9, 10 and 11: 3 and 9 are kept, 2 and 5 to 8 got lost, 9
/// builds on 3. Only their beginnings.
const H264: [&str; 6] = [
    "000000016764002aac2b200a00b7602d4040405000003e80003a9808400000000168ce3cb00000000165b80413effff8228a00020bfe3800086fc700010dfbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbefbe",
    "0000000161e044f82be0038460",
    "0000000161e06b900bf800e118",
    "0000000161e10b9291d418f001c230",
    "0000000161e12b44031e003846",
    "0000000161e14018f001c230",
];
const HEVC: [&str; 6] = [
    "0000000140010c01ffff2140000003000003000003000003007b930240000000014201012140000003000003000003000003007ba00280802e1f13964d290964be602d404040410000030001000003007808000000014401c0f7c0cd90000000012601af3eeb41fffa516bfe15c1fce947d43469",
    "000000010201d010fdc82bc064571a110000030000030004",
    "000000010201d018eb202b682fc068e9a28d600000030000",
    "000000010201d040fc80ada0c76927b946b0000003000003",
    "000000010201d048aac0a08b6418e06927b946b000000300",
    "000000010201d05581411620c76927b946b0000003000003",
];

fn bytes(hex: &str) -> Vec<u8> {
    let two = |i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
    (0..hex.len()).step_by(2).map(two).collect()
}
#[test]
fn h264_pictures_that_arrive_find_what_they_build_on() {
    let mut r = h264::Reader::default();
    for (n, hex) in [1, 3, 4, 9, 10, 11].into_iter().zip(H264) {
        let p = r.read(&bytes(hex)).unwrap();
        assert_eq!((p.full, p.num), (n == 1, n as u32 - 1));
        assert_eq!((p.sps.wide, p.sps.high), (80, 45));
        r.done(&p, n);
        let kept = |slot| (r.refs().iter()).find(|r| r.slot == Some(slot));
        assert_eq!(kept(0).and_then(|r| r.surface), (n >= 3).then_some(3));
        assert_eq!(kept(1).and_then(|r| r.surface), (n >= 9).then_some(9));
        assert!(r.refs().len() <= p.sps.refs);
    }
}
#[test]
fn hevc_pictures_that_arrive_find_what_they_build_on() {
    let mut r = hevc::Reader::default();
    for (n, hex) in [1, 3, 4, 9, 10, 11].into_iter().zip(HEVC) {
        let p = r.read(&bytes(hex)).unwrap();
        assert_eq!((p.full, p.order), (n == 1, n as i32 - 1));
        let built: Vec<_> = (p.long.iter().flatten())
            .map(|i| p.refs[*i].surface)
            .collect();
        let kept: &[usize] = match n {
            1 | 3 => &[],
            4 | 9 => &[3],
            _ => &[3, 9],
        };
        assert_eq!(built, kept, "picture {n}");
        // Its neighbour got lost.
        if n == 9 {
            assert_eq!(p.before, [None]);
        }
        r.done(&p, n);
    }
}
#[test]
fn damaged_pictures_are_refused_or_read_and_nothing_else() {
    let mut dice = 1u64;
    let mut roll = |n: usize| {
        dice = dice
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (dice >> 33) as usize % n
    };
    let (mut read, mut refused) = (0, 0);
    for _ in 0..20_000 {
        let (mut a, mut b) = (h264::Reader::default(), hevc::Reader::default());
        for (n, (one, two)) in H264.into_iter().zip(HEVC).enumerate() {
            for (h264, hex) in [(true, one), (false, two)] {
                let mut damaged = bytes(hex);
                for _ in 0..roll(4) {
                    let at = roll(damaged.len());
                    damaged[at] ^= 1 << roll(8);
                }
                damaged.truncate(damaged.len().saturating_sub(roll(3) * roll(8)));
                let fine = if h264 {
                    let p = a.read(&damaged);
                    p.map(|p| {
                        a.done(&p, n);
                        assert!(a.refs().len() <= 17);
                    })
                } else {
                    let p = b.read(&damaged);
                    p.map(|p| {
                        b.done(&p, n);
                        assert!(b.refs().len() <= 16);
                    })
                };
                match fine {
                    Ok(()) => read += 1,
                    Err(_) => refused += 1,
                }
            }
        }
    }
    assert!(
        read > 1_000 && refused > 1_000,
        "{read} read, {refused} refused"
    );
}
