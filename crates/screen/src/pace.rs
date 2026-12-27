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
    /// Of the voice's packets, in percent, evened out over some seconds.
    voice: f32,
    bad: Option<Instant>,
    good: Option<Instant>,
}
impl Default for Pace {
    fn default() -> Self {
        Self {
            kbps: FIRST,
            mode: Mode::Moving,
            voice: 0.,
            bad: None,
            good: None,
        }
    }
}
impl Pace {
    pub fn feel(&mut self, now: Instant, f: Feel) {
        let queue = f.queue.as_millis();
        // What is said of the voice covers two seconds, about a hundred packets,
        // so of a line that loses 5 percent it says anything from 1 to 12. Taken
        // as it is, every bad moment cost some picture and no good one was good
        // enough to give it back.
        self.voice += (f32::from(f.voice_lost) - self.voice) / 4.;
        // The picture mends its own losses. The voice cannot wait for that.
        let poor = f.lost > 15 || self.voice > 10. || queue > 120;
        let fine = f.lost < 8 && self.voice < 8. && queue < 40;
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
    /// What a voice says it lost, every second: the worse of two directions,
    /// each over the last 108 of 50 packets a second, as `Listener::lost`.
    fn voice(seed: u64, percent: u64, seconds: u32) -> Vec<Feel> {
        let mut dice = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut ways = [vec![], vec![]];
        (0..seconds)
            .map(|_| {
                let lost = ways.iter_mut().map(|way: &mut Vec<bool>| {
                    for _ in 0..50 {
                        dice ^= dice << 13;
                        dice ^= dice >> 7;
                        dice ^= dice << 17;
                        way.push((dice >> 20) % 100 < percent);
                    }
                    let last = &way[way.len().saturating_sub(108)..];
                    let gone = last.iter().filter(|gone| **gone).count();
                    (gone * 100).div_ceil(last.len()) as u8
                });
                Feel {
                    voice_lost: lost.max().unwrap(),
                    ..Default::default()
                }
            })
            .collect()
    }
    /// Chance puts many losses together now and then. That is no weaker line.
    #[test]
    fn five_percent_of_a_voice_lost_by_chance_never_takes_the_picture_away() {
        for seed in 1..=40 {
            let (mut pace, mut now) = (Pace::default(), Instant::now());
            for (second, f) in voice(seed, 5, 600).into_iter().enumerate() {
                now += Duration::from_secs(1);
                pace.feel(now, f);
                assert_eq!(pace.mode, Mode::Moving, "call {seed}, second {second}");
            }
            assert!(pace.kbps > FIRST, "call {seed}: {} kbit/s", pace.kbps);
        }
    }
    #[test]
    fn a_voice_that_loses_much_still_comes_first() {
        for seed in 1..=200 {
            let (mut pace, mut now) = (Pace::default(), Instant::now());
            for f in voice(seed, 20, 20) {
                now += Duration::from_secs(1);
                pace.feel(now, f);
            }
            assert_eq!(pace.mode, Mode::VoiceOnly, "call {seed}");
        }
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
