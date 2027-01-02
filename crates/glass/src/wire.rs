//! What two computers say to each other on [`ALPN`].
//!
//! Everything in a hurry is a datagram with a type byte first. The rest goes over
//! one stream, each [`Say`] with its length before it. What a later version adds
//! comes at the end of a message, or as a new one, and is skipped here.
use crate::{Mode, Us};
use serde::{Deserialize, Serialize};

pub const ALPN: &[u8] = b"bloop/glass/1";

/// The bytes of a picture part that aren't the picture.
pub const HEAD: usize = 33;
/// The longest picture, in bytes.
pub const LONGEST: usize = 4 << 20;
/// The longest [`Say`], in bytes.
pub const LONGEST_SAY: usize = 1 << 20;
/// Things done with the mouse and keyboard in one datagram at most.
pub const ACTS: usize = 96;
/// Keys held at once at most.
pub const KEYS: usize = 32;

const PART: u8 = 1;
const SOUND: u8 = 2;
const INPUT: u8 = 3;
const FEEL: u8 = 4;
const GOT: u8 = 5;

/// A moment of which only the lower half came over the line, near one that is
/// known. Right as long as they are less than half an hour apart.
pub fn near(known: Us, low: u32) -> Us {
    let away = low.wrapping_sub(known as u32) as i32;
    known.saturating_add_signed(i64::from(away))
}

/// A part of a picture, or a spare one. Pictures are counted from 1; 0 is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part<'a> {
    pub picture: u32,
    /// From `count` on they are the spare ones.
    pub index: u16,
    pub count: u16,
    pub spares: u16,
    /// Of every part, the last one filled up with zeros.
    pub size: u16,
    /// Of the picture.
    pub len: u32,
    /// The picture this one builds on. 0: it can be read by itself.
    pub builds_on: u32,
    /// By the host's clock.
    pub captured: u32,
    pub sent: u32,
    /// The last thing done with mouse or keyboard that the host knew of when the
    /// picture was captured. With it the viewer measures from hand to eye.
    pub hand: u32,
    pub bytes: &'a [u8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound<'a> {
    pub number: u32,
    pub captured: u32,
    pub bytes: &'a [u8],
}

/// Something done with the mouse or the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// How far the mouse went since the beginning, so that one that got lost is
    /// made good by the next.
    Move {
        x: i32,
        y: i32,
    },
    /// Where the pointer is on the screen, from 0 to 65535 both ways.
    At {
        x: u16,
        y: u16,
    },
    /// How far the wheel turned since the beginning, 120 for each notch.
    Wheel {
        x: i32,
        y: i32,
    },
    Button {
        button: u8,
        down: bool,
    },
    /// A key by its place ([`crate::keys`]).
    Key {
        key: u8,
        down: bool,
    },
}

/// What is held and how far everything moved, after the last thing done.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub moved: (i32, i32),
    pub wheel: (i32, i32),
    /// One bit for each.
    pub buttons: u8,
    pub keys: Vec<u8>,
}

/// All that was done and isn't confirmed yet, the oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Input {
    /// The number of the last thing done. `held` is what is true after it.
    pub last: u32,
    pub held: Held,
    pub acts: Vec<(u32, Act)>,
}

/// What the viewer noticed, all of it since the beginning or as it is now, so
/// that one that got lost isn't missed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Feel {
    /// By the viewer's clock.
    pub sent: u32,
    /// `now` of the last [`Got`], and how long ago that came.
    pub echo: u32,
    pub waited: u32,
    /// The newest picture there was a packet of. What is newer stands in line.
    pub seen: u32,
    /// The newest picture that was decoded.
    pub decoded: u32,
    /// The newest picture that can never be decoded.
    pub broken: u32,
    /// Packets that should have come, and that came.
    pub due: u32,
    pub came: u32,
    /// How long packets stand in line somewhere on the way, in microseconds.
    pub queue: u32,
    /// What the narrowest place on the way lets through, in kbit/s. 0: unknown.
    pub width: u32,
    /// What came lately, in kbit/s.
    pub kbps: u32,
    /// Packets missing of one picture, in the worst ones lately. They like to get
    /// lost several at once.
    pub worst: u32,
}

