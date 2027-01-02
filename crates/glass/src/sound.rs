//! What the other computer plays, packet after packet. Each one also brings the one
//! before, so one that gets lost is never heard. Enough of them wait here that an uneven
//! line isn't heard either, and no more than that: how many, the line decides.
use std::collections::BTreeMap;

/// One packet is 10 ms.
const MOST: usize = 12;
/// So many turns without one that comes too late, and fewer have to wait.
const CALM: u32 = 1_000;
/// So many turns with more than needed, and one is left out.
const MANY: u32 = 50;
/// What comes this many turns after it was missed was late. After that somebody had
/// stopped playing something and begins again.
const LATE: u32 = 20;

/// This one and the one before, as they go over the line.
pub fn pack(this: &[u8], before: &[u8]) -> Vec<u8> {
    let mut all = Vec::with_capacity(2 + this.len() + before.len());
    all.extend((this.len() as u16).to_be_bytes());
    all.extend(this);
    all.extend(before);
    all
}
fn unpack(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (len, rest) = bytes.split_at_checked(2)?;
    let (this, before) = rest.split_at_checked(u16::from_be_bytes(len.try_into().ok()?).into())?;
    (!this.is_empty()).then_some((this, before))
}

/// What to do for the next 10 ms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Play(Vec<u8>),
    /// Both, one turning into the other: too many wait.
    Two(Vec<u8>, Vec<u8>),
    /// It is missing. Something that fits takes its place.
    Lost,
    Silence,
}
#[derive(Debug)]
pub struct Ears {
    waits: BTreeMap<u32, Vec<u8>>,
    /// The one to play next.
    next: u32,
    plays: bool,
    /// How many have to be here before it begins.
    aim: usize,
    calm: u32,
    many: u32,
    /// Turns since there was nothing left to play.
    empty: u32,
    /// One came too late. For one turn nothing new is played, so that from now on one
    /// more waits here.
    rests: bool,
}
impl Default for Ears {
    fn default() -> Self {
        Self {
            waits: BTreeMap::new(),
            next: 0,
            plays: false,
            aim: 2,
            calm: 0,
            many: 0,
            empty: LATE,
            rests: false,
        }
    }
}
impl Ears {
    pub fn read(&mut self, number: u32, bytes: &[u8]) {
        let Some((this, before)) = unpack(bytes) else {
            return;
        };
        let ahead = number.wrapping_sub(self.next) as i32;
        if ahead.unsigned_abs() > 500 {
            // It was begun anew there.
            self.waits.clear();
            self.plays = false;
            self.next = number;
        } else if ahead < 0 {
            self.late();
            return;
        } else if !self.plays && self.empty < LATE {
            // There was nothing left, and here it goes on: it only came late.
            self.late();
        }
        self.waits.insert(number, this.into());
        if let Some(last) = number.checked_sub(1).filter(|n| *n >= self.next)
            && !before.is_empty()
        {
            self.waits.entry(last).or_insert_with(|| before.into());
        }
        while self.waits.len() > 2 * MOST {
            self.waits.pop_first();
        }
    }
    fn late(&mut self) {
        // One bad moment counts once.
        if self.calm > 2 {
            self.aim = (self.aim + 1).min(MOST);
            self.rests = self.plays && self.waits.len() < self.aim;
        }
        self.calm = 0;
        self.empty = LATE;
    }
    /// Asked once for each 10 ms that are played.
    pub fn tick(&mut self) -> Next {
        self.calm += 1;
        if self.calm >= CALM {
            self.calm = 0;
            self.aim = (self.aim - 1).max(1);
        }
        if !self.plays {
            self.empty = self.empty.saturating_add(1);
            if self.waits.len() < self.aim {
                return Next::Silence;
            }
            self.plays = true;
            self.many = 0;
            self.next = *self.waits.keys().next().unwrap_or(&self.next);
        }
        if std::mem::take(&mut self.rests) {
            return Next::Lost;
        }
        // What is left out because too many wait may be before this one.
        self.waits = self.waits.split_off(&self.next);
        let Some(this) = self.waits.remove(&self.next) else {
            if self.waits.is_empty() {
                self.plays = false;
                self.empty = 0;
            } else {
                self.next += 1;
            }
            return Next::Lost;
        };
        self.next += 1;
        self.many = if self.waits.len() > self.aim + 1 {
            self.many + 1
        } else {
            0
        };
        if self.many >= MANY
            && let Some(other) = self.waits.remove(&self.next)
        {
            self.many = MANY - 5;
            self.next += 1;
            return Next::Two(this, other);
        }
        Next::Play(this)
    }
    /// How long what comes now waits at most, in ms.
    pub fn waits_ms(&self) -> usize {
        self.waits.len() * 10
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Packets sent every 10 ms arrive as `late` says, in ms, or never.
    fn run(count: u32, late: impl Fn(u32) -> Option<u32>) -> (Vec<Next>, Ears) {
        let mut ears = Ears::default();
        let mut on_way: Vec<(u32, u32)> = (0..count)
            .filter_map(|n| Some((n * 10 + late(n)?, n)))
            .collect();
        on_way.sort();
        let mut on_way = on_way.into_iter().peekable();
        let mut all = vec![];
        for turn in 0..count + 30 {
            while let Some((_, n)) = on_way.next_if(|p| p.0 <= turn * 10) {
                let one = |n: u32| n.to_be_bytes().to_vec();
                let before = n.checked_sub(1).map(one).unwrap_or_default();
                ears.read(n + 7, &pack(&one(n), &before));
            }
            all.push(ears.tick());
        }
        (all, ears)
    }
    fn missing(all: &[Next]) -> usize {
        // At the end there is nothing left, which is no gap.
        let end = all.iter().rposition(|n| matches!(n, Next::Play(_)));
        let begin = all.iter().position(|n| matches!(n, Next::Play(_)));
        let heard = &all[begin.unwrap()..end.unwrap()];
        heard
            .iter()
            .filter(|n| matches!(n, Next::Lost | Next::Silence))
            .count()
    }
    #[test]
    fn on_an_even_line_all_is_played_in_order_and_hardly_waits() {
        let (all, _) = run(500, |_| Some(20));
        assert_eq!(missing(&all), 0);
        let played: Vec<u32> = all
            .iter()
            .filter_map(|n| match n {
                Next::Play(p) => Some(u32::from_be_bytes(p[..].try_into().unwrap())),
                _ => None,
            })
            .collect();
        assert!(played.is_sorted() && played.len() == 500);
        let first = all.iter().position(|n| matches!(n, Next::Play(_)));
        assert!(first.unwrap() <= 3, "{first:?}");
    }
    #[test]
    fn a_lost_one_is_not_heard() {
        let (all, _) = run(1000, |n| (n % 9 != 4).then_some(20));
        assert_eq!(missing(&all), 0);
    }
    #[test]
    fn an_uneven_line_is_heard_only_at_first_and_later_it_waits_less_again() {
        // The first ten seconds are uneven by up to 50 ms, like a phone network.
        let (all, ears) = run(6000, |n| {
            Some(if n < 1000 {
                20 + n.wrapping_mul(7919) % 50
            } else {
                20
            })
        });
        assert!(missing(&all[..300]) <= 12, "{}", missing(&all[..300]));
        assert!(missing(&all[300..]) <= 2, "{}", missing(&all[300..]));
        assert!(ears.aim <= 3, "{}", ears.aim);
        assert!(all.iter().any(|n| matches!(n, Next::Two(..))));
    }
    #[test]
    fn a_pause_is_no_late_packet() {
        let mut ears = Ears::default();
        for n in 0..200 {
            // Every second something short is played.
            for turn in 0..100 {
                if turn < 20 {
                    ears.read(n * 20 + turn, &pack(&[1], &[1]));
                }
                ears.tick();
            }
        }
        assert!(ears.aim <= 2, "{}", ears.aim);
    }
    #[test]
    fn nonsense_changes_nothing_and_a_new_beginning_is_followed() {
        let mut ears = Ears::default();
        for bad in [&[][..], &[0], &[0, 9, 1], &[0, 0, 1]] {
            ears.read(1, bad);
        }
        assert_eq!(ears.tick(), Next::Silence);
        for n in (90_000..90_050).chain(0..50) {
            ears.read(n, &pack(&[1], &[]));
            ears.tick();
        }
        assert!(matches!(ears.tick(), Next::Play(_) | Next::Lost));
        assert!(ears.next < 60);
        // Many at once don't pile up.
        (50..400).for_each(|n| ears.read(n, &pack(&[1], &[])));
        assert!(ears.waits.len() <= 2 * MOST);
    }
}
