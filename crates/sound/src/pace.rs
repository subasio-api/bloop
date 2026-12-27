//! What the thread of a call does when, without any device or clock of its own.
use std::time::{Duration, Instant};
use voice::TIME;

/// How long a missing device is left alone after a try.
const AGAIN: Duration = Duration::from_secs(1);

/// The silence that is said while there is no microphone.
#[derive(Default)]
pub struct Silence {
    /// Only while there is none.
    next: Option<Instant>,
}
impl Silence {
    /// Whether to say one silent frame now.
    pub fn due(&mut self, mic: bool, now: Instant) -> bool {
        if mic {
            self.next = None;
            return false;
        }
        let next = self.next.get_or_insert(now + TIME);
        if now < *next {
            return false;
        }
        // A little late, the beat is kept. What was missed is never made up for.
        *next += TIME;
        if *next <= now {
            *next = now + TIME;
        }
        true
    }
}

/// When to try to open a missing device.
pub struct Retry {
    next: Instant,
}
impl Retry {
    /// It was tried just now.
    pub fn new(now: Instant) -> Self {
        Self { next: now + AGAIN }
    }
    pub fn due(&self, missing: bool, now: Instant) -> bool {
        missing && now >= self.next
    }
    /// A try ended, whatever came of it. Counted from here, since a try may
    /// itself take long.
    pub fn tried(&mut self, now: Instant) {
        self.next = now + AGAIN;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The thread looks about every 3 ms.
    const LOOK: Duration = Duration::from_millis(3);

    /// How many silent frames go out in each 100 ms from `now` on.
    fn said(silence: &mut Silence, now: &mut Instant, tenths: u32) -> Vec<u32> {
        let mut all = vec![];
        for _ in 0..tenths {
            let (end, mut n) = (*now + Duration::from_millis(100), 0);
            while *now < end {
                n += u32::from(silence.due(false, *now));
                *now += LOOK;
            }
            all.push(n);
        }
        all
    }
    fn steady(all: &[u32]) {
        assert!(all.iter().all(|n| (4..=6).contains(n)), "{all:?}");
        // Looking every 3 ms makes each tenth 102 ms long.
        let (sum, due) = (all.iter().sum::<u32>(), all.len() as u32 * 102 / 20);
        assert!(sum.abs_diff(due) <= 2, "{sum}, not {due}: {all:?}");
    }

    #[test]
    fn a_microphone_lost_late_owes_no_silence() {
        let mut now = Instant::now();
        let mut silence = Silence::default();
        // Lost twice, each time after ten minutes.
        for _ in 0..2 {
            let lost = now + Duration::from_secs(600);
            while now < lost {
                assert!(!silence.due(true, now));
                now += LOOK;
            }
            steady(&said(&mut silence, &mut now, 50));
        }
    }
    #[test]
    fn after_a_stall_silence_goes_on_at_its_pace() {
        let mut now = Instant::now();
        let mut silence = Silence::default();
        steady(&said(&mut silence, &mut now, 20));
        for stall in [70, 1_500, 3_600_000] {
            now += Duration::from_millis(stall);
            steady(&said(&mut silence, &mut now, 20));
        }
    }
    #[test]
    fn a_missing_device_is_tried_about_once_a_second_until_it_is_there() {
        let mut now = Instant::now();
        let mut retry = Retry::new(now);
        let mut tries = 0;
        for _ in 0..10_000 {
            if retry.due(true, now) {
                tries += 1;
                // Failing takes a while too.
                now += Duration::from_millis(40);
                retry.tried(now);
            }
            now += LOOK;
        }
        assert!((27..=31).contains(&tries), "{tries} in 30 seconds");
        // There again, it is left alone. Lost much later, it is tried at once.
        assert!(!retry.due(false, now + AGAIN * 60));
        assert!(retry.due(true, now + AGAIN * 60));
    }
    #[test]
    fn a_try_that_takes_long_is_not_followed_by_the_next() {
        let start = Instant::now();
        let mut retry = Retry::new(start);
        assert!(retry.due(true, start + AGAIN));
        let ended = start + AGAIN * 4;
        retry.tried(ended);
        assert!(!retry.due(true, ended + LOOK));
        assert!(retry.due(true, ended + AGAIN));
    }
}
