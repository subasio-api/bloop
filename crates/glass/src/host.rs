use crate::{
    Build, Encoded, How, Mode, Us,
    fec::{self, Head},
    input::{Hands, Touch},
    rate::{Load, Rate},
    wire::{Datagram, Feel, Got, near},
};
use std::collections::VecDeque;

/// When nothing was heard of the viewer for this long, nothing is held any more.
pub const LET_GO: Us = 500_000;
/// A picture that takes this much longer than usual is stuck.
const STUCK: Us = 25_000;
/// While a break can't be mended, as nothing gets through, it is tried again this
/// often at least.
const TRY: Us = 1_000_000;
/// So much later the packets of a picture may still leave when the next is encoded:
/// about as long as that takes.
const OVERLAP: Us = 3_000;
/// Sending wakes up this often at most, so what is due until then goes together.
const TOGETHER: Us = 1_000;
/// The first answer may take this long before the line counts as stuck.
const UNKNOWN: Us = 300_000;
/// When packets stand in line for so long, the line is left to get empty. Then the
/// next picture shows whether there was a line at all.
const DRAIN: Us = 1_000_000;
/// Below this, in kbit/s, everything counts.
const SLOW: u32 = 2_000;
/// Packets of the last picture that are sent again.
const AGAIN: usize = 3;
/// Pictures whose builds are remembered.
const REMEMBER: usize = 512;
/// What was sent is counted over so long.
const LATELY: Us = 500_000;
/// What isn't there so much later than usual has something before it.
const OVERDUE: Us = 40_000;

