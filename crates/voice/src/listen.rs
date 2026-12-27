//! From packets to frames. Packets come late, out of order or never; the
//! speakers want a frame every 20 ms. So a packet waits a little before it is
//! heard: as long as nearly all of the last ten seconds would have needed, and
//! no longer. What did not come by then is made again from the packets after
//! it, or guessed.
use opus::{Decoder, Error, FRAME, Frame};
use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};

/// Microseconds in a frame.
const STEP: i64 = 20_000;
const SHORTEST: i64 = 2 * STEP;
const LONGEST: i64 = 500_000;
/// Packets that decide how long to wait.
const MEMORY: usize = 500;
/// A number further away than this is a new beginning, not a gap.
const FAR: u32 = 500;
/// The most packets kept, two seconds. Nothing waits that long, so more than
/// this only gather while there are no speakers to hear them.
const KEEP: usize = 100;
/// So many late packets in a row, over at least this long, and the sender's
/// clock is another one now: it stood still and went on with its next number.
/// What a network held back comes late too, but all at once.
const RUN: u32 = 10;
const RUN_TIME: Duration = Duration::from_millis(200);

/// Where a frame came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Nothing was said yet, or the call is over.
    Waiting,
    Heard,
    /// Its packet was lost, and later ones had it in small.
    Repaired,
    /// Lost for good.
    Guessed,
    /// The wait grew: a little sound was put in between.
    Stretched,
}
/// Counted since the start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub heard: u32,
    pub repaired: u32,
    pub guessed: u32,
    pub stretched: u32,
    /// Two frames made into one, because the wait became shorter.
    pub squeezed: u32,
    /// Packets that came after their turn.
    pub late: u32,
    /// The most guessed frames in a row.
    pub gap: u32,
    /// How long a packet waits now, in milliseconds.
    pub wait: u32,
}

