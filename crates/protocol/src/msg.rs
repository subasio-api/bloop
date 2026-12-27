//! Bloop Message on the wire: `bloop/msg/1`, offered under its own ALPN
//! ([`MSG_ALPN`](crate::MSG_ALPN)) and only while that module is on.
//!
//! On that connection the sender opens a stream for each [`Ask`], framed like
//! every other message (big-endian length, postcard bytes), and reads one
//! [`Answer`]. The connection proves who both devices are.
//!
//! A message is sealed once (see [`ratchet`](crate::ratchet)) and the same
//! bytes are sent until they are acknowledged, under an id that never changes.
//! So a retry can be recognised without opening it.
//!
//! Later versions add variants at the end of the enums and fields after
//! [`Content`]. This one answers [`Answer::Refused`] to an ask it does not
//! know, and ignores what follows a content. Nothing here is trusted before
//! [`Content::checked`].
use crate::ratchet::Sealed;
use anyhow::{Result, ensure};
use iroh::endpoint::{RecvStream, SendStream};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Random, chosen by the author.
pub type MessageId = [u8; 16];

/// The largest frame read: a full text of four-byte characters, several times.
pub const FRAME: usize = 64 * 1024;
/// The longest text, in characters.
pub const TEXT: usize = 4000;

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Keys to start a line with, for a device that has none yet.
    Keys,
    Take {
        id: MessageId,
        sealed: Sealed,
    },
    /// Would you keep sealed messages for this device while I am off? Only
    /// ever asked of a person's own other computer.
    Holds {
        to: [u8; 32],
    },
    /// Keep this for `to`, for at most `left` milliseconds. It cannot be
    /// opened by the one that keeps it.
    Hold {
        to: [u8; 32],
        id: MessageId,
        sealed: Sealed,
        left: u64,
    },
    /// What `from`, another computer of the same person, sealed for you.
    Carry {
        from: [u8; 32],
        id: MessageId,
        sealed: Sealed,
    },
}
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Not allowed, or not understood.
    Refused,
    Keys {
        identity: [u8; 32],
        one_time: [u8; 32],
    },
    /// It is on this device's disk, now or from an earlier try.
    Kept,
    /// This device cannot open it: it lost the line. Start a new one.
    Unreadable,
    /// Held here for the other device, which does not have it yet.
    Held,
}

/// What a sealed message says.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Content {
    pub kind: u8,
    /// The same id as outside the seal.
    pub id: MessageId,
    /// The author's clock, in milliseconds since 1970. Only shown.
    pub at: u64,
    /// The message this one answers.
    pub re: Option<MessageId>,
    pub text: String,
}
impl Content {
    pub const TEXT: u8 = 0;

    pub fn encode(&self) -> Result<Vec<u8>> {
        Ok(postcard::to_stdvec(self)?)
    }
    /// The content in these bytes, checked.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let (content, _later) = postcard::take_from_bytes::<Self>(bytes).ok()?;
        content.checked()
    }
    /// Control characters other than line breaks go, and the text is capped.
    /// A kind from a later version is kept, so it can be said that something
    /// arrived that this version cannot show.
    pub fn checked(self) -> Option<Self> {
        let text = clean(&self.text);
        (self.kind != Self::TEXT || !text.is_empty()).then_some(Self { text, ..self })
    }
}

fn clean(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(TEXT)
        .collect::<String>()
        .trim()
        .to_owned()
}
/// What a person typed, as it will be sent. Never cut short silently.
pub fn check_input(text: &str) -> Result<String> {
    ensure!(
        text.trim().chars().count() <= TEXT,
        "Keep it under {TEXT} characters."
    );
    let text = clean(text);
    ensure!(!text.is_empty(), "Write something first.");
    Ok(text)
}

