//! While somebody talks, files make room. A voice needs very little, but it
//! needs it now, and a file transfer fills every queue on the way.
//!
//! The two have connections of their own, so QUIC cannot put one before the
//! other. Instead every connection's congestion controller is put behind the
//! [`Lane`]: no call, and it decides alone, as ever; a call, and it may not
//! have more under way than the lane allows. The lane allows little at first,
//! more as long as the voice's round trip stays as short as it was then, and
//! less again as soon as it grows.
use super::*;
use noq_proto::{
    RttEstimator,
    congestion::{Bbr3Config, Controller, ControllerFactory, ControllerMetrics, CubicConfig},
};
use std::{any::Any, sync::atomic::AtomicU64};

/// What one connection may always have under way. The voice's own connection
/// is behind the lane as well, and needs far less.
const LEAST: u64 = 16 << 10;
/// And this much even if its own controller says less. After heavy loss that
/// falls to two packets a round trip, which is less than a voice says in one
/// over a slow way, and a voice cannot speak slower. It is bounded: about half
/// a second of voice.
const SPEAKS: u64 = 8 << 10;
/// More than any connection uses.
const MOST: u64 = 1 << 30;
/// A round trip longer by this is a queue.
const QUEUE: f64 = 0.030;
/// How long only the least is allowed: queues empty, and what the way takes
/// without them is seen.
const QUIET: u32 = 10;

/// See the top of this file.
#[derive(Debug, Default)]
pub struct Lane {
    /// Bytes under way for each connection. Zero while nobody talks.
    most: AtomicU64,
    feel: Mutex<Feel>,
}
#[derive(Debug, Default)]
struct Feel {
    ticks: u32,
    /// The round trip of late, and at its best, in seconds.
    now: f64,
    best: f64,
}
impl Lane {
    /// Somebody talks from now on.
    pub fn begin(&self) {
        *self.feel.lock().unwrap() = Feel::default();
        self.most.store(LEAST, Ordering::Relaxed);
    }
    pub fn end(&self) {
        self.most.store(0, Ordering::Relaxed);
    }
    /// Said ten times a second while somebody talks: the voice's round trip.
    pub fn feel(&self, trip: Duration) {
        let most = self.most.load(Ordering::Relaxed);
        let trip = trip.as_secs_f64();
        let mut f = self.feel.lock().unwrap();
        f.ticks += 1;
        f.now = match f.ticks {
            1 => trip,
            _ => f.now * 0.8 + trip * 0.2,
        };
        if f.ticks <= QUIET {
            f.best = f.now;
            return;
        }
        // The way itself may have become longer, so the best is slowly forgotten.
        f.best = (f.best + 0.000_05).min(f.now);
        let queue = f.now - f.best;
        let next = if queue > QUEUE {
            most * 3 / 4
        } else if queue < QUEUE / 2. {
            most + most / 8
        } else {
            most
        };
        if most > 0 {
            self.most.store(next.clamp(LEAST, MOST), Ordering::Relaxed);
        }
    }
    /// The voice's round trip of late, in ms.
    #[cfg(test)]
    pub(super) fn trip_ms(&self) -> u32 {
        (self.feel.lock().unwrap().now * 1000.) as u32
    }
    fn window(&self, own: u64) -> u64 {
        match self.most.load(Ordering::Relaxed) {
            0 => own,
            most => own.max(SPEAKS).min(most),
        }
    }
    /// The controller for `pace`, behind this lane.
    pub(crate) fn behind(
        self: &Arc<Self>,
        pace: lab::Pace,
    ) -> Arc<dyn ControllerFactory + Send + Sync> {
        Arc::new(Factory {
            lane: self.clone(),
            pace,
        })
    }
}
struct Factory {
    lane: Arc<Lane>,
    pace: lab::Pace,
}
impl ControllerFactory for Factory {
    fn build(self: Arc<Self>, now: Instant, mtu: u16) -> Box<dyn Controller> {
        Box::new(Behind {
            lane: self.lane.clone(),
            own: match self.pace {
                lab::Pace::Cubic => Arc::new(CubicConfig::default()).build(now, mtu),
                lab::Pace::Bbr3 => Arc::new(Bbr3Config::default()).build(now, mtu),
            },
        })
    }
}
#[derive(Debug)]
struct Behind {
    lane: Arc<Lane>,
    own: Box<dyn Controller>,
}
/// Everything is the controller's own, but for the window.
impl Controller for Behind {
    fn on_sent(&mut self, now: Instant, bytes: u64, largest_pn: u64) {
        self.own.on_sent(now, bytes, largest_pn);
    }
    fn on_packet_sent(&mut self, now: Instant, bytes: u16, pn: u64) {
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
        // Held back by the lane, it learns nothing about what the way can take.
        let held = self.lane.window(u64::MAX) < self.own.window();
        self.own
            .on_ack(now, sent, bytes, pn, app_limited || held, rtt);
    }
    fn on_end_acks(&mut self, now: Instant, in_flight: u64, app_limited: bool, pn: Option<u64>) {
        let held = self.lane.window(u64::MAX) < self.own.window();
        self.own
            .on_end_acks(now, in_flight, app_limited || held, pn);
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
        self.own.on_congestion_event(
            now,
            sent,
            is_persistent_congestion,
            is_ecn,
            lost_bytes,
            largest_lost_pn,
        );
    }
    fn on_packet_lost(&mut self, lost_bytes: u16, pn: u64, now: Instant) {
        self.own.on_packet_lost(lost_bytes, pn, now);
    }
    fn on_spurious_congestion_event(&mut self) {
        self.own.on_spurious_congestion_event();
    }
    fn on_mtu_update(&mut self, new_mtu: u16) {
        self.own.on_mtu_update(new_mtu);
    }
    fn on_ack_frequency_update(&mut self, threshold: u64, delay: Duration) {
        self.own.on_ack_frequency_update(threshold, delay);
    }
    fn window(&self) -> u64 {
        self.lane.window(self.own.window())
    }
    fn metrics(&self) -> ControllerMetrics {
        let mut m = self.own.metrics();
        m.congestion_window = self.window();
        m
    }
    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Behind {
            lane: self.lane.clone(),
            own: self.own.clone_box(),
        })
    }
    fn initial_window(&self) -> u64 {
        self.own.initial_window()
    }
    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self.own.into_any()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_have_everything_until_somebody_talks_and_again_after() {
        let lane = Arc::new(Lane::default());
        let own = Arc::new(CubicConfig::default()).build(Instant::now(), 1200);
        let behind = lane.behind(lab::Pace::Cubic).build(Instant::now(), 1200);
        assert_eq!(behind.window(), own.window());
        lane.feel(Duration::from_millis(500));
        assert_eq!(lane.window(MOST), MOST, "nobody talks");
        lane.begin();
        assert_eq!(lane.window(MOST), LEAST);
        assert_eq!(lane.window(12_000), 12_000, "no more than its own");
        assert_eq!(lane.window(2400), SPEAKS, "but enough for a voice");
        // A free way: more and more.
        for _ in 0..80 {
            lane.feel(Duration::from_millis(20));
        }
        let much = lane.window(MOST);
        assert!(much > 1 << 20, "{much}");
        // A queue: less at once.
        for _ in 0..60 {
            lane.feel(Duration::from_millis(200));
        }
        assert!(lane.window(MOST) < much / 100, "{}", lane.window(MOST));
        lane.end();
        assert_eq!(lane.window(MOST), MOST);
    }
}
