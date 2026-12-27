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
//! [`Content`], as [`Files`] and [`Voice`] already are. This one answers [`Answer::Refused`] to an ask it does not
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
    /// Where to ring this phone when something waits for it while it is away,
    /// or `None` to stop. See [`Push`].
    Wake {
        push: Option<Push>,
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

/// How to make a phone show that something is waiting. The phone's browser gave
/// it an address at Apple, Google or Mozilla, which shows a notice only for
/// whoever holds this key. The phone made the key itself, for nothing else. What
/// is sent there has no content at all, so nobody can put any in.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Push {
    pub endpoint: String,
    /// The P-256 key pair: the point, uncompressed, and the number behind it.
    pub public: Vec<u8>,
    pub private: [u8; 32],
}
impl std::fmt::Debug for Push {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Push")
    }
}
impl Push {
    /// The services browsers use. Nothing else is ever called, whatever a phone
    /// says: a computer must not be made to knock on doors for somebody.
    const SERVICES: [&str; 4] = [
        "push.apple.com",
        "fcm.googleapis.com",
        "push.services.mozilla.com",
        "notify.windows.com",
    ];
    pub fn checked(self) -> Option<Self> {
        (self.origin().is_some() && self.public.len() == 65 && self.public[0] == 4).then_some(self)
    }
    /// The service it belongs to, as `https://host`.
    pub fn origin(&self) -> Option<String> {
        let at = url::Url::parse(&self.endpoint).ok()?;
        let host = at.host_str()?;
        let known = (Self::SERVICES.iter()).any(|s| {
            host.strip_suffix(s)
                .is_some_and(|x| x.is_empty() || x.ends_with('.'))
        });
        let plain = at.scheme() == "https"
            && at.port().is_none()
            && at.username().is_empty()
            && at.password().is_none();
        (known && plain && self.endpoint.len() <= 2048).then(|| format!("https://{host}"))
    }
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
    /// What a [`Content::VOICE`] brings, written the same way.
    #[serde(skip)]
    pub voice: Option<Voice>,
}
/// A piece of a voice note. A note is sent while it is being spoken, so it is
/// several messages, each kept and acknowledged like any other. The pieces of
/// one note, put together in order, are one Opus recording.
#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Voice {
    /// The note it belongs to: the id of the message with the first piece.
    pub note: MessageId,
    pub part: u16,
    /// Nothing comes after it. Such a piece may be empty.
    pub last: bool,
    /// How long the note is up to here, in milliseconds.
    pub ms: u32,
    pub bytes: Vec<u8>,
}
impl Voice {
    /// The most bytes of one piece. With its seal it fits a frame.
    pub const PART: usize = 40 * 1024;
    /// The most pieces of one note.
    pub const PARTS: u16 = 300;
    /// The longest note that is recorded. A little more is read.
    pub const LENGTH: u32 = 2 * 60 * 1000;

