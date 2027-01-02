//! Between the callbacks of the system and the thread of a call.
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};

/// Samples from one thread to another without a lock: a sound callback that
/// waits is heard. One thread puts, one takes.
pub struct Ring {
    all: Box<[AtomicU32]>,
    /// Counted without end; the place is the rest after dividing.
    put: AtomicUsize,
    taken: AtomicUsize,
    /// The most samples the speakers took at once.
    bite: AtomicUsize,
    /// How often there was nothing left to take in the middle of the sound.
    torn: AtomicU32,
}
impl Ring {
    pub fn new(size: usize) -> Self {
        Self {
            all: (0..size.max(1)).map(|_| AtomicU32::new(0)).collect(),
            put: AtomicUsize::new(0),
            taken: AtomicUsize::new(0),
            bite: AtomicUsize::new(0),
            torn: AtomicU32::new(0),
        }
    }
    pub fn len(&self) -> usize {
        (self.put.load(Acquire)).wrapping_sub(self.taken.load(Acquire))
    }
    /// What does not fit is left out: the taker stood still for a second.
    pub fn put(&self, samples: impl Iterator<Item = f32>) {
        let mut at = self.put.load(Relaxed);
        let mut free = self.all.len() - self.len();
        for s in samples {
            if free == 0 {
                break;
            }
            self.all[at % self.all.len()].store(s.to_bits(), Relaxed);
            at = at.wrapping_add(1);
            free -= 1;
        }
        self.put.store(at, Release);
    }
    pub fn next(&self) -> Option<f32> {
        if self.len() == 0 {
            return None;
        }
        let at = self.taken.load(Relaxed);
        let s = f32::from_bits(self.all[at % self.all.len()].load(Relaxed));
        self.taken.store(at.wrapping_add(1), Release);
        Some(s)
    }
    /// The speakers are about to take this many.
    pub fn wants(&self, n: usize) {
        self.bite.fetch_max(n, Relaxed);
        // Before the first sound there is none to tear.
        if self.len() < n && self.put.load(Relaxed) > 0 {
            self.torn.fetch_add(1, Relaxed);
        }
    }
    pub fn torn(&self) -> u32 {
        self.torn.load(Relaxed)
    }
    /// Whether the speakers need more soon: one bite and `ahead` samples.
    pub fn short(&self, ahead: usize) -> bool {
        self.len() < (self.bite.load(Relaxed) + ahead).min(self.all.len() / 2)
    }
}

/// From one number of samples a second to another, by drawing a line between
/// neighbours. A voice has little above what that keeps, and most devices have
/// 48 kHz anyway. Coming down, neighbours are averaged first, so that nothing
/// high folds back as noise.
pub struct Rate {
    pub from: u32,
    pub to: u32,
    /// Where between `last` and the next sample the next result lies, counted
    /// in parts of `to`.
    at: u64,
    last: f32,
    low: f32,
}
impl Rate {
    pub fn new(from: u32, to: u32) -> Self {
        Self {
            from: from.max(1),
            to: to.max(1),
            at: 0,
            last: 0.,
            low: 0.,
        }
    }
    pub fn turn(&mut self, samples: impl Iterator<Item = f32>, out: &mut Vec<f32>) {
        if self.from == self.to {
            return out.extend(samples);
        }
        let (from, to) = (u64::from(self.from), u64::from(self.to));
        let keep = (to as f32 / from as f32).min(1.);
        for s in samples {
            self.low += (s - self.low) * keep;
            while self.at < to {
                let part = self.at as f32 / to as f32;
                out.push(self.last + (self.low - self.last) * part);
                self.at += from;
            }
            self.at -= to;
            self.last = self.low;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_cross_in_order_and_too_many_are_left_out() {
        let ring = Ring::new(1000);
        assert!(ring.short(1));
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut n = 0;
                while n < 50_000 {
                    let free = 1000 - ring.len();
                    let some = free.min(50_000 - n);
                    ring.put((n..n + some).map(|x| x as f32));
                    n += some;
                    std::thread::yield_now();
                }
            });
            let mut n = 0;
            while n < 50_000 {
                match ring.next() {
                    Some(s) => {
                        assert_eq!(s, n as f32);
                        n += 1;
                    }
                    None => std::thread::yield_now(),
                }
            }
        });
        ring.put((0..5000).map(|x| x as f32));
        assert_eq!(ring.len(), 1000);
        ring.wants(300);
        assert!(!ring.short(100));
    }
    #[test]
    fn a_tone_keeps_its_pitch_whatever_the_device() {
        for (from, to) in [
            (44_100, 48_000),
            (48_000, 44_100),
            (16_000, 48_000),
            (96_000, 48_000),
        ] {
            let mut rate = Rate::new(from, to);
            let mut out = vec![];
            let tone = |i: u32| (std::f32::consts::TAU * 440. * i as f32 / from as f32).sin();
            // In pieces, as devices give it.
            for piece in 0..100 {
                let n = from / 100;
                rate.turn((piece * n..(piece + 1) * n).map(tone), &mut out);
            }
            assert!(out.len().abs_diff(to as usize) <= 2, "{from} to {to}");
            let up = out.windows(2).filter(|w| w[0] < 0. && w[1] >= 0.).count();
            assert!(up.abs_diff(440) <= 1, "{from} to {to}: {up} Hz");
            let top = out.iter().fold(0f32, |a, b| a.max(*b));
            assert!((0.9..1.01).contains(&top), "{from} to {to}: {top}");
        }
    }
}
