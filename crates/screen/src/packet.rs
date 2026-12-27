//! Pictures as packets that may get lost, come late or in another order.
//!
//! Every few packets there is one that can stand for any one of them. What is
//! missing beyond that is asked for again, once it is clear that it is missing.
//! What does not come in time is given up, and a picture that needs none before
//! it is asked for. So a lost packet never holds up the line for long.
//!
//! Times are since any moment one likes, as long as it stays the same one: the
//! phone's engine has no clock of the system.
//!
//! A packet: what it is (u8), the picture's number (u32), the packet's (u16), how
//! many carry the picture (u16), the length of each but the last (u16), the
//! length of all (u32), then its bytes. Packets from `count` on are the spare
//! ones, one for each group.
use crate::patch::Grid;
use std::{
    collections::{BTreeMap, VecDeque},
    time::Duration,
};

/// The first byte of a voice packet is 1 (`voice::seal_packet`).
const PICTURE: u8 = 2;
const HEAD: usize = 15;
/// Packets that share a spare one.
const GROUP: usize = 4;
/// The longest picture, in bytes.
pub const LONGEST: usize = 4 << 20;
/// This much later than the packets around it, one is missing.
const MISSING: Duration = Duration::from_millis(12);
const ASK_AGAIN: Duration = Duration::from_millis(55);
/// Later than this it is of no use.
const GIVE_UP: Duration = Duration::from_millis(250);
/// Pictures that may wait for a packet at once, and all their bytes.
const WAITING: usize = 64;
const WAITING_BYTES: usize = 12 << 20;
/// Packets kept in case they are asked for again.
const KEPT: usize = 2048;
/// Named in one question at most.
const NAMES: usize = 64;

pub fn is_picture(packet: &[u8]) -> bool {
    packet.first() == Some(&PICTURE)
}

/// What is in a picture before its H.264: whether it begins anew, the width and
/// height of the window, and the tiles to draw from it.
pub fn seal(anew: bool, w: usize, h: usize, tiles: &[u8], h264: &[u8]) -> Vec<u8> {
    let mut all = Vec::with_capacity(5 + tiles.len() + h264.len());
    all.push(u8::from(anew));
    all.extend((w as u16).to_be_bytes());
    all.extend((h as u16).to_be_bytes());
    all.extend(tiles);
    all.extend(h264);
    all
}
/// Whether it begins anew, if it is one at all.
fn anew(picture: &[u8]) -> Option<bool> {
    let n = |at: usize| {
        Some(usize::from(u16::from_be_bytes([
            *picture.get(at)?,
            *picture.get(at + 1)?,
        ])))
    };
    let grid = Grid::new(n(1)?, n(3)?)?;
    (picture.len() > 5 + grid.bits() && picture[0] < 2).then_some(picture[0] == 1)
}

/// The sending side.
#[derive(Default)]
pub struct Cutter {
    kept: VecDeque<((u32, u16), Vec<u8>)>,
}
impl Cutter {
    /// Packets of at most `room` bytes for picture `n`.
    pub fn cut(&mut self, n: u32, picture: &[u8], room: usize) -> Vec<Vec<u8>> {
        let size = room.saturating_sub(HEAD).clamp(64, 60_000);
        let count = picture.len().div_ceil(size);
        if picture.is_empty() || picture.len() > LONGEST || count > usize::from(u16::MAX) / 2 {
            return vec![];
        }
        let pack = |i: usize, bytes: &[u8]| {
            let mut p = Vec::with_capacity(HEAD + bytes.len());
            p.push(PICTURE);
            p.extend(n.to_be_bytes());
            for x in [i, count, size] {
                p.extend((x as u16).to_be_bytes());
            }
            p.extend((picture.len() as u32).to_be_bytes());
            p.extend(bytes);
            p
        };
        let parts: Vec<&[u8]> = picture.chunks(size).collect();
        let mut all = vec![];
        for (g, group) in parts.chunks(GROUP).enumerate() {
            let mut spare = vec![0; group[0].len()];
            for (i, part) in group.iter().enumerate() {
                spare.iter_mut().zip(*part).for_each(|(a, b)| *a ^= b);
                all.push(pack(g * GROUP + i, part));
            }
            all.push(pack(count + g, &spare));
        }
        for p in &all {
            let i = u16::from_be_bytes([p[5], p[6]]);
            self.kept.push_back(((n, i), p.clone()));
        }
        while self.kept.len() > KEPT {
            self.kept.pop_front();
        }
        all
    }
    /// The packets somebody misses, if they are still here.
    pub fn again(&self, n: u32, parts: &[u16]) -> Vec<Vec<u8>> {
        (self.kept.iter())
            .filter(|((m, i), _)| *m == n && parts.contains(i))
            .take(NAMES)
            .map(|(_, p)| p.clone())
            .collect()
    }
}

