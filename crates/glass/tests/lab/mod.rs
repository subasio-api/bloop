//! Two sessions with a line between them, in simulated time. The line is exact
//! and the same on every computer; what encodes and decodes may be real, and
//! then its real time is added.
#![allow(dead_code)]
use glass::{Encoded, Host, How, Mode, Us, View, input::Touch};
use std::collections::VecDeque;

pub const MS: Us = 1_000;

#[derive(Clone, Copy, Debug)]
pub struct Way {
    /// There and back.
    pub trip: Us,
    /// Of 100 packets.
    pub loss: f64,
    /// Lost packets come this many in a row.
    pub burst: f64,
    /// Now and then everything is held up for up to this long, as on Wi-Fi.
    pub jitter: Us,
    /// Each moment takes up to so much longer than another, in turns of 10 ms, as in a phone
    /// network. That is no line.
    pub sways: Us,
    /// The screen shows something new only in the first part of every so long.
    pub calm: Option<(Us, Us)>,
    /// Packets that overtake others, of 100.
    pub overtake: f64,
    pub kbps: f64,
    /// From this moment on it takes only so much.
    pub then: Option<(Us, f64)>,
    /// This much may stand in line before more is thrown away. A common router
    /// takes a tenth of a second, a relay many seconds.
    pub holds: Us,
    /// So many bytes pass quickly before `kbps` counts, as where somebody else's
    /// computer in between allows only so much.
    pub free: f64,
    /// Every so often nothing gets through for so long.
    pub gone: Option<(Us, Us)>,
    /// From this moment on the way there is so much longer.
    pub farther: Option<(Us, Us)>,
}
impl Way {
    pub const CABLE: Self = Self {
        trip: 0,
        loss: 0.,
        burst: 1.,
        jitter: 0,
        sways: 0,
        calm: None,
        overtake: 0.,
        kbps: 1_000_000.,
        then: None,
        holds: 100 * MS,
        free: 0.,
        gone: None,
        farther: None,
    };
}
pub struct Dice(u64);
impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    /// From 0 to 1.
    pub fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}
/// One direction.
struct Line {
    way: Way,
    dice: Dice,
    free: f64,
    /// What is left of [`Way::free`], and since when.
    left: (f64, Us),
    losing: bool,
    held_until: Us,
    sway: (Us, Us),
    latest: Us,
    /// When it arrives, in order.
    on_way: Vec<(Us, Vec<u8>)>,
}
impl Line {
    fn new(way: Way, seed: u64) -> Self {
        Self {
            way,
            dice: Dice::new(seed),
            free: 0.,
            left: (way.free, 0),
            losing: false,
            held_until: 0,
            sway: (0, 0),
            latest: 0,
            on_way: vec![],
        }
    }
    fn send(&mut self, now: Us, packet: Vec<u8>) {
        let w = self.way;
        let mut kbps = w.then.filter(|t| now >= t.0).map_or(w.kbps, |t| t.1);
        // 60 bytes are around every packet.
        let bytes = (packet.len() + 60) as f64;
        let mut start = self.free.max(now as f64);
        if let Some((every, long)) = w.gone
            && now % every < long
            && now > every
        {
            start = start.max((now - now % every + long) as f64);
        }
        if start - now as f64 > w.holds as f64 {
            return;
        }
        if w.free > 0. {
            let more = (now - self.left.1) as f64 * kbps / 8_000.;
            self.left = ((self.left.0 + more).min(w.free) - bytes, now);
            if self.left.0 > 0. {
                kbps = kbps.max(200_000.);
            }
        }
        self.free = start + bytes * 8_000. / kbps;
        let loss = w.loss / 100.;
        self.losing = if self.losing && w.burst > 1. {
            self.dice.roll() > 1. / w.burst
        } else {
            self.dice.roll() < loss / w.burst.max(1.)
        };
        if self.losing {
            return;
        }
        let more = w.farther.filter(|f| now >= f.0).map_or(0, |f| f.1);
        let mut at = self.free as Us + w.trip / 2 + more;
        if w.jitter > 0 {
            if now > self.held_until + 15 * MS && self.dice.roll() < 0.02 {
                self.held_until = now + (self.dice.roll() * w.jitter as f64) as Us;
            }
            at = at.max(self.held_until + w.trip / 2);
        }
        if w.sways > 0 {
            if now / (10 * MS) != self.sway.0 {
                self.sway = (now / (10 * MS), (self.dice.roll() * w.sways as f64) as Us);
            }
            at += self.sway.1;
        }
        at = at.max(self.latest);
        if self.dice.roll() * 100. < w.overtake {
            at += (self.dice.roll() * 2_000.) as Us;
        } else {
            self.latest = at;
        }
        let place = self.on_way.partition_point(|p| p.0 <= at);
        self.on_way.insert(place, (at, packet));
    }
    fn arrived(&mut self, now: Us) -> Vec<Vec<u8>> {
        let n = self.on_way.partition_point(|p| p.0 <= now);
        self.on_way.drain(..n).map(|p| p.1).collect()
    }
}

