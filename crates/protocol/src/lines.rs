//! Every line of one device, as one value that is saved whole. For the phone,
//! whose browser keeps it as a single record; a computer keeps its lines in its
//! database (`transfer-core/src/message/store.rs`) by the same rules.
//!
//! Whoever uses it changes a copy, saves the copy together with whatever the
//! change means, and only then goes on with it. Nothing sealed leaves the
//! device before that, and a failed save leaves everything as it was.
use crate::ratchet::{Keys, Line, Sealed};
use anyhow::Result;
use serde::{Deserialize, Serialize};

/// The lines kept with one device. Both sides may start one at once, and a
/// late message can still arrive on an earlier one.
const KEPT: usize = 5;

#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    device: String,
    id: String,
    state: Vec<u8>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Lines {
    keys: Vec<u8>,
    /// The one used last comes last.
    lines: Vec<Saved>,
}
impl Lines {
    pub fn new() -> Result<Self> {
        Ok(Self {
            keys: Keys::new().save()?,
            lines: vec![],
        })
    }
    pub fn save(&self) -> Result<Vec<u8>> {
        Ok(postcard::to_stdvec(self)?)
    }
    pub fn load(bytes: &[u8]) -> Result<Self> {
        let all: Self = postcard::from_bytes(bytes)?;
        Keys::load(&all.keys)?;
        Ok(all)
    }
    fn keep(&mut self, device: &str, line: &Line) -> Result<()> {
        let id = line.id();
        self.lines.retain(|l| l.device != device || l.id != id);
        self.lines.push(Saved {
            device: device.into(),
            id,
            state: line.save()?,
        });
        let many = self.lines.iter().filter(|l| l.device == device).count();
        if many > KEPT
            && let Some(oldest) = self.lines.iter().position(|l| l.device == device)
        {
            self.lines.remove(oldest);
        }
        Ok(())
    }
    /// Keys for another device to start a line to this one.
    pub fn give_keys(&mut self) -> Result<([u8; 32], [u8; 32])> {
        let mut keys = Keys::load(&self.keys)?;
        let one_time = keys.one_time()?;
        self.keys = keys.save()?;
        Ok((keys.identity(), one_time))
    }
    /// Start a line to `device` with the keys it just gave.
    pub fn start(&mut self, device: &str, identity: [u8; 32], one_time: [u8; 32]) -> Result<()> {
        let line = Keys::load(&self.keys)?.start(identity, one_time)?;
        self.keep(device, &line)
    }
    /// Seal for `device` on the line used last, or `None` without a line.
    pub fn seal(&mut self, device: &str, text: &[u8]) -> Result<Option<Sealed>> {
        let Some(at) = self.lines.iter().rposition(|l| l.device == device) else {
            return Ok(None);
        };
        let mut line = Line::load(&self.lines[at].state)?;
        let sealed = line.seal(text)?;
        self.lines[at].state = line.save()?;
        Ok(Some(sealed))
    }
    /// What `device` sealed, or `None` when this device cannot open it.
    pub fn open(&mut self, device: &str, sealed: &Sealed) -> Result<Option<Vec<u8>>> {
        let known = (self.lines.iter()).find(|l| l.device == device && l.id == sealed.line);
        let opened = match known {
            Some(saved) => {
                let mut line = Line::load(&saved.state)?;
                line.open(sealed).map(|text| (line, text))
            }
            None if sealed.first => {
                let mut keys = Keys::load(&self.keys)?;
                let joined = keys.join(sealed);
                if joined.is_ok() {
                    self.keys = keys.save()?;
                }
                joined
            }
            None => return Ok(None),
        };
        let Ok((line, text)) = opened else {
            return Ok(None);
        };
        self.keep(device, &line)?;
        Ok(Some(text))
    }
    /// Whether there is this line to `device`.
    pub fn has(&self, device: &str, id: &str) -> bool {
        (self.lines.iter()).any(|l| l.device == device && l.id == id)
    }
    /// `device` cannot open what was sealed on this line.
    pub fn drop_line(&mut self, device: &str, id: &str) {
        self.lines.retain(|l| l.device != device || l.id != id);
    }
    /// Forget everything about `device`.
    pub fn forget(&mut self, device: &str) {
        self.lines.retain(|l| l.device != device);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(l: &Lines) -> Lines {
        Lines::load(&l.save().unwrap()).unwrap()
    }
    fn pair() -> (Lines, Lines) {
        let (mut a, mut b) = (Lines::new().unwrap(), Lines::new().unwrap());
        assert!(a.seal("b", b"x").unwrap().is_none());
        let (identity, one) = b.give_keys().unwrap();
        a.start("b", identity, one).unwrap();
        (a, b)
    }

    #[test]
    fn both_ways_through_saving() {
        let (mut a, mut b) = pair();
        for i in 0..6u8 {
            (a, b) = (saved(&a), saved(&b));
            let there = a.seal("b", &[i]).unwrap().unwrap();
            assert_eq!(b.open("a", &there).unwrap().unwrap(), [i]);
            // It opens once.
            assert!(b.open("a", &there).unwrap().is_none());
            let back = b.seal("a", &[i, i]).unwrap().unwrap();
            assert_eq!(a.open("b", &back).unwrap().unwrap(), [i, i]);
        }
        assert!(Lines::load(b"damaged").is_err());
    }

    /// A save that fails leaves the copy that was not saved unused.
    #[test]
    fn a_change_that_was_not_saved_costs_nothing() {
        let (mut a, b) = pair();
        let one = a.seal("b", b"one").unwrap().unwrap();
        let mut lost = b.clone();
        assert!(lost.open("a", &one).unwrap().is_some());
        let mut kept = b;
        assert_eq!(kept.open("a", &one).unwrap().unwrap(), b"one");
    }

    #[test]
    fn a_line_belongs_to_one_device_and_a_lost_one_is_replaced() {
        let (mut a, mut b) = pair();
        let one = a.seal("b", b"one").unwrap().unwrap();
        b.open("a", &one).unwrap().unwrap();
        let two = a.seal("b", b"two").unwrap().unwrap();
        assert!(b.open("someone else", &two).unwrap().is_none());
        // `b` lost everything.
        let mut b = Lines::new().unwrap();
        assert!(b.open("a", &two).unwrap().is_none());
        a.drop_line("b", &two.line);
        assert!(a.seal("b", b"two").unwrap().is_none());
        let (identity, one) = b.give_keys().unwrap();
        a.start("b", identity, one).unwrap();
        let again = a.seal("b", b"two").unwrap().unwrap();
        assert_eq!(b.open("a", &again).unwrap().unwrap(), b"two");
        b.forget("a");
        assert!(b.seal("a", b"x").unwrap().is_none());
    }

    #[test]
    fn only_the_newest_lines_are_kept() {
        let (mut a, mut b) = (Lines::new().unwrap(), Lines::new().unwrap());
        for n in 0..8 {
            let (identity, one) = b.give_keys().unwrap();
            a.start("b", identity, one).unwrap();
            a.start("c", identity, one).unwrap();
            assert_eq!(a.lines.len(), 2 * KEPT.min(n + 1));
        }
        let sealed = a.seal("b", b"x").unwrap().unwrap();
        assert_eq!(b.open("a", &sealed).unwrap().unwrap(), b"x");
    }
}
