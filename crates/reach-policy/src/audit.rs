//! The log on this computer. Every line carries the hash of the line before.
//!
//! A line is the BLAKE3 hash of the rest, a space, and JSON with the number of
//! the line, the hash before it, the time and what happened. A changed, missing,
//! repeated or moved line is found by [`verify`]. Lines missing from the end are
//! found only by comparing with a [`Head`] noted earlier, and nothing here stops
//! somebody who can write this person's files from making a whole new log.
use crate::{Act, Action, Denied, Ended, Id, KeyKind, LeaseId, Nonce, Opens, PeerKey, Scope};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{BufRead as _, BufReader, Read as _, Seek as _, SeekFrom, Write as _},
    path::Path,
};

/// No line is longer: requests are cut to size before they get here.
const LONGEST: u64 = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "kebab-case")]
pub enum Event {
    Started {
        host: PeerKey,
    },
    /// The computer stopped in the middle of writing a line. What it was about
    /// did not happen, because a line is written first.
    CutLineRemoved {
        bytes: u64,
    },
    Granted {
        lease: LeaseId,
        peer: PeerKey,
        scope: Scope,
        expires_at: u64,
        folders: Vec<String>,
        programs: Vec<String>,
        /// It may also propose touches of windows.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        touches: bool,
    },
    ApproverAdded {
        id: String,
        kind: KeyKind,
        origin: String,
    },
    ApproverRemoved {
        id: String,
    },
    Opened {
        lease: LeaseId,
        peer: PeerKey,
        scope: Scope,
    },
    Observed {
        lease: LeaseId,
        subject: String,
    },
    InputBegan {
        lease: LeaseId,
    },
    /// Asked for, and now waiting for a person.
    CardMade {
        lease: LeaseId,
        nonce: Nonce,
        expires_at: u64,
        action: Action,
    },
    /// The same for a touch of a window. Not what it would type, only how much.
    TouchCardMade {
        lease: LeaseId,
        nonce: Nonce,
        expires_at: u64,
        app: String,
        title: String,
        role: String,
        name: String,
        act: Act,
        typed: usize,
    },
    /// The person was asked to say that it is them.
    OpenCardMade {
        lease: LeaseId,
        nonce: Nonce,
        expires_at: u64,
        opens: Opens,
    },
    /// Open from now on, until nobody uses it for a while. `here` by the person at
    /// this computer.
    Unlocked {
        lease: LeaseId,
        here: bool,
    },
    Locked {
        lease: LeaseId,
    },
    /// About to do something that is no program: `write`, `open` and the like.
    Doing {
        lease: LeaseId,
        act: String,
        about: String,
    },
    Approved {
        lease: LeaseId,
        nonce: Nonce,
        approver: String,
        kind: KeyKind,
    },
    /// A person said no. The card is worth nothing from then on.
    Declined {
        lease: LeaseId,
        nonce: Nonce,
    },
    /// Told from now on when this file changes, and nothing of what is in it.
    Watching {
        lease: LeaseId,
        path: String,
    },
    /// About to start.
    Running {
        lease: LeaseId,
        action: Action,
        sandboxed: bool,
        nonce: Option<Nonce>,
    },
    Finished {
        lease: LeaseId,
        how: Option<Ended>,
        code: Option<i32>,
    },
    Refused {
        lease: LeaseId,
        peer: PeerKey,
        why: Denied,
        action: Option<Action>,
        nonce: Option<Nonce>,
    },
    /// There were too many refusals for this lease, or for all that belong to
    /// none. Requests are still refused, but no more of that is written.
    RefusalsNotRecorded {
        lease: LeaseId,
        peer: PeerKey,
    },
    Revoked {
        lease: LeaseId,
        why: Denied,
    },
    Killed,
}

/// A line as saved, after its hash.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub number: u64,
    pub before: Id<32>,
    /// Seconds since 1970.
    pub time: u64,
    pub event: Event,
}

/// The end of a log: how many lines it has, and the hash of the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    pub lines: u64,
    pub hash: Id<32>,
}

pub(crate) fn hash(body: &[u8]) -> Id<32> {
    Id(*blake3::Hasher::new_derive_key("bloop reach audit line 1")
        .update(body)
        .finalize()
        .as_bytes())
}

const EMPTY: Head = Head {
    lines: 0,
    hash: Id([0; 32]),
};

