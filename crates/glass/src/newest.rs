//! Which picture is decoded: always the newest that can be. There is no buffer
//! that evens out the line, because that is what makes others slow.
use crate::{
    Us,
    fec::Gather,
    wire::{LONGEST, Part, near},
};
use std::collections::{BTreeMap, VecDeque};

/// Pictures that are remembered at once.
const WAITING: u32 = 48;
/// Whole ones and parts of others, in bytes.
const WAITING_BYTES: usize = 6 * LONGEST;
/// A number further ahead than this is nonsense.
const AHEAD: u32 = 1 << 16;
/// Packets overtake each other. At least and at most this long one is waited for.
const PATIENT: Us = 500;
const LONGEST_PATIENCE: Us = 30_000;

/// A picture that can be decoded now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whole {
    pub picture: u32,
    pub builds_on: u32,
    /// By the host's clock.
    pub captured: Us,
    pub sent: Us,
    /// By the viewer's clock.
    pub whole: Us,
    pub hand: u32,
    pub bytes: Vec<u8>,
}
#[derive(Debug)]
struct Open {
    gather: Gather,
    whole: Option<Whole>,
    builds_on: u32,
    /// When its first and its latest packet came.
    first: Us,
    latest: Us,
    /// The last packet of it came, so nothing more is on the way.
    end: bool,
    /// Handed over to be decoded.
    taken: bool,
    failed: bool,
    bytes: usize,
}
#[derive(Debug, Default)]
pub struct Newest {
    open: BTreeMap<u32, Open>,
    /// The newest there was a packet of.
    seen: u32,
    decoded: u32,
    /// Decoded lately, so another may build on them.
    known: VecDeque<u32>,
    /// How late a packet still came after one that was sent later.
    late: Us,
    /// Packets that should have come and that came, of pictures that are over.
    due: u32,
    came: u32,
    /// Packets missing of each of the last pictures.
    missing: VecDeque<u32>,
    host: Us,
}
impl Newest {
    /// Takes a packet in. The host's clock as it sent it.
    pub fn add(&mut self, now: Us, p: &Part) -> Option<Us> {
        let first = self.seen == 0;
        if !first && (p.picture > self.seen + AHEAD || p.picture + WAITING <= self.seen) {
            return None;
        }
        self.host = if first {
            p.sent.into()
        } else {
            near(self.host, p.sent).max(self.host)
        };
        let (captured, sent) = (near(self.host, p.captured), near(self.host, p.sent));
        if p.picture > self.seen {
            // Whole pictures nobody saw a packet of. How many packets, nobody
            // knows, so each counts as one.
            let gap = if first { 0 } else { p.picture - self.seen - 1 };
            self.due = self.due.wrapping_add(gap);
            self.seen = p.picture;
        } else if let Some(next) = self.open.range(p.picture + 1..).next() {
            let late = now.saturating_sub(next.1.first).min(LONGEST_PATIENCE);
            self.late = self.late.max(late);
        }
        let open = self.open.entry(p.picture).or_insert_with(|| Open {
            gather: Gather::new(p),
            whole: None,
            builds_on: p.builds_on,
            first: now,
            latest: now,
            end: false,
            taken: false,
            failed: false,
            bytes: 0,
        });
        open.latest = now;
        open.end |= p.index + 1 == p.count + p.spares;
        let whole = open.gather.add(p);
        let over = open.whole.is_some() || p.picture <= self.decoded;
        open.bytes += if over { 0 } else { p.bytes.len() };
        if let Some(bytes) = whole.filter(|_| p.picture > self.decoded) {
            open.bytes = bytes.len();
            open.whole = Some(Whole {
                picture: p.picture,
                builds_on: p.builds_on,
                captured,
                sent,
                whole: now,
                hand: p.hand,
                bytes,
            });
        }
        self.tidy();
        Some(sent)
    }
    fn tidy(&mut self) {
        while let Some((n, open)) = self.open.first_key_value() {
            let bytes = || self.open.values().map(|o| o.bytes).sum::<usize>();
            // Late packets of a picture still count for a moment.
            let over = *n + 8 <= self.seen && *n <= self.decoded;
            if !over && *n + WAITING > self.seen && bytes() <= WAITING_BYTES {
                break;
            }
            let (due, came) = open.gather.counted();
            self.due = self.due.wrapping_add(due as u32);
            self.came = self.came.wrapping_add(came as u32);
            self.missing.push_back((due - came) as u32);
            if self.missing.len() > 256 {
                self.missing.pop_front();
            }
            self.open.pop_first();
        }
    }
    fn can(&self, n: u32) -> bool {
        let on = |o: &Open| o.builds_on == 0 || self.known.contains(&o.builds_on);
        self.open
            .get(&n)
            .is_some_and(|o| o.whole.is_some() && !o.failed && on(o))
    }
    /// The next to decode, on the shortest way to the newest that is possible.
    /// It has to be followed by [`Newest::decoded`] or [`Newest::failed`].
    pub fn take(&mut self) -> Option<Whole> {
        let whole = |n: &u32| {
            (*n > self.decoded)
                .then(|| self.open.get(n))?
                .filter(|o| o.whole.is_some() && !o.failed)
        };
        for (end, _) in self.open.range(self.decoded + 1..).rev() {
            let mut n = *end;
            while let Some(open) = whole(&n) {
                if self.can(n) {
                    let open = self.open.get_mut(&n)?;
                    open.taken = true;
                    return open.whole.take();
                }
                n = open.builds_on;
            }
        }
        None
    }
    pub fn decoded(&mut self, n: u32) {
        self.decoded = self.decoded.max(n);
        self.known.push_back(n);
        if self.known.len() > 256 {
            self.known.pop_front();
        }
        // What is older is never shown, so its bytes can go.
        for open in self.open.range_mut(..=n).map(|(_, o)| o) {
            (open.whole, open.bytes) = (None, 0);
        }
    }
    pub fn failed(&mut self, n: u32) {
        if let Some(open) = self.open.get_mut(&n) {
            open.failed = true;
        }
    }
    pub fn newest_seen(&self) -> u32 {
        self.seen
    }
    pub fn newest_decoded(&self) -> u32 {
        self.decoded
    }
    /// Packets missing of a picture, in the worst of a hundred.
    pub fn worst(&self) -> u32 {
        let mut all: Vec<_> = self.missing.iter().copied().collect();
        all.sort_unstable();
        all.get(all.len() * 99 / 100).copied().unwrap_or(0)
    }
    pub fn counted(&self) -> (u32, u32) {
        (self.due, self.came)
    }
    fn patience(&self) -> Us {
        // Half as much again as was needed so far.
        (self.late + self.late / 2).clamp(PATIENT, LONGEST_PATIENCE)
    }
    /// When picture `n` is given up, if nothing more of it comes.
    fn given_up(&self, n: u32) -> Option<Us> {
        let open = self.open.get(&n);
        if open.is_some_and(|o| o.failed) {
            return Some(0);
        }
        if open.is_some_and(|o| o.whole.is_some() || o.taken) {
            return None;
        }
        // The next picture is on its way, or this one's last packet is here.
        let next = self.open.range(n + 1..).next().map(|(_, o)| o.first);
        let end = open.filter(|o| o.end).map(|o| o.latest);
        let since = match (next, end) {
            (Some(a), Some(b)) => a.min(b),
            (a, b) => a.or(b)?,
        };
        // As long as packets of it come, it isn't over.
        let since = since.max(open.map_or(0, |o| if o.end { 0 } else { o.latest }));
        Some(since + self.patience())
    }
    /// The newest picture that can never be decoded, or 0, and when to look
    /// again because then there may be one.
    pub fn broken(&self, now: Us) -> (u32, Option<Us>) {
        let (mut broken, mut look) = (0, None);
        // Pictures that can still be decoded, or may become so.
        let mut fine: Vec<u32> = vec![];
        for n in self.decoded.max(self.seen.saturating_sub(WAITING)) + 1..=self.seen {
            let on = self.open.get(&n).map(|o| o.builds_on);
            let lost = self.given_up(n);
            if lost.is_some_and(|t| t <= now) {
                broken = n;
                continue;
            }
            look = match (look, lost) {
                (Some(a), Some(b)) => Some(std::cmp::min::<Us>(a, b)),
                (a, b) => a.or(b),
            };
            match on {
                Some(b) if b != 0 && !fine.contains(&b) && !self.known.contains(&b) => broken = n,
                _ => fine.push(n),
            }
        }
        // Something newer still works, so nobody misses it.
        if fine.last().is_some_and(|f| *f > broken) {
            broken = 0;
        }
        (broken, look)
    }
    /// About once a second: a line that was restless may be calm again.
    pub fn calm(&mut self) {
        self.late -= self.late / 8;
    }
    pub fn host_clock(&self) -> Us {
        self.host
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fec::{Head, cut},
        wire::Datagram,
    };

