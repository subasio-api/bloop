//! Mouse and keys: at once, never twice, and nothing stays pressed.
use crate::{
    Us,
    wire::{ACTS, Act, Datagram, Held, Input, KEYS},
};
use std::collections::VecDeque;

/// Said again this soon while nothing else happens, then more and more seldom.
const AGAIN: Us = 4_000;
const SELDOM: Us = 64_000;

impl Held {
    fn does(&mut self, act: Act) {
        match act {
            Act::Move { x, y } => self.moved = (x, y),
            Act::Wheel { x, y } => self.wheel = (x, y),
            Act::At { .. } => {}
            Act::Button { button, down } => {
                let bit = 1u8.checked_shl(button.into()).unwrap_or(0);
                self.buttons = if down {
                    self.buttons | bit
                } else {
                    self.buttons & !bit
                };
            }
            Act::Key { key, down } => {
                self.keys.retain(|k| *k != key);
                if down && self.keys.len() < KEYS {
                    self.keys.push(key);
                }
            }
        }
    }
}
/// Whether the second makes the first needless when it follows it.
fn covers(first: &Act, second: &Act) -> bool {
    matches!(
        (first, second),
        (Act::Move { .. }, Act::Move { .. })
            | (Act::At { .. }, Act::At { .. })
            | (Act::Wheel { .. }, Act::Wheel { .. })
    )
}

/// The viewer's side.
#[derive(Debug, Default)]
pub struct Reads {
    last: u32,
    held: Held,
    /// Not confirmed yet.
    open: VecDeque<(u32, Act, Us)>,
    said: Us,
    again: Us,
}
impl Reads {
    /// The mouse went this far.
    pub fn moved(&mut self, now: Us, x: i32, y: i32) {
        let (a, b) = self.held.moved;
        let (x, y) = (a.wrapping_add(x), b.wrapping_add(y));
        self.did(now, Act::Move { x, y });
    }
    /// The wheel turned this far, 120 for each notch.
    pub fn wheel(&mut self, now: Us, x: i32, y: i32) {
        let (a, b) = self.held.wheel;
        let (x, y) = (a.wrapping_add(x), b.wrapping_add(y));
        self.did(now, Act::Wheel { x, y });
    }
    pub fn at(&mut self, now: Us, x: u16, y: u16) {
        self.did(now, Act::At { x, y });
    }
    pub fn button(&mut self, now: Us, button: u8, down: bool) {
        if button < 8 {
            self.did(now, Act::Button { button, down });
        }
    }
    pub fn key(&mut self, now: Us, key: u8, down: bool) {
        self.did(now, Act::Key { key, down });
    }
    /// The window is no longer used: everything held is let go.
    pub fn let_go(&mut self, now: Us) {
        for key in self.held.keys.clone() {
            self.key(now, key, false);
        }
        let buttons = self.held.buttons;
        for button in (0..8).filter(|b| buttons >> b & 1 == 1) {
            self.button(now, button, false);
        }
    }
    fn did(&mut self, now: Us, act: Act) {
        self.held.does(act);
        self.last += 1;
        // Only what was the last in a row of movements has to be said again.
        if self.open.back().is_some_and(|(_, a, _)| covers(a, &act)) {
            self.open.pop_back();
        }
        self.open.push_back((self.last, act, now));
        // `held` makes good what falls off here.
        while self.open.len() > ACTS {
            self.open.pop_front();
        }
        (self.said, self.again) = (0, 0);
    }
    /// The host knows everything up to this number.
    pub fn confirmed(&mut self, number: u32) {
        while self.open.front().is_some_and(|(n, ..)| *n <= number) {
            self.open.pop_front();
        }
    }
    /// What to send now, if anything.
    pub fn due(&mut self, now: Us) -> Option<Vec<u8>> {
        if self.open.is_empty() || (self.again > 0 && now < self.said + self.again) {
            return None;
        }
        self.said = now;
        self.again = (self.again * 2).clamp(AGAIN, SELDOM);
        let input = Input {
            last: self.last,
            held: self.held.clone(),
            acts: self.open.iter().map(|(n, a, _)| (*n, *a)).collect(),
        };
        Some(Datagram::Input(input).write())
    }
    /// When [`Reads::due`] has something next.
    pub fn next(&self) -> Option<Us> {
        (!self.open.is_empty()).then_some(self.said + self.again)
    }
    pub fn last(&self) -> u32 {
        self.last
    }
}