/// Reads whole lines. Gives the end, the bytes up to there and the bytes of a
/// last line that was cut.
fn walk(file: &File, mut each: impl FnMut(Head, Entry)) -> Result<(Head, u64, u64), Denied> {
    let mut lines = BufReader::new(file);
    let (mut head, mut good) = (EMPTY, 0);
    loop {
        let mut line = Vec::new();
        let read = (&mut lines).take(LONGEST).read_until(b'\n', &mut line);
        let read = read.map_err(|_| Denied::Audit)? as u64;
        if line.pop() != Some(b'\n') {
            // `read` is 0 at the end of the file.
            return match read < LONGEST {
                true => Ok((head, good, read)),
                false => Err(Denied::Audit),
            };
        }
        let (named, body) = line.split_at_checked(64).ok_or(Denied::Audit)?;
        let body = body.strip_prefix(b" ").ok_or(Denied::Audit)?;
        let named = std::str::from_utf8(named).ok().and_then(Id::parse);
        let entry: Entry = serde_json::from_slice(body).map_err(|_| Denied::Audit)?;
        if named != Some(hash(body)) || entry.number != head.lines || entry.before != head.hash {
            return Err(Denied::Audit);
        }
        head = Head {
            lines: head.lines + 1,
            hash: hash(body),
        };
        good += read;
        each(head, entry);
    }
}

/// Checks a whole log, and that it still contains `earlier`.
pub fn verify(path: &Path, earlier: Option<Head>) -> Result<Head, Denied> {
    let mut found = earlier.is_none_or(|e| e == EMPTY);
    let file = File::open(path).map_err(|_| Denied::Audit)?;
    let (head, _, cut) = walk(&file, |head, _| found |= Some(head) == earlier)?;
    match found && cut == 0 {
        true => Ok(head),
        false => Err(Denied::Audit),
    }
}

/// Every entry of a log that is whole.
pub fn read(path: &Path) -> Result<Vec<Entry>, Denied> {
    let mut entries = Vec::new();
    let file = File::open(path).map_err(|_| Denied::Audit)?;
    walk(&file, |_, entry| entries.push(entry))?;
    Ok(entries)
}

/// The log while it is written. Only one at a time can be.
#[derive(Debug)]
pub(crate) struct Log {
    file: File,
    _lock: File,
    head: Head,
    /// A line may be half written, so nothing can follow it.
    broken: bool,
    /// Whether to wait for the disk when asked to. Always, outside tests.
    waits: bool,
}

impl Log {
    /// Made for this person only, and never through a link.
    fn options() -> OpenOptions {
        let mut options = OpenOptions::new();
        options.read(true).create(true).truncate(false);
        // On Windows a file opened for appending cannot be cut.
        #[cfg(windows)]
        options.write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options
                .append(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW);
        }
        options
    }
    /// Opens or makes the log. One that was tampered with is refused and left as
    /// it is.
    pub fn open(path: &Path, now: u64, waits: bool) -> Result<Log, Denied> {
        // Beside the log and not on it: on Windows a locked file cannot be read.
        let mut beside = path.as_os_str().to_owned();
        beside.push(".lock");
        let lock = Log::options().open(beside).map_err(|_| Denied::Audit)?;
        lock.try_lock().map_err(|_| Denied::Audit)?;
        let mut file = Log::options().open(path).map_err(|_| Denied::Audit)?;
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return Err(Denied::Audit);
        }
        file.rewind().map_err(|_| Denied::Audit)?;
        let (head, good, cut) = walk(&file, |_, _| {})?;
        let mut log = Log {
            file,
            _lock: lock,
            head,
            broken: false,
            waits,
        };
        if cut > 0 {
            log.file.set_len(good).map_err(|_| Denied::Audit)?;
        }
        (log.file.seek(SeekFrom::End(0))).map_err(|_| Denied::Audit)?;
        if cut > 0 {
            log.add(now, Event::CutLineRemoved { bytes: cut }, true)?;
        }
        Ok(log)
    }
    pub fn head(&self) -> Head {
        self.head
    }
    /// Writes one line. `surely` waits until the disk has it.
    pub fn add(&mut self, now: u64, event: Event, surely: bool) -> Result<(), Denied> {
        if self.broken {
            return Err(Denied::Audit);
        }
        let entry = Entry {
            number: self.head.lines,
            before: self.head.hash,
            time: now,
            event,
        };
        let body = serde_json::to_string(&entry).map_err(|_| Denied::Audit)?;
        let hash = hash(body.as_bytes());
        let line = format!("{hash} {body}\n");
        self.broken = true;
        if line.len() as u64 > LONGEST {
            return Err(Denied::Audit);
        }
        (self.file.write_all(line.as_bytes())).map_err(|_| Denied::Audit)?;
        if surely && self.waits {
            self.file.sync_data().map_err(|_| Denied::Audit)?;
        }
        self.broken = false;
        self.head = Head {
            lines: self.head.lines + 1,
            hash,
        };
        Ok(())
    }
}
