//! Replies to a transfer and quick notes, sent on their own connection.
//!
//! A note never rides inside a transfer frame, so no wire struct is widened
//! and nothing about `bloop/1` changes. It is offered under its own ALPN,
//! [`NOTE_ALPN`](crate::NOTE_ALPN). v0.4.2 does not list that ALPN, so the
//! handshake is refused before a single byte is read and the sender reports
//! that the other device cannot take replies yet. Transfers are untouched.
//!
//! On that connection the sender opens one stream and writes one [`Note`]
//! framed like every other message (big-endian length, postcard bytes). The
//! receiver answers one byte: [`TAKEN`] or [`REFUSED`].
//!
//! Later versions add fields at the end of `Note`; this one reads what it
//! knows and ignores the rest. Nothing here is trusted: see [`Note::checked`].
use crate::messages::encode;
use anyhow::Result;
use serde::{Deserialize, Serialize};

/// The receiver kept the note.
pub const TAKEN: u8 = 1;
/// The receiver did not: no transfer of that kind with that device, a device
/// that may not send quick notes, or a thread that is full.
pub const REFUSED: u8 = 0;

#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Note {
    /// 0 means "nothing here", which is never kept.
    pub v: u8,
    /// The manifest id (64 lowercase hex characters) of the transfer this
    /// replies to. Empty for a quick note about no transfer.
    pub re: String,
    pub text: String,
}

impl Note {
    pub const VERSION: u8 = 1;
    /// The longest note, in characters. Replies are short acknowledgements.
    pub const TEXT: usize = 500;

    /// A reply about the transfer whose manifest id is `re`.
    pub fn reply(re: &str, text: &str) -> Self {
        Self {
            v: Self::VERSION,
            re: re.to_owned(),
            text: text.to_owned(),
        }
    }
    /// A quick note about no transfer.
    pub fn quick(text: &str) -> Self {
        Self::reply("", text)
    }
    /// Never trust what another device says. Control characters other than
    /// line breaks go, the text is trimmed and capped, and a note with no
    /// text, no version or a malformed transfer id is not a note at all.
    pub fn checked(self) -> Option<Self> {
        if self.v == 0 || !(self.re.is_empty() || is_id(&self.re)) {
            return None;
        }
        let text = clean_text(&self.text);
        (!text.is_empty()).then_some(Self {
            v: self.v,
            re: self.re,
            text,
        })
    }
    /// The bytes of the note, without the length in front.
    pub fn encode(&self) -> Result<Vec<u8>> {
        encode(self)
    }
    /// The note in these bytes, checked. Fields from later versions after the
    /// ones known here are ignored; anything unreadable is `None`.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let (note, _later) = postcard::take_from_bytes::<Self>(bytes).ok()?;
        note.checked()
    }
}