pub struct Listener {
    decoder: Decoder,
    waiting: BTreeMap<u32, Box<[u8]>>,
    /// The first packet: when it came and its number.
    first: Option<(Instant, u32)>,
    /// The number to be heard next, once it began.
    next: Option<u32>,
    /// The highest number so far, and which of the 127 below it came.
    top: u32,
    came: u128,
    /// How much later than the first, compared to its number, each one came.
    delays: VecDeque<i64>,
    /// Late packets since the last one in time: when the first came, how many.
    run: Option<(Instant, u32)>,
    soonest: i64,
    wait: i64,
    /// Frames since the wait was last adapted.
    calm: u32,
    gap: u32,
    tally: Tally,
    /// How often it began anew.
    #[cfg(test)]
    anew: u32,
}
impl Listener {
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            decoder: Decoder::new()?,
            waiting: BTreeMap::new(),
            first: None,
            next: None,
            top: 0,
            came: 0,
            delays: VecDeque::new(),
            run: None,
            soonest: 0,
            wait: SHORTEST,
            calm: 0,
            gap: 0,
            tally: Tally::default(),
            #[cfg(test)]
            anew: 0,
        })
    }
    /// Microseconds from the first packet to `now`.
    fn since(&self, now: Instant) -> i64 {
        self.first.map_or(0, |(at, _)| {
            now.saturating_duration_since(at).as_micros() as i64
                - at.saturating_duration_since(now).as_micros() as i64
        })
    }
    /// Forgets the timing: the next packet is the first one again.
    fn begin_anew(&mut self) {
        self.first = None;
        self.next = None;
        self.waiting.clear();
        self.delays.clear();
        self.run = None;
        (self.top, self.came) = (0, 0);
        #[cfg(test)]
        {
            self.anew += 1;
        }
    }
    pub fn take(&mut self, n: u32, packet: &[u8], now: Instant) {
        if packet.is_empty() || packet.len() > 1500 {
            return;
        }
        if self.first.is_some() && n.abs_diff(self.top) > FAR {
            self.begin_anew();
        }
        let from = match self.first {
            Some((_, from)) => from,
            None => {
                self.first = Some((now, n));
                (self.top, self.came) = (n, 0);
                n
            }
        };
        if n > self.top {
            self.came = self.came.checked_shl(n - self.top).unwrap_or(0);
            self.top = n;
        }
        if let Some(bit) = 1u128.checked_shl(self.top - n) {
            if self.came & bit != 0 {
                return;
            }
            self.came |= bit;
        }
        if self.delays.len() == MEMORY {
            self.delays.pop_front();
        }
        let delay = self.since(now) - (i64::from(n) - i64::from(from)) * STEP;
        self.delays.push_back(delay);
        // Often at first, when each one tells a lot.
        if self.delays.len() < 50 || n.is_multiple_of(10) {
            self.settle();
        }
        if self.next.is_some_and(|next| n < next) {
            let (since, count) = self.run.get_or_insert((now, 0));
            *count += 1;
            if *count >= RUN && now.saturating_duration_since(*since) >= RUN_TIME {
                self.begin_anew();
                // As the first packet it cannot be late, so this ends here.
                return self.take(n, packet, now);
            }
            self.tally.late += 1;
            return;
        }
        self.run = None;
        self.waiting.insert(n, packet.into());
        if self.waiting.len() > KEEP {
            self.waiting.pop_first();
        }
    }
    /// How long to wait from now on.
    fn settle(&mut self) {
        let mut all: Vec<i64> = self.delays.iter().copied().collect();
        all.sort_unstable();
        self.soonest = all[0];
        let most = all[(all.len() * 98 / 100).min(all.len() - 1)] - self.soonest;
        // Whatever repairs a lost packet comes at least one frame after it.
        let repair = if self.lost() > 0 { STEP } else { 0 };
        self.wait = (most + STEP + repair).clamp(SHORTEST, LONGEST);
    }
    /// Of the packets of the last two seconds. The newest may still come.
    pub fn lost(&self) -> u8 {
        let Some((_, from)) = self.first else {
            return 0;
        };
        const NEW: u32 = 20;
        let known = (self.top - from.min(self.top) + 1).min(128);
        if known <= NEW {
            return 0;
        }
        let all = known - NEW;
        let mask = (u128::MAX >> (128 - all)) << NEW;
        let gone = all - (self.came & mask).count_ones();
        (gone * 100).div_ceil(all) as u8
    }
    #[cfg(test)]
    pub(crate) fn waiting(&self) -> usize {
        self.waiting.len()
    }
    pub fn tally(&self) -> Tally {
        Tally {
            wait: (self.wait / 1000) as u32,
            ..self.tally
        }
    }
    pub fn hear(&mut self, now: Instant, out: &mut Frame) -> How {
        out.fill(0.);
        let Some((_, from)) = self.first else {
            return How::Waiting;
        };
        // The number whose turn it is if nothing but the clock counted.
        let due = i64::from(from) + (self.since(now) - self.soonest - self.wait).div_euclid(STEP);
        let next = match self.next {
            Some(next) => next,
            None => match self.waiting.keys().next() {
                Some(n) if i64::from(*n) <= due => *n,
                _ => return How::Waiting,
            },
        };
        self.next = Some(next);
        self.calm += 1;
        let behind = due - i64::from(next);
        if behind <= -2 && self.calm > 2 {
            self.calm = 0;
            self.tally.stretched += 1;
            self.decoder.guess(out);
            return How::Stretched;
        }
        if behind > 25 {
            // The speakers stood still, as when the computer slept.
            self.next = u32::try_from(due).ok();
        } else if behind >= 3 && self.calm > 10 {
            self.calm = 0;
            self.tally.squeezed += 1;
            let mut second = [0.; FRAME];
            self.play(out);
            let how = self.play(&mut second);
            for (i, (a, b)) in out.iter_mut().zip(second).enumerate() {
                let part = i as f32 / FRAME as f32;
                *a = *a * (1. - part) + b * part;
            }
            return how;
        }
        self.play(out)
    }
    /// The frame whose turn it is.
    fn play(&mut self, out: &mut Frame) -> How {
        let n = self.next.unwrap_or_default();
        self.next = Some(n.saturating_add(1));
        self.waiting = self.waiting.split_off(&n);
        let whole = self.waiting.remove(&n);
        if whole.is_some_and(|p| self.decoder.decode(&p, out).is_ok()) {
            self.gap = 0;
            self.tally.heard += 1;
            return How::Heard;
        }
        // The nearest one that came after it knows it best. A browser's packet
        // only knows the one right before.
        let mut repaired = false;
        for (m, p) in self.waiting.iter().take(3) {
            let back = (m - n) as usize;
            repaired =
                back == 1 && self.decoder.before(p, out) || self.decoder.earlier(p, back, out);
            if repaired {
                break;
            }
        }
        if repaired {
            self.gap = 0;
            self.tally.repaired += 1;
            return How::Repaired;
        }
        self.decoder.guess(out);
        self.gap += 1;
        self.tally.guessed += 1;
        self.tally.gap = self.tally.gap.max(self.gap);
        How::Guessed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::talk::{Lane, Talker};

    fn voice(n: u32) -> Frame {
        std::array::from_fn(|i| {
            let t = (n as usize * FRAME + i) as f32 / 48_000.;
            let turn = std::f32::consts::TAU * t;
            let loud = 0.6 + 0.4 * (3. * turn).sin();
            let buzz: f32 = (1..12)
                .map(|h| (140. * h as f32 * turn).sin() / h as f32)
                .sum();
            0.15 * loud * buzz
        })
    }
    /// A made-up network and a made-up clock. `trip` gives the milliseconds a
    /// packet needs, or `None` when it is lost.
    fn call(
        lane: Lane,
        seconds: u32,
        trip: impl FnMut(u32) -> Option<u32>,
    ) -> (Listener, Vec<How>) {
        call_with_stalls(lane, seconds, &[], trip)
    }
    /// Before packet `n` of a stall `(n, ms)` the sender stands still for that
    /// long, and then goes on with its next number.
    fn call_with_stalls(
        lane: Lane,
        seconds: u32,
        stalls: &[(u32, u32)],
        mut trip: impl FnMut(u32) -> Option<u32>,
    ) -> (Listener, Vec<How>) {
        let start = Instant::now();
        let at = |ms: u32| start + Duration::from_millis(ms.into());
        let mut talker = Talker::new(lane).unwrap();
        talker.tune(15).unwrap();
        let mut under_way: Vec<(u32, u32, Vec<u8>)> = vec![];
        for i in 0..seconds * 50 {
            let stood: u32 = stalls.iter().filter(|s| s.0 <= i).map(|s| s.1).sum();
            let (n, p) = talker.say(&voice(i)).unwrap();
            if let Some(ms) = trip(i) {
                under_way.push((i * 20 + stood + ms, n, p.to_vec()));
            }
        }
        under_way.sort_by_key(|p| p.0);
        let mut listener = Listener::new().unwrap();
        let (mut hows, mut out) = (vec![], [0.; FRAME]);
        let mut arriving = under_way.into_iter().peekable();
        for i in 0..seconds * 50 {
            let now = i * 20 + 7;
            while let Some((ms, n, p)) = arriving.next_if(|p| p.0 <= now) {
                listener.take(n, &p, at(ms));
            }
            hows.push(listener.hear(at(now), &mut out));
            assert!(out.iter().all(|x| x.is_finite()));
        }
        (listener, hows)
    }
    fn random() -> impl FnMut(u32) -> u32 {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        move |most| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % u64::from(most)) as u32
        }
    }

    #[test]
    fn a_good_network_is_heard_whole_and_soon() {
        let (l, hows) = call(Lane::Quic, 10, |_| Some(30));
        let t = l.tally();
        assert_eq!((t.guessed, t.repaired, t.late, l.lost()), (0, 0, 0, 0));
        assert!(t.wait <= 40, "{t:?}");
        let quiet = hows.iter().filter(|h| **h == How::Waiting).count();
        assert!(quiet < 8, "begins after {quiet} frames");
    }
    #[test]
    fn late_and_lost_packets_leave_no_hole() {
        let mut any = random();
        let (l, hows) = call(Lane::Quic, 30, |_| {
            let (lost, ms) = (any(100) < 15, any(120));
            (!lost).then_some(40 + ms)
        });
        let t = l.tally();
        assert!((8..=22).contains(&l.lost()), "{}", l.lost());
        assert!((100..=200).contains(&t.wait), "{t:?}");
        let made = t.heard + t.repaired + t.guessed;
        assert!(t.guessed * 100 <= made, "{t:?}");
        assert!(t.gap <= 2, "{t:?}");
        let began = hows.iter().position(|h| *h != How::Waiting).unwrap();
        assert!(!hows[began..].contains(&How::Waiting), "never stops again");
    }
    #[test]
    fn a_hole_of_200_ms_is_repaired() {
        let (l, _) = call(Lane::Quic, 10, |n| {
            // It waits long enough for what comes after the hole.
            let ms = if n % 17 == 0 { 260 } else { 30 };
            (!(300..310).contains(&n)).then_some(ms)
        });
        let t = l.tally();
        assert!(t.repaired >= 10 && t.gap <= 1, "{t:?}");
    }
    #[test]
    fn a_phone_without_dred_repairs_single_losses() {
        let (l, _) = call(Lane::Rtc, 10, |n| (n % 9 != 4).then_some(30));
        let t = l.tally();
        // libopus leaves the copy out where the voice pauses.
        assert!(t.repaired > 25 && t.gap == 1, "{t:?}");
    }
    #[test]
    fn it_goes_on_after_the_line_was_dead_and_after_a_restart() {
        let (_, hows) = call(Lane::Quic, 12, |n| {
            (!(200..350).contains(&n)).then_some(if n < 350 { 30 } else { 60 })
        });
        assert!(hows[hows.len() - 100..].iter().all(|h| *h == How::Heard));

        // The numbers begin again far away.
        let mut l = Listener::new().unwrap();
        let mut talker = Talker::new(Lane::Quic).unwrap();
        let (start, mut out) = (Instant::now(), [0.; FRAME]);
        for i in 0..100u32 {
            let now = start + Duration::from_millis((i * 20).into());
            let (n, p) = talker.say(&voice(i)).unwrap();
            let n = if i < 50 { 5_000_000 + n } else { n };
            l.take(n, p, now);
            l.hear(now, &mut out);
        }
        assert!(l.tally().heard > 85, "{:?}", l.tally());
    }
    /// The speakers were lost, and the other device talks on.
    #[test]
    fn without_speakers_only_the_newest_packets_are_kept() {
        let mut l = Listener::new().unwrap();
        let mut talker = Talker::new(Lane::Quic).unwrap();
        let (start, mut out) = (Instant::now(), [0.; FRAME]);
        let at = |i: u32| start + Duration::from_millis((i * 20).into());
        let mut most = 0;
        for i in 0..5_000 {
            let (n, p) = talker.say(&voice(i)).unwrap();
            l.take(n, p, at(i));
            most = most.max(l.waiting());
        }
        assert!(most <= KEEP, "{most} packets kept");
        // With speakers again it goes on where the other device is now.
        for i in 5_000..5_100 {
            let (n, p) = talker.say(&voice(i)).unwrap();
            l.take(n, p, at(i));
            assert_eq!(l.hear(at(i), &mut out), How::Heard);
        }
        assert!(l.waiting() < 5, "{}", l.waiting());
    }
    /// The frames from `ms` milliseconds after the call began.
    fn from(hows: &[How], ms: u32) -> &[How] {
        &hows[ms.div_ceil(20) as usize..]
    }
    /// Milliseconds from `ms` until every further frame was heard.
    fn whole_after(hows: &[How], ms: u32) -> usize {
        let hows = from(hows, ms);
        hows.iter()
            .rposition(|h| *h != How::Heard)
            .map_or(0, |i| (i + 1) * 20)
    }
    /// The sender's computer was busy, and its numbers go on without a gap.
    #[test]
    fn it_is_heard_again_soon_after_the_sender_stood_still() {
        let took = [600, 1_000, 5_000].map(|stall| {
            let (l, hows) = call_with_stalls(Lane::Quic, 60, &[(1_000, stall)], |_| Some(30));
            let whole = whole_after(&hows, 20_000 + stall);
            println!(
                "still for {stall} ms: whole after {whole} ms, {:?}",
                l.tally()
            );
            (whole, l.anew)
        });
        assert!(took.iter().all(|t| t.0 <= 1_000 && t.1 == 1), "{took:?}");
    }
    #[test]
    fn it_is_heard_again_on_a_bad_network_after_the_sender_stood_still() {
        let took = [600, 1_000, 5_000].map(|stall| {
            let mut any = random();
            let (l, hows) = call_with_stalls(Lane::Quic, 40, &[(1_000, stall)], |_| {
                let (lost, ms) = (any(100) < 15, any(120));
                (!lost).then_some(40 + ms)
            });
            let after = from(&hows, 20_000 + stall + 2_000);
            let count = |how| after.iter().filter(|h| **h == how).count();
            let silent = count(How::Waiting);
            let made_up = count(How::Guessed) + count(How::Stretched);
            println!(
                "still for {stall} ms: {silent} silent and {made_up} made up of {}, {:?}",
                after.len(),
                l.tally()
            );
            (silent, made_up * 100 <= after.len() * 3, l.anew)
        });
        assert_eq!(took, [(0, true, 1); 3]);
    }
    /// What was held back comes all at once. It is late too, but the sender's
    /// clock went on, so the old timing is still right.
    #[test]
    fn a_burst_after_a_pause_of_the_network_is_no_new_beginning() {
        let (l, hows) = call(Lane::Quic, 40, |i| {
            let paused = (1_000..1_030).contains(&i);
            Some(30 + if paused { (1_030 - i) * 20 } else { 0 })
        });
        let missing = from(&hows, 20_600)
            .iter()
            .rposition(|h| matches!(h, How::Guessed | How::Waiting))
            .map_or(0, |i| (i + 1) * 20);
        let whole = whole_after(&hows, 20_600);
        println!(
            "nothing missing after {missing} ms, whole after {whole} ms, {:?}",
            l.tally()
        );
        assert!(missing <= 1_000, "{missing} ms");
        // Until then the wait grows, a frame at a time. It took as long, and
        // ended with the same wait, before a run of late packets counted.
        assert!(
            whole <= 1_140 && l.tally().wait <= 40,
            "{whole} ms, {:?}",
            l.tally()
        );
        assert_eq!(l.anew, 0);
    }
    /// As above, but what was held back trickles out over 400 ms, faster than it
    /// is spoken: a radio that catches up.
    #[test]
    fn packets_held_back_and_let_go_slowly_are_heard_again_soon() {
        for held in [20, 40, 80] {
            let (l, hows) = call(Lane::Quic, 40, |i| {
                let late = (1_000..1_000 + held).contains(&i);
                // The last of them comes 400 ms after the first.
                let out = (1_000 + held) * 20 + (i.max(1_000) - 1_000) * 400 / held;
                Some(30 + if late { out.saturating_sub(i * 20) } else { 0 })
            });
            let after = 20_000 + held * 20 + 400;
            let missing = from(&hows, after)
                .iter()
                .rposition(|h| matches!(h, How::Guessed | How::Waiting))
                .map_or(0, |i| (i + 1) * 20);
            let whole = whole_after(&hows, after);
            println!(
                "{held}: missing {missing} ms, whole {whole} ms, {:?}",
                l.tally()
            );
            assert!(missing <= 1_000, "{held}: {missing} ms");
            assert!(
                whole <= 2_000 && l.tally().wait <= 200,
                "{held}: {whole} ms"
            );
        }
    }
    #[test]
    fn a_bad_network_alone_is_no_new_beginning() {
        let mut any = random();
        let (l, _) = call(Lane::Quic, 120, |_| {
            let (lost, ms) = (any(100) < 15, any(120));
            (!lost).then_some(40 + ms)
        });
        assert_eq!(l.anew, 0);
    }
    #[test]
    fn it_recovers_each_time_the_sender_stood_still() {
        let stalls = [(500, 1_000), (1_000, 1_000)];
        let (l, hows) = call_with_stalls(Lane::Quic, 40, &stalls, |_| Some(30));
        // It stands still from 10 to 11 seconds, and from 21 to 22.
        let between = &hows[..21_000 / 20];
        let took = [whole_after(between, 11_000), whole_after(&hows, 22_000)];
        println!("whole after {took:?} ms, {:?}", l.tally());
        assert!(took.iter().all(|ms| *ms <= 1_000), "{took:?}");
        assert_eq!(l.anew, 2);
    }
    #[test]
    fn hostile_packets_cost_little_and_break_nothing() {
        let mut l = Listener::new().unwrap();
        let (mut any, start, mut out) = (random(), Instant::now(), [0.; FRAME]);
        for i in 0..20_000u32 {
            let n = match any(4) {
                0 => any(u32::MAX),
                1 => u32::MAX - any(3),
                _ => any(2_000),
            };
            let junk: Vec<u8> = (0..any(60)).map(|_| any(256) as u8).collect();
            let now = start + Duration::from_millis((i / 4).into());
            l.take(n, &junk, now);
            assert!(l.waiting() <= KEEP);
            if i % 20 == 0 {
                l.hear(now, &mut out);
                l.lost();
                assert!(out.iter().all(|x| x.is_finite()));
            }
        }
    }
}