    fn send(picture: u32, builds_on: u32, len: usize, spares: usize) -> Vec<Vec<u8>> {
        let head = Head {
            picture,
            builds_on,
            ..Default::default()
        };
        cut(head, &vec![picture as u8; len], 1200, spares)
    }
    fn take(n: &mut Newest, now: Us, packets: &[Vec<u8>]) {
        for p in packets {
            let Some(Datagram::Part(p)) = Datagram::read(p) else {
                panic!()
            };
            n.add(now, &p);
        }
    }
    fn next(n: &mut Newest) -> Option<u32> {
        let w = n.take()?;
        assert!(w.bytes.iter().all(|b| *b == w.picture as u8));
        n.decoded(w.picture);
        Some(w.picture)
    }
    #[test]
    fn a_picture_that_builds_on_an_older_one_overtakes_the_ones_between() {
        let mut n = Newest::default();
        take(&mut n, 0, &send(1, 0, 5000, 1));
        assert_eq!(next(&mut n), Some(1));
        // 2 lost two packets and has one spare.
        take(&mut n, 8_000, &send(2, 1, 5000, 1)[2..]);
        assert_eq!(n.broken(8_100), (0, Some(8_500)));
        take(&mut n, 16_000, &send(3, 2, 5000, 1));
        assert_eq!((next(&mut n), n.broken(16_600).0), (None, 3));
        take(&mut n, 24_000, &send(4, 1, 5000, 1));
        assert_eq!(n.broken(24_000).0, 0);
        take(&mut n, 32_000, &send(5, 4, 5000, 1));
        assert_eq!((next(&mut n), next(&mut n)), (Some(4), Some(5)));
        assert_eq!((next(&mut n), n.broken(90_000).0), (None, 0));
        // Too late for this one.
        take(&mut n, 33_000, &send(2, 1, 5000, 1)[..2]);
        assert_eq!(next(&mut n), None);
    }
    #[test]
    fn a_full_picture_makes_everything_before_it_needless() {
        let mut n = Newest::default();
        for i in 1..=4 {
            take(&mut n, 0, &send(i, i - 1, 3000, 1));
        }
        take(&mut n, 0, &send(5, 0, 3000, 1));
        assert_eq!((next(&mut n), next(&mut n)), (Some(5), None));
    }
    #[test]
    fn packets_that_overtake_each_other_break_nothing() {
        let mut n = Newest::default();
        take(&mut n, 0, &send(1, 0, 5000, 1));
        next(&mut n);
        let (two, three) = (send(2, 1, 5000, 1), send(3, 2, 5000, 1));
        take(&mut n, 8_000, &two[..2]);
        take(&mut n, 8_100, &three);
        assert_eq!(n.broken(8_200).0, 0, "it may still come");
        take(&mut n, 8_300, &two[2..]);
        assert_eq!((next(&mut n), next(&mut n)), (Some(2), Some(3)));
        // Whoever was 3 ms late once is given more time from then on.
        let (four, five) = (send(4, 3, 5000, 1), send(5, 4, 5000, 1));
        take(&mut n, 20_000, &five);
        take(&mut n, 23_000, &four[..1]);
        assert_eq!(n.broken(26_000).0, 0);
        assert_eq!(n.broken(30_000).0, 5);
    }
    #[test]
    fn what_the_decoder_refuses_is_broken_too() {
        let mut n = Newest::default();
        take(&mut n, 0, &send(1, 0, 500, 1));
        assert_eq!(n.take().unwrap().picture, 1);
        n.failed(1);
        assert_eq!((n.broken(0).0, n.take()), (1, None));
    }
    #[test]
    fn it_never_keeps_much_and_counts_what_got_lost() {
        let mut n = Newest::default();
        for i in 1..=2_000u32 {
            let packets = send(i, i - 1, 40_000, 2);
            take(&mut n, u64::from(i) * 8_333, &packets[4..]);
            assert!(n.open.len() <= WAITING as usize);
        }
        let (due, came) = n.counted();
        assert!((due - came).abs_diff(4 * (due / 37)) <= 4, "{due} {came}");
        // Huge ones.
        for i in 2_001..=2_040u32 {
            take(&mut n, 0, &send(i, i - 1, LONGEST, 1)[2..]);
            let kept: usize = n.open.values().map(|o| o.bytes).sum();
            assert!(kept <= WAITING_BYTES, "{kept}");
        }
        // A number from nowhere changes nothing.
        take(&mut n, 0, &send(u32::MAX, 5, 100, 1));
        assert_eq!(n.seen, 2_040);
    }
}