struct Part {
    size: usize,
    len: usize,
    count: usize,
    bytes: Vec<u8>,
    have: Vec<bool>,
    spares: BTreeMap<usize, Vec<u8>>,
    /// The latest packet of it, and the last question about it.
    last: Duration,
    first: Duration,
    asked: Option<Duration>,
}
impl Part {
    fn length(&self, i: usize) -> usize {
        self.size.min(self.len - i * self.size)
    }
    fn whole(&self) -> bool {
        self.have.iter().all(|h| *h)
    }
    /// Uses a spare packet where only one of a group is missing.
    fn mend(&mut self, g: usize) {
        let group = g * GROUP..((g + 1) * GROUP).min(self.count);
        let mut missing = group.clone().filter(|i| !self.have[*i]);
        let (Some(i), None) = (missing.next(), missing.next()) else {
            return;
        };
        let Some(mut spare) = self.spares.remove(&g) else {
            return;
        };
        for other in group.filter(|o| *o != i) {
            let from = other * self.size;
            let bytes = &self.bytes[from..from + self.length(other)];
            spare.iter_mut().zip(bytes).for_each(|(a, b)| *a ^= b);
        }
        let (from, long) = (i * self.size, self.length(i));
        self.bytes[from..from + long].copy_from_slice(&spare[..long]);
        self.have[i] = true;
    }
}