/// What the host's system should do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    /// By this much.
    Move {
        x: i32,
        y: i32,
    },
    At {
        x: u16,
        y: u16,
    },
    Wheel {
        x: i32,
        y: i32,
    },
    Button {
        button: u8,
        down: bool,
    },
    Key {
        key: u8,
        down: bool,
    },
}
/// The host's side.
#[derive(Debug, Default)]
pub struct Hands {
    last: u32,
    held: Held,
}
impl Hands {
    pub fn last(&self) -> u32 {
        self.last
    }
    pub fn read(&mut self, input: &Input) -> Vec<Touch> {
        let mut all = vec![];
        if input.last <= self.last {
            return all;
        }
        for (number, act) in &input.acts {
            if *number > self.last {
                self.does(*act, &mut all);
            }
        }
        // What was done but is not in it any more: only how it ended counts.
        let end = &input.held;
        for key in self.held.keys.clone() {
            if !end.keys.contains(&key) {
                self.does(Act::Key { key, down: false }, &mut all);
            }
        }
        for key in &end.keys {
            self.does(
                Act::Key {
                    key: *key,
                    down: true,
                },
                &mut all,
            );
        }
        for button in 0..8 {
            let down = end.buttons >> button & 1 == 1;
            self.does(Act::Button { button, down }, &mut all);
        }
        let ((x, y), (a, b)) = (end.moved, end.wheel);
        self.does(Act::Move { x, y }, &mut all);
        self.does(Act::Wheel { x: a, y: b }, &mut all);
        self.last = input.last;
        all
    }
    /// Everything held is let go, whatever the reason.
    pub fn let_go(&mut self) -> Vec<Touch> {
        let mut all = vec![];
        for key in self.held.keys.clone() {
            self.does(Act::Key { key, down: false }, &mut all);
        }
        for button in 0..8 {
            self.does(
                Act::Button {
                    button,
                    down: false,
                },
                &mut all,
            );
        }
        all
    }
    /// Only what changes something comes out.
    fn does(&mut self, act: Act, all: &mut Vec<Touch>) {
        let by = |old: (i32, i32), x: i32, y: i32| (x.wrapping_sub(old.0), y.wrapping_sub(old.1));
        let touch = match act {
            Act::Move { x, y } => {
                let (x, y) = by(self.held.moved, x, y);
                ((x, y) != (0, 0)).then_some(Touch::Move { x, y })
            }
            Act::Wheel { x, y } => {
                let (x, y) = by(self.held.wheel, x, y);
                ((x, y) != (0, 0)).then_some(Touch::Wheel { x, y })
            }
            Act::At { x, y } => Some(Touch::At { x, y }),
            Act::Button { button, down } => {
                let is = self.held.buttons >> button & 1 == 1;
                (is != down).then_some(Touch::Button { button, down })
            }
            Act::Key { key, down } => {
                let is = self.held.keys.contains(&key);
                (is != down && (!down || self.held.keys.len() < KEYS))
                    .then_some(Touch::Key { key, down })
            }
        };
        self.held.does(act);
        all.extend(touch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(hands: &mut Hands, packet: &[u8]) -> Vec<Touch> {
        match Datagram::read(packet) {
            Some(Datagram::Input(i)) => hands.read(&i),
            other => panic!("{other:?}"),
        }
    }
    /// Half of the packets get lost, some come twice or late.
    #[test]
    fn on_a_bad_line_everything_arrives_once_and_in_order() {
        let (mut reads, mut hands) = (Reads::default(), Hands::default());
        let mut dice = 5u32;
        let mut roll = |n: u32| {
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (dice >> 16) % n
        };
        let (mut want, mut got, mut way) = ((0, 0), (0, 0), vec![]);
        let (mut typed, mut seen) = (vec![], vec![]);
        for ms in 0..20_000u64 {
            let now = ms * 1_000 + 1;
            if ms < 19_000 {
                reads.moved(now, 1, -2);
                want = (want.0 + 1, want.1 - 2);
                if ms % 40 == 0 {
                    let key = 4 + roll(20) as u8;
                    // Pressed and let go within one millisecond.
                    reads.key(now, key, true);
                    reads.key(now, key, false);
                    typed.push(key);
                }
            }
            if let Some(p) = reads.due(now) {
                assert!(p.len() < 1200, "{}", p.len());
                if roll(2) == 0 {
                    way.push(p.clone());
                    way.extend((roll(5) == 0).then_some(p));
                }
            }
            // It takes a while, and some overtake others.
            if way.len() > 20 || ms > 19_000 && !way.is_empty() {
                for touch in read(&mut hands, &way.remove(roll(way.len() as u32) as usize)) {
                    match touch {
                        Touch::Move { x, y } => got = (got.0 + x, got.1 + y),
                        Touch::Key { key, down: true } => seen.push(key),
                        _ => {}
                    }
                }
                if roll(2) == 0 {
                    reads.confirmed(hands.last());
                }
            }
        }
        assert_eq!((got, seen), (want, typed));
        assert_eq!(hands.held.keys, []);
    }
    #[test]
    fn it_is_said_at_once_and_again_until_it_is_confirmed() {
        let mut reads = Reads::default();
        assert_eq!((reads.due(5), reads.next()), (None, None));
        reads.key(1_000, 4, true);
        assert!(reads.due(1_000).is_some());
        assert!(reads.due(1_001).is_none());
        assert_eq!(reads.next(), Some(5_000));
        assert!(reads.due(5_000).is_some());
        assert_eq!(reads.next(), Some(13_000));
        // Something new never waits for that.
        reads.moved(5_100, 1, 1);
        assert!(reads.due(5_100).is_some());
        reads.confirmed(2);
        assert_eq!(reads.next(), None);
    }
    #[test]
    fn a_long_gap_leaves_no_key_held() {
        let (mut reads, mut hands) = (Reads::default(), Hands::default());
        reads.key(1, 0xE1, true);
        reads.button(1, 0, true);
        assert_eq!(read(&mut hands, &reads.due(1).unwrap()).len(), 2);
        for i in 0..1_000 {
            reads.key(2, 4 + (i % 20) as u8, i % 40 < 20);
        }
        reads.let_go(3);
        read(&mut hands, &reads.due(3).unwrap());
        assert_eq!((hands.held.buttons, hands.held.keys.len()), (0, 0));
        // And when the line breaks for good.
        reads.key(4, 7, true);
        reads.button(4, 2, true);
        read(&mut hands, &reads.due(4).unwrap());
        assert_eq!(
            hands.let_go(),
            [
                Touch::Key {
                    key: 7,
                    down: false
                },
                Touch::Button {
                    button: 2,
                    down: false
                }
            ]
        );
        assert_eq!(hands.let_go(), []);
    }
}
