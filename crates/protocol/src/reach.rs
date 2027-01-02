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

    // From here on, since 1.1.0: one conversation with the computer, under a
    // lease called `all`. Everything but `unlock-card`, `unlock`, `events`,
    // `halt` and `lock` is answered with `locked` until the person signed.
    /// Make the card that opens this lease, or with `terminal` one terminal.
    UnlockCard {
        lease: String,
        #[serde(default)]
        terminal: bool,
    },
    Unlock {
        lease: String,
        card: Value,
        approval: Value,
    },
    Lock {
        lease: String,
    },
    /// The person did something on the page, so it stays open.
    Here {
        lease: String,
    },
    /// What happened after the number `after`, and what happens. `book` is the one
    /// those numbers are from: with another everything is told again.
    Events {
        lease: String,
        #[serde(default)]
        book: String,
        #[serde(default)]
        after: u64,
    },
    /// Run this line as the person typed it. The answer is `started`, or `asks` when
    /// it needs a yes of its own. `sure` counts only at the computer itself.
    Command {
        lease: String,
        line: String,
        #[serde(default)]
        sure: bool,
    },
    CommandSigned {
        lease: String,
        card: Value,
        approval: Value,
    },
    /// Open the person's shell. At the computer itself nothing is signed.
    Terminal {
        lease: String,
        rows: u16,
        columns: u16,
        #[serde(default)]
        card: Value,
        #[serde(default)]
        approval: Value,
    },
    /// Keys for a program that runs.
    Type {
        lease: String,
        block: String,
        text: String,
    },
    Resize {
        lease: String,
        block: String,
        rows: u16,
        columns: u16,
    },
    /// End a program or a task.
    Halt {
        lease: String,
        block: String,
    },
    /// Where the next line runs.
    Folder {
        lease: String,
        path: String,
    },
    /// Forget what was said and written, but not what still runs.
    Clear {
        lease: String,
    },
    /// Tell the model of the computer what to do. `mode` is `plan`, `normal` or
    /// `autonomous`.
    Say {
        lease: String,
        text: String,
        mode: String,
        /// Its programs may use the internet for this task.
        #[serde(default)]
        net: bool,
    },
    /// Make the card for what a block of the kind `asks` wants.
    Review {
        lease: String,
        block: String,
    },
    /// Yes to it. At the computer itself nothing is signed.
    Agree {
        lease: String,
        block: String,
        #[serde(default)]
        card: Value,
        #[serde(default)]
        approval: Value,
    },
    Refuse {
        lease: String,
        block: String,
    },
    /// Put back what a task changed. `block` is what the person asked for.
    Undo {
        lease: String,
        block: String,
    },
    /// The model itself. `act` is `get`, `cancel`, `use`, `remove` or `off`.
    Model {
        lease: String,
        act: String,
        #[serde(default)]
        name: String,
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
        /// Only for a computer that may use this one, if this one can show all of its
        /// screen: whether the person here said yes to that, too.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        screen: Option<bool>,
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
    /// This line needs a yes of its own. `why` is `deletes`, `admin`, `installs`,
    /// `power`, `disk`, `system`, `ends` or `unclear`. Without a card the person is
    /// at the computer, and says it there.
    Asks {
        line: String,
        why: String,
        #[serde(default)]
        card: Value,
    },
    /// Some of what happened, in order. With another `book` than before, all that
    /// was told is from another time and does not count any more.
    Events {
        book: String,
        events: Vec<Event>,
        /// How things stand, if that changed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        now: Option<Now>,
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
    /// `look`, `run`, `glass` or `all`. A `glass` ends sooner or later than this
    /// says: twenty minutes after the last touch. An `all` lasts until it is taken
    /// back, and can be used wherever one of the others can while it is open.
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
/// One entry of what happened. Asked again from its number, nothing is missed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub seq: u64,
    #[serde(flatten)]
    pub what: What,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
pub enum What {
    /// A new block, or an old one as it is now.
    Block { block: Block },
    /// More that a block wrote. `at` counts its bytes from the very first.
    Out { id: String, at: u64, text: String },
}
/// One thing that was asked, said or done. All of its words are untrusted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Block {
    pub id: String,
    /// Where it stands among the others.
    pub order: u64,
    /// `asked` by the person, `says` the model, `run` a line, `terminal`, `did`
    /// something to a file, `opened` an app or a page, `asks` for a yes, or `note`.
    pub kind: String,
    /// The `asked` block it belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// `running`, `ended`, `stopped` or `failed`. For `asks`: `waiting`, `yes` or
    /// `no`.
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<i32>,
    /// The line, the words, or what it was done to.
    pub text: String,
    /// More about it: why it asks, what changed in a file, or the mode of a task.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub more: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// Milliseconds since 1970, by the clock of the computer.
    pub began: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<u64>,
    /// The start of what it wrote is gone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
    /// What it changed can be put back.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub undo: bool,
    /// Files a task changed.
    #[serde(skip_serializing_if = "none")]
    pub changed: u64,
}
fn none(n: &u64) -> bool {
    *n == 0
}
/// How things stand at the computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Now {
    pub folder: String,
    pub home: String,
    /// `mac`, `windows` or `linux`.
    pub system: String,
    /// The shell that reads lines, such as `zsh` or `PowerShell`.
    pub shell: String,
    /// The `asked` block the model works on.
    pub task: Option<String>,
    pub model: Model,
}
/// The model that works at the computer, if the person wants one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Model {
    /// `off` until the person turned it on, `missing` without the program that runs
    /// models, `none` without a model, `getting` one, or `ready`.
    pub state: String,
    /// The one in use, or that is being fetched.
    pub name: String,
    /// The ones that are there, and could be used.
    pub there: Vec<ModelFile>,
    /// The ones that could be fetched, the fitting one first.
    pub offers: Vec<ModelFile>,
    /// Bytes fetched, and all.
    pub got: [u64; 2],
    /// Bytes free on the disk.
    pub free: u64,
    /// Why the last try failed: `no-room`, `no-answer`, or what it said itself.
    pub trouble: String,
    /// This system can keep what it runs in one folder.
    pub boxed: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelFile {
    pub name: String,
    pub size: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub license: String,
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
                r#"{"ask":"events","lease":"a","book":"b","after":7}"#,
                Ask::Events {
                    lease: "a".into(),
                    book: "b".into(),
                    after: 7,
                },
            ),
            (
                r#"{"ask":"type","lease":"a","block":"b","text":"y\r"}"#,
                Ask::Type {
                    lease: "a".into(),
                    block: "b".into(),
                    text: "y\r".into(),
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
        let out = What::Out {
            id: "a".into(),
            at: 3,
            text: "hi".into(),
        };
        assert_eq!(
            serde_json::to_string(&Event { seq: 9, what: out }).unwrap(),
            r#"{"seq":9,"event":"out","id":"a","at":3,"text":"hi"}"#
        );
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