    /// The container a recording starts with, as browsers name it. Only what
    /// browsers record Opus in.
    pub fn kind(bytes: &[u8]) -> Option<&'static str> {
        match bytes {
            [0x1a, 0x45, 0xdf, 0xa3, ..] => Some("audio/webm"),
            [b'O', b'g', b'g', b'S', ..] => Some("audio/ogg"),
            _ => None,
        }
    }
    fn checked(self, id: &MessageId) -> Option<Self> {
        let first = self.part == 0;
        (self.bytes.len() <= Self::PART
            && (self.last || !self.bytes.is_empty())
            && self.part < Self::PARTS
            && self.ms <= 2 * Self::LENGTH
            && first == (self.note == *id)
            && (!first || Self::kind(&self.bytes).is_some()))
        .then_some(self)
    }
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
    pub const VOICE: u8 = 2;

    pub fn encode(&self) -> Result<Vec<u8>> {
        Ok(match (&self.files, &self.voice) {
            (Some(files), _) => postcard::to_stdvec(&(self, files))?,
            (_, Some(voice)) => postcard::to_stdvec(&(self, voice))?,
            _ => postcard::to_stdvec(self)?,
        })
    }
    /// The content in these bytes, checked.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let (mut content, later) = postcard::take_from_bytes::<Self>(bytes).ok()?;
        if content.kind == Self::FILES {
            let (files, _later) = postcard::take_from_bytes::<Files>(later).ok()?;
            content.files = Some(files.checked()?);
        }
        if content.kind == Self::VOICE {
            let (voice, _later) = postcard::take_from_bytes::<Voice>(later).ok()?;
            content.voice = Some(voice.checked(&content.id)?);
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
            voice: None,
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

    fn spoken(voice: Voice) -> Content {
        Content {
            kind: Content::VOICE,
            voice: Some(voice),
            ..content("")
        }
    }
    fn voice() -> Voice {
        Voice {
            note: [7; 16],
            part: 0,
            last: false,
            ms: 1000,
            bytes: vec![0x1a, 0x45, 0xdf, 0xa3],
        }
    }

    #[test]
    fn a_piece_of_a_voice_note_is_checked() {
        let sent = spoken(voice());
        let bytes = sent.encode().unwrap();
        assert_eq!(Content::decode(&bytes), Some(sent.clone()));
        let later = [bytes.clone(), vec![9; 5]].concat();
        assert_eq!(Content::decode(&later), Some(sent));
        assert_eq!(Content::decode(&bytes[..bytes.len() - 1]), None);
        let next = Voice {
            note: [1; 16],
            part: 1,
            bytes: vec![1],
            ..voice()
        };
        // The end may bring nothing more.
        let end = Voice {
            last: true,
            bytes: vec![],
            ..next.clone()
        };
        for good in [next.clone(), end] {
            assert!(Content::decode(&spoken(good).encode().unwrap()).is_some());
        }
        for bad in [
            // No recording, or one of another kind.
            Voice {
                bytes: b"<svg onload=x>".to_vec(),
                ..voice()
            },
            // The first piece names the note, and no other does.
            Voice {
                note: [1; 16],
                ..voice()
            },
            Voice {
                note: [7; 16],
                ..next.clone()
            },
            Voice {
                bytes: vec![],
                ..next.clone()
            },
            Voice {
                bytes: vec![1; Voice::PART + 1],
                ..next.clone()
            },
            Voice {
                part: Voice::PARTS,
                ..next.clone()
            },
            Voice {
                ms: u32::MAX,
                ..next
            },
        ] {
            let bytes = spoken(bad.clone()).encode().unwrap();
            assert_eq!(Content::decode(&bytes), None, "{} {}", bad.part, bad.ms);
        }
    }

    #[test]
    fn only_the_browsers_own_services_are_rung() {
        let push = |endpoint: &str| Push {
            endpoint: endpoint.into(),
            public: [vec![4], vec![1; 64]].concat(),
            private: [3; 32],
        };
        for (good, origin) in [
            (
                "https://web.push.apple.com/QGuQyavXutnMH",
                "https://web.push.apple.com",
            ),
            (
                "https://fcm.googleapis.com/fcm/send/a:b",
                "https://fcm.googleapis.com",
            ),
            (
                "https://updates.push.services.mozilla.com/wpush/v2/x",
                "https://updates.push.services.mozilla.com",
            ),
            (
                "https://wns2-am3p.notify.windows.com/w/?token=x",
                "https://wns2-am3p.notify.windows.com",
            ),
        ] {
            assert_eq!(push(good).origin().as_deref(), Some(origin));
            assert!(push(good).checked().is_some());
        }
        for bad in [
            "http://web.push.apple.com/x",
            "https://evilpush.apple.com.example/x",
            "https://notpush.apple.com/x",
            "https://web.push.apple.com:8443/x",
            "https://me@web.push.apple.com/x",
            "https://127.0.0.1/x",
            "https://192.168.1.1/x",
            "file:///etc/passwd",
            "",
        ] {
            assert!(push(bad).checked().is_none(), "{bad}");
        }
        let key = Push {
            public: vec![4; 64],
            ..push("https://web.push.apple.com/x")
        };
        assert!(key.checked().is_none());
        // It never ends up in a log.
        assert_eq!(
            format!("{:?}", push("https://web.push.apple.com/x")),
            "Push"
        );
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
        let piece = spoken(Voice {
            bytes: vec![0x1a; Voice::PART],
            ..voice()
        });
        assert!(piece.encode().unwrap().len() + 1024 < FRAME);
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
        assert_eq!(ask(&Ask::Wake { push: None }), "0700");
        let push = Some(Push {
            endpoint: "e".into(),
            public: vec![4, 5],
            private: other,
        });
        assert_eq!(ask(&Ask::Wake { push }), format!("07010165020405{nine}"));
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
        assert_eq!(
            hex(&spoken(voice()).encode().unwrap()),
            format!(
                "02{seven}0501{}00{seven}0000e807041a45dfa3",
                "08".repeat(16)
            )
        );
    }
}
