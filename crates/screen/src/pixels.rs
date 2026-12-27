//! Small things done to pixels where the system does not do them itself.
use crate::Frame;

/// Blacks out a rectangle: left, top, right, bottom. It may reach outside.
pub(crate) fn black(f: &mut Frame, [left, top, right, bottom]: [i32; 4]) {
    let within = |x: i32, most: usize| x.clamp(0, most as i32) as usize;
    let (left, right) = (within(left, f.w), within(right, f.w));
    for y in within(top, f.h)..within(bottom, f.h) {
        if left < right {
            f.bgra[(y * f.w + left) * 4..(y * f.w + right) * 4].fill(0);
        }
    }
}
/// The same picture with even sides, and no larger than `most`.
pub(crate) fn fit(f: Frame, most: (usize, usize)) -> Frame {
    let less = (most.0 as f64 / f.w as f64)
        .min(most.1 as f64 / f.h as f64)
        .min(1.);
    let even = |x: usize| ((x as f64 * less) as usize & !1).max(2);
    let (w, h) = (even(f.w), even(f.h));
    if (w, h) == (f.w, f.h) {
        return f;
    }
    // Only a line or column is cut off when it is not made smaller.
    let from = |i: usize, all: usize, now: usize| match less < 1. {
        true => i * all / now,
        false => i,
    };
    let mut bgra = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let y = from(y, f.h, h).min(f.h - 1);
        for x in 0..w {
            let at = (y * f.w + from(x, f.w, w).min(f.w - 1)) * 4;
            bgra.extend_from_slice(&f.bgra[at..at + 4]);
        }
    }
    Frame { w, h, bgra }
}
/// 4:2:0 as encoders want it: BT.709, 16 to 235. The sides are even.
pub(crate) fn nv12(f: &Frame) -> Vec<u8> {
    let (w, h) = (f.w & !1, f.h & !1);
    let mut out = Vec::with_capacity(w * h * 3 / 2);
    let point = |x: usize, y: usize| {
        let at = (y * f.w + x) * 4;
        [2, 1, 0].map(|i| i32::from(f.bgra[at + i]))
    };
    for y in 0..h {
        out.extend((0..w).map(|x| {
            let [r, g, b] = point(x, y);
            (16 + ((47 * r + 157 * g + 16 * b + 128) >> 8)) as u8
        }));
    }
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let four = [
                point(x, y),
                point(x + 1, y),
                point(x, y + 1),
                point(x + 1, y + 1),
            ];
            let [r, g, b] = [0, 1, 2].map(|i| four.iter().map(|p| p[i]).sum::<i32>() / 4);
            let u = 128 + ((-26 * r - 86 * g + 112 * b + 128) >> 8);
            let v = 128 + ((112 * r - 102 * g - 10 * b + 128) >> 8);
            out.extend([u.clamp(16, 240) as u8, v.clamp(16, 240) as u8]);
        }
    }
    out
}
/// The kinds of the units in H.264 with start codes.
pub(crate) fn kinds(h264: &[u8]) -> Vec<u8> {
    (h264.windows(4).filter(|w| w[..3] == [0, 0, 1]))
        .map(|w| w[3] & 31)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_lies_over_a_window_is_black_and_nothing_else_is() {
        let mut f = Frame {
            w: 4,
            h: 3,
            bgra: vec![9; 48],
        };
        black(&mut f, [2, -5, 99, 2]);
        black(&mut f, [3, 1, 1, 2]);
        black(&mut f, [-9, -9, -1, -1]);
        let shades: Vec<u8> = f.bgra.iter().step_by(4).copied().collect();
        assert_eq!(shades, [9, 9, 0, 0, 9, 9, 0, 0, 9, 9, 9, 9]);
    }
    #[test]
    fn sides_become_even_and_colors_what_encoders_want() {
        let white = |w, h| Frame {
            w,
            h,
            bgra: vec![255; w * h * 4],
        };
        let small = fit(white(7, 5), (100, 100));
        assert_eq!((small.w, small.h, small.bgra.len()), (6, 4, 96));
        let half = fit(white(200, 100), (100, 100));
        assert_eq!((half.w, half.h), (100, 50));
        assert_eq!(nv12(&white(2, 2)), [235, 235, 235, 235, 128, 128]);
        let black = Frame {
            w: 2,
            h: 2,
            bgra: vec![0; 16],
        };
        assert_eq!(nv12(&black), [16, 16, 16, 16, 128, 128]);
        let red = Frame {
            w: 2,
            h: 2,
            bgra: [0, 0, 255, 0].repeat(4),
        };
        assert_eq!(nv12(&red), [63, 63, 63, 63, 102, 240]);
        assert_eq!(kinds(&[0, 0, 0, 1, 0x67, 5, 0, 0, 1, 0x65, 1]), [7, 5]);
    }
}
