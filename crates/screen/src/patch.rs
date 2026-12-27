//! Exact pixels of a few tiles, made small. A window full of code has few
//! colors, so each tile is written as a list of its colors when that is shorter.
//!
//! A patch: the number of the last picture it is newer than (u32), width and
//! height of the window (u16 each), how many tiles (u16); then for each tile its
//! number (u16), how it is written (u8) and its points. All of it deflated.
use crate::Frame;
use miniz_oxide::{deflate::compress_to_vec, inflate::decompress_to_vec_with_limit};

/// Tiles are squares of this side, smaller at the right and lower edge.
pub const TILE: usize = 64;
/// Tiles in one patch at most, so that nothing else waits long for it.
pub const TILES: usize = 48;
/// The largest side of a picture.
pub const SIDE: usize = 4096;
const HEAD: usize = 10;
const COLORS: u8 = 0;
const POINTS: u8 = 1;

/// How a picture is cut into tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
}
impl Grid {
    pub fn new(w: usize, h: usize) -> Option<Grid> {
        ((1..=SIDE).contains(&w) && (1..=SIDE).contains(&h)).then_some(Grid { w, h })
    }
    pub fn across(self) -> usize {
        self.w.div_ceil(TILE)
    }
    pub fn count(self) -> usize {
        self.across() * self.h.div_ceil(TILE)
    }
    /// Bytes of a list that has one bit for every tile.
    pub fn bits(self) -> usize {
        self.count().div_ceil(8)
    }
    /// Left, top, width and height of a tile.
    pub fn tile(self, i: usize) -> (usize, usize, usize, usize) {
        let (x, y) = (i % self.across() * TILE, i / self.across() * TILE);
        (x, y, TILE.min(self.w - x), TILE.min(self.h - y))
    }
}

fn write_tile(out: &mut Vec<u8>, frame: &Frame, (x, y, w, h): (usize, usize, usize, usize)) {
    let line = |row: usize| {
        let from = ((y + row) * frame.w + x) * 4;
        frame.bgra[from..from + w * 4].as_chunks::<4>().0
    };
    let points = || (0..h).flat_map(line).map(|p| [p[2], p[1], p[0]]);
    // Few enough colors to say each with one byte?
    let mut colors: Vec<[u8; 3]> = Vec::with_capacity(32);
    let mut which = Vec::with_capacity(w * h);
    let mut last = 0;
    let few = points().all(|p| {
        if colors.get(last) != Some(&p) {
            last = match colors.iter().position(|c| *c == p) {
                Some(at) => at,
                None if colors.len() < 64 => {
                    colors.push(p);
                    colors.len() - 1
                }
                None => return false,
            };
        }
        which.push(last as u8);
        true
    });
    if few {
        out.extend([COLORS, colors.len() as u8]);
        out.extend(colors.as_flattened());
        out.extend(which);
        return;
    }
    out.push(POINTS);
    for row in 0..h {
        // Each point as the difference from the one before it.
        let mut before = [0u8; 3];
        for p in line(row) {
            let p = [p[2], p[1], p[0]];
            out.extend([0, 1, 2].map(|i| p[i].wrapping_sub(before[i])));
            before = p;
        }
    }
}
/// A patch with these tiles of a picture, newer than picture `after`.
pub fn seal(frame: &Frame, tiles: &[usize], after: u32) -> Vec<u8> {
    let grid = Grid {
        w: frame.w,
        h: frame.h,
    };
    let mut all = Vec::with_capacity(HEAD + tiles.len() * TILE * TILE);
    all.extend(after.to_be_bytes());
    for n in [frame.w, frame.h, tiles.len()] {
        all.extend((n as u16).to_be_bytes());
    }
    for i in tiles {
        all.extend((*i as u16).to_be_bytes());
        write_tile(&mut all, frame, grid.tile(*i));
    }
    compress_to_vec(&all, 1)
}

