//! Forward-secret lines between two devices, for Bloop Message.
//!
//! This only wraps `vodozemac`, the reviewed Olm (3DH and Double Ratchet)
//! implementation Matrix uses: each message has its own key, which is gone
//! once used, so keys taken later open nothing sent before. It decides nothing
//! about trust. Whoever calls it must know from the connection which device a
//! key or message came from.
//!
//! State is saved after every use and before anything leaves the device. Using
//! an older state again would repeat a key.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use vodozemac::{
    Curve25519PublicKey,
    olm::{Account, AccountPickle, OlmMessage, Session, SessionConfig, SessionPickle},
};

/// A message only the device at the other end of `line` can open.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Sealed {
    /// It carries what the other side needs to open the line.
    pub first: bool,
    pub line: String,
    pub bytes: Vec<u8>,
}
impl Sealed {
    fn message(&self) -> Result<OlmMessage> {
        let m = OlmMessage::from_parts(usize::from(!self.first), &self.bytes)?;
        if let OlmMessage::PreKey(p) = &m {
            ensure!(p.session_id() == self.line, "Mislabelled message");
        }
        Ok(m)
    }
}

/// This device's own message keys.
pub struct Keys(Account);
impl Keys {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(Account::new())
    }
    pub fn save(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&self.0.pickle())?)
    }
    pub fn load(bytes: &[u8]) -> Result<Self> {
        let saved: AccountPickle = serde_json::from_slice(bytes)?;
        Ok(Self(saved.into()))
    }
    pub fn identity(&self) -> [u8; 32] {
        self.0.curve25519_key().to_bytes()
    }
    /// A key for one device to start one line with. The oldest unused ones
    /// are forgotten when there are very many.
    pub fn one_time(&mut self) -> Result<[u8; 32]> {
        self.0.generate_one_time_keys(1);
        let key = (self.0.one_time_keys().into_values().next()).context("No one-time key")?;
        self.0.mark_keys_as_published();
        Ok(key.to_bytes())
    }
    /// Start a line to the device that gave these keys.
    pub fn start(&self, identity: [u8; 32], one_time: [u8; 32]) -> Result<Line> {
        let line = self.0.create_outbound_session(
            SessionConfig::version_1(),
            Curve25519PublicKey::from_bytes(identity),
            Curve25519PublicKey::from_bytes(one_time),
        )?;
        Ok(Line(line))
    }
    /// Join the line a first message opens, and read that message.
    pub fn join(&mut self, sealed: &Sealed) -> Result<(Line, Vec<u8>)> {
        let OlmMessage::PreKey(first) = sealed.message()? else {
            anyhow::bail!("Not the first message of a line");
        };
        let from = first.identity_key();
        let made = (self.0).create_inbound_session(SessionConfig::version_1(), from, &first)?;
        Ok((Line(made.session), made.plaintext))
    }
}

/// One end of a line between two devices.
pub struct Line(Session);
impl Line {
    pub fn id(&self) -> String {
        self.0.session_id()
    }
    pub fn save(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&self.0.pickle())?)
    }
    pub fn load(bytes: &[u8]) -> Result<Self> {
        let saved: SessionPickle = serde_json::from_slice(bytes)?;
        Ok(Self(saved.into()))
    }
    pub fn seal(&mut self, text: &[u8]) -> Result<Sealed> {
        let (kind, bytes) = self.0.encrypt(text)?.to_parts();
        Ok(Sealed {
            first: kind == 0,
            line: self.id(),
            bytes,
        })
    }
    pub fn open(&mut self, sealed: &Sealed) -> Result<Vec<u8>> {
        ensure!(sealed.line == self.id(), "Another line");
        Ok(self.0.decrypt(&sealed.message()?)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (Keys, Keys, Line) {
        let (a, mut b) = (Keys::new(), Keys::new());
        let one = b.one_time().unwrap();
        let line = a.start(b.identity(), one).unwrap();
        (a, b, line)
    }

    #[test]
    fn a_line_works_both_ways_and_survives_saving() {
        let (_, mut b, mut out) = pair();
        let first = out.seal(b"one").unwrap();
        assert!(first.first);
        // Both ends restart between any two messages.
        b = Keys::load(&b.save().unwrap()).unwrap();
        let (mut back, text) = b.join(&first).unwrap();
        assert_eq!(text, b"one");
        for i in 0..5u8 {
            out = Line::load(&out.save().unwrap()).unwrap();
            back = Line::load(&back.save().unwrap()).unwrap();
            let there = out.seal(&[i]).unwrap();
            assert_eq!(back.open(&there).unwrap(), [i]);
            let here = back.seal(&[i, i]).unwrap();
            assert!(!here.first);
            assert_eq!(out.open(&here).unwrap(), [i, i]);
        }
    }

    #[test]
    fn nothing_opens_twice_elsewhere_or_altered() {
        let (_, mut b, mut out) = pair();
        let first = out.seal(b"one").unwrap();
        let (mut back, _) = b.join(&first).unwrap();
        // Its key is gone: that is what protects older messages.
        assert!(back.open(&first).is_err());
        assert!(b.join(&first).is_err(), "a one-time key opens one line");
        let next = out.seal(b"two").unwrap();
        for i in 0..next.bytes.len() {
            let mut bad = next.clone();
            bad.bytes[i] ^= 1;
            assert!(back.open(&bad).is_err(), "byte {i}");
        }
        assert_eq!(back.open(&next).unwrap(), b"two");
        assert!(Keys::new().join(&out.seal(b"x").unwrap()).is_err());
        let mislabelled = Sealed {
            line: "x".into(),
            ..out.seal(b"y").unwrap()
        };
        assert!(b.join(&mislabelled).is_err());
        assert!(!next.bytes.windows(3).any(|w| w == b"two"));
    }

    #[test]
    fn missing_and_late_messages_still_open() {
        let (_, mut b, mut out) = pair();
        let all: Vec<_> = (0..6u8).map(|i| out.seal(&[i]).unwrap()).collect();
        let (mut back, _) = b.join(&all[2]).unwrap();
        for i in [5, 0, 1, 4] {
            assert_eq!(back.open(&all[i]).unwrap(), [i as u8]);
        }
    }
}
