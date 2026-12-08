//! The short pairing code, such as `7-purple-lantern`: a public number that picks the relay
//! topic, and two secret words that are the SPAKE2 password and never leave the device.

use std::fmt;
use std::sync::LazyLock;

use sha2::{Digest, Sha256};

/// The app's 256-word list, shared with the room codes so both read the same words.
static WORDS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let source = include_str!("../../shared/src/words.ts");
    let list = source.split('`').nth(1).expect("word list between backticks");
    let words: Vec<_> = list.split_whitespace().collect();
    assert_eq!(words.len(), 256, "the word list has 256 words");
    words
});

/// The highest number a code uses.
pub const MAX_NAMEPLATE: u16 = 999;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairCode {
    nameplate: u16,
    words: [&'static str; 2],
}

impl PairCode {
    /// A new random code: a number up to [`MAX_NAMEPLATE`] and two words (16 secret bits; each
    /// try needs a live exchange with the other device, so they cannot be guessed offline).
    pub fn generate() -> Result<Self, getrandom::Error> {
        let pick = |n: u64| getrandom::u64().map(|r| (r % n) as usize);
        Ok(Self {
            nameplate: 1 + pick(u64::from(MAX_NAMEPLATE))? as u16,
            words: [WORDS[pick(256)?], WORDS[pick(256)?]],
        })
    }

    /// Reads a code as people type it: `7-purple-lantern`, `7 Purple Lantern`,
    /// `007 purple,lantern`.
    pub fn parse(input: &str) -> Option<Self> {
        let lower = input.to_lowercase();
        let parts: Vec<_> =
            lower.split(|c: char| !c.is_ascii_alphanumeric()).filter(|p| !p.is_empty()).collect();
        let [number, first, second] = parts.as_slice() else { return None };
        if number.len() > 4 || !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let nameplate: u16 = number.parse().ok()?;
        if !(1..=MAX_NAMEPLATE).contains(&nameplate) {
            return None;
        }
        let word = |w: &str| WORDS.iter().copied().find(|known| *known == w);
        Some(Self { nameplate, words: [word(first)?, word(second)?] })
    }

    /// The relay topic. It comes from the number alone, so the relay learns nothing of the words.
    pub fn topic(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(b"bloop/pair/v1/code-topic/");
        hash.update(self.nameplate.to_be_bytes());
        hash.finalize().into()
    }

    pub(crate) fn nameplate(&self) -> u16 {
        self.nameplate
    }

    pub(crate) fn password(&self) -> String {
        format!("{}-{}", self.words[0], self.words[1])
    }
}

impl fmt::Display for PairCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}-{}", self.nameplate, self.words[0], self.words[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_writes_and_what_people_type() {
        for _ in 0..50 {
            let code = PairCode::generate().expect("random");
            assert_eq!(PairCode::parse(&code.to_string()), Some(code.clone()));
            let typed = code.to_string().to_uppercase().replace('-', " ");
            assert_eq!(PairCode::parse(&typed), Some(code));
        }
        let code = PairCode::parse(" 007 Acorn,  amber ").expect("parsed");
        assert_eq!(code.to_string(), "7-acorn-amber");
    }

    #[test]
    fn refuses_what_cannot_be_a_code() {
        let bad_codes = ["", "7-acorn", "0-acorn-amber", "1000-acorn-amber", "7-acorn-zzz"];
        for bad in bad_codes.into_iter().chain(["x-acorn-amber", "7-acorn-amber-x"]) {
            assert_eq!(PairCode::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_topic_depends_on_the_number_only() {
        let a = PairCode::parse("7-acorn-amber").expect("a");
        let b = PairCode::parse("7-apple-arrow").expect("b");
        let c = PairCode::parse("8-acorn-amber").expect("c");
        assert_eq!(a.topic(), b.topic());
        assert_ne!(a.topic(), c.topic());
    }
}
