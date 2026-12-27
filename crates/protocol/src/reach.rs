//! Bloop Reach on the wire: `bloop/reach/1`, offered under its own ALPN
//! ([`REACH_ALPN`](crate::REACH_ALPN)) and only by a computer on which that
//! module is on. The connection proves which device asks.
//!
//! The device opens a stream for each [`Ask`] and reads one [`Answer`], or for
//! `hello`, `look` and `follow` one after another until either side ends it.
//! Frames are a big-endian length and JSON. Cards and approvals are passed on as
//! they are: only the page and the rules (`crates/reach-policy`) read them.
//!
//! Later versions add variants, and fields that may be missing. An ask this
//! version does not know is answered with `no`.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The largest frame read.
pub const FRAME: usize = 128 * 1024;
/// The most program output one [`Answer::Output`] carries, in bytes. JSON may
/// need six letters for one.
pub const PIECE: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "kebab-case")]
pub enum Ask {
    /// What may I do here? Answered again whenever that changes.
    Hello,
    /// How is this computer doing? Answered every few seconds.
    Look {
        lease: String,
    },
    /// Tell me when this file changes. It shows among the notices.
    Watch {
        lease: String,
        path: String,
    },
    /// This key should count as the person's approval. A person at the computer
    /// decides.
    Offer {
        key: Key,
    },
    /// Make a card for a program and its arguments, in one of the folders.
    Propose {
        lease: String,
        words: Vec<String>,
        folder: String,
    },
    /// The person said no.
    Decline {
        lease: String,
        nonce: String,
    },
    /// The person said yes.
    Run {
        lease: String,
        card: Value,
        approval: Value,
        #[serde(default)]
        rules: Rules,
    },
    /// What a program wrote, from this byte on, and what it writes.
    Follow {
        run: String,
        from: u64,
    },
    Stop {
        run: String,
    },
    /// Which windows may be shown?
    Windows {
        lease: String,
    },
    /// Show me this one. After `done` the stream goes on as
    /// [`crate::screen`] says.
    Glass {
        lease: String,
        window: u32,
    },
    /// The person signed what the agent at the computer waits for. `lease` is
    /// the phone's own, for commands.
    AgentApprove {
        lease: String,
        nonce: String,
        approval: Value,
    },
    /// The person said no to it.
    AgentDecline {
        lease: String,
        nonce: String,
    },
    /// The person takes over, or lets the agent go on.
    AgentPause {
        lease: String,
        on: bool,
    },
    /// Give the agent a picture of this window, as it is now, and maybe a
    /// question about it. `lease` is the one for windows.
    AgentShow {
        lease: String,
        window: u32,
        #[serde(default)]
        text: String,
    },
}

/// A key that signs approvals, as the page made it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    /// `passkey` or `web-crypto`.
    pub kind: String,
    /// Both in base64url without padding. The point is the uncompressed P-256
    /// public key.
    pub id: String,
    pub point: String,
    /// The page it was made on.
    pub origin: String,
}

/// When to give notice of a running program. No model is asked and nothing is
/// guessed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// A regular expression that a line of its output fits.
    pub line: Option<String>,
    /// It ended.
    pub end: bool,
    /// It wrote nothing for this many seconds.
    pub quiet: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "kebab-case")]
pub enum Answer {
    Allowed {
        leases: Vec<Lease>,
        /// Whether this device's key counts: `yes`, `waiting` or `no`.
        approves: String,
        runs: Vec<Run>,
        notices: Vec<Notice>,
        /// The agent at the computer that works with this device's yes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<Agent>,
    },
    Pulse(Pulse),
    Card {
        card: Value,
    },
    Started {
        run: String,
    },
    Output {
        /// Where `text` begins. Later than asked for when the start is gone.
        from: u64,
        /// Where to go on.
        next: u64,
        /// It wrote more than this already. Only without it, and once the run
        /// is over, is this the end.
        #[serde(default)]
        more: bool,
        text: String,
        run: Run,
    },
    Done,
    Windows {
        windows: Vec<Window>,
    },
    /// A reason from the rules, such as `expired`, or `not-yours`, `not-understood`,
    /// `program-not-found`, `bad-pattern`, `busy`.
    No {
        why: String,
    },
}
impl Answer {
    pub fn no(why: &str) -> Answer {
        Answer::No { why: why.into() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lease {
    pub id: String,
    /// `look`, `run` or `glass`. The last ends sooner or later than this says:
    /// twenty minutes after the last touch.
    pub may: String,
    /// Milliseconds since 1970, by the clock of the computer.
    pub until: u64,
    pub folders: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub words: Vec<String>,
    pub folder: String,
    pub began: u64,
    /// `running`, `ended`, `stopped` or `failed`.
    pub state: String,
    pub code: Option<i32>,
}
/// A window that is not private.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub id: u32,
    pub app: String,
    pub title: String,
}
/// A program at the computer that asks there for what it wants to do, and what it
/// did. All of its words, and those of windows, are untrusted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Agent {
    /// What it calls itself.
    pub name: String,
    /// `away`, `working`, `waiting` or `paused`.
    pub state: String,
    /// What it last said it does.
    pub says: String,
    /// The window it last read or wants to touch.
    pub window: Option<Window>,
    /// The one thing that waits for the person.
    pub card: Option<AgentCard>,
    /// The last things it did, the newest at the end.
    pub steps: Vec<Step>,
    /// The programs that run for it now.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<AgentRun>,
}
/// A program that a person signed for an agent, until it has ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRun {
    pub id: String,
    /// Its name without the folder. [`Ask::Stop`] with the id ends it.
    pub program: String,
    pub began: u64,
    /// `running`, or `stopping` once somebody stopped it.
    pub state: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentCard {
    /// `run` or `touch`: which of the two kinds of card this is.
    pub kind: String,
    pub card: Value,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub at: u64,
    /// `windows`, `read`, `picture`, `press`, `write`, `run`, `no` or `asked`.
    /// `clicked` is a `write` that ended before the typing, and `maybe` a touch
    /// of which a part was done and nobody knows how much.
    pub what: String,
    /// What it was about.
    pub text: String,
}
/// Something a rule was waiting for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub at: u64,
    /// `line`, `end`, `quiet` or `file`.
    pub what: String,
    /// The program it is about, if any.
    pub run: Option<String>,
    /// The line, or the file. Untrusted, like all output.
    pub text: String,
}
/// How a computer is doing. Names of programs only: no arguments, no window
/// titles, no contents.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pulse {
    pub at: u64,
    /// Of all processors together, 0 to 100.
    pub cpu: f32,
    pub cores: usize,
    /// Bytes: used, all.
    pub memory: [u64; 2],
    /// Bytes on the disk with Bloop's folder: free, all.
    pub disk: [u64; 2],
    /// Seconds since it started.
    pub up: u64,
    /// The busiest programs.
    pub busy: Vec<Program>,
    /// Programs with a window on the screen, the front one first. `None` where
    /// the system cannot say.
    pub windows: Option<Vec<String>>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Program {
    pub name: String,
    /// 100 is one whole processor.
    pub cpu: f32,
    pub memory: u64,
}