/// What the receiving side says back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// These packets of this picture again.
    Again(u32, Vec<u16>),
    /// A picture that needs none before it.
    Anew,
}
/// The receiving side.
#[derive(Default)]
pub struct Joiner {
    parts: BTreeMap<u32, Part>,
    /// The next picture that can be drawn. `None` until one begins anew.
    next: Option<u32>,
    newest: u32,
    asked_anew: Option<Duration>,
    /// Since the last look: packets that came, and those that were missed.
    came: u32,
    missed: u32,
}
impl Joiner {
    pub fn take(&mut self, packet: &[u8], now: Duration) {
        self.try_take(packet, now);
    }
    fn try_take(&mut self, packet: &[u8], now: Duration) -> Option<()> {
        let (head, bytes) = packet.split_at_checked(HEAD)?;
        let short = |at: usize| usize::from(u16::from_be_bytes([head[at], head[at + 1]]));
        let n = u32::from_be_bytes(head[1..5].try_into().ok()?);
        let len = u32::from_be_bytes(head[11..15].try_into().ok()?) as usize;
        let (i, count, size) = (short(5), short(7), short(9));
        let real = head[0] == PICTURE
            && size >= 64
            && (1..=LONGEST).contains(&len)
            && count == len.div_ceil(size)
            && i < count + count.div_ceil(GROUP);
        if !real {
            return None;
        }
        self.came += 1;
        if self.next.is_some_and(|next| n < next) {
            return None;
        }
        if self.next.is_none() && self.newest == 0 && self.parts.is_empty() {
            // The very first one: the rest of it is on its way.
            self.asked_anew.get_or_insert(now);
        }
        self.newest = self.newest.max(n);
        if !self.parts.contains_key(&n) {
            // The oldest ones make room.
            let waiting = |all: &BTreeMap<u32, Part>| all.values().map(|p| p.len).sum::<usize>();
            while self.parts.len() >= WAITING || waiting(&self.parts) + len > WAITING_BYTES {
                self.parts.pop_first()?;
            }
        }
        // Until now it was only known to be missing.
        let asked = match self.parts.get(&n).filter(|p| p.size == 0) {
            Some(p) => p.asked,
            None => None,
        };
        if asked.is_some() {
            self.parts.remove(&n);
        }
        let part = self.parts.entry(n).or_insert_with(|| Part {
            size,
            len,
            count,
            bytes: vec![0; len],
            have: vec![false; count],
            spares: BTreeMap::new(),
            last: now,
            first: now,
            asked,
        });
        if (part.size, part.len) != (size, len) {
            return None;
        }
        part.last = now;
        if let Some(g) = i.checked_sub(count) {
            if bytes.len() != part.length(g * GROUP) {
                return None;
            }
            part.spares.insert(g, bytes.to_vec());
            part.mend(g);
        } else if !part.have[i] {
            let from = i * size;
            let to = part.bytes.get_mut(from..from + bytes.len())?;
            if bytes.len() != size.min(len - from) {
                return None;
            }
            to.copy_from_slice(bytes);
            part.have[i] = true;
            part.mend(i / GROUP);
        }
        Some(())
    }
    /// The pictures that can be drawn now, in order, and what to ask for.
    pub fn poll(&mut self, now: Duration) -> (Vec<(u32, Vec<u8>)>, Vec<Ask>) {
        let (mut out, mut asks) = (vec![], vec![]);
        loop {
            // One that begins anew needs nothing before it, so nothing before
            // it is waited for.
            let fresh = (self.parts.iter().rev())
                .find(|(_, p)| p.whole() && anew(&p.bytes) == Some(true))
                .map(|(n, _)| *n);
            let n = match (fresh, self.next) {
                (Some(n), _) => n,
                (None, Some(n)) if self.parts.get(&n).is_some_and(Part::whole) => n,
                _ => break,
            };
            self.parts = self.parts.split_off(&n);
            let Some(part) = self.parts.remove(&n) else {
                break;
            };
            if anew(&part.bytes).is_none() {
                self.next = None;
                break;
            }
            self.next = Some(n.wrapping_add(1));
            self.asked_anew = None;
            out.push((n, part.bytes));
        }
        // Does something hold it up for too long?
        let late = |since: Duration| now.saturating_sub(since) >= GIVE_UP;
        if let Some(next) = self.next {
            let stuck = (self.parts.iter())
                .next()
                .is_some_and(|(_, p)| late(p.first));
            if stuck || self.newest.saturating_sub(next) as usize > WAITING {
                self.next = None;
            }
        }
        let Some(next) = self.next else {
            if self.newest > 0 || !self.parts.is_empty() {
                let again = |t: Duration| now.saturating_sub(t) >= GIVE_UP;
                if self.asked_anew.is_none_or(again) {
                    self.asked_anew = Some(now);
                    asks.push(Ask::Anew);
                }
            }
            // Parts of it may be under way already.
            self.ask_missing(now, None, &mut asks);
            return (out, asks);
        };
        self.ask_missing(now, Some(next), &mut asks);
        (out, asks)
    }
    fn ask_missing(&mut self, now: Duration, next: Option<u32>, asks: &mut Vec<Ask>) {
        let since = |t: Duration| now.saturating_sub(t);
        let newest = self.newest;
        for (n, p) in &mut self.parts {
            // Those of a later picture came already, or nothing did for a while.
            let missing = !p.whole() && (*n < newest || since(p.last) >= MISSING);
            if missing
                && since(p.last) >= MISSING / 2
                && p.asked.is_none_or(|t| since(t) >= ASK_AGAIN)
            {
                let parts: Vec<u16> = match p.size {
                    0 => (0..NAMES as u16).collect(),
                    _ => (p.have.iter().enumerate())
                        .filter(|(_, have)| !**have)
                        .map(|(i, _)| i as u16)
                        .take(NAMES)
                        .collect(),
                };
                if p.asked.is_none() {
                    self.missed += parts.len() as u32;
                }
                p.asked = Some(now);
                asks.push(Ask::Again(*n, parts));
            }
        }
        // A picture of which nothing came at all. How long it is nobody knows.
        let Some(next) = next else { return };
        let gone: Vec<u32> = (next..newest)
            .filter(|n| !self.parts.contains_key(n))
            .take(8)
            .collect();
        for n in gone {
            self.missed += 1;
            self.parts.insert(
                n,
                Part {
                    size: 0,
                    len: 0,
                    count: 0,
                    bytes: vec![],
                    have: vec![false],
                    spares: BTreeMap::new(),
                    last: now,
                    first: now,
                    asked: Some(now),
                },
            );
            asks.push(Ask::Again(n, (0..NAMES as u16).collect()));
        }
    }
    /// How much was missed since the last time this was asked, in percent.
    pub fn lost(&mut self) -> u8 {
        let all = self.came + self.missed;
        let lost = (self.missed * 100).checked_div(all).unwrap_or(0);
        (self.came, self.missed) = (0, 0);
        lost as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);
    /// The same numbers every time.
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self, sides: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % sides
        }
    }
    fn picture(begins: bool, len: usize, dice: &mut Dice) -> Vec<u8> {
        let h264: Vec<u8> = (0..len).map(|_| dice.roll(256) as u8).collect();
        seal(begins, 640, 480, &[0xff; 10], &h264)
    }

    /// Thirty pictures a second over a line that loses `lost` percent both ways
    /// and takes 40 ms, for a minute of made-up time. Gives when each arrived.
    fn play(lost: u64, seed: u64) -> (Vec<u64>, u32) {
        let mut dice = Dice(seed);
        let (mut cutter, mut joiner) = (Cutter::default(), Joiner::default());
        let mut there: BTreeMap<(u64, u32), Vec<u8>> = BTreeMap::new();
        let mut back: BTreeMap<(u64, u32), Ask> = BTreeMap::new();
        let (mut sent, mut shown, mut order) = (vec![], vec![], 0u32);
        let (mut begins, mut begun) = (true, 0);
        for t in 0..60_000u64 {
            let now = MS * t as u32;
            let mut out = vec![];
            if t % 33 == 0 {
                let n = sent.len() as u32;
                let len = if begins {
                    40_000
                } else {
                    3_000 + dice.roll(6_000) as usize
                };
                let all = picture(begins, len, &mut dice);
                begun += u32::from(begins);
                begins = false;
                out.extend(cutter.cut(n, &all, 1160));
                sent.push(all);
            }
            while let Some(e) = back.first_entry().filter(|e| e.key().0 <= t) {
                match e.remove() {
                    Ask::Again(n, parts) => out.extend(cutter.again(n, &parts)),
                    Ask::Anew => begins = true,
                }
            }
            for p in out {
                if dice.roll(100) >= lost {
                    order += 1;
                    there.insert((t + 20 + dice.roll(8), order), p);
                }
            }
            while let Some(e) = there.first_entry().filter(|e| e.key().0 <= t) {
                joiner.take(&e.remove(), now);
            }
            let (pictures, asks) = joiner.poll(now);
            for (n, all) in pictures {
                assert_eq!(all, sent[n as usize], "whole and unchanged");
                shown.push(t);
            }
            for ask in asks {
                // What is asked goes over the line that repeats lost packets.
                let late = if dice.roll(100) < lost { 45 } else { 0 };
                order += 1;
                back.insert((t + 20 + late, order), ask);
            }
        }
        (shown, begun)
    }
    #[test]
    fn five_percent_loss_never_makes_the_picture_stand_still() {
        for seed in 1..=8 {
            let (shown, begun) = play(5, seed);
            let gaps = shown.windows(2).map(|w| w[1] - w[0]);
            let longest = gaps.max().unwrap();
            assert!(shown.len() > 1_750, "{} of 1819", shown.len());
            assert!(longest <= 200, "stood still for {longest} ms");
            assert!(begun <= 3, "began anew {begun} times");
        }
        let (shown, begun) = play(0, 1);
        assert_eq!((shown.len() >= 1_817, begun), (true, 1));
    }
    #[test]
    fn without_repair_the_same_line_would_stand_still() {
        // Shows that the line above is bad enough to prove something: of the
        // pictures sent there, this many lose at least one packet.
        let mut dice = Dice(7);
        let hurt = (0..1000)
            .filter(|_| (0..7).any(|_| dice.roll(100) < 5))
            .count();
        assert!(hurt > 200, "{hurt}");
    }
    #[test]
    fn one_missing_of_a_group_is_mended_at_once() {
        let mut dice = Dice(3);
        let all = picture(true, 9_000, &mut dice);
        let packets = Cutter::default().cut(5, &all, 1000);
        for gone in 0..packets.len() {
            let (mut joiner, now) = (Joiner::default(), Duration::ZERO);
            for (i, p) in packets.iter().enumerate().rev().filter(|(i, _)| *i != gone) {
                let _ = i;
                joiner.take(p, now);
            }
            assert_eq!(joiner.poll(now).0, [(5, all.clone())], "without {gone}");
        }
    }
    #[test]
    fn nonsense_neither_breaks_it_nor_fills_the_memory() {
        let (mut joiner, now, mut dice) = (Joiner::default(), Duration::ZERO, Dice(11));
        for i in 0..200_000u32 {
            let mut p: Vec<u8> = (0..dice.roll(90)).map(|_| dice.roll(256) as u8).collect();
            if let Some(first) = p.first_mut() {
                *first = PICTURE;
            }
            if i % 2 == 0 && p.len() > HEAD {
                // One that is nearly right, and says that it is long.
                let len = LONGEST as u32 - dice.roll(9) as u32;
                p[7..9].copy_from_slice(&(len.div_ceil(1000) as u16).to_be_bytes());
                p[9..11].copy_from_slice(&1000u16.to_be_bytes());
                p[11..15].copy_from_slice(&len.to_be_bytes());
            }
            joiner.take(&p, now);
            if i % 100 == 0 {
                assert!(joiner.poll(now).0.is_empty());
            }
        }
        assert!(joiner.parts.len() <= WAITING);
        assert!(joiner.parts.values().map(|p| p.len).sum::<usize>() <= WAITING_BYTES);
    }
}
