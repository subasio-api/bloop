//! A window of one computer, shown on another device. A call and Reach both
//! carry it like this, on a connection they already have:
//!
//! - one stream. Down it come [`Down`] and the exact pixels, up it goes [`Up`];
//! - beside it, moving pictures as datagrams (`screen::packet`).
//!
//! [`Viewer`] is the watching end, the same in the desktop engine and in the
//! phone's. It gives the page short messages: a byte that says what it is, then
//! for [`SAID`] JSON, for [`PICTURE`] the number (u32) and the picture as
//! `screen::packet::seal` wrote it, for [`EXACT`] what `screen::patch::open` gives.
use anyhow::{Context, Result, ensure};
pub use screen::{Held, Key, Touch, pace::Mode};
use screen::{
    packet::{self, Joiner},
    patch,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const SAID: u8 = 0;
pub const PICTURE: u8 = 1;
pub const EXACT: u8 = 2;
/// Added to these three for a computer's own picture of what it shows.
pub const OWN: u8 = 4;
/// The longest piece on the stream.
const PIECE: usize = 1 << 20;
/// Letters typed at once.
pub const TEXT: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "kebab-case")]
pub enum Down {
    /// The first thing.
    Open { app: String, title: String },
    /// How much the line can take.
    Mode { mode: Mode },
    /// The window shows something private just now, so nothing of it comes.
    Hidden { on: bool },
    /// Touches do nothing: `person` while somebody uses that computer, `behind`
    /// while the window is not in front, or a reason of the rules.
    Held { why: String },
    /// Somebody's pointer or a line that is being drawn.
    Mark(Mark),
    /// Why it ended: `over`, `gone`, or a reason of the rules.
    Over { why: String },
}
/// Shown for a moment and kept nowhere. Places go from 0 to 65535.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub x: u16,
    pub y: u16,
    /// It draws; otherwise it only points.
    pub ink: bool,
    /// Not joined to the one before.
    pub begins: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "kebab-case")]
pub enum Up {
    Again {
        n: u32,
        parts: Vec<u16>,
    },
    /// A picture that needs none before it, or with `all` everything again.
    Anew {
        all: bool,
    },
    /// So much is lost, in percent. Said every second.
    Seen {
        lost: u8,
    },
    Mark(Mark),
    /// Only Reach listens to this.
    Touch {
        touch: Touch,
    },
    Bye,
}

pub async fn put_down(to: &mut (impl AsyncWrite + Unpin), x: &Down) -> Result<()> {
    put(to, SAID, &serde_json::to_vec(x)?).await
}
pub async fn put_exact(to: &mut (impl AsyncWrite + Unpin), patch: &[u8]) -> Result<()> {
    put(to, EXACT, patch).await
}
async fn put(to: &mut (impl AsyncWrite + Unpin), kind: u8, bytes: &[u8]) -> Result<()> {
    ensure!(bytes.len() < PIECE, "Too much at once");
    let mut all = Vec::with_capacity(5 + bytes.len());
    all.extend((bytes.len() as u32 + 1).to_be_bytes());
    all.push(kind);
    all.extend(bytes);
    to.write_all(&all).await?;
    Ok(())
}
/// The next piece for [`Viewer::piece`].
pub async fn take_down(from: &mut (impl AsyncRead + Unpin)) -> Result<Vec<u8>> {
    let len = from.read_u32().await? as usize;
    ensure!((1..=PIECE).contains(&len), "Not a piece of a picture");
    let mut all = vec![0; len];
    from.read_exact(&mut all).await?;
    Ok(all)
}

