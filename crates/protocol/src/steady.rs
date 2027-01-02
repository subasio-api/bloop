//! Lost is not full. Cubic takes every lost packet for a full line and sends a
//! third less. On Wi-Fi, campus networks and phones packets get lost in the air
//! all the time, so it ends up sending next to nothing on a wide, empty line.
//!
//! This stands before Cubic and passes on only what says that the line is full:
//! - packets wait somewhere on the way, seen from the quickest of each round trip;
//! - or more is lost than such lines lose by themselves. What a line loses whatever
//!   is sent is learnt: when sending much less doesn't make it lose less, it wasn't
//!   because of us.
//!
//! Cubic also climbs by the clock. On a wide line around the world it needs minutes to
//! fill it. So this looks for itself as well, once in each round trip: while nothing
//! waits on the way it takes more, and it rests just at what the line holds. The larger
//! of the two counts. That way a line is full after seconds. Where Cubic is ahead, a long
//! queue can still build up as with any other program; sending less there would leave the
//! line to them.
#[cfg(target_family = "wasm")]
use n0_future::time::Instant;
use noq_proto::{
    RttEstimator,
    congestion::{Controller, ControllerFactory, ControllerMetrics, CubicConfig},
};
#[cfg(not(target_family = "wasm"))]
use std::time::Instant;
use std::{any::Any, sync::Arc, time::Duration};

/// Packets that overtake others on the way are not lost. Phone networks and busy Wi-Fi do
/// that a lot, and on a wide line hundreds overtake one. So not three later ones decide, as
/// usual, but most of a round trip. The library knows the trip only from the quickest packets,
/// so with half of one many that were just late counted as lost. Much longer, and a line that
/// does lose a lot waits for what has to be sent again.
pub const OVERTAKES: u32 = 1000;
pub const LATE: f32 = 1.75;

/// Lost by chance on any line, as a share of what is sent.
const CHANCE: f64 = 0.03;
/// A few at once are chance too, however little is sent.
const FEW: f64 = 3.;
/// A line that loses more than this is treated as full, whatever was learnt.
const WORST: f64 = 0.15;
/// The quickest round trip is forgotten after one to two of these: the way may
/// have become longer.
const REMEMBERS: Duration = Duration::from_secs(15);
/// So many bytes under way are a lot.
const WIDE: u64 = 2_000_000;
/// Packets that may be under way before anything is known, spread over a round trip.
const FIRST: u64 = 64;
/// And never fewer, however full the line is.
const LEAST: u64 = 32;
/// More is never under way: 1 Gbit/s once around the world and back.
const MOST: u64 = 64 << 20;
/// Versions before 1.2 end a connection once more than 1024 pieces of a file are missing at
/// the same time. So many may be, counting what is lost until it is sent again.
const MISSING: f64 = 400.;
/// How much faster than the line packets may leave, so that a late clock takes nothing away.
const PACE: f64 = 2.;
/// Packets needed to say what a line loses by itself.
const ENOUGH: f64 = 200.;

#[derive(Debug, Default)]
pub struct SteadyConfig;
impl ControllerFactory for SteadyConfig {
    fn build(self: Arc<Self>, now: Instant, mtu: u16) -> Box<dyn Controller> {
        Box::new(Steady::new(now, mtu))
    }
}

