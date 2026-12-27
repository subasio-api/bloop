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
//! [`Content`], as [`Files`] already is. This one answers [`Answer::Refused`] to an ask it does not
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
/// The most messages one [`Ask::Read`] names.
pub const READS: usize = 256;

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
    /// I am writing to you right now. Only from someone who chose to say so.
    /// Nothing keeps it.
    Typing,
    /// I have read these messages of yours, at most [`READS`]. Only from
    /// someone who chose to say so.
    Read {
        ids: Vec<MessageId>,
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
    /// It is on this device's disk, now or from an earlier try. Also the
    /// answer to `Typing` and `Read`: noted.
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
    /// What a [`Content::FILES`] is about. Written after the other fields, and
    /// only for that kind.
    #[serde(skip)]
    pub files: Option<Files>,
}
/// Files sent along with a message. They travel as an ordinary transfer, which
/// is offered, accepted and verified like any other; this only says which one
/// belongs here. `text` is what was written with them, and may be empty.
#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Files {
    /// The transfer's manifest id.
    pub transfer: [u8; 32],
    /// The device the files go to. The message goes to all of a person's.
    pub to: [u8; 32],
    /// The first file or folder.
    pub name: String,
    pub count: u32,
    pub total: u64,
    /// A small picture of the first image, or empty.
    pub preview: Vec<u8>,
}
impl Files {
    /// The largest preview, as in an offer.
    pub const PREVIEW: usize = crate::More::THUMB_BYTES;
    const NAME: usize = 255;

    /// Nothing another device says is trusted. A preview that is too large or
    /// no image is dropped, and the rest stays.
    fn checked(mut self) -> Option<Self> {
        self.name = (self.name.chars())
            .filter(|c| !c.is_control())
            .take(Self::NAME)
            .collect();
        if self.preview.len() > Self::PREVIEW || crate::image_kind(&self.preview).is_none() {
            self.preview = vec![];
        }
        (!self.name.trim().is_empty() && self.count > 0).then_some(self)
    }
}
impl Content {
    pub const TEXT: u8 = 0;
    pub const FILES: u8 = 1;

    pub fn encode(&self) -> Result<Vec<u8>> {
        Ok(match &self.files {
            Some(files) => postcard::to_stdvec(&(self, files))?,
            None => postcard::to_stdvec(self)?,
        })
    }
    /// The content in these bytes, checked.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let (mut content, later) = postcard::take_from_bytes::<Self>(bytes).ok()?;
        if content.kind == Self::FILES {
            let (files, _later) = postcard::take_from_bytes::<Files>(later).ok()?;
            content.files = Some(files.checked()?);
        }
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
/// What a person typed to go with files. It may be empty, and is short enough
/// to travel with the offer too, for a device without messages.
pub fn check_caption(text: &str) -> Result<String> {
    ensure!(
        text.trim().chars().count() <= crate::Extra::MESSAGE,
        "Keep the text with files under {} characters.",
        crate::Extra::MESSAGE
    );
    Ok(clean(text))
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
            files: None,
        }
    }
    fn files() -> Files {
        Files {
            transfer: [1; 32],
            to: [2; 32],
            name: "a.jpg".into(),
            count: 1,
            total: 300,
            preview: vec![0xff, 0xd8, 0xff, 0xe0],
        }
    }
    fn with(files: Files) -> Content {
        Content {
            kind: Content::FILES,
            files: Some(files),
            ..content("")
        }
    }

    #[test]
    fn files_follow_the_content_and_are_checked() {
        let sent = with(files());
        let bytes = sent.encode().unwrap();
        assert_eq!(Content::decode(&bytes), Some(sent));
        // Later fields are ignored here as well.
        let later = [bytes.clone(), vec![9; 5]].concat();
        assert_eq!(Content::decode(&later), Some(with(files())));
        // Cut short, without a name or without a file: not a message.
        assert_eq!(Content::decode(&bytes[..bytes.len() - 5]), None);
        for bad in [
            Files {
                name: " \u{7}".into(),
                ..files()
            },
            Files {
                count: 0,
                ..files()
            },
        ] {
            assert_eq!(Content::decode(&with(bad).encode().unwrap()), None);
        }
        // What is no small image is never shown as one.
        for preview in [b"<svg onload=x>".to_vec(), vec![0xff; 9], {
            let mut big = vec![0; Files::PREVIEW + 1];
            big[..4].copy_from_slice(&[0xff, 0xd8, 0xff, 0xe0]);
            big
        }] {
            let odd = with(Files { preview, ..files() });
            let got = Content::decode(&odd.encode().unwrap()).unwrap();
            assert!(got.files.unwrap().preview.is_empty());
        }
    }

    #[test]
    fn the_largest_message_fits_a_frame() {
        let mut preview = vec![0; Files::PREVIEW];
        preview[..4].copy_from_slice(&[0xff, 0xd8, 0xff, 0xe0]);
        let most = Content {
            text: "\u{1f600}".repeat(TEXT),
            ..with(Files {
                name: "\u{1f600}".repeat(Files::NAME),
                preview,
                ..files()
            })
        };
        // Sealing adds a few hundred bytes at most.
        assert!(most.encode().unwrap().len() + 1024 < FRAME);
        let ids = Ask::Read {
            ids: vec![[9; 16]; READS],
        };
        assert!(postcard::to_stdvec(&ids).unwrap().len() < FRAME);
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
        assert_eq!(ask(&Ask::Typing), "05");
        assert_eq!(ask(&Ask::Read { ids: vec![id] }), format!("0601{seven}"));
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
        let (one, two) = ("01".repeat(32), "02".repeat(32));
        assert_eq!(
            hex(&with(files()).encode().unwrap()),
            format!(
                "01{}0501{}00{one}{two}05612e6a706701ac0204ffd8ffe0",
                "07".repeat(16),
                "08".repeat(16)
            )
        );
    }
}