/// The computer that is used. It says how to encode, cuts pictures into packets
/// and hands on what was done with the mouse and keyboard.
#[derive(Debug)]
pub struct Host {
    rate: Rate,
    slots: u8,
    room: usize,
    n: u32,
    /// Number, what it built on, and when it left.
    sent: VecDeque<(u32, u32, Us)>,
    decoded: u32,
    /// The picture that mended the last break.
    mended: u32,
    broken: bool,
    /// Kept by the encoder and known to be there, and one that isn't yet.
    safe: Option<(u8, u32)>,
    maybe: Option<(u8, u32)>,
    /// The newest picture the viewer had a packet of, and since when nothing newer
    /// came although it should have.
    seen: u32,
    tries: u32,
    /// This picture leaves when nothing else is on the way.
    alone: Option<u32>,
    /// Waits here for its turn, so that nothing on the way has to hold all of a
    /// picture at once, and when the next may leave.
    out: VecDeque<Vec<u8>>,
    waiting: usize,
    /// What waits is no picture like others, see [`Rate::takes`].
    whole: bool,
    free: Us,
    last: Vec<Vec<u8>>,
    /// So many of them are spare.
    spare: usize,
    last_sent: Us,
    again: Us,
    trip: Us,
    /// `trip` was measured.
    known: bool,
    /// How much longer than the way itself the viewer takes to say a picture is
    /// decoded.
    heard: Us,
    newest_feel: Us,
    crept: Us,
    /// When the viewer was last answered only so that it hears of the line.
    answered: Us,
    /// How much left when, for as long as [`LATELY`].
    lately: VecDeque<(Us, usize)>,
    hands: Hands,
    held: bool,
    /// Packets missing of the worst pictures lately.
    worst: usize,
}
impl Host {
    /// `slots`: how many pictures the encoder can keep. `room`: the longest
    /// datagram.
    pub fn new(mode: Mode, size: (u32, u32), per_second: u32, slots: u8, room: usize) -> Self {
        Self {
            rate: Rate::new(mode, size.0, size.1, per_second),
            slots,
            room,
            n: 0,
            sent: VecDeque::new(),
            decoded: 0,
            mended: 0,
            broken: false,
            safe: None,
            maybe: None,
            seen: 0,
            tries: 0,
            alone: None,
            out: VecDeque::new(),
            waiting: 0,
            whole: false,
            free: 0,
            last: vec![],
            spare: 0,
            last_sent: 0,
            again: 0,
            trip: 50_000,
            known: false,
            heard: 10_000,
            newest_feel: 0,
            crept: 0,
            answered: 0,
            lately: VecDeque::new(),
            hands: Hands::default(),
            held: false,
            worst: 0,
        }
    }
    /// Another choice, another size, or another screen. The encoder begins anew.
    pub fn shape(&mut self, mode: Mode, size: (u32, u32), per_second: u32) {
        self.rate.shape(mode, size.0, size.1, per_second);
        (self.safe, self.maybe, self.broken) = (None, None, true);
    }
    /// The line takes another way, see [`Rate::changed`].
    pub fn changed(&mut self, narrow: bool) {
        self.rate.changed(narrow);
        (self.known, self.alone) = (false, None);
    }
    pub fn rate(&self) -> &Rate {
        &self.rate
    }
    /// How it goes, for whoever looks for what is wrong.
    pub fn tells(&self, now: Us) -> String {
        format!(
            "sent {} seen {} decoded {}{}, last {} + {} packets, waits {}, {}, trip {} ms, felt {} ms ago",
            self.n,
            self.seen,
            self.decoded,
            if self.broken { " broken" } else { "" },
            self.last.len() - self.spare,
            self.spare,
            self.waiting,
            self.rate.tells(),
            self.trip / 1000,
            now.saturating_sub(self.newest_feel) / 1000,
        )
    }
    pub fn trip(&self) -> Us {
        self.trip
    }
    /// Whether a new picture may leave. Not while the ones before it are stuck
    /// somewhere: it would only stand in line behind them. The newest there is
    /// then goes as soon as they are through.
    pub fn ready(&self, now: Us) -> bool {
        if self.leaves(now) > now + OVERLAP {
            return false;
        }
        // After a break nothing is decoded until it is mended. What still arrives
        // shows whether the line is free.
        let drains = self.drains(now);
        let through = match self.broken {
            true => self.seen,
            false => self.decoded.max(self.mended.saturating_sub(1)),
        };
        let on_way = self.sent.iter().rev().take_while(|s| s.0 > through).last();
        let Some((_, _, sent)) = on_way.copied() else {
            return true;
        };
        let patience = match self.known {
            true => self.trip + self.heard + STUCK,
            false => UNKNOWN,
        };
        if now < sent + patience && !drains {
            return true;
        }
        // All of it may be lost, and then nothing would ever go on.
        let tries = (patience << self.tries.min(5)).min(TRY.max(patience));
        let pause = if drains { TRY.max(patience) } else { tries };
        (self.broken || drains) && now >= self.last_sent + pause
    }
    fn drains(&self, now: Us) -> bool {
        self.alone.is_none() && self.rate.stands().is_some_and(|s| now >= s + DRAIN)
    }
    /// When all that waits here has left.
    fn leaves(&self, now: Us) -> Us {
        self.free.max(now) + self.rate.takes(self.waiting, self.whole)
    }
    fn queue(&mut self, now: Us, packets: Vec<Vec<u8>>) {
        self.waiting += packets.iter().map(Vec::len).sum::<usize>();
        self.out.extend(packets);
        self.free = self.free.max(now);
    }
    /// What leaves now, and when to ask again if there is more.
    pub fn out(&mut self, now: Us) -> (Vec<Vec<u8>>, Option<Us>) {
        let mut all = vec![];
        while self.free < now + TOGETHER
            && let Some(p) = self.out.pop_front()
        {
            self.waiting -= p.len();
            self.free = self.free.max(now) + self.rate.takes(p.len(), self.whole);
            self.lately.push_back((now, p.len()));
            all.push(p);
        }
        (
            all,
            (!self.out.is_empty()).then_some(self.free.saturating_sub(TOGETHER / 2)),
        )
    }
    /// How to encode the picture that comes next. Followed by [`Host::send`].
    pub fn how(&self) -> How {
        let build = match (self.n, self.broken, self.safe) {
            (0, ..) | (_, true, None) => Build::Full,
            (_, true, Some((slot, picture))) => Build::Kept { slot, picture },
            _ => Build::Last,
        };
        // One is always on its way to become the safe one, in the other slot.
        let waiting = self.maybe.is_some() && !self.broken;
        let slot = self.safe.map_or(0, |(s, _)| (s + 1) % self.slots.max(1));
        let keep = (!waiting && self.slots > 1).then_some(slot);
        // A picture that begins anew is much longer, so the line needs a rest.
        let spare = 1. + self.spare_share();
        How {
            build,
            keep,
            kbps: (f64::from(self.rate.kbps()) / spare) as u32,
            per_second: self.rate.per_second(),
        }
    }
    /// On a long way a picture that is beyond help stands still for longer, so
    /// fewer may be.
    fn one_in(&self) -> f64 {
        (1_000. + self.trip as f64 / 20.).min(10_000.)
    }
    /// Spare packets for a picture of so many. Many hang on one that mends a break.
    fn spares(&self, count: usize, mends: bool) -> usize {
        let loss = self
            .rate
            .chance(self.newest_feel)
            .max(if mends { 0.05 } else { 0. });
        let one_in = if mends { 100_000. } else { self.one_in() };
        let evenly = fec::spares(count, loss, one_in);
        // Lost several at once, there are more of them than that says.
        let much = if mends { 2 } else { 1 };
        let most = count.div_ceil(2);
        evenly.max((self.worst * much + usize::from(self.worst > 0)).min(most))
    }
    fn spare_share(&self) -> f64 {
        let bytes = f64::from(self.rate.kbps()) * 125. / f64::from(self.rate.per_second());
        let count = (bytes / self.room as f64).ceil().max(1.) as usize;
        self.spares(count, false) as f64 / count as f64
    }
    /// Takes a picture. Its packets leave through [`Host::out`]. Returns how many
    /// bytes they are.
    pub fn send(&mut self, now: Us, captured: Us, how: How, picture: &Encoded) -> usize {
        let builds_on = match how.build {
            _ if picture.full => 0,
            Build::Full => 0,
            Build::Last => self.n,
            Build::Kept { picture, .. } => picture,
        };
        let n = self.n + 1;
        let head = Head {
            picture: n,
            builds_on,
            captured: captured as u32,
            sent: now as u32,
            hand: self.hands.last(),
        };
        let count = picture
            .bytes
            .len()
            .div_ceil(self.room.saturating_sub(33).max(64));
        let spares = self.spares(count, how.build != Build::Last || picture.full);
        let packets = fec::cut(head, &picture.bytes, self.room, spares);
        if packets.is_empty() {
            // The viewer never hears of it, so the next one can't build on it.
            self.broken = true;
            return 0;
        }
        if picture.full {
            // The encoder forgot what it kept.
            (self.safe, self.maybe) = (None, None);
        }
        if let Some(slot) = how.keep {
            self.maybe = Some((slot, n));
        }
        // Not one that was already being encoded when the break was told of.
        if self.broken && builds_on != self.n {
            (self.broken, self.mended) = (false, n);
        }
        // All of the ones before it, not only their first packets.
        let empty = self.decoded == self.n || (self.broken && self.seen == self.n);
        if self.drains(now) && empty {
            self.alone = Some(n);
        }
        self.n = n;
        // One that waited while nothing got through was a try.
        let stuck = self.broken && self.sent.back().is_some_and(|s| s.0 > self.seen);
        self.tries = if stuck { self.tries + 1 } else { 0 };
        self.last.clone_from(&packets);
        self.spare = packets.len().saturating_sub(count);
        let bytes = packets.iter().map(Vec::len).sum();
        self.whole = picture.full || builds_on != n - 1;
        self.queue(now, packets);
        let left = self.leaves(now);
        self.sent.push_back((n, builds_on, left));
        if self.sent.len() > REMEMBER {
            self.sent.pop_front();
        }
        (self.last_sent, self.again) = (left, self.trip + self.heard + 2 * STUCK);
        bytes
    }
    /// The encoder failed, or began anew by itself.
    pub fn lost(&mut self) {
        (self.safe, self.maybe, self.broken) = (None, None, true);
    }
    /// Whether the viewer decoded `n`, because the one it told of builds on it.
    fn there(&self, n: u32) -> bool {
        let mut at = self.decoded;
        for (picture, builds_on, _) in self.sent.iter().rev() {
            if at <= n {
                break;
            }
            if *picture == at {
                at = *builds_on;
            }
        }
        at == n
    }
    /// Takes a datagram in: what to send back and what to touch.
    pub fn read(&mut self, now: Us, datagram: &[u8]) -> (Option<Vec<u8>>, Vec<Touch>) {
        match Datagram::read(datagram) {
            Some(Datagram::Input(input)) => {
                let touches = self.hands.read(&input);
                self.held = true;
                (Some(self.got(now, None)), touches)
            }
            Some(Datagram::Feel(f)) => {
                self.feel(now, &f);
                // On a slow line the answers alone would take a good part of it.
                let often = if self.rate.kbps() < SLOW { 100_000 } else { 0 };
                let answer = now >= self.answered + often;
                if answer {
                    self.answered = now;
                }
                (answer.then(|| self.got(now, Some(f.sent))), vec![])
            }
            _ => (None, vec![]),
        }
    }
    fn got(&self, now: Us, echo: Option<u32>) -> Vec<u8> {
        let got = Got {
            echo: echo.unwrap_or(0),
            came: now as u32,
            now: now as u32,
            hand: self.hands.last(),
        };
        Datagram::Got(got).write()
    }
    fn load(&mut self, now: Us, f: &Feel) -> Load {
        while self.lately.front().is_some_and(|l| l.0 + LATELY < now) {
            self.lately.pop_front();
        }
        let bytes: usize = self.lately.iter().map(|l| l.1).sum();
        let kbps = bytes as f64 * 8_000. / LATELY as f64;
        let first = self.sent.iter().rev().take_while(|s| s.0 > f.seen).last();
        let overdue = first.is_some_and(|s| now > s.2 + self.trip + OVERDUE);
        Load {
            kbps,
            busy: overdue || kbps > f64::from(self.rate.kbps()) * 0.4,
        }
    }
    fn feel(&mut self, now: Us, f: &Feel) {
        self.newest_feel = now;
        let load = self.load(now, f);
        self.rate.feel(now, self.trip, f, load);
        if self.alone.is_some_and(|n| f.seen >= n) {
            self.alone = None;
            if self.rate.stands().is_some() && self.rate.longer(now, f) {
                self.trip += Us::from(f.queue);
            }
        }
        let stands = self.rate.stands().is_some();
        // At most twice as long after a second.
        let since = now.saturating_sub(self.crept).min(1_000_000);
        let creep = |t: Us| {
            if stands {
                0
            } else {
                (t + 1_000) * since / 1_000_000
            }
        };
        self.crept = now;
        if f.seen > self.seen && f.seen <= self.n {
            (self.seen, self.tries) = (f.seen, 0);
        }
        if f.echo != 0 {
            let trip = now.saturating_sub(near(now, f.echo) + Us::from(f.waited));
            // The shortest counts, but not forever. While packets stand in line it only
            // shows how long that is: taken for the way, it would allow ever more.
            self.trip = if self.known {
                trip.min(self.trip + creep(self.trip))
            } else {
                trip
            };
            self.known = true;
        }
        if f.decoded > self.decoded && f.decoded <= self.n {
            self.decoded = f.decoded;
            if self.decoded == self.n {
                let all = now.saturating_sub(self.last_sent + self.trip);
                self.heard = all.min(self.heard + creep(self.heard));
            }
            if let Some((slot, n)) = self.maybe
                && n <= self.decoded
            {
                // Another one overtook it if it isn't there.
                if self.there(n) {
                    self.safe = Some((slot, n));
                }
                self.maybe = None;
            }
        }
        // What broke before the last mend is mended.
        if f.broken > self.mended.max(self.decoded) && f.broken <= self.n {
            self.broken = true;
            self.maybe = None;
        }
        self.worst = f.worst as usize;
    }
    /// Whether the next picture has to be sent even if nothing on the screen
    /// changed, because the viewer can't show the last one.
    pub fn needs_picture(&self) -> bool {
        self.broken
    }
    /// Sends the end of the last picture again until it is known to be there, as
    /// nothing after it would show that it is missing. Only the end, as the line may
    /// be full and the picture still on its way. Returns what has to be let go,
    /// because the viewer is gone.
    pub fn due(&mut self, now: Us) -> Vec<Touch> {
        let gone = self.held && now >= self.newest_feel + LET_GO;
        let touches = if gone { self.hands.let_go() } else { vec![] };
        self.held &= !gone;
        let quiet = self.n > self.decoded && !gone && !self.broken;
        if !quiet || self.last.is_empty() || now < self.last_sent + self.again {
            return touches;
        }
        self.last_sent = now;
        self.again = (self.again * 2).min(500_000);
        let end = self.last.len().saturating_sub(AGAIN);
        self.queue(now, self.last[end..].to_vec());
        touches
    }
}