/// The host's answer to every [`Feel`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Got {
    /// `sent` of the [`Feel`].
    pub echo: u32,
    /// When that came and when this left, by the host's clock.
    pub came: u32,
    pub now: u32,
    /// The last thing done with mouse and keyboard that arrived.
    pub hand: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Datagram<'a> {
    Part(Part<'a>),
    Sound(Sound<'a>),
    Input(Input),
    Feel(Feel),
    Got(Got),
}

struct Read<'a>(&'a [u8]);
impl<'a> Read<'a> {
    fn n<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (n, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*n)
    }
    fn u8(&mut self) -> Option<u8> {
        self.n().map(u8::from_be_bytes)
    }
    fn u16(&mut self) -> Option<u16> {
        self.n().map(u16::from_be_bytes)
    }
    fn u32(&mut self) -> Option<u32> {
        self.n().map(u32::from_be_bytes)
    }
    fn pair(&mut self) -> Option<(i32, i32)> {
        Some((self.u32()? as i32, self.u32()? as i32))
    }
}
fn put(to: &mut Vec<u8>, all: &[u32]) {
    all.iter().for_each(|x| to.extend(x.to_be_bytes()));
}

impl<'a> Datagram<'a> {
    /// None for what is damaged, cut, or from a later version.
    pub fn read(bytes: &'a [u8]) -> Option<Self> {
        let mut r = Read(bytes);
        Some(match r.u8()? {
            PART => {
                let part = Part {
                    picture: r.u32()?,
                    index: r.u16()?,
                    count: r.u16()?,
                    spares: r.u16()?,
                    size: r.u16()?,
                    len: r.u32()?,
                    builds_on: r.u32()?,
                    captured: r.u32()?,
                    sent: r.u32()?,
                    hand: r.u32()?,
                    bytes: r.0,
                };
                Self::Part(part.right().then_some(part)?)
            }
            SOUND => Self::Sound(Sound {
                number: r.u32()?,
                captured: r.u32()?,
                bytes: r.0,
            }),
            INPUT => Self::Input(Input::read(&mut r)?),
            FEEL => Self::Feel(Feel {
                sent: r.u32()?,
                echo: r.u32()?,
                waited: r.u32()?,
                seen: r.u32()?,
                decoded: r.u32()?,
                broken: r.u32()?,
                due: r.u32()?,
                came: r.u32()?,
                queue: r.u32()?,
                width: r.u32()?,
                kbps: r.u32()?,
                worst: r.u32()?,
            }),
            GOT => Self::Got(Got {
                echo: r.u32()?,
                came: r.u32()?,
                now: r.u32()?,
                hand: r.u32()?,
            }),
            _ => return None,
        })
    }
    pub fn write(&self) -> Vec<u8> {
        let mut o = vec![];
        match self {
            Self::Part(p) => {
                o.reserve_exact(HEAD + p.bytes.len());
                o.push(PART);
                put(&mut o, &[p.picture]);
                for x in [p.index, p.count, p.spares, p.size] {
                    o.extend(x.to_be_bytes());
                }
                put(&mut o, &[p.len, p.builds_on, p.captured, p.sent, p.hand]);
                o.extend(p.bytes);
            }
            Self::Sound(s) => {
                o.push(SOUND);
                put(&mut o, &[s.number, s.captured]);
                o.extend(s.bytes);
            }
            Self::Input(i) => i.write(&mut o),
            Self::Feel(f) => {
                o.push(FEEL);
                let all = [
                    f.sent, f.echo, f.waited, f.seen, f.decoded, f.broken, f.due, f.came, f.queue,
                    f.width, f.kbps, f.worst,
                ];
                put(&mut o, &all);
            }
            Self::Got(g) => {
                o.push(GOT);
                put(&mut o, &[g.echo, g.came, g.now, g.hand]);
            }
        }
        o
    }
}
impl Part<'_> {
    /// Whether its numbers can be true at all.
    fn right(&self) -> bool {
        let (count, size, len) = (
            usize::from(self.count),
            usize::from(self.size),
            self.len as usize,
        );
        self.picture > 0
            && self.builds_on < self.picture
            && (1..=LONGEST).contains(&len)
            && size > 0
            && size.is_multiple_of(2)
            && self.bytes.len() == size
            && len.div_ceil(size) == count
            && usize::from(self.spares) <= crate::fec::most_spares(count)
            && usize::from(self.index) < count + usize::from(self.spares)
    }
}
impl Input {
    fn read(r: &mut Read) -> Option<Self> {
        let last = r.u32()?;
        let mut held = Held {
            moved: r.pair()?,
            wheel: r.pair()?,
            buttons: r.u8()?,
            keys: vec![],
        };
        let keys = usize::from(r.u8()?);
        if keys > KEYS {
            return None;
        }
        for _ in 0..keys {
            held.keys.push(r.u8()?);
        }
        let count = usize::from(r.u8()?);
        if count > ACTS {
            return None;
        }
        let mut acts = Vec::with_capacity(count);
        for _ in 0..count {
            let number = last.checked_sub(u32::from(r.u16()?))?;
            let act = match r.u8()? {
                0 => r.pair().map(|(x, y)| Act::Move { x, y })?,
                1 => Act::At {
                    x: r.u16()?,
                    y: r.u16()?,
                },
                2 => r.pair().map(|(x, y)| Act::Wheel { x, y })?,
                k @ (3 | 4) => Act::Button {
                    button: r.u8().filter(|b| *b < 8)?,
                    down: k == 4,
                },
                k @ (5 | 6) => Act::Key {
                    key: r.u8()?,
                    down: k == 6,
                },
                _ => return None,
            };
            // In order, and every number once.
            if acts.last().is_some_and(|(n, _)| *n >= number) {
                return None;
            }
            acts.push((number, act));
        }
        Some(Self { last, held, acts })
    }
    fn write(&self, o: &mut Vec<u8>) {
        let pair = |o: &mut Vec<u8>, (x, y): (i32, i32)| put(o, &[x as u32, y as u32]);
        o.push(INPUT);
        put(o, &[self.last]);
        pair(o, self.held.moved);
        pair(o, self.held.wheel);
        o.push(self.held.buttons);
        let keys = &self.held.keys[..self.held.keys.len().min(KEYS)];
        o.push(keys.len() as u8);
        o.extend(keys);
        let acts = &self.acts[self.acts.len().saturating_sub(ACTS)..];
        o.push(acts.len() as u8);
        for (number, act) in acts {
            o.extend(((self.last - number) as u16).to_be_bytes());
            match *act {
                Act::Move { x, y } => {
                    o.push(0);
                    pair(o, (x, y));
                }
                Act::At { x, y } => {
                    o.push(1);
                    o.extend(x.to_be_bytes());
                    o.extend(y.to_be_bytes());
                }
                Act::Wheel { x, y } => {
                    o.push(2);
                    pair(o, (x, y));
                }
                Act::Button { button, down } => o.extend([3 + u8::from(down), button]),
                Act::Key { key, down } => o.extend([5 + u8::from(down), key]),
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Codec {
    H264,
    Hevc,
    Av1,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub id: u32,
    pub name: String,
    pub w: u32,
    pub h: u32,
    /// Pictures a second.
    pub refresh: u32,
}
/// A way into a server that carries packets between two networks. For some hours only.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pass {
    /// As WebRTC writes them: `turn:host:port?transport=udp`.
    pub servers: Vec<String>,
    pub user: String,
    pub pass: String,
}
impl std::fmt::Debug for Pass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pass")
    }
}
/// What helps two computers meet whose networks keep them apart.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Help {
    /// Where packets of this one come from.
    pub from: Vec<std::net::IpAddr>,
    /// An address it opened at a server.
    pub at: Option<std::net::SocketAddr>,
    pub pass: Option<Pass>,
    /// Where on this computer it goes to the other one's address at its server.
    pub door: Option<std::net::SocketAddr>,
}
/// What goes over the stream. New ones and new fields only at the end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Say {
    /// The viewer's first words: what it can decode, best first, and its screen.
    Hello {
        codecs: Vec<Codec>,
        mode: Mode,
        w: u32,
        h: u32,
        refresh: u32,
    },
    /// The host's answer.
    Welcome {
        codec: Codec,
        screens: Vec<Screen>,
    },
    Choose {
        mode: Mode,
        screen: u32,
    },
    /// The pointer, which the viewer draws. Four bytes a point: red, green, blue
    /// and how solid it is.
    Pointer {
        w: u16,
        h: u16,
        /// The point of it that touches.
        x: u16,
        y: u16,
        rgba: Vec<u8>,
    },
    /// A program hid or locked the pointer, or gave it back.
    PointerLocked(bool),
    Clipboard(String),
    /// Why it is over.
    End(End),
    /// Pictures come like this from now on.
    Kind {
        codec: Codec,
        w: u32,
        h: u32,
    },
    /// The host can't be used from elsewhere now, or can again.
    Shut(Option<Shut>),
    /// Somebody at the host uses it, or no longer. Until then nothing done here counts.
    Person(bool),
    /// The first word on the line the host opens in turn, which brings the pictures.
    Pictures,
    /// It goes through a public relay, or what is done against that.
    Help(Help),
    /// What the viewer wants beside the picture, said before [`Say::Choose`]: what the host
    /// plays, and that what is copied on one side can be pasted on the other.
    Share {
        sound: bool,
        copies: bool,
    },
    /// A piece of what was copied. Together they are what [`Pieces`] gives back.
    Copied {
        last: bool,
        bytes: Vec<u8>,
    },
}
/// So much of what was copied goes at once, as the pointer uses the same way.
const PIECE: usize = 128 << 10;
/// What was copied, in pieces to be said one after the other.
pub fn pieces(all: &[u8]) -> Vec<Say> {
    let count = all.len().div_ceil(PIECE);
    (all.chunks(PIECE).enumerate())
        .map(|(i, bytes)| Say::Copied {
            last: i + 1 == count,
            bytes: bytes.into(),
        })
        .collect()
}
/// Puts the pieces together again.
#[derive(Debug, Default)]
pub struct Pieces(Vec<u8>, bool);
impl Pieces {
    /// The whole once its last piece is here. Nothing of one that is larger than `most`.
    pub fn add(&mut self, last: bool, bytes: &[u8], most: usize) -> Option<Vec<u8>> {
        self.1 |= self.0.len() + bytes.len() > most;
        if self.1 {
            self.0 = vec![];
        } else {
            self.0.extend_from_slice(bytes);
        }
        if !last {
            return None;
        }
        let much = std::mem::take(&mut self.1);
        let all = std::mem::take(&mut self.0);
        (!much).then_some(all)
    }
}
#[cfg(test)]
#[test]
fn what_was_copied_comes_together_again_unless_it_is_too_large() {
    let mut there = Pieces::default();
    let mut go = |long: usize, most: usize| {
        let all: Vec<u8> = (0..long).map(|i| i as u8).collect();
        let mut got = vec![];
        for say in pieces(&all) {
            assert!(say.write().unwrap().len() <= LONGEST_SAY);
            let Say::Copied { last, bytes } = say else {
                panic!()
            };
            got.extend(there.add(last, &bytes, most));
        }
        (got.len() == 1).then(|| assert_eq!(got[0], all)).is_some()
    };
    assert!(go(10, 1 << 20));
    assert!(go(PIECE * 3, 1 << 20));
    assert!(!go(PIECE * 3 + 1, PIECE * 3));
    assert!(go(PIECE + 1, 1 << 20));
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    /// Somebody closed it.
    Closed,
    /// It isn't allowed, or no longer.
    NotAllowed,
    /// The host can't show its screen.
    NoScreen,
    /// Neither can use what the other has.
    NoCodec,
    /// The person has to say at the viewer that it is them.
    Locked,
    /// The person at the host has not allowed the whole screen.
    Ask,
    /// The viewer is no computer of the person's own.
    NotYours,
    /// Another device sees or uses it.
    Busy,
    /// Something broke at the host.
    Broken,
}
impl End {
    /// The reason, as Bloop's window knows it.
    pub fn word(self) -> &'static str {
        match self {
            End::Closed => "closed",
            End::NotAllowed => "no-lease",
            End::NoScreen => "no-whole-screen",
            End::NoCodec => "no-codec",
            End::Locked => "locked",
            End::Ask => "ask-screen",
            End::NotYours => "not-yours",
            End::Busy => "screen-busy",
            End::Broken => "screen-broken",
        }
    }
}
/// Why the host can't be used from elsewhere at this moment. Its system keeps every
/// normal program out there, and Bloop doesn't work around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shut {
    /// The sign-in screen, the lock, or the question for an administrator.
    Windows,
    /// The program in front runs as administrator, and Bloop does not.
    Administrator,
    /// Bloop can't use the mouse and keyboard, or can't notice who sits there.
    Hands,
}
impl Shut {
    /// For the person who looks at it.
    pub fn words(self) -> &'static str {
        match self {
            Shut::Windows => {
                "Windows shows its sign-in screen or asks for an administrator. That can only be answered at that computer."
            }
            Shut::Administrator => {
                "The program in front runs as administrator, so Windows lets nobody use it from elsewhere. Click another window, or answer at that computer."
            }
            Shut::Hands => "Bloop can’t use the mouse and keyboard there, so you can only look.",
        }
    }
}
impl Say {
    /// With its length before it, ready for the stream.
    pub fn write(&self) -> crate::Result<Vec<u8>> {
        let bytes = postcard::to_stdvec(self).map_err(|e| e.to_string())?;
        if bytes.len() > LONGEST_SAY {
            return Err("That is too large to send.".into());
        }
        let mut all = (bytes.len() as u32).to_be_bytes().to_vec();
        all.extend(bytes);
        Ok(all)
    }
    /// Without its length. None for what a later version says.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        postcard::take_from_bytes(bytes)
            .ok()
            .map(|(say, _later)| say)
    }
}