/// The note text as it is kept and shown: trimmed, without control
/// characters other than line breaks, at most [`Note::TEXT`] characters.
pub fn clean_text(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(Note::TEXT)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// What a person typed, checked before anything is sent: never cut short
/// silently (too long is an error the page can show), and never empty once
/// cleaned. Returns the text as it will be sent.
pub fn check_input(text: &str) -> Result<String, String> {
    if text.trim().chars().count() > Note::TEXT {
        return Err(format!("Keep it under {} characters.", Note::TEXT));
    }
    let text = clean_text(text);
    if text.is_empty() {
        return Err("Write something first.".to_owned());
    }
    Ok(text)
}

/// A manifest id as `Manifest::id` writes it.
pub fn is_id(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Entry, Manifest,
        messages::{Hello, decode_more},
    };

    fn id() -> String {
        Manifest(vec![Entry {
            name: "a".into(),
            size: 3,
            hash: [1; 32],
            dir: false,
        }])
        .id()
    }

    #[test]
    fn a_reply_round_trips() {
        let note = Note::reply(&id(), "Got it, thanks\nMissing slide 4 though");
        let got = Note::decode(&note.encode().unwrap()).unwrap();
        assert_eq!(got, note);
        let quick = Note::quick("Leaving in 5");
        assert_eq!(Note::decode(&quick.encode().unwrap()).unwrap(), quick);
    }

    #[test]
    fn manifest_ids_are_what_a_reply_points_at() {
        assert!(is_id(&id()));
        assert!(!is_id(""));
        assert!(!is_id(&id().to_uppercase()));
        assert!(!is_id(&format!("{}0", id())));
        assert!(!is_id(&"../".repeat(22)[..64]));
    }

    #[test]
    fn what_a_peer_writes_is_cleaned() {
        let raw = format!("  ok\u{7}\u{1b}[2J\nthanks {}  ", "x".repeat(2000));
        let got = Note::decode(&Note::reply(&id(), &raw).encode().unwrap()).unwrap();
        assert!(got.text.starts_with("ok[2J\nthanks x"));
        assert!(!got.text.chars().any(|c| c.is_control() && c != '\n'));
        assert_eq!(got.text.chars().count(), Note::TEXT);
    }

    #[test]
    fn empty_unversioned_or_misdirected_notes_are_refused() {
        assert_eq!(Note::quick("   \u{7} ").checked(), None);
        assert_eq!(
            Note {
                v: 0,
                ..Note::quick("hi")
            }
            .checked(),
            None
        );
        assert_eq!(Note::reply("not-an-id", "hi").checked(), None);
        assert_eq!(Note::reply(&id().to_uppercase(), "hi").checked(), None);
        assert_eq!(Note::decode(&[]), None);
        assert_eq!(Note::decode(&[0xff; 9]), None);
    }

    #[test]
    fn typed_text_is_checked_before_sending() {
        assert_eq!(check_input("  hi\u{7} there \n").unwrap(), "hi there");
        assert!(check_input("").unwrap_err().contains("Write something"));
        assert!(
            check_input(" \n\u{7} ")
                .unwrap_err()
                .contains("Write something")
        );
        assert!(check_input(&"x".repeat(Note::TEXT)).is_ok());
        let long = "x".repeat(Note::TEXT + 1);
        assert!(check_input(&long).unwrap_err().contains("500"));
        // Surrounding space does not count toward the limit.
        assert!(check_input(&format!("  {}  ", "x".repeat(Note::TEXT))).is_ok());
    }

    /// A later version adds fields at the end; this one still reads the note.
    #[test]
    fn a_later_note_with_more_fields_still_reads() {
        let later = (Note::reply(&id(), "hi"), 7u32, "reaction");
        let got = Note::decode(&encode(&later).unwrap()).unwrap();
        assert_eq!(got.text, "hi");
        assert_eq!(got.re, id());
        let v2 = Note {
            v: 2,
            ..Note::quick("hi")
        };
        assert_eq!(Note::decode(&v2.encode().unwrap()).unwrap().v, 2);
    }

    /// Notes have their own ALPN, which v0.4.2 never offers, so a v0.4.2
    /// peer refuses the handshake instead of misreading a note as a
    /// transfer. Every ALPN stays distinct.
    #[test]
    fn notes_never_share_the_transfer_alpn() {
        let all = [
            crate::ALPN,
            crate::PRESENCE_ALPN,
            crate::DIRECT_ALPN,
            crate::pairing::PAIR_ALPN,
            crate::NOTE_ALPN,
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert_eq!(
            crate::ALPN,
            b"bloop/1",
            "the v0.4.2 transfer ALPN is pinned"
        );
    }

    /// Even if a note's bytes reached a transfer reader by mistake, they
    /// would never read as a file offer.
    #[test]
    fn a_note_is_never_an_offer() {
        let bytes = Note::reply(&id(), "hi").encode().unwrap();
        assert!(decode_more::<Hello>(&bytes).is_err());
    }
}
