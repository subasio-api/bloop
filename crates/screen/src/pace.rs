//! How much picture the line can take. The voice comes first: on a weak line
//! the picture becomes coarser, then stands still and only sharp pieces follow,
//! and at last it waits, all by itself, and comes back when the line is better.
use std::time::{Duration, Instant};

pub const LEAST: u32 = 300;
pub const MOST: u32 = 12_000;
const FIRST: u32 = 3_000;
/// This long at the least before it gives up more.
const BAD: Duration = Duration::from_secs(2);
/// This long without trouble before it takes some back.
const GOOD: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// Everything.
    Moving,
    /// Only what stands still, piece by piece.
    Still,
    /// Nothing but the voice.
    VoiceOnly,
}

/// What was noticed since the last time, about every second or more often.
#[derive(Clone, Copy, Debug, Default)]
pub struct Feel {
    /// Of the picture's packets, in percent.
    pub lost: u8,
    /// Of the voice's, in either direction, in percent. Zero without a call.
    pub voice_lost: u8,
    /// How much longer than at its best a round trip takes.
    pub queue: Duration,
}

#[derive(Debug)]
pub struct Pace {
    pub kbps: u32,
    pub mode: Mode,
    bad: Option<Instant>,
    good: Option<Instant>,
}
impl Default for Pace {
    fn default() -> Self {
        Self {
            kbps: FIRST,
            mode: Mode::Moving,
            bad: None,
            good: None,
        }
    }
}
impl Pace {
    pub fn feel(&mut self, now: Instant, f: Feel) {
        let queue = f.queue.as_millis();
        // The picture mends its own losses. The voice cannot wait for that.
        let poor = f.lost > 15 || f.voice_lost > 8 || queue > 120;
        let fine = f.lost < 8 && f.voice_lost < 3 && queue < 40;
        if poor {
            self.good = None;
            let since = *self.bad.get_or_insert(now);
            self.kbps = (self.kbps * 7 / 10).max(LEAST);
            if self.kbps == LEAST && now - since >= BAD {
                self.mode = match self.mode {
                    Mode::Moving => Mode::Still,
                    Mode::Still | Mode::VoiceOnly => Mode::VoiceOnly,
                };
                self.bad = Some(now);
            }
        } else if fine {
            self.bad = None;
            let since = *self.good.get_or_insert(now);
            if self.mode == Mode::Moving {
                self.kbps = (self.kbps * 11 / 10).min(MOST);
            } else if now - since >= GOOD {
                self.mode = match self.mode {
                    Mode::VoiceOnly => Mode::Still,
                    _ => Mode::Moving,
                };
                self.good = Some(now);
            }
        } else {
            (self.bad, self.good) = (None, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(pace: &mut Pace, now: &mut Instant, seconds: u32, f: Feel) -> Vec<Mode> {
        (0..seconds)
            .map(|_| {
                *now += Duration::from_secs(1);
                pace.feel(*now, f);
                pace.mode
            })
            .collect()
    }

    #[test]
    fn on_a_weak_line_the_voice_is_what_is_left_and_the_picture_comes_back() {
        let (mut pace, mut now) = (Pace::default(), Instant::now());
        let weak = Feel {
            voice_lost: 20,
            ..Default::default()
        };
        let modes = run(&mut pace, &mut now, 20, weak);
        // First coarser, then still, then the voice alone. Never back and forth.
        assert_eq!(modes[0], Mode::Moving);
        assert!(modes.contains(&Mode::Still));
        assert_eq!(modes[15], Mode::VoiceOnly);
        assert!(modes.is_sorted_by_key(|m| *m as u8));
        assert_eq!(pace.kbps, LEAST);
        let modes = run(&mut pace, &mut now, 30, Feel::default());
        assert_eq!(modes[2], Mode::VoiceOnly, "not at the first good second");
        assert_eq!(*modes.last().unwrap(), Mode::Moving);
        assert!(pace.kbps > LEAST);
    }
    #[test]
    fn a_line_that_only_loses_some_keeps_its_picture() {
        let (mut pace, mut now) = (Pace::default(), Instant::now());
        let some = Feel {
            lost: 5,
            ..Default::default()
        };
        assert!(
            run(&mut pace, &mut now, 60, some)
                .iter()
                .all(|m| *m == Mode::Moving)
        );
        assert_eq!(pace.kbps, MOST);
        // A long queue is trouble as well.
        let slow = Feel {
            queue: Duration::from_millis(300),
            ..Default::default()
        };
        run(&mut pace, &mut now, 3, slow);
        assert!(pace.kbps < MOST / 2);
    }
}