/// Opened for whoever draws it: the same head, then each tile's number and its
/// points with four bytes each: red, green, blue, 255. `None` for anything that
/// is not whole. What the other device sent is never trusted.
pub fn open(sealed: &[u8]) -> Option<Vec<u8>> {
    let most = HEAD + TILES * (TILE * TILE * 3 + 3);
    let all = decompress_to_vec_with_limit(sealed, most).ok()?;
    let (head, mut rest) = all.split_at_checked(HEAD)?;
    let n = |at: usize| usize::from(u16::from_be_bytes([head[at], head[at + 1]]));
    let (grid, count) = (Grid::new(n(4), n(6))?, n(8));
    if count > TILES {
        return None;
    }
    let mut take = |n: usize| {
        let (some, more) = rest.split_at_checked(n)?;
        rest = more;
        Some(some)
    };
    let mut out = Vec::with_capacity(HEAD + count * (TILE * TILE * 4 + 2));
    out.extend(head);
    for _ in 0..count {
        let number = take(2)?;
        let i = usize::from(u16::from_be_bytes([number[0], number[1]]));
        if i >= grid.count() {
            return None;
        }
        let (_, _, w, h) = grid.tile(i);
        out.extend(number);
        match take(1)?[0] {
            COLORS => {
                let many = usize::from(take(1)?[0]);
                let colors = take(many * 3)?.as_chunks::<3>().0;
                for which in take(w * h)? {
                    let [r, g, b] = *colors.get(usize::from(*which))?;
                    out.extend([r, g, b, 255]);
                }
            }
            POINTS => {
                for row in take(w * h * 3)?.chunks_exact(w * 3) {
                    let mut p = [0u8; 3];
                    for d in row.as_chunks::<3>().0 {
                        p = [0, 1, 2].map(|i| p[i].wrapping_add(d[i]));
                        out.extend([p[0], p[1], p[2], 255]);
                    }
                }
            }
            _ => return None,
        }
    }
    rest.is_empty().then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: usize, h: usize, color: impl Fn(usize, usize) -> [u8; 3]) -> Frame {
        let points = (0..w * h).flat_map(|i| {
            let [r, g, b] = color(i % w, i / w);
            [b, g, r, 0]
        });
        Frame {
            w,
            h,
            bgra: points.collect(),
        }
    }

    #[test]
    fn every_point_comes_back_exactly() {
        let code = picture(150, 70, |x, y| match (x * 7 + y * 3) % 11 {
            0 => [255, 255, 254],
            1 => [200, 30, 31],
            _ => [30, 30, 30],
        });
        let photo = picture(150, 70, |x, y| {
            [(x * y) as u8, (x + y * 5) as u8, (x * 3) as u8]
        });
        for frame in [code, photo] {
            let grid = Grid::new(150, 70).unwrap();
            assert_eq!(grid.count(), 6);
            let sealed = seal(&frame, &[0, 2, 5], 9);
            let open = open(&sealed).unwrap();
            assert_eq!(open[..4], [0, 0, 0, 9]);
            let mut at = HEAD;
            for i in [0usize, 2, 5] {
                assert_eq!(open[at..at + 2], (i as u16).to_be_bytes());
                at += 2;
                let (x, y, w, h) = grid.tile(i);
                for row in y..y + h {
                    for col in x..x + w {
                        let p = &frame.bgra[(row * 150 + col) * 4..][..4];
                        assert_eq!(open[at..at + 4], [p[2], p[1], p[0], 255]);
                        at += 4;
                    }
                }
            }
            assert_eq!(at, open.len());
        }
    }
    #[test]
    fn a_patch_that_is_not_whole_is_nothing() {
        let frame = picture(100, 100, |x, y| [x as u8, y as u8, 0]);
        let sealed = seal(&frame, &[0, 3], 1);
        for n in 0..sealed.len() {
            assert!(open(&sealed[..n]).is_none(), "cut at {n}");
        }
        let whole = miniz_oxide::inflate::decompress_to_vec(&sealed).unwrap();
        let change = |f: &dyn Fn(&mut Vec<u8>)| {
            let mut other = whole.clone();
            f(&mut other);
            open(&compress_to_vec(&other, 1))
        };
        assert!(change(&|_| {}).is_some());
        assert!(change(&|b| b.push(0)).is_none(), "more than it says");
        assert!(change(&|b| b[4..6].fill(0)).is_none(), "no width");
        assert!(change(&|b| b[4..6].fill(255)).is_none(), "too wide");
        assert!(change(&|b| b[8..10].fill(255)).is_none(), "too many");
        assert!(change(&|b| b[11] = 200).is_none(), "no such tile");
        // Small on the way, endless when opened.
        assert!(open(&compress_to_vec(&vec![0; 50_000_000], 9)).is_none());
    }
}
