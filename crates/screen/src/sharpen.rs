//! What of the window changed, what stands still by now, and so what to send:
//! moving pictures while it changes, exact pixels once it does not.
//!
//! Every picture names all tiles that are not exact at the other end yet, not
//! only those that changed since the last one. So a picture that is lost for
//! good leaves no hole: the next one names its tiles as well, and in the end the
//! exact pixels do.
use crate::{
    Frame,
    patch::{self, Grid, TILES},
};
use std::time::{Duration, Instant};

/// A tile that did not change for this long is sent exactly.
pub const STILL: Duration = Duration::from_millis(150);

#[derive(Default)]
pub struct Sharpener {
    now: Frame,
    /// For each tile that is not exact there: when it last changed.
    moved: Vec<Option<Instant>>,
}
impl Sharpener {
    fn grid(&self) -> Option<Grid> {
        Grid::new(self.now.w, self.now.h)
    }
    /// The window as it is now. Whether anything is different.
    pub fn look(&mut self, frame: Frame, now: Instant) -> bool {
        let Some(grid) = Grid::new(frame.w, frame.h) else {
            return false;
        };
        if frame.bgra.len() != frame.w * frame.h * 4 {
            return false;
        }
        if (self.now.w, self.now.h) != (frame.w, frame.h) {
            self.moved = vec![Some(now); grid.count()];
            self.now = frame;
            return true;
        }
        let mut any = false;
        let across = grid.across();
        // Line by line, which is quick: most lines are the same as before.
        for (y, (new, old)) in (frame.bgra.chunks_exact(frame.w * 4))
            .zip(self.now.bgra.chunks_exact(frame.w * 4))
            .enumerate()
        {
            if new == old {
                continue;
            }
            any = true;
            let row = &mut self.moved[y / patch::TILE * across..][..across];
            let tiles = new.chunks(patch::TILE * 4).zip(old.chunks(patch::TILE * 4));
            for (moved, (new, old)) in row.iter_mut().zip(tiles) {
                if new != old {
                    *moved = Some(now);
                }
            }
        }
        if any {
            self.now = frame;
        }
        any
    }
    /// Nothing is there yet at the other end: all of it goes again.
    pub fn anew(&mut self, now: Instant) {
        self.moved.fill(Some(now));
    }
    pub fn frame(&self) -> &Frame {
        &self.now
    }
    /// The tiles that are not exact there, one bit for each.
    pub fn not_exact(&self) -> Vec<u8> {
        let mut bits = vec![0; self.moved.len().div_ceil(8)];
        for (i, _) in self.moved.iter().enumerate().filter(|(_, m)| m.is_some()) {
            bits[i / 8] |= 1 << (i % 8);
        }
        bits
    }
    pub fn is_exact(&self) -> bool {
        self.moved.iter().all(Option::is_none)
    }
    /// When the next tile will have stood still for long enough.
    pub fn next(&self) -> Option<Instant> {
        self.moved.iter().flatten().min().map(|t| *t + STILL)
    }
    /// Exact pixels of tiles that stand still, those first that do so for
    /// longest. `after` is the number of the last picture that was sent. They
    /// count as exact from now on, so the patch must not get lost.
    pub fn patch(&mut self, now: Instant, after: u32) -> Option<Vec<u8>> {
        self.grid()?;
        let mut still: Vec<(Instant, usize)> = (self.moved.iter().enumerate())
            .filter_map(|(i, m)| Some(((*m)?, i)))
            .filter(|(m, _)| now.saturating_duration_since(*m) >= STILL)
            .collect();
        still.sort_unstable();
        still.truncate(TILES);
        let tiles: Vec<usize> = still.into_iter().map(|(_, i)| i).collect();
        if tiles.is_empty() {
            return None;
        }
        let sealed = patch::seal(&self.now, &tiles, after);
        for i in tiles {
            self.moved[i] = None;
        }
        Some(sealed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: usize, h: usize, shade: u8) -> Frame {
        Frame {
            w,
            h,
            bgra: vec![shade; w * h * 4],
        }
    }
    fn dot(f: &mut Frame, x: usize, y: usize) {
        let at = (y * f.w + x) * 4;
        f.bgra[at] ^= 0xff;
    }
    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn a_tile_is_exact_as_soon_as_it_stood_still_and_no_sooner() {
        let (mut s, start) = (Sharpener::default(), Instant::now());
        let mut f = frame(200, 130, 9);
        assert!(s.look(f.clone(), start));
        assert_eq!(s.not_exact(), [0xff, 0x0f], "twelve tiles");
        assert!(s.patch(start + 149 * MS, 1).is_none());
        assert_eq!(s.next(), Some(start + STILL));
        assert!(s.patch(start + STILL, 1).is_some());
        assert!(s.is_exact() && s.next().is_none());

        // One letter is typed: only its tile goes, and not while it changes.
        let typed = start + 1000 * MS;
        for i in 0..5 {
            dot(&mut f, 70, 3 + i);
            assert!(s.look(f.clone(), typed + 100 * MS * i as u32));
            assert!(s.patch(typed + 100 * MS * i as u32, 2).is_none());
        }
        assert_eq!(s.not_exact(), [0b10, 0]);
        let until = typed + 400 * MS + STILL;
        assert!(s.patch(until - MS, 2).is_none());
        let one = patch::open(&s.patch(until, 2).unwrap()).unwrap();
        assert_eq!(one[8..12], [0, 1, 0, 1], "one tile, number 1");
        assert!(!s.look(f, until), "nothing is different");
    }
    #[test]
    fn what_blinks_does_not_keep_the_rest_from_getting_sharp() {
        let (mut s, start) = (Sharpener::default(), Instant::now());
        let mut f = frame(640, 64, 1);
        s.look(f.clone(), start);
        for i in 1..=10 {
            dot(&mut f, 0, 0);
            s.look(f.clone(), start + 50 * MS * i);
            let _ = s.patch(start + 50 * MS * i, i);
        }
        assert_eq!(s.not_exact(), [1, 0], "all but the one that blinks");
    }
    #[test]
    fn another_size_or_a_new_watcher_begins_anew() {
        let (mut s, start) = (Sharpener::default(), Instant::now());
        s.look(frame(64, 64, 1), start);
        assert!(s.patch(start + STILL, 0).is_some());
        assert!(s.look(frame(65, 64, 1), start));
        assert_eq!(s.not_exact(), [3]);
        while s.patch(start + STILL, 0).is_some() {}
        s.anew(start);
        assert_eq!(s.not_exact(), [3]);
        // A picture that is not whole changes nothing.
        let broken = Frame {
            w: 65,
            h: 64,
            bgra: vec![0; 5],
        };
        assert!(!s.look(broken, start) && !s.look(frame(0, 0, 0), start));
    }
}
