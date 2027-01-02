//! How much the line takes. Judged by growing delay, before anything is lost.
//!
//! The viewer listens ([`Ear`]): how long packets stand in line, and how far
//! apart those of one picture arrive that left together, which shows how wide
//! the narrowest place is. The host decides ([`Rate`]).
use crate::{Mode, Us, wire::Feel};
use std::collections::VecDeque;

/// Public relays let through as little as 400 in all.
pub const LEAST: u32 = 150;
/// Before anything is known of the line. Most homes send this much, and where more
/// fits it takes less than half a second to get there.
const FIRST: u32 = 10_000;

/// Where a relay in between allows only so much, it is begun with this.
const NARROW: f64 = 1_000.;

/// So long after packets stood in line, what got lost is put down to that.
const FULL: Us = 3_000_000;

/// What came is counted over so long.
const SHORT: Us = 100_000;
const LONG: Us = 500_000;
/// Longer than Wi-Fi ever holds something up, and so long that nothing else explains it.
const STANDS: Us = 150_000;
const SURE: Us = 400_000;
/// Phone networks and Wi-Fi deliver this much later now and then, without any line.
const UNREST: Us = 40_000;
const LASTS: Us = 50_000;

/// What the host itself sends.
#[derive(Clone, Copy, Debug)]
pub struct Load {
    /// Lately, in kbit/s.
    pub kbps: f64,
    /// About as much as the rate allows, or something sent long ago isn't there yet. If
    /// not, what comes late has no line of ours before it, and that little comes only says
    /// that there was little to send.
    pub busy: bool,
}

/// What the viewer hears of the line.
#[derive(Debug, Default)]
pub struct Ear {
    /// The shortest way, and when. It gets no longer than two clocks drift apart: if it
    /// were only the shortest lately, a line that stands for long would look free.
    base: Option<(Us, i64)>,
    picture: u32,
    first: Us,
    bytes: usize,
    packets: u32,
    last: Us,
    /// How much longer than the shortest way the first packets of the last
    /// pictures took, and when.
    waited: VecDeque<(Us, i64)>,
    widths: VecDeque<u32>,
    came: VecDeque<(Us, usize)>,
}
impl Ear {
    /// A packet of `bytes` came, with everything around it. `sent` by the host's
    /// clock: it only has to run as fast as ours, not to say the same.
    pub fn heard(&mut self, now: Us, sent: Us, picture: u32, bytes: usize) {
        let way = now as i64 - sent as i64;
        if self.base(now).is_none_or(|b| way <= b) {
            self.base = Some((now, way));
        }
        self.came.push_back((now, bytes));
        while self.came.front().is_some_and(|c| c.0 + LONG < now) {
            self.came.pop_front();
        }
        if picture > self.picture {
            self.measure();
            (self.picture, self.first) = (picture, now);
            (self.bytes, self.packets) = (0, 0);
            self.waited.push_back((now, way));
            while self.waited.len() > 1 && self.waited[0].0 + 60_000 < now {
                self.waited.pop_front();
            }
        } else if picture == self.picture {
            self.bytes += bytes;
            self.packets += 1;
            self.last = now;
        }
    }
    fn base(&self, now: Us) -> Option<i64> {
        let (at, way) = self.base?;
        Some(way + (now.saturating_sub(at) / 20_000) as i64)
    }
    /// How wide the line is, from the picture that is over.
    fn measure(&mut self) {
        let took = self.last.saturating_sub(self.first);
        if self.packets < 6 || took == 0 {
            return;
        }
        let kbps = (self.bytes as u64 * 8_000 / took).min(u32::MAX.into());
        self.widths.push_back(kbps as u32);
        if self.widths.len() > 64 {
            self.widths.pop_front();
        }
    }
    /// Standing in line somewhere on the way. A single late packet, as on Wi-Fi,
    /// is no line: only what even the quickest had to wait counts.
    pub fn queue(&self) -> Us {
        let base = self.waited.back().and_then(|w| self.base(w.0));
        let least = self.waited.iter().map(|w| w.1).min();
        match (least, base) {
            (Some(l), Some(b)) => (l - b).max(0) as Us,
            _ => 0,
        }
    }
    /// In kbit/s, 0 if it isn't known. A packet that was held up makes the line
    /// look narrower than it is, so the wider answers count.
    pub fn width(&self) -> u32 {
        let mut all: Vec<_> = self.widths.iter().copied().collect();
        all.sort_unstable();
        all.get(all.len() * 9 / 10).copied().unwrap_or(0)
    }
    /// What came in the last tenth of a second, in kbit/s. On a slow line that is only a
    /// packet or two, so there it is what came in half a second.
    pub fn kbps(&self, now: Us) -> u32 {
        let since = |long| self.came.iter().filter(move |c| c.0 + long >= now);
        let long = if since(SHORT).count() < 12 {
            LONG
        } else {
            SHORT
        };
        (since(long).map(|c| c.1).sum::<usize>() as u64 * 8_000 / long) as u32
    }
}