pub async fn put<T: Serialize>(to: &mut (impl AsyncWrite + Unpin), x: &T) -> Result<()> {
    let bytes = serde_json::to_vec(x)?;
    ensure!(bytes.len() <= FRAME, "Too much at once");
    to.write_u32(bytes.len() as u32).await?;
    to.write_all(&bytes).await?;
    Ok(())
}
/// The next frame, or `None` when it is not one this version knows.
pub async fn take<T: DeserializeOwned>(from: &mut (impl AsyncRead + Unpin)) -> Result<Option<T>> {
    let n = from.read_u32().await? as usize;
    ensure!(n <= FRAME, "Too much at once");
    let mut bytes = vec![0; n];
    from.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page writes and reads these. A change here breaks released copies.
    #[test]
    fn the_wire_does_not_move() {
        let run = r#"{"ask":"run","lease":"01","card":{"a":1},"approval":{"b":2}}"#;
        let Ask::Run { rules, card, .. } = serde_json::from_str(run).unwrap() else {
            panic!()
        };
        assert_eq!((rules, &card["a"]), (Rules::default(), &1.into()));
        for (text, ask) in [
            (r#"{"ask":"hello"}"#, Ask::Hello),
            (
                r#"{"ask":"glass","lease":"a","window":7}"#,
                Ask::Glass {
                    lease: "a".into(),
                    window: 7,
                },
            ),
            (
                r#"{"ask":"agent-pause","lease":"a","on":true}"#,
                Ask::AgentPause {
                    lease: "a".into(),
                    on: true,
                },
            ),
            (
                r#"{"ask":"agent-show","lease":"a","window":7,"text":"why"}"#,
                Ask::AgentShow {
                    lease: "a".into(),
                    window: 7,
                    text: "why".into(),
                },
            ),
            (
                r#"{"ask":"follow","run":"a","from":7}"#,
                Ask::Follow {
                    run: "a".into(),
                    from: 7,
                },
            ),
            (
                r#"{"ask":"propose","lease":"01","words":["git","log"],"folder":"/w"}"#,
                Ask::Propose {
                    lease: "01".into(),
                    words: vec!["git".into(), "log".into()],
                    folder: "/w".into(),
                },
            ),
        ] {
            assert_eq!(serde_json::from_str::<Ask>(text).unwrap(), ask);
            assert_eq!(serde_json::to_string(&ask).unwrap(), text);
        }
        let no = serde_json::to_string(&Answer::no("expired")).unwrap();
        assert_eq!(no, r#"{"say":"no","why":"expired"}"#);
        let pulse = serde_json::to_value(Answer::Pulse(Pulse::default())).unwrap();
        assert_eq!(pulse["say"], "pulse");
    }

    #[tokio::test]
    async fn a_frame_is_bounded_and_an_unknown_ask_is_not_an_error() {
        let mut wire = vec![];
        put(&mut wire, &serde_json::json!({"ask": "fly"}))
            .await
            .unwrap();
        assert_eq!(take::<Ask>(&mut &wire[..]).await.unwrap(), None);
        assert!(take::<Ask>(&mut &[0xff; 8][..]).await.is_err());
        // The worst a program can write still fits.
        let run = Run {
            id: "0".repeat(16),
            words: vec!["w".repeat(8192)],
            folder: "f".repeat(1024),
            began: 1,
            state: "running".into(),
            code: None,
        };
        let text = "\u{1}".repeat(PIECE);
        let (from, next) = (0, PIECE as u64);
        let most = Answer::Output {
            from,
            next,
            more: true,
            text,
            run,
        };
        put(&mut wire, &most).await.unwrap();
    }
}