/// Encodes and decodes, really or not.
pub trait Codec {
    fn slots(&self) -> u8;
    /// Picture `n` and how long it took.
    fn encode(&mut self, n: u32, how: How) -> (Encoded, Us);
    /// Which picture it is, if it could be read, and how long that took.
    fn decode(&mut self, bytes: &[u8]) -> (Option<u32>, Us);
}
/// As quick as a common graphics chip. It notices when it is given a picture
/// that builds on one it never got, and then shows nothing.
#[derive(Default)]
pub struct Pretend {
    pub n: u32,
    pub kept: [Option<u32>; 2],
    pub has: Vec<u32>,
    pub full: u32,
    /// No picture is smaller, however little is allowed, and none that begins anew.
    pub least: (u32, u32),
}
impl Codec for Pretend {
    fn slots(&self) -> u8 {
        2
    }
    fn encode(&mut self, n: u32, how: How) -> (Encoded, Us) {
        let on = match how.build {
            glass::Build::Full => 0,
            glass::Build::Last => self.n,
            glass::Build::Kept { slot, .. } => self.kept[usize::from(slot)].expect("kept"),
        };
        if on == 0 {
            self.kept = [None; 2];
            self.full += 1;
        }
        if let Some(slot) = how.keep {
            self.kept[usize::from(slot)] = Some(n);
        }
        self.n = n;
        let len = how.kbps * 125 / how.per_second * if on == 0 { 4 } else { 1 };
        let least = if on == 0 { self.least.1 } else { self.least.0 };
        let mut bytes = vec![7; len.max(12).max(least) as usize];
        bytes[..4].copy_from_slice(&n.to_be_bytes());
        bytes[4..8].copy_from_slice(&on.to_be_bytes());
        (
            Encoded {
                bytes,
                full: on == 0,
            },
            3_500,
        )
    }
    fn decode(&mut self, bytes: &[u8]) -> (Option<u32>, Us) {
        let n = |i: usize| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap());
        let ok = n(4) == 0 || self.has.contains(&n(4));
        self.has.extend(ok.then_some(n(0)));
        (ok.then_some(n(0)), 2_500)
    }
}

#[derive(Debug, Default)]
pub struct Report {
    /// From the screen of the one to a decoded picture at the other, without the
    /// time the line itself needs. In milliseconds: middle, 95 of 100, longest.
    pub added: [f64; 3],
    pub hand: f64,
    pub per_second: f64,
    /// Gaps of more than two and a half pictures, and the longest in ms.
    pub stutters: u32,
    /// Decoded, but not the picture that was sent.
    pub wrong: u32,
    pub gap: f64,
    /// Sent for the picture in all, in Mbit/s, and how much of it is spare.
    pub mbps: f64,
    pub touches: Vec<Touch>,
    /// When which picture was there.
    pub shown: Vec<(Us, u32)>,
}
pub struct Setup {
    pub way: Way,
    pub mode: Mode,
    pub size: (u32, u32),
    pub per_second: u32,
    pub time: Us,
    /// Left out of the figures, while the line is still being learnt.
    pub settle: Us,
    pub seed: u64,
}

const TICK: Us = 50;