pub async fn put<T: Serialize>(s: &mut SendStream, x: &T) -> Result<()> {
    let bytes = postcard::to_stdvec(x)?;
    ensure!(bytes.len() <= FRAME, "Message too large");
    s.write_u32(bytes.len() as u32).await?;
    s.write_all(&bytes).await?;
    s.finish()?;
    Ok(())
}
/// The frame on this stream, or `None` when it is not one this version knows.
pub async fn take<T: DeserializeOwned>(r: &mut RecvStream) -> Result<Option<T>> {
    let n = r.read_u32().await? as usize;
    ensure!(n <= FRAME, "Oversized message");
    let mut bytes = vec![0; n];
    r.read_exact(&mut bytes).await?;
    Ok(postcard::take_from_bytes(&bytes).ok().map(|(x, _later)| x))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content(text: &str) -> Content {
        Content {
            kind: Content::TEXT,
            id: [7; 16],
            at: 5,
            re: Some([8; 16]),
            text: text.into(),
        }
    }

    #[test]
    fn a_content_round_trips_and_later_fields_are_ignored() {
        let c = content("hi\nthere");
        assert_eq!(Content::decode(&c.encode().unwrap()), Some(c.clone()));
        let later = postcard::to_stdvec(&(&c, 9u32, "reaction")).unwrap();
        assert_eq!(Content::decode(&later), Some(c));
        assert_eq!(Content::decode(&[]), None);
        assert_eq!(Content::decode(&[0xff; 40]), None);
    }

    #[test]
    fn what_a_peer_writes_is_cleaned() {
        let long = format!("  a\u{7}\u{1b}[2J{} ", "é".repeat(2 * TEXT));
        let got = content(&long).checked().unwrap();
        assert!(got.text.starts_with("a[2Jé"));
        assert_eq!(got.text.chars().count(), TEXT);
        assert_eq!(content(" \u{7}\n ").checked(), None);
        // Something a later version sends is still known to have arrived.
        let later = Content {
            kind: 200,
            ..content("")
        };
        assert_eq!(later.clone().checked(), Some(later));
    }

    #[test]
    fn typed_text_is_never_cut_short() {
        assert_eq!(check_input(" hi \n").unwrap(), "hi");
        assert!(check_input(&"x".repeat(TEXT)).is_ok());
        assert!(check_input(&"x".repeat(TEXT + 1)).is_err());
        assert!(check_input(" \u{7} ").is_err());
    }

    /// These bytes are the protocol. A change here breaks released copies.
    #[test]
    fn the_wire_does_not_move() {
        let hex = |x: &[u8]| -> String { x.iter().map(|b| format!("{b:02x}")).collect::<String>() };
        let sealed = Sealed {
            first: true,
            line: "L".into(),
            bytes: vec![1, 2],
        };
        let (id, other) = ([7; 16], [9; 32]);
        let ask = |a: &Ask| hex(&postcard::to_stdvec(a).unwrap());
        assert_eq!(ask(&Ask::Keys), "00");
        assert_eq!(
            ask(&Ask::Take {
                id,
                sealed: sealed.clone()
            }),
            format!("01{}01014c020102", "07".repeat(16))
        );
        let (seven, nine) = ("07".repeat(16), "09".repeat(32));
        assert_eq!(ask(&Ask::Holds { to: other }), format!("02{nine}"));
        let hold = Ask::Hold {
            to: other,
            id,
            sealed: sealed.clone(),
            left: 5,
        };
        assert_eq!(ask(&hold), format!("03{nine}{seven}01014c02010205"));
        let from = other;
        assert_eq!(
            ask(&Ask::Carry { from, id, sealed }),
            format!("04{nine}{seven}01014c020102")
        );
        let answer = |a: &Answer| hex(&postcard::to_stdvec(a).unwrap());
        assert_eq!(answer(&Answer::Refused), "00");
        let keys = Answer::Keys {
            identity: [1; 32],
            one_time: [2; 32],
        };
        assert_eq!(
            answer(&keys),
            format!("01{}{}", "01".repeat(32), "02".repeat(32))
        );
        assert_eq!(answer(&Answer::Kept), "02");
        assert_eq!(answer(&Answer::Unreadable), "03");
        assert_eq!(answer(&Answer::Held), "04");
        assert_eq!(
            hex(&content("hi").encode().unwrap()),
            format!("00{}0501{}026869", "07".repeat(16), "08".repeat(16))
        );
    }
}