/// What became of the packets of about one round trip.
#[derive(Clone, Copy, Debug)]
struct Round {
    from: Instant,
    came: f64,
    lost: f64,
    quickest: Duration,
    /// All trips together.
    trips: Duration,
    bytes: u64,
    seen: u32,
    /// There was less to send than it was allowed.
    idle: bool,
}
impl Round {
    fn new(from: Instant) -> Self {
        Self {
            from,
            came: 0.,
            lost: 0.,
            quickest: Duration::MAX,
            trips: Duration::ZERO,
            bytes: 0,
            seen: 0,
            idle: false,
        }
    }
    /// How much longer than the quickest the others took, in seconds.
    fn uneven(&self) -> f64 {
        if self.seen == 0 {
            return 0.;
        }
        let usual = self.trips.as_secs_f64() / f64::from(self.seen);
        (usual - self.quickest.as_secs_f64()).max(0.)
    }
}
/// It sends less since a moment ago, to see whether less is lost.
#[derive(Clone, Copy, Debug)]
struct Try {
    share: f64,
    came: f64,
    lost: f64,
    /// Enough was sent to tell: up to this packet, known since then. Which of them were lost
    /// is known later than which of them came.
    till: Option<(u64, Instant)>,
}
impl Try {
    fn counts(&self, pn: u64) -> bool {
        self.till.is_none_or(|(last, _)| pn <= last)
    }
}
#[derive(Debug)]
struct Steady {
    own: Box<dyn Controller>,
    /// The last packet sent, and the last one before it was told to send less.
    /// What was sent before says nothing about now.
    sent: u64,
    asked: u64,
    /// The quickest round trip of this span and of the one before.
    quickest: [Duration; 2],
    turned: Instant,
    round: Round,
    before: Round,
    trip: Duration,
    /// How much longer than the quickest packet of a round the others take, in seconds,
    /// while nothing waits. A phone network hands them over unevenly.
    uneven: f64,
    tried: Option<Try>,
    /// What this line loses by itself.
    own_loss: f64,
    mtu: u64,
    /// What may be under way while nothing waits anywhere. See [`Steady::widens`].
    wide: u64,
    /// No more than this, see [`MISSING`].
    most: u64,
    /// What the line held when it was last full, or zero.
    full_at: u64,
    /// That was seen from packets that waited, so it is certain.
    waited: bool,
    /// Rounds in a row in which it went past where the line was full.
    climbs: u32,
    /// Cubic's own start was ended.
    told: bool,
    /// Rounds in which it stays as it is.
    rests: u32,
    /// The share lost lately.
    loses: f64,
    /// Bytes a second that arrived in the last rounds.
    carried: [f64; 3],
}
impl Steady {
    fn new(now: Instant, mtu: u16) -> Self {
        Self {
            own: Arc::new(CubicConfig::default()).build(now, mtu),
            sent: 0,
            asked: 0,
            quickest: [Duration::MAX; 2],
            turned: now,
            round: Round::new(now),
            before: Round::new(now),
            trip: Duration::ZERO,
            uneven: 0.,
            tried: None,
            own_loss: 0.,
            mtu: mtu.into(),
            wide: FIRST * u64::from(mtu),
            most: MOST,
            full_at: 0,
            waited: false,
            told: false,
            climbs: 0,
            rests: 0,
            loses: 0.,
            carried: [0.; 3],
        }
    }
    fn best(&self) -> Duration {
        self.quickest[0].min(self.quickest[1])
    }
    /// By how much a round trip was longer than it has to be. Of a few packets that come
    /// unevenly even the quickest is late by chance, the less the more there are.
    fn over(&self, round: &Round) -> Duration {
        let chance = self.uneven.max(round.uneven() / 2.) * 6. / f64::from(round.seen.max(6));
        (round.quickest.saturating_sub(self.best())).saturating_sub(Duration::from_secs_f64(chance))
    }
    /// A share of the quickest trip, within limits in ms.
    fn part(&self, share: f64, least: u64, most: u64) -> Duration {
        let part = self.best().min(Duration::from_secs(10)).mul_f64(share);
        part.clamp(Duration::from_millis(least), Duration::from_millis(most))
    }
    /// What the line holds: what it carries in its quickest trip, and in the time that
    /// packets are late there anyway. Everywhere answers come a little late and in groups, and
    /// without that it would be empty at times.
    fn holds(&self) -> u64 {
        if self.best() == Duration::MAX {
            return 0;
        }
        let best = self.best().as_secs_f64();
        let trip = best * 1.08 + self.uneven.min(best).max(0.005);
        (self.carried.iter().copied().fold(0., f64::max) * trip) as u64
    }
    /// The round that is under way counts as well, once there is enough of it. At the end of a
    /// start it is the only one that saw the whole line, and with the one before it only three
    /// quarters of the line were used for a long time.
    fn sees(&mut self, now: Instant) {
        let took = now.duration_since(self.round.from);
        let enough = self.trip.mul_f64(0.3).max(Duration::from_millis(10));
        let carried = self.round.bytes as f64 / took.as_secs_f64().max(0.001);
        if took > enough && self.round.seen > 30 && carried > self.carried[2] {
            self.carried.rotate_left(1);
            self.carried[2] = carried;
        }
    }
    /// It was full with this much under way.
    fn stays(&mut self, full: u64, rests: u32) {
        self.full_at = full.max(LEAST * self.mtu);
        self.wide = self.full_at;
        (self.rests, self.climbs) = (rests, 0);
    }
    /// Once for each round trip. Cubic climbs by the clock, which takes minutes on a wide
    /// line around the world. This looks instead: as long as nothing waits on the way
    /// there is room, and it takes more at once.
    fn widens(&mut self, last: &Round, now: Instant) {
        let took = now.duration_since(last.from).as_secs_f64();
        if last.bytes == 0 || took <= 0. {
            return;
        }
        let carried = last.bytes as f64 / took;
        if !last.idle || carried > self.carried[2] {
            self.carried.rotate_left(1);
            self.carried[2] = carried;
        }
        let share = (last.lost / (last.lost + last.came).max(1.)).max(self.own_loss);
        self.most = match share > 0. {
            true => ((MISSING / share) as u64 * self.mtu).clamp(LEAST * self.mtu, MOST),
            false => MOST,
        };
        // Did the last step only make it lose more? Then it was full before it.
        let all = last.lost + last.came;
        let worse = last.lost > FEW + all * (self.loses * 2. + 0.005);
        self.loses += (last.lost / all.max(1.) - self.loses) / 8.;
        let over = self.over(last);
        // A queue that grows looks uneven as well, so it is believed slowly.
        let uneven = last.uneven() - self.uneven;
        if uneven < 0. {
            self.uneven += uneven / 2.;
        } else if over <= self.part(0.12, 2, 15) {
            self.uneven += uneven / 8.;
        }
        if over > self.part(0.5, 8, 40) {
            // Not lost yet, but it will be, and everything else waits behind it.
            self.waited = true;
            self.stays(self.holds(), 4);
        } else if worse && self.full_at != 0 && self.wide > self.full_at {
            self.stays(self.full_at, 8);
        } else if self.rests > 0 {
            self.rests -= 1;
        } else if over > self.part(0.12, 2, 15) {
            self.climbs = 0;
        } else if !last.idle {
            let more = match self.full_at {
                // Twice as much each time throws away as much as the line holds before it
                // is noticed. On a wide one that is thousands of packets.
                0 if self.wide < WIDE => 2.,
                0 => 1.3,
                full if self.wide < full * 9 / 10 => 1.5,
                // More that is under way but doesn't arrive any faster only waits.
                _ if self.holds() < self.wide / 5 * 4 => 1.,
                // What is seen is a round trip old, so here it feels its way.
                _ => {
                    // Slowly at first. Once it has gone on for a while there is a lot of room.
                    self.rests = u32::from(self.climbs < 3);
                    self.climbs += 1;
                    1. + (0.02 * f64::from(1 << self.climbs.min(6))).min(0.25)
                }
            };
            self.wide = ((self.wide as f64 * more) as u64).min(self.most);
        }
    }
    /// At the start both double. Cubic would until a good part of it is thrown away; here
    /// that ends at the first sign that something waits, or once it is a lot.
    fn starts(&mut self, now: Instant, sent: Instant, pn: u64) {
        if self.full_at != 0 {
            return;
        }
        let cubic = self.own.window();
        if self.round.seen >= 12 && self.over(&self.round) > self.part(0.125, 4, 16) {
            self.waited = true;
            self.stays(self.holds().max(self.window() / 2), 2);
            self.asked = self.sent;
        } else if !self.told && cubic > 2 * WIDE {
            self.wide = self.wide.max(cubic);
        } else {
            return;
        }
        if !self.told {
            self.told = true;
            self.own.on_congestion_event(now, sent, false, false, 0, pn);
        }
    }
    /// Bytes a second that packets leave with. By itself the library waits for its clock after
    /// each 2 ms' worth, and what the clock is late is lost: on Windows a third of the line
    /// stayed empty. What may be under way is limited all the same, so this only decides how
    /// evenly it leaves.
    fn pace(&self) -> Option<u64> {
        let trip = self.trip.as_secs_f64();
        (trip > 0.).then(|| (self.window() as f64 / trip * PACE) as u64)
    }
    fn waits(&self) -> bool {
        let now = self.round.quickest.min(self.before.quickest);
        now != Duration::MAX && now > self.best() + self.part(0.5, 8, 40)
    }
    fn full(&mut self) -> bool {
        if self.waits() {
            self.tried = None;
            self.waited = true;
            return true;
        }
        let lost = self.round.lost + self.before.lost;
        let all = lost + self.round.came + self.before.came;
        let usual = (self.own_loss * 1.5 + CHANCE).min(WORST);
        if lost <= FEW + all * usual {
            return false;
        }
        // Still finding out. Asking anew each time would never end on a bad line.
        if let Some(t) = &self.tried
            && lost / all < (t.share * 2.).max(WORST)
        {
            return false;
        }
        self.tried = Some(Try {
            share: lost / all,
            came: 0.,
            lost: 0.,
            till: None,
        });
        true
    }
    /// Sending less: did it help?
    fn learn(&mut self, now: Instant) {
        let Some(t) = self.tried else { return };
        let Some((_, since)) = t.till else { return };
        if now.duration_since(since) < self.trip.mul_f32(LATE - 0.9) {
            return;
        }
        let all = t.came + t.lost;
        let share = t.lost / all;
        self.own_loss = if share > t.share * 0.5 {
            // So it wasn't full then, and where it is isn't known.
            self.rests = 0;
            if !self.waited {
                self.full_at = 0;
            }
            share.max(self.own_loss)
        } else {
            self.own_loss.min(share)
        };
        self.tried = None;
    }
}
impl Controller for Steady {
    fn on_sent(&mut self, now: Instant, bytes: u64, largest_pn: u64) {
        self.own.on_sent(now, bytes, largest_pn);
    }
    fn on_packet_sent(&mut self, now: Instant, bytes: u16, pn: u64) {
        self.sent = self.sent.max(pn);
        self.own.on_packet_sent(now, bytes, pn);
    }
    fn on_cwnd_limited(&mut self) {
        self.own.on_cwnd_limited();
    }
    fn on_ack(
        &mut self,
        now: Instant,
        sent: Instant,
        bytes: u64,
        pn: u64,
        app_limited: bool,
        rtt: &RttEstimator,
    ) {
        if now.duration_since(self.turned) > REMEMBERS {
            self.quickest = [Duration::MAX, self.quickest[0]];
            self.turned = now;
        }
        if now.duration_since(self.round.from) > self.trip.max(Duration::from_millis(10)) {
            self.before = std::mem::replace(&mut self.round, Round::new(now));
            let last = self.before;
            self.widens(&last, now);
        }
        let trip = now.saturating_duration_since(sent);
        self.trip = rtt.get();
        self.quickest[0] = self.quickest[0].min(trip);
        self.round.quickest = self.round.quickest.min(trip);
        self.round.trips += trip;
        self.round.bytes += bytes;
        self.round.idle |= app_limited;
        self.round.seen += 1;
        self.starts(now, sent, pn);
        if pn > self.asked {
            self.round.came += 1.;
            if let Some(t) = &mut self.tried
                && t.counts(pn)
            {
                t.came += 1.;
                if t.till.is_none() && t.came + t.lost >= ENOUGH {
                    t.till = Some((pn, now));
                }
            }
            self.learn(now);
        }
        self.own.on_ack(now, sent, bytes, pn, app_limited, rtt);
    }
    fn on_end_acks(&mut self, now: Instant, in_flight: u64, app_limited: bool, pn: Option<u64>) {
        self.own.on_end_acks(now, in_flight, app_limited, pn);
    }
    fn on_packet_lost(&mut self, lost_bytes: u16, pn: u64, now: Instant) {
        if pn > self.asked {
            self.round.lost += 1.;
            if let Some(t) = &mut self.tried
                && t.counts(pn)
            {
                t.lost += 1.;
            }
        }
        self.own.on_packet_lost(lost_bytes, pn, now);
    }
    fn on_congestion_event(
        &mut self,
        now: Instant,
        sent: Instant,
        is_persistent_congestion: bool,
        is_ecn: bool,
        lost_bytes: u64,
        largest_lost_pn: u64,
    ) {
        if !is_persistent_congestion && !is_ecn && (largest_lost_pn <= self.asked || !self.full()) {
            return;
        }
        self.sees(now);
        if is_persistent_congestion {
            // Nothing came for a while, so the way is gone or has become another one. What is
            // known about it says nothing any more, and it begins anew.
            self.wide = LEAST * self.mtu;
            self.carried = [0.; 3];
            (self.full_at, self.waited) = (0, false);
            (self.rests, self.climbs) = (0, 0);
        } else {
            let held = match self.waits() {
                true => self.holds(),
                // Nothing could wait there, so all that is too much gets lost.
                false => self.holds() / 10 * 9,
            };
            self.stays(held, if self.full_at == 0 { 2 } else { 3 });
        }
        self.told = true;
        self.asked = self.sent;
        self.round = Round::new(now);
        self.before = self.round;
        self.own.on_congestion_event(
            now,
            sent,
            is_persistent_congestion,
            is_ecn,
            lost_bytes,
            largest_lost_pn,
        );
    }
    fn on_spurious_congestion_event(&mut self) {
        self.own.on_spurious_congestion_event();
    }
    fn on_mtu_update(&mut self, new_mtu: u16) {
        self.mtu = new_mtu.into();
        self.own.on_mtu_update(new_mtu);
    }
    fn on_ack_frequency_update(&mut self, threshold: u64, delay: Duration) {
        self.own.on_ack_frequency_update(threshold, delay);
    }
    fn window(&self) -> u64 {
        self.own.window().max(self.wide).min(self.most)
    }
    fn metrics(&self) -> ControllerMetrics {
        let mut m = self.own.metrics();
        m.congestion_window = self.window();
        m.pacing_rate = self.pace();
        m
    }
    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Self {
            own: self.own.clone_box(),
            ..*self
        })
    }
    fn initial_window(&self) -> u64 {
        self.own.initial_window().max(FIRST * self.mtu)
    }
    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self.own.into_any()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The network library gives out what 2 ms are worth and then waits. Whoever wakes it
    /// does so a millisecond or two late, which must not make it send less than it may.
    #[test]
    fn a_clock_that_wakes_late_takes_nothing_away() {
        for (window, trip) in [(1_200_000, 86), (4_000_000, 180), (600_000, 20)] {
            let mut c = Steady::new(Instant::now(), 1452);
            assert!(c.metrics().pacing_rate.is_none(), "nothing is known yet");
            (c.wide, c.trip) = (window, Duration::from_millis(trip));
            // Bytes a millisecond.
            let fair = window as f64 / trip as f64;
            let rate = (c.metrics().pacing_rate).map_or(fair * 1.25, |r| r as f64 / 1000.);
            let burst = rate * 2.;
            // Emptied at once, then waited for, and 1.5 ms late.
            let gives = burst / (burst / rate + 1.5);
            assert!(gives >= fair, "{gives:.0} of {fair:.0} bytes a ms");
            assert!(rate <= fair * 2.5, "nor all of it at once");
        }
    }
}
