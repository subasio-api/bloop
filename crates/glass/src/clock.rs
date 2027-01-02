//! What the other computer's clock says now. A question that came back quickest
//! was held up the least, so it tells the most.
use crate::Us;
use std::collections::VecDeque;

/// Two clocks drift apart by some millionths, so old answers are forgotten.
const REMEMBER: Us = 15_000_000;

#[derive(Debug, Default)]
pub struct Clock {
    /// When, how long there and back, and how far theirs is ahead. Only answers
    /// that a later one didn't beat, so the first is always the best.
    best: VecDeque<(Us, Us, i64)>,
    last: Us,
}
impl Clock {
    /// Asked at `asked`, answered at `back` by our clock. It came there at `came`
    /// and was answered at `left` by theirs.
    pub fn heard(&mut self, asked: Us, came: Us, left: Us, back: Us) {
        let (Some(all), Some(there)) = (back.checked_sub(asked), left.checked_sub(came)) else {
            return;
        };
        let Some(trip) = all.checked_sub(there) else {
            return;
        };
        let ahead = ((came as i64 - asked as i64) + (left as i64 - back as i64)) / 2;
        self.last = trip;
        while self.best.back().is_some_and(|(_, t, _)| *t >= trip) {
            self.best.pop_back();
        }
        self.best.push_back((back, trip, ahead));
        while self.best.len() > 1 && self.best[0].0 + REMEMBER < back {
            self.best.pop_front();
        }
    }
    /// The shortest way there and back lately.
    pub fn trip(&self) -> Option<Us> {
        self.best.front().map(|b| b.1)
    }
    /// The last way there and back.
    pub fn last_trip(&self) -> Option<Us> {
        self.trip().map(|_| self.last)
    }
    /// A moment of theirs by our clock.
    pub fn ours(&self, theirs: Us) -> Option<Us> {
        let ahead = self.best.front()?.2;
        Some(theirs.saturating_add_signed(-ahead))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quickest_answer_counts_and_waiting_there_does_not() {
        let mut c = Clock::default();
        assert_eq!(c.ours(5), None);
        // Theirs is 1 s ahead. 4 ms each way, but one answer stood in line.
        c.heard(10_000, 1_014_000, 1_019_000, 23_000);
        c.heard(30_000, 1_034_000, 1_034_000, 98_000);
        assert_eq!((c.trip(), c.last_trip()), (Some(8_000), Some(68_000)));
        assert_eq!(c.ours(1_500_000), Some(500_000));
    }
    #[test]
    fn it_follows_a_clock_that_drifts() {
        let mut c = Clock::default();
        // 100 millionths, with now and then a quick answer.
        for i in 0..6_000u64 {
            let now = 1_000_000 + i * 10_000;
            let theirs = |t: Us| t + 5_000_000 + t / 10_000;
            let slow = if i % 50 == 0 { 0 } else { i * 7_919 % 9_000 };
            let came = now + 2_000 + slow;
            c.heard(now, theirs(came), theirs(came), came + 2_000);
            let off = c.ours(theirs(now)).unwrap().abs_diff(now);
            assert!(off < 2_000, "after {i}: {off}");
        }
    }
    #[test]
    fn nonsense_is_ignored() {
        let mut c = Clock::default();
        c.heard(10, 5, 4, 20);
        c.heard(10, 5, 900, 20);
        c.heard(30, 5, 5, 20);
        assert_eq!(c.trip(), None);
    }
}