#[derive(Debug)]
pub struct Rate {
    mode: Mode,
    /// Points of a picture, and pictures a second at most.
    points: f64,
    most_per_second: u32,
    /// Everything that is sent for the picture, with its spare packets.
    kbps: f64,
    per_second: u32,
    /// Where it last was too much.
    ceiling: f64,
    /// It never was too much so far.
    quick: bool,
    cut: Us,
    grew: Us,
    /// Packets that get lost: lately, and what the line always loses.
    loss: f64,
    usual: f64,
    /// While it is tried whether sending less helps against losses: how much got
    /// lost and what was sent when that began, and what was counted since the cut.
    trial: Option<(f64, f64, (f64, f64))>,
    counted: Option<(Us, u32, u32)>,
    /// What the viewer takes for a line though it is only a longer way.
    longer: f64,
    stands: Option<Us>,
    /// When packets last stood in line.
    full: Option<Us>,
    /// How wide the narrowest place is, 0 if nobody knows.
    width: f64,
    /// What came while packets stood in line for long: no more fits, however wide the
    /// line looks. A relay lets a little through quickly before it holds the rest up,
    /// and what was measured before the way changed says nothing any more.
    fits: Option<f64>,
    /// The longest line since they stand in one.
    longest: f64,
    /// How late packets usually are although nothing of ours is before them.
    unrest: f64,
    /// Like `ceiling`, but not forgotten as soon as a little more went well.
    limit: f64,
    /// The most that was too much lately.
    top: f64,
    felt: Us,
    counts: u32,
}
impl Rate {
    pub fn new(mode: Mode, w: u32, h: u32, per_second: u32) -> Self {
        let mut rate = Self {
            mode,
            points: 1.,
            most_per_second: per_second.max(1),
            kbps: FIRST.into(),
            per_second: per_second.max(1),
            ceiling: f64::MAX,
            quick: true,
            cut: 0,
            grew: 0,
            // Until something is known it is better to be careful.
            loss: 0.03,
            usual: 0.,
            trial: None,
            counted: None,
            longer: 0.,
            stands: None,
            full: None,
            width: 0.,
            fits: None,
            longest: 0.,
            unrest: 0.,
            limit: 1e9,
            top: 0.,
            felt: 0,
            counts: 0,
        };
        rate.shape(mode, w, h, per_second);
        rate
    }
    /// The line takes another way, so nothing that was known of it holds any more.
    /// `narrow`: through somebody's relay, which seldom lets much through.
    pub fn changed(&mut self, narrow: bool) {
        (self.ceiling, self.quick, self.trial) = (f64::MAX, true, None);
        (self.longer, self.longest, self.stands, self.full) = (0., 0., None, None);
        (self.width, self.unrest, self.limit) = (0., 0., 1e9);
        self.top = 0.;
        self.fits = narrow.then_some(NARROW);
        self.kbps = self.kbps.min(if narrow { NARROW } else { FIRST.into() });
        self.pictures();
    }
    /// Another choice, another size, or another screen.
    pub fn shape(&mut self, mode: Mode, w: u32, h: u32, per_second: u32) {
        self.mode = mode;
        self.points = f64::from(w.max(16)) * f64::from(h.max(16));
        self.most_per_second = per_second.clamp(1, 1_000);
        self.per_second = self.most_per_second;
        self.kbps = self.kbps.min(self.most());
    }
    /// So many kbit/s give each point `bits` in every picture.
    fn worth(&self, bits: f64, per_second: u32) -> f64 {
        self.points * f64::from(per_second) * bits / 1000.
    }
    /// More than this is hardly seen.
    fn most(&self) -> f64 {
        let bits = if self.mode == Mode::Sharp { 0.25 } else { 0.15 };
        self.worth(bits, self.most_per_second).max(LEAST.into())
    }
    /// This long a line is too long, and this share of the line's width is
    /// used at most. The rest makes a picture arrive sooner.
    fn aims(&self) -> (f64, f64) {
        match self.mode {
            Mode::Game => (2_000., 0.5),
            Mode::Automatic => (4_000., 0.7),
            Mode::Sharp => (8_000., 0.85),
        }
    }
    pub fn feel(&mut self, now: Us, trip: Us, f: &Feel, load: Load) {
        self.count(now, f);
        let (long, share) = self.aims();
        // Only who sends more than fits makes a line. Far below that, something comes late
        // for other reasons, unless it is much and goes on.
        // Where it was too much once, that is known better than any width.
        let wide = self.fits.is_none()
            && load.kbps < f64::from(f.width) * 0.4
            && load.kbps < self.limit * 0.5;
        let usual = (long + self.unrest * 5.).min(UNREST as f64);
        let long = if wide { UNREST as f64 } else { usual };
        let queue = self.stood(now, f, load.busy, long, wide);
        let lasts = !wide || self.stands.is_some_and(|at| now >= at + LASTS);
        // How late things are when nothing of ours is in the way.
        let since = (now.saturating_sub(self.felt).min(100_000)) as f64;
        self.felt = now;
        // It may have become wider, which is believed slowly.
        self.limit = (self.limit * (1. + since / 15e6)).min(1e9);
        self.top *= 1. - since / 10e6;
        // Much less is sent than when it first was too much, all of it comes, and it is
        // late all the same: so that isn't because of us.
        let helpless = load.kbps < self.top * 0.6 && f64::from(f.kbps) > load.kbps * 0.8;
        if (wide || helpless) && load.kbps > 0. {
            let queue = f64::from(f.queue).min(UNREST as f64);
            self.unrest += (queue - self.unrest) * since / 5e5;
        }
        let sure = queue > STANDS as f64 && self.stands.is_some_and(|at| now >= at + SURE);
        if sure && f.kbps > 0 {
            let came = f64::from(f.kbps);
            self.fits = Some(self.fits.map_or(came, |fits| fits.min(came)));
        }
        self.width = f.width.into();
        if let Some(fits) = self.fits {
            self.width = if f.width > 0 {
                self.width.min(fits)
            } else {
                fits
            };
        }
        let again = trip + 60_000;
        let may = now >= self.cut + again;
        let full = queue > long && lasts;
        // Far less is sent than the line is wide and nothing stands in it, so a few lost
        // packets are chance, as on Wi-Fi. Sending less would only seem to help. Some lines
        // throw away what is too much without a line before, but that is a lot.
        let wide = self.width * 0.3 > self.kbps && self.stands.is_none();
        let lossy = self.loss > self.usual + if wide { 0.15 } else { 0.05 };
        if full && may {
            // Standing in line shows that it was too much, and by how much.
            let came = f64::from(f.kbps) * 0.85;
            self.ceiling = self.kbps;
            self.limit = self.kbps;
            self.top = self.top.max(self.kbps);
            // Far too long a line leaves no doubt about what fits.
            let least = if sure { 0. } else { 0.4 };
            self.kbps = (self.kbps * 0.85).min(came.max(self.kbps * least));
            (self.cut, self.grew, self.trial) = (now, now, None);
            self.quick = false;
        } else if may && let Some((before, sent, (due, lost))) = self.trial {
            // Enough has to be counted to tell.
            if due >= 150. || now >= self.cut + again + 600_000 {
                let loss = lost / due.max(1.);
                (self.trial, self.loss) = (None, loss);
                if loss < before * 0.35 {
                    // It helped, so that much is too much.
                    (self.ceiling, self.quick) = (sent, false);
                } else {
                    // A line that always loses some isn't helped by sending less.
                    self.usual = loss;
                    self.kbps = sent.min(self.most());
                }
            }
        } else if may && lossy {
            // Sends less to see whether less gets lost then.
            self.trial = Some((self.loss, self.kbps, (0., 0.)));
            self.kbps *= ((1. - self.loss) * 0.9).clamp(0.3, 0.65);
            (self.cut, self.grew) = (now, now);
        } else if self.trial.is_none() && queue < long / 2. && now >= self.grew + 50_000 {
            self.grew = now;
            // It may have become wider again.
            self.fits = self.fits.map(|f| f * 1.02).filter(|f| *f < 1e6);
            // Only what was really used says that more may fit. But where much more did, it
            // doesn't begin from nothing when the screen moves again.
            let known =
                wide && self.kbps < f64::from(FIRST).min(self.width * 0.2).min(self.limit * 0.5);
            if known || f64::from(f.kbps) > self.kbps * 0.4 {
                let near = !known && self.kbps > self.ceiling * 0.85;
                // Until it was too much for the first time, quickly.
                self.kbps *= match (near, self.quick || known) {
                    (true, _) => 1.01,
                    (_, true) => 1.2,
                    _ => 1.08,
                };
                if self.kbps > self.ceiling * 1.1 {
                    self.ceiling = f64::MAX;
                }
            }
        }
        let mut most = self.most();
        if self.width > 0. {
            // Below what looks good nothing is given up only to arrive sooner. But
            // more than fits never arrives.
            let good = self.worth(0.05, self.per_second).min(self.width * 0.85);
            most = most.min((self.width * share).max(good));
        }
        self.kbps = self.kbps.min(most).max(LEAST.into());
        self.pictures();
    }
    /// Since when packets stand in line, if they do.
    pub fn stands(&self) -> Option<Us> {
        self.stands
    }
    /// They took as long although nothing was before them. So there is no line: the way
    /// became longer. Whether that is so.
    pub fn longer(&mut self, now: Us, f: &Feel) -> bool {
        if f64::from(f.queue) - self.longer < self.longest * 0.7 {
            // Much less than before, so there was one, and more is to be done about it.
            self.stands = Some(now);
            self.longest = 0.;
            return false;
        }
        (self.longer, self.fits) = (f.queue.into(), None);
        self.stands = Some(now);
        true
    }
    /// How long packets stand in line.
    fn stood(&mut self, now: Us, f: &Feel, busy: bool, long: f64, wide: bool) -> f64 {
        self.longer = self.longer.min(f.queue.into());
        let queue = match busy || !wide {
            true => f64::from(f.queue) - self.longer,
            false => 0.,
        };
        self.stands = (queue > long).then(|| self.stands.unwrap_or(now));
        self.longest = if self.stands.is_some() {
            self.longest.max(queue)
        } else {
            0.
        };
        // Wi-Fi holds everything up for a moment now and then. That is no full line.
        if self.stands.is_some_and(|since| now >= since + 150_000) {
            self.full = Some(now);
        }
        queue
    }
    /// How long so many bytes take when they leave as quickly as the line may take
    /// them. Not quicker, as much of a picture gets lost when the narrowest place has
    /// no room for all of it. `whole`: it begins anew or mends a break, so it is large
    /// and nothing goes on without it. Then not even a little more than fits.
    pub fn takes(&self, bytes: usize, whole: bool) -> Us {
        let kbps = match (self.width > 0., whole) {
            (true, true) => self.width * 0.9,
            // A little more, or it would never show that more fits.
            (true, false) => (self.width * 1.5).max(self.kbps * 1.5),
            (false, _) if self.fits.is_some() => self.kbps * 1.5,
            (false, _) => self.kbps.max(FIRST.into()),
        };
        (bytes as f64 * 8_000. / kbps.max(LEAST.into())) as Us
    }
    fn count(&mut self, now: Us, f: &Feel) {
        let Some((since, due, came)) = self.counted else {
            self.counted = Some((now, f.due, f.came));
            return;
        };
        let (d, c) = (f.due.wrapping_sub(due), f.came.wrapping_sub(came));
        // An old one that came late.
        if d > u32::MAX / 2 || now < since + 50_000 || d < 30 {
            return;
        }
        self.counted = Some((now, f.due, f.came));
        let lost = f64::from(d.saturating_sub(c));
        // Not what was already on its way.
        if now >= self.cut + 60_000
            && let Some((.., all)) = &mut self.trial
        {
            *all = (all.0 + f64::from(d), all.1 + lost);
        }
        let loss = lost / f64::from(d);
        // Worse counts at once, better only after a while, but for the guess at the start.
        self.counts = self.counts.saturating_add(1);
        let better = (1. / f64::from(self.counts + 1)).max(0.05);
        self.loss += (loss - self.loss) * if loss > self.loss { 0.4 } else { better };
        self.usual = self.usual.min(self.loss);
    }
    /// `Game` gives up sharpness before speed, `Sharp` the other way round.
    fn pictures(&mut self) {
        let need = match self.mode {
            Mode::Game => 0.012,
            Mode::Automatic => 0.03,
            Mode::Sharp => 0.08,
        };
        // Never fewer than 5, if the screen has that many.
        let steps = [1, 2, 4, 8, 16].map(|by| (self.most_per_second / by).max(5));
        let steps = steps.map(|s| s.min(self.most_per_second));
        let at = steps
            .iter()
            .position(|s| *s == self.per_second)
            .unwrap_or(0);
        // Fewer than a quarter only if there is no other way.
        let need = |at: usize| if at < 2 { need } else { 0.012 };
        if at < 4 && self.kbps < self.worth(need(at), steps[at]) {
            self.per_second = steps[at + 1];
        } else if at > 0 && self.kbps > self.worth(need(at - 1), steps[at - 1]) * 1.3 {
            self.per_second = steps[at - 1];
        }
    }
    pub(crate) fn tells(&self) -> String {
        format!(
            "{} kbit/s of {}, {}/s, uneven {} us, limit {}, lost {:.1} %, usually {:.1}{}{}",
            self.kbps as u32,
            self.width as u32,
            self.per_second,
            self.unrest as u32,
            self.fits.unwrap_or(self.limit) as u32,
            self.loss * 100.,
            self.usual * 100.,
            if self.stands.is_some() {
                ", stands"
            } else {
                ""
            },
            if self.trial.is_some() {
                ", tries less"
            } else {
                ""
            },
        )
    }
    /// How much gets lost that spare packets help against. When the line is full it
    /// throws packets away, and more of them would only keep it full.
    pub fn chance(&self, now: Us) -> f64 {
        let full = self.full.is_some_and(|at| now < at + FULL);
        if full {
            self.loss.min(self.usual + 0.03)
        } else {
            self.loss
        }
    }
    pub fn loss(&self) -> f64 {
        self.loss
    }
    pub fn kbps(&self) -> u32 {
        self.kbps as u32
    }
    pub fn per_second(&self) -> u32 {
        self.per_second
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Us = 1_000;
    /// A line that takes `takes` kbit/s and loses some, felt every 10 ms.
    struct Line {
        rate: Rate,
        now: Us,
        queue: f64,
        due: f64,
        came: f64,
    }
    impl Line {
        fn new(mode: Mode) -> Self {
            let rate = Rate::new(mode, 2560, 1440, 120);
            Self {
                rate,
                now: 0,
                queue: 0.,
                due: 0.,
                came: 0.,
            }
        }
        fn run(&mut self, seconds: u64, takes: f64, lost: f64) -> f64 {
            let mut longest = 0f64;
            for step in 0..seconds * 100 {
                self.now += 10 * MS;
                let kbps = f64::from(self.rate.kbps());
                self.queue = (self.queue + (kbps / takes - 1.) * 10_000.).max(0.);
                let packets = kbps * 10. / 8. / 1200.;
                self.due += packets;
                self.came += packets * (1. - lost);
                let f = Feel {
                    due: self.due as u32,
                    came: self.came as u32,
                    queue: self.queue as u32,
                    width: takes as u32,
                    kbps: kbps.min(takes) as u32,
                    ..Default::default()
                };
                let load = Load { kbps, busy: true };
                self.rate.feel(self.now, 20 * MS, &f, load);
                if step > seconds * 50 {
                    longest = longest.max(self.queue);
                }
            }
            longest
        }
    }
    #[test]
    fn a_wide_line_is_used_and_a_narrow_one_never_fills_up() {
        let mut l = Line::new(Mode::Game);
        l.run(5, 1_000_000., 0.);
        assert_eq!(l.rate.kbps(), l.rate.most() as u32);
        assert_eq!(l.rate.per_second(), 120);
        // It becomes narrow all of a sudden, then wide again.
        let longest = l.run(10, 12_000., 0.);
        assert!(longest < 8_000., "{longest} us in line");
        assert!(
            (5_000..13_000).contains(&l.rate.kbps()),
            "{}",
            l.rate.kbps()
        );
        l.run(10, 300_000., 0.);
        assert!(l.rate.kbps() > 50_000, "{}", l.rate.kbps());
    }
    #[test]
    fn a_line_that_always_loses_some_keeps_its_picture() {
        for lost in [0.01, 0.05, 0.1] {
            let mut l = Line::new(Mode::Automatic);
            l.run(20, 200_000., lost);
            assert!(l.rate.kbps() > 40_000, "{lost}: {}", l.rate.kbps());
            assert!((l.rate.loss() - lost).abs() < 0.02, "{}", l.rate.loss());
        }
    }
    #[test]
    fn a_game_stays_quick_and_text_stays_sharp() {
        let at = |mode| {
            let mut l = Line::new(mode);
            l.run(10, 10_000., 0.);
            l.rate.per_second()
        };
        assert_eq!(at(Mode::Game), 120);
        assert!(at(Mode::Sharp) < 60);
    }
    #[test]
    fn late_packets_are_no_line_but_a_line_is() {
        let mut ear = Ear::default();
        let hear = |ear: &mut Ear, n: u32, wait: &dyn Fn(u32) -> Us| {
            let sent = 5_000_000 + Us::from(n) * 8_333;
            for p in 0..20 {
                ear.heard(sent + 700 + wait(n) + p * 100, sent, n, 1250);
            }
        };
        (1..200).for_each(|n| hear(&mut ear, n, &|n| Us::from(n % 4) * 3_000));
        assert_eq!(ear.queue(), 0);
        assert!((95_000..=106_000).contains(&ear.width()), "{}", ear.width());
        (200..230).for_each(|n| hear(&mut ear, n, &|_| 6_000));
        assert!((5_900..=6_000).contains(&ear.queue()), "{}", ear.queue());
        let now = 5_000_000 + 229 * 8_333 + 8_000;
        assert!(
            (20_000..28_000).contains(&ear.kbps(now)),
            "{}",
            ear.kbps(now)
        );
    }
    /// A full line throws packets away. Answered with more spare ones it stays full.
    #[test]
    fn what_a_full_line_throws_away_is_not_answered_with_more() {
        let lost = |queue| {
            let mut r = Rate::new(Mode::Game, 1920, 1080, 60);
            for i in 1..200u32 {
                let f = Feel {
                    due: i * 10,
                    came: i * 7,
                    queue,
                    width: 5_000,
                    kbps: 5_000,
                    ..Default::default()
                };
                let load = Load {
                    kbps: 7_000.,
                    busy: true,
                };
                r.feel(Us::from(i) * 10 * MS, 40 * MS, &f, load);
            }
            assert!(r.loss() > 0.25, "{}", r.loss());
            r.chance(2_000 * MS)
        };
        assert!(lost(30_000) < 0.05, "{}", lost(30_000));
        // On one that is free it is chance, and there they help.
        assert!(lost(0) > 0.25, "{}", lost(0));
    }
}