pub fn run(s: &Setup, codec: &mut dyn Codec) -> Report {
    let mut host = Host::new(s.mode, s.size, s.per_second, codec.slots(), 1200);
    let mut view = View::default();
    let (mut there, mut back) = (Line::new(s.way, s.seed), Line::new(s.way, s.seed + 99));
    back.way.then = None;
    back.way.kbps = back.way.kbps.max(20_000.);
    // Their clocks have nothing to do with each other.
    let theirs = |now: Us| now + 4_294_000_000;
    let mut waiting: Option<(u32, Us)> = None;
    let mut encoding: Option<(Us, u32, Us, How, Encoded)> = None;
    let mut decoding: Option<(Us, Us, Option<u32>, glass::newest::Whole)> = None;
    let (mut tick, mut next, mut captures) = (0u32, 0, VecDeque::new());
    let (mut bytes, mut added, mut r) = (0usize, vec![], Report::default());
    let mut now = 1_000;
    while now < s.time {
        let h = theirs(now);
        // The host's screen shows something new.
        if now >= Us::from(tick + 1) * 1_000_000 / Us::from(s.per_second) {
            tick += 1;
            if s.way.calm.is_none_or(|(every, busy)| now % every < busy) {
                waiting = Some((tick, now));
            }
            view.hand.moved(now, 1, 0);
        }
        if encoding.as_ref().is_some_and(|e| e.0 <= now) {
            let (_, n, at, how, picture) = encoding.take().unwrap();
            captures.push_back((n, at));
            host.send(h, theirs(at), how, &picture);
        }
        if encoding.is_none() && now + 200 >= next && waiting.is_some() && host.ready(h) {
            let (n, at) = waiting.take().unwrap();
            let how = host.how();
            next = at + 1_000_000 / Us::from(how.per_second);
            let (picture, took) = codec.encode(n, how);
            encoding = Some((now + took, n, at, how, picture));
        }
        r.touches.extend(host.due(h));
        for p in host.out(h).0 {
            bytes += if now > s.settle { p.len() } else { 0 };
            there.send(now, p);
        }
        for p in back.arrived(now) {
            let (answer, touches) = host.read(h, &p);
            r.touches.extend(touches);
            answer.into_iter().for_each(|a| there.send(now, a));
        }
        // The viewer.
        there.arrived(now).iter().for_each(|p| view.read(now, p));
        if decoding.as_ref().is_some_and(|d| d.0 <= now) {
            let (_, began, ok, whole) = decoding.take().unwrap();
            if let Some(n) = ok {
                view.decoded(now, began, &whole);
                view.shown(now, now, &whole);
                while captures.front().is_some_and(|c| c.0 < n) {
                    captures.pop_front();
                }
                match captures.front().filter(|c| c.0 == n) {
                    Some((_, at)) => {
                        r.shown.push((now, n));
                        if now > s.settle {
                            added.push((now - at - s.way.trip / 2) as f64 / 1000.);
                        }
                    }
                    None => r.wrong += 1,
                }
            } else {
                view.failed(&whole);
            }
        }
        if decoding.is_none()
            && let Some(whole) = view.take()
        {
            let (ok, took) = codec.decode(&whole.bytes);
            decoding = Some((now + took, now, ok, whole));
        }
        view.due(now).into_iter().for_each(|p| back.send(now, p));
        now += TICK;
    }
    let seconds = (s.time - s.settle) as f64 / 1e6;
    let at: Vec<Us> = r
        .shown
        .iter()
        .map(|x| x.0)
        .filter(|t| *t > s.settle)
        .collect();
    let gaps = || at.windows(2).map(|w| (w[1] - w[0]) as f64 / 1000.);
    let long = 2_500. / f64::from(s.per_second);
    r.stutters = gaps().filter(|g| *g > long).count() as u32;
    r.gap = gaps().fold(0., f64::max);
    r.per_second = added.len() as f64 / seconds;
    r.mbps = bytes as f64 * 8. / 1e6 / seconds;
    added.sort_by(f64::total_cmp);
    if let Some(last) = added.last() {
        r.added = [added[added.len() / 2], added[added.len() * 95 / 100], *last];
    }
    let hand = view.meter.took(glass::meter::Step::Hand);
    r.hand = hand.map_or(0., |h| f64::from(h.middle) / 1000.);
    r
}