/// The watching end.
#[derive(Default)]
pub struct Viewer {
    joiner: Joiner,
    told: Duration,
}
impl Viewer {
    /// A datagram. Anything else but a picture's is ignored.
    pub fn packet(&mut self, bytes: &[u8], now: Duration) {
        if packet::is_picture(bytes) {
            self.joiner.take(bytes, now);
        }
    }
    /// A piece from the stream, as a message for the page. `None` for what a
    /// later version says.
    pub fn piece(&self, piece: &[u8]) -> Result<Option<Vec<u8>>> {
        let (kind, bytes) = piece.split_first().context("Empty")?;
        match *kind {
            SAID => match serde_json::from_slice::<Down>(bytes) {
                Ok(said) => Ok(Some([&[SAID][..], &serde_json::to_vec(&said)?].concat())),
                Err(_) => Ok(None),
            },
            EXACT => {
                let open = patch::open(bytes).context("Not a piece of a picture")?;
                Ok(Some([&[EXACT][..], &open].concat()))
            }
            _ => Ok(None),
        }
    }
    /// The pictures that can be drawn now, and what to say. To be asked after
    /// each packet, and every few milliseconds while they come.
    pub fn poll(&mut self, now: Duration) -> (Vec<Vec<u8>>, Vec<Up>) {
        let (pictures, asks) = self.joiner.poll(now);
        let pictures = pictures
            .into_iter()
            .map(|(n, p)| [&[PICTURE][..], &n.to_be_bytes(), &p].concat())
            .collect();
        let mut ups: Vec<Up> = (asks.into_iter())
            .map(|ask| match ask {
                packet::Ask::Again(n, parts) => Up::Again { n, parts },
                packet::Ask::Anew => Up::Anew { all: false },
            })
            .collect();
        if now.saturating_sub(self.told) >= Duration::from_secs(1) {
            self.told = now;
            ups.push(Up::Seen {
                lost: self.joiner.lost(),
            });
        }
        (pictures, ups)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page writes and reads these.
    #[test]
    fn the_wire_does_not_move() {
        let up = |text: &str, up: Up| {
            assert_eq!(serde_json::to_string(&up).unwrap(), text);
            assert_eq!(serde_json::from_str::<Up>(text).unwrap(), up);
        };
        let mark = Mark {
            x: 1,
            y: 65535,
            ink: true,
            begins: false,
        };
        up(r#"{"say":"anew","all":true}"#, Up::Anew { all: true });
        up(
            r#"{"say":"mark","x":1,"y":65535,"ink":true,"begins":false}"#,
            Up::Mark(mark),
        );
        up(
            r#"{"say":"touch","touch":{"do":"press","x":5,"y":6,"down":true,"right":false}}"#,
            Up::Touch {
                touch: Touch::Press {
                    x: 5,
                    y: 6,
                    down: true,
                    right: false,
                },
            },
        );
        up(
            r#"{"say":"touch","touch":{"do":"key","key":"page-up","down":true,"with":{"main":true,"shift":false,"alt":false}}}"#,
            Up::Touch {
                touch: Touch::Key {
                    key: Key::PageUp,
                    down: true,
                    with: Held {
                        main: true,
                        ..Default::default()
                    },
                },
            },
        );
        let down = serde_json::to_string(&Down::Mode {
            mode: Mode::VoiceOnly,
        })
        .unwrap();
        assert_eq!(down, r#"{"say":"mode","mode":"voice-only"}"#);
    }
    #[tokio::test]
    async fn pieces_arrive_and_nonsense_is_an_error_or_skipped() {
        let viewer = Viewer::default();
        let mut wire = vec![];
        put_down(&mut wire, &Down::Hidden { on: true })
            .await
            .unwrap();
        let piece = take_down(&mut &wire[..]).await.unwrap();
        let said = viewer.piece(&piece).unwrap().unwrap();
        assert_eq!(
            said,
            [&[SAID][..], br#"{"say":"hidden","on":true}"#].concat()
        );
        assert!(viewer.piece(br#" {"say":"later"}"#).unwrap().is_none());
        assert!(
            viewer
                .piece(&[&[SAID][..], br#"{"say":"later"}"#].concat())
                .unwrap()
                .is_none()
        );
        assert!(viewer.piece(&[EXACT, 1, 2, 3]).is_err() && viewer.piece(&[]).is_err());
        assert!(take_down(&mut &[255u8; 9][..]).await.is_err());
    }
}
