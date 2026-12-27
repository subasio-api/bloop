//! One picture of a window, or of a part of it, as a PNG. Only when asked for:
//! what a window says in words comes from [`crate::tree`].
use crate::{Blind, Eyes, Frame, Seen, privacy};
use std::time::{Duration, Instant};

/// Large enough to read, and small enough to send.
const MOST: (usize, usize) = (1400, 1400);
const WAIT: Duration = Duration::from_secs(3);

/// Opens the window, takes one picture and closes it again. `area` is left, top,
/// right and bottom, each from 0 to 65535. What is private is judged before and
/// after, as for a window that is shown.
pub fn still(eyes: &dyn Eyes, id: u32, area: Option<[u16; 4]>) -> Result<Frame, Blind> {
    let open = || match eyes.window(id) {
        None => Err(Blind::Gone),
        Some(w) if !privacy::may_show(&w, false) => Err(Blind::Private),
        Some(_) => Ok(()),
    };
    open()?;
    let mut source = eyes.open(id, MOST)?;
    let until = Instant::now() + WAIT;
    let frame = loop {
        match source.next(Duration::from_millis(100)) {
            Seen::New(frame) if frame.w > 0 && frame.h > 0 => break frame,
            Seen::Gone => return Err(Blind::Gone),
            _ if Instant::now() > until => return Err(Blind::Failed),
            _ => {}
        }
    };
    drop(source);
    open()?;
    Ok(match area {
        None => frame,
        Some(area) => crop(&frame, area),
    })
}
/// A part of a picture with a little around it.
pub fn crop(f: &Frame, [left, top, right, bottom]: [u16; 4]) -> Frame {
    const AROUND: usize = 12;
    let part = |from: u16, to: u16, long: usize| {
        let at = |x: u16| usize::from(x) * long / 65535;
        let first = at(from).saturating_sub(AROUND).min(long - 1);
        (first, (at(to) + AROUND).clamp(first + 1, long))
    };
    let ((x0, x1), (y0, y1)) = (part(left, right, f.w), part(top, bottom, f.h));
    let lines = f.bgra.chunks_exact(f.w * 4).take(y1).skip(y0);
    Frame {
        w: x1 - x0,
        h: y1 - y0,
        bgra: lines.flat_map(|l| &l[x0 * 4..x1 * 4]).copied().collect(),
    }
}
/// The picture as a PNG file.
pub fn png(f: &Frame) -> Vec<u8> {
    let mut raw = Vec::with_capacity(f.h * (f.w * 3 + 1));
    let mut above = vec![0u8; f.w * 3];
    for line in f.bgra.chunks_exact(f.w * 4) {
        // Each line as its difference to the one above, which packs well.
        raw.push(2);
        let now: Vec<u8> = (line.as_chunks::<4>().0.iter())
            .flat_map(|p| [p[2], p[1], p[0]])
            .collect();
        raw.extend(now.iter().zip(&above).map(|(a, b)| a.wrapping_sub(*b)));
        above = now;
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8; 4], body: &[u8]| {
        out.extend((body.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend(kind);
        out.extend(body);
        let sum = crc(&out[from..]);
        out.extend(sum.to_be_bytes());
    };
    let mut head = [(f.w as u32).to_be_bytes(), (f.h as u32).to_be_bytes()].concat();
    head.extend([8, 2, 0, 0, 0]);
    chunk(b"IHDR", &head);
    chunk(
        b"IDAT",
        &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6),
    );
    chunk(b"IEND", &[]);
    out
}
fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |sum, b| {
        (0..8).fold(sum ^ u32::from(*b), |s, _| {
            (s >> 1) ^ (0xedb8_8320 & (s & 1).wrapping_neg())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: usize, h: usize) -> Frame {
        let points = (0..w * h).flat_map(|i| [(i % w) as u8, (i / w) as u8, 7, 0]);
        Frame {
            w,
            h,
            bgra: points.collect(),
        }
    }
    #[test]
    fn a_part_is_that_part_and_never_outside() {
        let f = frame(200, 100);
        let c = crop(&f, [32768, 32768, 32768, 32768]);
        assert_eq!((c.w, c.h), (24, 24));
        assert_eq!(c.bgra[..2], [88, 38]);
        assert_eq!(crop(&f, [0, 0, 65535, 65535]), f);
        for area in [[65535; 4], [0; 4], [65535, 65535, 0, 0]] {
            let c = crop(&f, area);
            assert!(c.w > 0 && c.h > 0 && c.bgra.len() == c.w * c.h * 4);
        }
    }
    #[test]
    fn a_png_is_one() {
        // The check value everybody uses for this sum.
        assert_eq!(crc(b"123456789"), 0xcbf4_3926);
        let f = frame(5, 3);
        let file = png(&f);
        let idat = file.windows(4).position(|w| w == b"IDAT").unwrap();
        let long = u32::from_be_bytes(file[idat - 4..idat].try_into().unwrap()) as usize;
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&file[idat + 4..][..long]).unwrap();
        assert_eq!(raw.len(), 3 * 16);
        // Red, green, blue of the first two points, then the change of line 1.
        assert_eq!(raw[..7], [2, 7, 0, 0, 7, 0, 1]);
        assert_eq!(raw[16..20], [2, 0, 1, 0]);
    }
}
