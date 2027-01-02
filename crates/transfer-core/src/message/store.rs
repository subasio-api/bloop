//! The messages on this computer's disk: one encrypted, searchable database.
//!
//! Every change is one transaction, and whatever a change means for the
//! ratchet is in the same one. A crash therefore leaves a message either not
//! yet sealed or sealed once, and either not yet received or received whole.
//! The state is read inside each transaction, never remembered between them,
//! so a second copy of the engine during a restart does no harm.
use super::{key, step};
use anyhow::{Context, Result, ensure};
use protocol::{
    group::GroupId,
    msg::{self, Change, Content, Files, MessageId, Push, Voice},
    ratchet::{Keys, Line, Sealed},
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Serialize;
use std::{path::Path, time::Duration};

mod group;
pub use group::{Chat, Fellow, Group, Joined, Which};

pub const FILE: &str = "messages.db";
/// How long a message waits for a device before it is given up, visibly.
pub const EXPIRY: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The most messages waiting for one device.
pub const WAITING: usize = 500;
/// The lines kept with one device. Both sides may start one at once, and a
/// late message can still arrive on an earlier one.
const LINES: usize = 5;

/// The kind of a message that was deleted. Its place stays, so that a repeat is
/// known and an answer to it does not hang in the air.
pub const GONE: u8 = 255;
/// The kind of a line this device wrote into its own copy of a group's talk, such
/// as that somebody was added. Never sent, and never taken from anyone.
pub const NEWS: u8 = 254;

/// Where a message of mine is, for one device it is meant for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[repr(u8)]
pub enum State {
    /// On this computer only.
    Waiting = 0,
    /// The device said it is on its disk.
    Delivered = 1,
    /// Given up after [`EXPIRY`].
    Expired = 2,
    /// Being handed over as a note right now.
    Noting = 3,
    /// Handed over as a note without hearing back. It may have arrived, so it
    /// is never sent again by itself.
    Unsure = 4,
    /// The device took it as a note: it has no Bloop Message, or has it off.
    Noted = 5,
    /// Its person has read it, and chose to say so.
    Read = 6,
    /// The device cannot do this, such as deleting something.
    Unable = 7,
    /// Not in the group, there or here.
    Out = 8,
}
/// Why a message still waits, when it is not just that the device is away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[repr(u8)]
pub enum Why {
    Away = 0,
    /// The device does not take messages from this one.
    Refused = 1,
    /// The device has no messages, and this is too long for a note.
    TooLong = 2,
    /// The device's Bloop is too old for messages and for notes.
    TooOld = 3,
    /// The device has its messages off now, and this one was already on its
    /// way as a message.
    Off = 4,
}
fn state(n: u8) -> State {
    use State::*;
    [
        Waiting, Delivered, Expired, Noting, Unsure, Noted, Read, Unable, Out,
    ]
    .into_iter()
    .find(|s| *s as u8 == n)
    .unwrap_or(Unsure)
}
fn why(n: u8) -> Why {
    [Why::Refused, Why::TooLong, Why::TooOld, Why::Off]
        .into_iter()
        .find(|w| *w as u8 == n)
        .unwrap_or(Why::Away)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Delivery {
    pub device: String,
    pub state: State,
    pub why: Why,
    /// When a message that still waits is given up.
    pub expires: u64,
}
/// The beginning of the message another one answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Quote {
    /// As in [`Message`].
    pub author: String,
    /// Its text, or the name of the files it brought.
    pub text: String,
}
/// A message as the window shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Message {
    /// Its place in the order it was written or arrived here.
    pub seq: i64,
    pub id: MessageId,
    /// The device that wrote it, or empty for this one.
    pub author: String,
    pub kind: u8,
    pub text: String,
    pub re: Option<MessageId>,
    /// What `re` names, while it is here.
    pub quote: Option<Quote>,
    pub files: Option<Files>,
    pub voice: Option<Spoken>,
    /// When it was written here, or arrived here.
    pub at: u64,
    /// For a message of mine: how it stands with each device.
    pub to: Vec<Delivery>,
    pub edited: bool,
    /// Its author deleted it.
    pub gone: bool,
    pub reactions: Vec<Reaction>,
    /// For one of mine that was edited or deleted: how the last such change
    /// stands with each device that has it.
    pub follows: Vec<Delivery>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reaction {
    pub emoji: String,
    /// As in [`Message::author`], the first one first.
    pub by: Vec<String>,
}
/// What is here of a voice note. Its sound is asked for apart, see
/// [`Store::voice`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Spoken {
    /// How long it is so far, in milliseconds.
    pub ms: u32,
    /// How many pieces arrived, in order from the first.
    pub parts: u32,
    /// Nothing is missing and nothing more comes.
    pub whole: bool,
}
/// The next message for a device.
pub struct Next {
    pub seq: i64,
    pub id: MessageId,
    pub kind: u8,
    pub text: String,
    pub expires: u64,
    /// Written in a group, so it goes nowhere else and never as a note.
    pub grouped: bool,
    /// `None` until there is a line to that device, and for a change until it is
    /// known what the device understands.
    pub sealed: Option<Sealed>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Taken {
    New,
    /// It was here already.
    Again,
    Unreadable,
    /// It could be read, and is not kept: its author is not in that group, or
    /// this device is not.
    Out,
}

/// What became of a sealed message this computer was asked to hold.
#[derive(Debug, PartialEq, Eq)]
pub enum Held {
    New,
    Already,
    /// The device it is for has it.
    Delivered,
    /// Not kept: this computer does not hold messages, or holds too many.
    No,
}
/// A sealed message held for `device`, written by another computer.
pub struct Parcel {
    pub seq: i64,
    pub author: String,
    pub id: MessageId,
    pub sealed: Sealed,
}

pub struct Store(Connection);

// `read` is 0 for a message nobody has looked at, 1 for one that was read, and
// 2 for one that was read and whose author is still to be told.
const TABLES: &str = "
CREATE TABLE own(
  one INTEGER PRIMARY KEY CHECK(one=1), keys BLOB NOT NULL, mirror INTEGER NOT NULL DEFAULT 0);
CREATE TABLE held(
  seq INTEGER PRIMARY KEY AUTOINCREMENT, author TEXT NOT NULL, device TEXT NOT NULL,
  id BLOB NOT NULL, expires INTEGER NOT NULL, first INTEGER, line TEXT, sealed BLOB,
  UNIQUE(author,device,id));
CREATE TABLE lines(
  device TEXT NOT NULL, id TEXT NOT NULL, state BLOB NOT NULL, used INTEGER NOT NULL,
  PRIMARY KEY(device,id)) WITHOUT ROWID;
CREATE TABLE messages(
  seq INTEGER PRIMARY KEY AUTOINCREMENT, author TEXT NOT NULL, id BLOB NOT NULL,
  kind INTEGER NOT NULL, text TEXT NOT NULL, re BLOB, at INTEGER NOT NULL,
  written INTEGER NOT NULL, name TEXT NOT NULL DEFAULT '', files BLOB,
  read INTEGER NOT NULL DEFAULT 0, UNIQUE(author,id));
CREATE INDEX named ON messages(id);
CREATE INDEX unread ON messages(author,seq) WHERE read=0;
CREATE INDEX untold ON messages(author,seq) WHERE read=2;
CREATE TABLE deliveries(
  message INTEGER NOT NULL REFERENCES messages(seq), device TEXT NOT NULL,
  state INTEGER NOT NULL DEFAULT 0, why INTEGER NOT NULL DEFAULT 0,
  expires INTEGER NOT NULL, first INTEGER, line TEXT, sealed BLOB,
  PRIMARY KEY(message,device)) WITHOUT ROWID;
CREATE INDEX waiting ON deliveries(device,message) WHERE state=0;
CREATE INDEX sent ON deliveries(device,message);
CREATE VIRTUAL TABLE words USING fts5(
  text, name, content='messages', content_rowid='seq', tokenize='unicode61 remove_diacritics 2');
CREATE TRIGGER words_in AFTER INSERT ON messages BEGIN
  INSERT INTO words(rowid,text,name) VALUES(new.seq,new.text,new.name); END;
CREATE TRIGGER words_out AFTER DELETE ON messages BEGIN
  INSERT INTO words(words,rowid,text,name) VALUES('delete',old.seq,old.text,old.name); END;
PRAGMA user_version=1;";

// The pieces of voice notes, and the phones that asked to be rung. `rung` is
// when a phone was last rung since it was there, and `newest` what waited then.
// `edits` has what became of a message since it was written, also when that is
// heard before the message itself: its new text, or none when it was deleted.
const LATER: &str = "
CREATE TABLE IF NOT EXISTS voice(
  author TEXT NOT NULL, id BLOB NOT NULL, note BLOB NOT NULL, part INTEGER NOT NULL,
  last INTEGER NOT NULL, ms INTEGER NOT NULL, sound BLOB NOT NULL,
  PRIMARY KEY(author,note,part), UNIQUE(author,id)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS rings(
  device TEXT PRIMARY KEY, push BLOB NOT NULL, rung INTEGER NOT NULL DEFAULT 0,
  newest INTEGER NOT NULL DEFAULT 0) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS switches(name TEXT PRIMARY KEY) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS able(device TEXT PRIMARY KEY, what INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS reactions(
  message INTEGER NOT NULL REFERENCES messages(seq), by TEXT NOT NULL, emoji TEXT NOT NULL,
  n INTEGER NOT NULL, PRIMARY KEY(message,by,emoji)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS edits(
  author TEXT NOT NULL, id BLOB NOT NULL, text TEXT, PRIMARY KEY(author,id)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS about ON messages(re) WHERE kind=3;
CREATE TRIGGER IF NOT EXISTS words_new AFTER UPDATE OF text,name ON messages BEGIN
  INSERT INTO words(words,rowid,text,name) VALUES('delete',old.seq,old.text,old.name);
  INSERT INTO words(rowid,text,name) VALUES(new.seq,new.text,new.name); END;";
/// The most different signs one device puts on one message.
const SIGNS: i64 = 12;
/// The switch for [`Store::rings`].
const RINGS: &str = "rings";
/// A phone that was rung and did not come is rung again for something new only
/// after this.
pub const RING_APART: Duration = Duration::from_secs(60 * 60);

impl Store {
    /// Open the messages in `dir`, making an empty database the first time.
    /// A database that does not open is left exactly as it is.
    pub fn open(dir: &Path) -> Result<Self> {
        let path = dir.join(FILE);
        let fresh = std::fs::metadata(&path).map_or(true, |m| m.len() == 0);
        let key = key::key(dir, fresh)?;
        let mut private = std::fs::OpenOptions::new();
        private.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut private, 0o600);
        private.open(&path)?;
        let db = Connection::open(&path)?;
        db.busy_timeout(Duration::from_secs(10))?;
        // The key itself, not a password, so opening takes no time.
        let hex = blake3::Hash::from(key).to_hex();
        db.execute_batch(&format!("PRAGMA key=\"x'{hex}'\";"))?;
        // Acknowledged means it survives losing power. Deleted means gone.
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA fullfsync=ON;
             PRAGMA checkpoint_fullfsync=ON; PRAGMA secure_delete=ON; PRAGMA foreign_keys=ON;",
        )
        .context("Your messages could not be opened")?;
        let mut store = Self(db);
        store.change(|t| {
            let version: i64 = t.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            ensure!(version <= 1, "Your messages need a newer Bloop");
            if version == 0 {
                t.execute_batch(TABLES)?;
                t.execute(
                    "INSERT INTO own(one,keys) VALUES(1,?)",
                    [Keys::new().save()?],
                )?;
            }
            t.execute_batch(LATER)?;
            t.execute_batch(group::TABLES)?;
            let grouped: bool = t.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('messages') WHERE name='grp')",
                [],
                |r| r.get(0),
            )?;
            if !grouped {
                t.execute("ALTER TABLE messages ADD COLUMN grp BLOB", [])?;
            }
            t.execute(
                "CREATE INDEX IF NOT EXISTS grouped ON messages(grp,seq) WHERE grp IS NOT NULL",
                [],
            )?;
            // Bloop stopped while handing over a note: nobody knows.
            t.execute("UPDATE deliveries SET state=4 WHERE state=3", [])?;
            Ok(())
        })?;
        Ok(store)
    }
    fn change<T>(&mut self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let t = (self.0).transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = f(&t)?;
        step();
        t.commit()?;
        step();
        Ok(out)
    }

    /// Keep a message of mine, waiting for each of `devices`.
    pub fn write(&mut self, devices: &[String], content: &Content, now: u64) -> Result<i64> {
        ensure!(!devices.is_empty(), "Choose who to write to.");
        self.change(|t| {
            if let Some(id) = content.group {
                ensure!(group::is_here(t, id)?, "You are no longer in this group.");
            }
            send_to(t, devices, content, now)
        })
    }
    /// Change the message at `seq`, here and wherever it is or may be. Gives the
    /// devices that are to hear of it.
    pub fn alter(
        &mut self,
        seq: i64,
        id: MessageId,
        change: Change,
        now: u64,
    ) -> Result<Vec<String>> {
        self.change(|t| {
            let (author, target, kind, grp): (String, MessageId, u8, Option<GroupId>) = t
                .query_row(
                    "SELECT author,id,kind,grp FROM messages WHERE seq=?
                     AND kind NOT IN(3,4,254)",
                    [seq],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?
                .context("That message is gone.")?;
            ensure!(kind != GONE, "That message was deleted.");
            let react = matches!(change, Change::React { .. });
            ensure!(react || author.is_empty(), "Only its author can do that.");
            if let Change::Edit { .. } = change {
                ensure!(
                    [Content::TEXT, Content::FILES].contains(&kind),
                    "That can’t be edited."
                );
            }
            // Where it never was there is nothing to change. One that waits
            // unsealed simply goes out as it is now, or not at all.
            let mut devices: Vec<String> = if author.is_empty() {
                let mut q = t.prepare(
                    "SELECT device FROM deliveries WHERE message=?1
                     AND (state IN(1,6) OR (state=0 AND (?2 OR sealed IS NOT NULL)))",
                )?;
                q.query_map(params![seq, react], |r| r.get(0))?
                    .collect::<Result<_, _>>()?
            } else if let Some(id) = grp {
                group::others(t, id)?
            } else {
                vec![author.clone()]
            };
            if let Some(id) = grp {
                ensure!(group::is_here(t, id)?, "You are no longer in this group.");
                // Nothing said there reaches somebody who left.
                let others = group::others(t, id)?;
                devices.retain(|d| others.contains(d));
            }
            if change == Change::Delete {
                t.execute(
                    "UPDATE deliveries SET state=2 WHERE message=? AND state=0 AND sealed IS NULL",
                    [seq],
                )?;
            }
            apply(t, "", &author, target, &change)?;
            if !devices.is_empty() {
                let content = Content {
                    kind: Content::CHANGE,
                    id,
                    at: now,
                    re: Some(target),
                    change: Some(change),
                    group: grp,
                    ..Default::default()
                };
                send_to(t, &devices, &content, now)?;
            }
            Ok(devices)
        })
    }
    /// Whether something waits for `device` that it is not known to understand.
    pub fn puzzles(&self, device: &str) -> Result<bool> {
        Ok((self.0).query_row(
            "SELECT EXISTS(SELECT 1 FROM deliveries d JOIN messages m ON m.seq=d.message
             WHERE d.device=?1 AND d.state=0 AND d.sealed IS NULL
             AND (m.kind=3 OR m.grp IS NOT NULL) AND NOT EXISTS(SELECT 1 FROM able
             WHERE device=?1 AND what&(CASE WHEN m.grp IS NULL THEN ?2 ELSE ?3 END)))",
            params![device, msg::CHANGES, msg::GROUPS],
            |r| r.get(0),
        )?)
    }
    /// What `device` says it understands. What waits for it from a group is given
    /// up when it knows none.
    pub fn able(&mut self, device: &str, what: u32) -> Result<()> {
        self.change(|t| {
            if what & msg::GROUPS == 0 {
                t.execute(
                    "UPDATE deliveries SET state=7 WHERE state=0 AND device=? AND sealed IS NULL
                     AND message IN(SELECT seq FROM messages WHERE grp IS NOT NULL)",
                    [device],
                )?;
            }
            t.execute(
                "INSERT OR REPLACE INTO able VALUES(?,?)",
                params![device, what],
            )?;
            Ok(())
        })
    }
    /// The devices something waits for.
    pub fn waiting(&self, now: u64) -> Result<Vec<String>> {
        let mut q = (self.0).prepare(
            "SELECT device FROM deliveries WHERE state=0
             UNION SELECT device FROM held WHERE sealed IS NOT NULL
             UNION SELECT author FROM messages WHERE read=2
             UNION SELECT device FROM told t JOIN groups g ON g.id=t.grp
             WHERE mine=1 AND t.turn<g.turn AND at>?",
        )?;
        let since = now.saturating_sub(EXPIRY.as_millis() as u64) as i64;
        let all = q
            .query_map([since], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(all)
    }
    /// The oldest message waiting for `device` after the one at `after`. With
    /// `seal`, it is sealed here, once, if there is a line to that device. Ask
    /// for that only when it is about to be sent: sealed means it may have
    /// been.
    pub fn next(
        &mut self,
        device: &str,
        after: i64,
        seal: bool,
        which: Which,
    ) -> Result<Option<Next>> {
        self.change(|t| {
            let found = t
                .query_row(
                    &format!(
                    "SELECT m.seq,m.id,m.text,m.kind,m.re,m.written,d.first,d.line,d.sealed,d.expires,
                            m.files,m.grp
                     FROM deliveries d JOIN messages m ON m.seq=d.message
                     WHERE d.device=?1 AND d.state=0 AND d.message>?2 AND {}
                     AND (m.grp IS NULL OR EXISTS(SELECT 1 FROM told t
                     WHERE t.grp=m.grp AND t.device=?1 AND t.turn>0))
                     ORDER BY d.message LIMIT 1", which.sql()),
                    params![device, after, which.key()],
                    |r| {
                        let kind = r.get(3)?;
                        let content = Content {
                            id: r.get(1)?,
                            text: r.get(2)?,
                            kind,
                            re: r.get(4)?,
                            at: r.get::<_, i64>(5)? as u64,
                            files: files(kind, r.get(10)?),
                            // Only phones record voice notes.
                            voice: None,
                            change: change(kind, r.get(10)?),
                            left: left(kind, r.get(10)?),
                            group: r.get(11)?,
                        };
                        let sealed = match r.get::<_, Option<Vec<u8>>>(8)? {
                            Some(bytes) => Some(Sealed {
                                first: r.get(6)?,
                                line: r.get(7)?,
                                bytes,
                            }),
                            None => None,
                        };
                        let expires = r.get::<_, i64>(9)? as u64;
                        Ok((r.get::<_, i64>(0)?, content, expires, sealed))
                    },
                )
                .optional()?;
            let Some((seq, mut content, expires, mut sealed)) = found else {
                return Ok(None);
            };
            let mut known = true;
            if (content.change.is_some() || content.group.is_some())
                && seal
                && sealed.is_none()
            {
                let able: Option<u32> = t
                    .query_row("SELECT what FROM able WHERE device=?", [device], |r| {
                        r.get(0)
                    })
                    .optional()?;
                let (needs, plain) = match (&content.group, &content.change) {
                    // What was said in a group is for nowhere else.
                    (None, Some(change)) => (msg::CHANGES, change.plain()),
                    _ => (msg::GROUPS, None),
                };
                match (able, plain) {
                    (None, _) => known = false,
                    (Some(what), _) if what & needs != 0 => {}
                    (_, Some(text)) => {
                        content = Content {
                            kind: Content::TEXT,
                            text,
                            change: None,
                            ..content
                        }
                    }
                    (_, None) => {
                        t.execute(
                            "UPDATE deliveries SET state=7 WHERE message=? AND device=?",
                            params![seq, device],
                        )?;
                        return Ok(Some(Next {
                            seq,
                            id: content.id,
                            kind: GONE,
                            text: content.text,
                            expires,
                            grouped: content.group.is_some(),
                            sealed,
                        }));
                    }
                }
            }
            if seal
                && known
                && sealed.is_none()
                && let Some(mut line) = newest(t, device)?
            {
                let s = line.seal(&content.encode()?)?;
                t.execute(
                    "UPDATE lines SET state=? WHERE device=? AND id=?",
                    params![line.save()?, device, line.id()],
                )?;
                t.execute(
                    "UPDATE deliveries SET first=?,line=?,sealed=? WHERE message=? AND device=?",
                    params![s.first, s.line, s.bytes, seq, device],
                )?;
                sealed = Some(s);
            }
            Ok(Some(Next {
                seq,
                id: content.id,
                kind: content.kind,
                text: content.text,
                expires,
                grouped: content.group.is_some(),
                sealed,
            }))
        })
    }
    /// Start a line to `device` with the keys it just gave.
    pub fn start(&mut self, device: &str, identity: [u8; 32], one_time: [u8; 32]) -> Result<()> {
        self.change(|t| {
            let line = own(t)?.start(identity, one_time)?;
            keep_line(t, device, &line)
        })
    }
    /// `device` cannot open what was sealed on this line, so it did not keep
    /// it. Forget the line and what was sealed on it. Other lines stay: the
    /// device may be writing on them.
    pub fn unseal(&mut self, device: &str, line: &str) -> Result<()> {
        self.change(|t| {
            t.execute(
                "DELETE FROM lines WHERE device=? AND id=?",
                params![device, line],
            )?;
            t.execute(
                "UPDATE deliveries SET first=NULL,line=NULL,sealed=NULL
                 WHERE device=? AND line=? AND state=0",
                params![device, line],
            )?;
            Ok(())
        })
    }
    /// Say why everything waiting for `device` still waits. Whether that is
    /// news.
    pub fn hold(&mut self, device: &str, why: Why) -> Result<bool> {
        if why == Why::Away {
            return Ok(false);
        }
        self.change(|t| {
            Ok(t.execute(
                "UPDATE deliveries SET why=?2 WHERE device=?1 AND state=0 AND why<>?2",
                params![device, why as u8],
            )? > 0)
        })
    }
    /// A try ended without a word while handing over a note: nobody knows.
    pub fn unsure(&mut self, device: &str) -> Result<()> {
        self.change(|t| {
            t.execute(
                "UPDATE deliveries SET state=4 WHERE state=3 AND device=?",
                [device],
            )?;
            Ok(())
        })
    }
    /// Say how a waiting message stands now. The sealed copy goes with the wait.
    /// One given up on can still turn out to have arrived.
    pub fn mark(&mut self, seq: i64, device: &str, to: State, why: Why) -> Result<()> {
        self.change(|t| {
            t.execute(
                "UPDATE deliveries SET state=?3,why=?4,
                 sealed=CASE ?3 WHEN 0 THEN sealed END
                 WHERE message=?1 AND device=?2 AND (state IN(0,3)
                 OR (state=4 AND ?3=5) OR (state=2 AND ?3 IN(1,5)))",
                params![seq, device, to as u8, why as u8],
            )?;
            Ok(())
        })
    }
    /// Give up on what waited too long. How many that were.
    pub fn expire(&mut self, now: u64) -> Result<usize> {
        self.change(|t| {
            t.execute("DELETE FROM held WHERE expires<=?", [now as i64])?;
            // Nobody waits that long to hear that something was read.
            t.execute(
                "UPDATE messages SET read=1 WHERE read=2 AND at<=?",
                [now.saturating_sub(EXPIRY.as_millis() as u64) as i64],
            )?;
            Ok(t.execute(
                "UPDATE deliveries SET state=2,sealed=NULL WHERE state=0 AND expires<=?",
                [now as i64],
            )?)
        })
    }

    /// Everything from `devices` up to `seq` was looked at. With `tell`, their
    /// authors are to hear of it. Whether anything was new.
    pub fn read(&mut self, chat: &Chat, seq: i64, tell: bool) -> Result<bool> {
        self.change(|t| {
            Ok(t.execute(
                &format!(
                    "UPDATE messages AS m SET read=?3 WHERE read=0 AND seq<=?2 AND author<>''
                     AND {}",
                    chat.with()
                ),
                params![chat.key()?, seq, 1 + u8::from(tell)],
            )? > 0)
        })
    }
    /// How many messages of each device nobody has looked at.
    pub fn unread(&self) -> Result<Vec<(String, u64)>> {
        let mut q = (self.0).prepare(
            "SELECT author,count(*) FROM messages WHERE read=0 AND author<>'' AND grp IS NULL
             GROUP BY author",
        )?;
        let all = q
            .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?
            .collect::<Result<_, _>>()?;
        Ok(all)
    }
    /// The oldest `limit` messages of `device` that were read without it
    /// having heard so.
    pub fn untold(&self, device: &str, limit: usize) -> Result<Vec<(i64, MessageId)>> {
        let mut q = (self.0).prepare(
            "SELECT seq,id FROM messages WHERE read=2 AND author=? ORDER BY seq LIMIT ?",
        )?;
        let all = q
            .query_map(params![device, limit as i64], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<Result<_, _>>()?;
        Ok(all)
    }
    /// `device` heard what was read up to `seq`, or is not to hear it.
    pub fn told(&mut self, device: &str, seq: i64) -> Result<()> {
        self.change(|t| {
            t.execute(
                "UPDATE messages SET read=1 WHERE read=2 AND author=? AND seq<=?",
                params![device, seq],
            )?;
            Ok(())
        })
    }
    /// `device` says its person read these of mine. That also means they
    /// arrived. Whether it is news.
    pub fn was_read(&mut self, device: &str, ids: &[MessageId]) -> Result<bool> {
        self.change(|t| {
            let mut news = 0;
            for id in ids {
                news += t.execute(
                    "UPDATE deliveries SET state=6,sealed=NULL WHERE device=?1 AND state IN(0,1,2)
                     AND message=(SELECT seq FROM messages WHERE author='' AND id=?2)",
                    params![device, id],
                )?;
            }
            Ok(news > 0)
        })
    }

    /// Whether this computer holds sealed messages for the person's others.
    pub fn mirror(&self) -> Result<bool> {
        Ok((self.0).query_row("SELECT mirror FROM own", [], |r| r.get(0))?)
    }
    /// Turning it off forgets everything held.
    pub fn set_mirror(&mut self, on: bool) -> Result<()> {
        self.change(|t| {
            t.execute("UPDATE own SET mirror=?", [on])?;
            if !on {
                t.execute("DELETE FROM held", [])?;
            }
            Ok(())
        })
    }
    /// Hold what `author` sealed for `device` until `expires`. For a `fellow`,
    /// somebody of a group, also without holding for the person's own.
    pub fn hold_for(
        &mut self,
        author: &str,
        device: &str,
        id: MessageId,
        sealed: &Sealed,
        expires: u64,
        fellow: bool,
    ) -> Result<Held> {
        self.change(|t| {
            if !fellow && !t.query_row("SELECT mirror FROM own", [], |r| r.get::<_, bool>(0))? {
                return Ok(Held::No);
            }
            let known: Option<Option<String>> = t
                .query_row(
                    "SELECT CASE WHEN sealed IS NOT NULL THEN line END FROM held
                     WHERE author=? AND device=? AND id=?",
                    params![author, device, id],
                    |r| r.get(0),
                )
                .optional()?;
            match known {
                Some(None) => return Ok(Held::Delivered),
                Some(Some(line)) if line == sealed.line => return Ok(Held::Already),
                // Sealed again, because the device could not open the first.
                Some(_) => {
                    t.execute(
                        "UPDATE held SET first=?,line=?,sealed=? WHERE author=? AND device=? AND id=?",
                        params![sealed.first, sealed.line, sealed.bytes, author, device, id],
                    )?;
                    return Ok(Held::New);
                }
                None => {}
            }
            let many: i64 = t.query_row(
                "SELECT count(*) FROM held WHERE author=? AND device=? AND sealed IS NOT NULL",
                params![author, device],
                |r| r.get(0),
            )?;
            if many >= WAITING as i64 {
                return Ok(Held::No);
            }
            t.execute(
                "INSERT INTO held(author,device,id,expires,first,line,sealed) VALUES(?,?,?,?,?,?,?)",
                params![
                    author,
                    device,
                    id,
                    expires as i64,
                    sealed.first,
                    sealed.line,
                    sealed.bytes
                ],
            )?;
            Ok(Held::New)
        })
    }
    #[cfg(test)]
    pub fn held_count(&self, device: &str) -> Result<i64> {
        let sql = "SELECT count(*) FROM held WHERE device=? AND sealed IS NOT NULL";
        Ok(self.0.query_row(sql, [device], |r| r.get(0))?)
    }
    /// The oldest message held for `device`.
    pub fn parcel(&self, device: &str) -> Result<Option<Parcel>> {
        Ok((self.0)
            .query_row(
                "SELECT seq,author,id,first,line,sealed FROM held
                 WHERE device=? AND sealed IS NOT NULL ORDER BY seq LIMIT 1",
                [device],
                |r| {
                    Ok(Parcel {
                        seq: r.get(0)?,
                        author: r.get(1)?,
                        id: r.get(2)?,
                        sealed: Sealed {
                            first: r.get(3)?,
                            line: r.get(4)?,
                            bytes: r.get(5)?,
                        },
                    })
                },
            )
            .optional()?)
    }
    /// A held message is done with. When it was `delivered`, that is remembered
    /// without the message, to tell its author.
    pub fn drop_parcel(&mut self, seq: i64, delivered: bool) -> Result<()> {
        self.change(|t| {
            t.execute(
                match delivered {
                    true => "UPDATE held SET first=NULL,line=NULL,sealed=NULL WHERE seq=?",
                    false => "DELETE FROM held WHERE seq=?",
                },
                [seq],
            )?;
            Ok(())
        })
    }

    /// Keys for another device to start a line to this one.
    pub fn give_keys(&mut self) -> Result<([u8; 32], [u8; 32])> {
        self.change(|t| {
            let mut own = own(t)?;
            let one_time = own.one_time()?;
            t.execute("UPDATE own SET keys=?", [own.save()?])?;
            Ok((own.identity(), one_time))
        })
    }
    /// Open and keep a message from `device`. When this returns, it is on disk.
    /// One that was `carried` by another computer proves its author only by the
    /// line, so it never opens a new one. With `strict` only what was written in
    /// a group is taken.
    #[allow(clippy::too_many_arguments)]
    pub fn take(
        &mut self,
        device: &str,
        id: MessageId,
        sealed: &Sealed,
        carried: bool,
        strict: bool,
        now: u64,
    ) -> Result<Taken> {
        self.change(|t| {
            let here: bool = t.query_row(
                // A note is listed under its first piece's id, also when another
                // piece came first.
                "SELECT EXISTS(SELECT 1 FROM messages WHERE author=?1 AND id=?2 AND kind<>2)
                 OR EXISTS(SELECT 1 FROM voice WHERE author=?1 AND id=?2)",
                params![device, id],
                |r| r.get(0),
            )?;
            if here {
                return Ok(Taken::Again);
            }
            let known: Option<Vec<u8>> = t
                .query_row(
                    "SELECT state FROM lines WHERE device=? AND id=?",
                    params![device, sealed.line],
                    |r| r.get(0),
                )
                .optional()?;
            let opened = match known {
                Some(state) => {
                    let mut line = Line::load(&state)?;
                    line.open(sealed).map(|text| (line, text))
                }
                None if sealed.first && !carried => {
                    let mut own = own(t)?;
                    let joined = own.join(sealed);
                    if joined.is_ok() {
                        t.execute("UPDATE own SET keys=?", [own.save()?])?;
                    }
                    joined
                }
                None => return Ok(Taken::Unreadable),
            };
            let Ok((line, text)) = opened else {
                return Ok(Taken::Unreadable);
            };
            let content = Content::decode(&text).filter(|c| c.id == id);
            let Some(mut content) = content else {
                // Rolled back: the line stays as it was.
                anyhow::bail!("Not a message");
            };
            keep_line(t, device, &line)?;
            let belongs = match content.group {
                Some(id) => group::writes_in(t, id, device)?,
                None => !strict,
            };
            if !belongs {
                return Ok(Taken::Out);
            }
            if content.kind >= NEWS {
                // Only this device writes those. It is something else, then.
                content.kind = NEWS - 1;
            }
            if let (Some(turn), Some(id)) = (content.left, content.group) {
                insert(t, device, &content, now)?;
                group::gone(t, id, device, turn)?;
                return Ok(Taken::New);
            }
            match (&content.voice, &content.change, content.re) {
                (Some(piece), ..) => keep_piece(t, device, &content, piece, now)?,
                (_, Some(change), Some(re)) => {
                    insert(t, device, &content, now)?;
                    if let (Some(id), Change::React { .. }) = (content.group, change) {
                        // In a group it can be anybody's.
                        let author: Option<String> = t
                            .query_row(
                                "SELECT author FROM messages WHERE id=? AND grp=? AND kind<>3",
                                params![re, id],
                                |r| r.get(0),
                            )
                            .optional()?;
                        if let Some(author) = author {
                            apply(t, device, &author, re, change)?;
                        }
                        return Ok(Taken::New);
                    }
                    // It may be about one of mine that this device has, or about
                    // one of its own, and only the latter is its to change.
                    let mine = matches!(change, Change::React { .. })
                        && t.query_row(
                            "SELECT EXISTS(SELECT 1 FROM messages m JOIN deliveries d
                             ON d.message=m.seq AND d.device=? WHERE m.author='' AND m.id=?)",
                            params![device, re],
                            |r| r.get(0),
                        )?;
                    let author = if mine { "" } else { device };
                    apply(t, device, author, re, change)?;
                }
                _ => drop(insert(t, device, &content, now)?),
            }
            Ok(Taken::New)
        })
    }

    /// The newest `limit` messages of `chat` before `before`, oldest first.
    pub fn thread(&self, chat: &Chat, before: i64, limit: usize) -> Result<Vec<Message>> {
        self.list(
            &format!(
                "SELECT m.seq,m.id,m.author,m.kind,m.text,m.re,m.at,m.files FROM messages m
                 WHERE m.seq<?2 AND m.kind<>3 AND {} ORDER BY m.seq DESC LIMIT ?3",
                chat.with()
            ),
            params![chat.key()?, before, limit as i64],
        )
    }
    /// Where a page of `thread` ends that shows up to `after` messages newer
    /// than the one at `seq`.
    pub fn page_with(&self, chat: &Chat, seq: i64, after: usize) -> Result<i64> {
        let end = (self.0)
            .query_row(
                &format!(
                    "SELECT m.seq FROM messages m WHERE m.seq>?2 AND m.kind<>3 AND {}
                     ORDER BY m.seq LIMIT 1 OFFSET ?3",
                    chat.with()
                ),
                params![chat.key()?, seq, after as i64],
                |r| r.get(0),
            )
            .optional()?;
        Ok(end.unwrap_or(i64::MAX))
    }
    /// The newest messages of `chat` that contain every word typed,
    /// or its beginning, in their text or in the name of the files they bring.
    pub fn search(&self, chat: &Chat, typed: &str, limit: usize) -> Result<Vec<Message>> {
        // Each word is quoted, so nothing typed is taken for a command.
        let words: Vec<String> = typed
            .split_whitespace()
            .map(|w| format!("\"{}\"*", w.replace('"', "\"\"")))
            .collect();
        if words.is_empty() {
            return Ok(vec![]);
        }
        self.list(
            &format!(
                "SELECT m.seq,m.id,m.author,m.kind,m.text,m.re,m.at,m.files FROM words
                 JOIN messages m ON m.seq=words.rowid WHERE words MATCH ?2 AND m.kind<>254
                 AND {} ORDER BY m.seq DESC LIMIT ?3",
                chat.with()
            ),
            params![chat.key()?, words.join(" "), limit as i64],
        )
    }
    fn list(&self, sql: &str, with: impl rusqlite::Params) -> Result<Vec<Message>> {
        let mut q = self.0.prepare(sql)?;
        let mut all = q
            .query_map(with, |r| {
                let kind = r.get(3)?;
                Ok(Message {
                    seq: r.get(0)?,
                    id: r.get(1)?,
                    author: r.get(2)?,
                    kind,
                    text: r.get(4)?,
                    re: r.get(5)?,
                    quote: None,
                    files: files(kind, r.get(7)?),
                    voice: None,
                    at: r.get::<_, i64>(6)? as u64,
                    to: vec![],
                    edited: false,
                    gone: kind == GONE,
                    reactions: vec![],
                    follows: vec![],
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        all.reverse();
        for m in all.iter_mut().filter(|m| m.kind == Content::VOICE) {
            m.voice = Some(self.spoken(&m.author, m.id)?);
        }
        let mut q = (self.0).prepare(
            "SELECT author,CASE WHEN kind=255 THEN 'Deleted message'
             WHEN kind=2 THEN 'Voice note' WHEN text='' THEN name
             ELSE substr(text,1,140) END FROM messages WHERE id=? AND kind<>3 LIMIT 1",
        )?;
        for m in &mut all {
            let Some(re) = m.re else { continue };
            m.quote = q
                .query_row([re], |r| {
                    Ok(Quote {
                        author: r.get(0)?,
                        text: r.get(1)?,
                    })
                })
                .optional()?;
        }
        let mut q = (self.0).prepare(
            "SELECT device,state,why,expires FROM deliveries WHERE message=? ORDER BY device",
        )?;
        let mut to = |seq: i64| -> Result<Vec<Delivery>> {
            Ok(q.query_map([seq], |r| {
                Ok(Delivery {
                    device: r.get(0)?,
                    state: state(r.get(1)?),
                    why: why(r.get(2)?),
                    expires: r.get::<_, i64>(3)? as u64,
                })
            })?
            .collect::<Result<_, _>>()?)
        };
        for m in &mut all {
            m.edited = !m.gone
                && self.0.query_row(
                    "SELECT EXISTS(SELECT 1 FROM edits WHERE author=? AND id=?)",
                    params![m.author, m.id],
                    |r| r.get(0),
                )?;
            m.reactions = self.reactions(m.seq)?;
            if m.author.is_empty() {
                m.to = to(m.seq)?;
                if (m.edited || m.gone)
                    && let Some(seq) = self.last_change(m.id)?
                {
                    m.follows = to(seq)?;
                }
            }
        }
        Ok(all)
    }
    fn reactions(&self, seq: i64) -> Result<Vec<Reaction>> {
        let mut q =
            (self.0).prepare("SELECT emoji,by FROM reactions WHERE message=? ORDER BY n,by")?;
        let mut out: Vec<Reaction> = vec![];
        let mut rows = q.query([seq])?;
        while let Some(r) = rows.next()? {
            let (emoji, by): (String, String) = (r.get(0)?, r.get(1)?);
            match out.iter_mut().find(|x| x.emoji == emoji) {
                Some(x) => x.by.push(by),
                None => out.push(Reaction {
                    emoji,
                    by: vec![by],
                }),
            }
        }
        Ok(out)
    }
    /// The last edit of a message of mine, or that it was deleted.
    fn last_change(&self, id: MessageId) -> Result<Option<i64>> {
        let mut q = (self.0).prepare(
            "SELECT seq,files FROM messages WHERE re=? AND kind=3 AND author='' ORDER BY seq DESC",
        )?;
        let mut rows = q.query([id])?;
        while let Some(r) = rows.next()? {
            let change = change(Content::CHANGE, r.get(1)?);
            if !matches!(change, None | Some(Change::React { .. })) {
                return Ok(Some(r.get(0)?));
            }
        }
        Ok(None)
    }
    /// What is here of a voice note, without a gap.
    fn spoken(&self, author: &str, note: MessageId) -> Result<Spoken> {
        let mut out = Spoken {
            ms: 0,
            parts: 0,
            whole: false,
        };
        let mut q = (self.0)
            .prepare("SELECT part,last,ms FROM voice WHERE author=? AND note=? ORDER BY part")?;
        let mut rows = q.query(params![author, note])?;
        while let Some(r) = rows.next()? {
            if r.get::<_, u32>(0)? != out.parts || out.whole {
                break;
            }
            (out.parts, out.whole, out.ms) = (out.parts + 1, r.get(1)?, r.get(2)?);
        }
        Ok(out)
    }
    /// The sound of a voice note, as far as it is here without a gap.
    pub fn voice(&self, author: &str, note: MessageId) -> Result<Vec<u8>> {
        let mut out = vec![];
        let mut q = (self.0).prepare(
            "SELECT sound FROM voice WHERE author=? AND note=? AND part<? ORDER BY part",
        )?;
        let parts = self.spoken(author, note)?.parts;
        let mut rows = q.query(params![author, note, parts])?;
        while let Some(r) = rows.next()? {
            out.extend(r.get::<_, Vec<u8>>(0)?);
        }
        Ok(out)
    }

    /// Whether phones that asked for it are rung when something waits.
    pub fn rings(&self) -> Result<bool> {
        let sql = "SELECT EXISTS(SELECT 1 FROM switches WHERE name=?)";
        Ok((self.0).query_row(sql, [RINGS], |r| r.get(0))?)
    }
    /// Turning it off forgets how to ring anyone.
    pub fn set_rings(&mut self, on: bool) -> Result<()> {
        self.change(|t| {
            t.execute(
                match on {
                    true => "INSERT OR IGNORE INTO switches VALUES(?)",
                    false => "DELETE FROM switches WHERE name=?",
                },
                [RINGS],
            )?;
            if !on {
                t.execute("DELETE FROM rings", [])?;
            }
            Ok(())
        })
    }
    /// Remember how to ring `device`, or forget it. `false` when this computer
    /// rings nobody.
    pub fn set_ring(&mut self, device: &str, push: Option<&Push>) -> Result<bool> {
        if push.is_some() && !self.rings()? {
            return Ok(false);
        }
        self.change(|t| {
            t.execute("DELETE FROM rings WHERE device=?", [device])?;
            if let Some(push) = push {
                t.execute(
                    "INSERT INTO rings(device,push) VALUES(?,?)",
                    params![device, postcard::to_stdvec(push)?],
                )?;
            }
            Ok(true)
        })
    }
    /// How to ring `device`, if it is to be rung now: something waits for it,
    /// and it was not rung since it was last there, or that was long ago and
    /// something new came. That it was is remembered with the answer.
    pub fn ring(&mut self, device: &str, now: u64) -> Result<Option<Push>> {
        self.change(|t| {
            let newest: Option<i64> = t.query_row(
                // Nobody is rung for a reaction.
                "SELECT max(d.message) FROM deliveries d JOIN messages m ON m.seq=d.message
                 WHERE d.device=? AND d.state=0 AND m.kind<>3",
                [device],
                |r| r.get(0),
            )?;
            let Some(newest) = newest else {
                return Ok(None);
            };
            let before = now.saturating_sub(RING_APART.as_millis() as u64) as i64;
            let push: Option<Vec<u8>> = t
                .query_row(
                    "SELECT push FROM rings WHERE device=?
                     AND (rung=0 OR (rung<=? AND newest<?))",
                    params![device, before, newest],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(push) = push else {
                return Ok(None);
            };
            t.execute(
                "UPDATE rings SET rung=?,newest=? WHERE device=?",
                params![now as i64, newest, device],
            )?;
            Ok(postcard::from_bytes(&push).ok())
        })
    }
    /// `device` was here, so the next thing that waits for it rings it again.
    pub fn came(&self, device: &str) -> Result<()> {
        let sql = "UPDATE rings SET rung=0 WHERE device=? AND rung<>0";
        (self.0).execute(sql, [device])?;
        Ok(())
    }

    /// The words of a message of `author`, for a notice. `None` for files,
    /// which have their own, for the later pieces of a voice note, and for what
    /// this version cannot show.
    ///
    /// With the name of the group it was written in, or nothing. A group that
    /// is muted gives no notice, unless this person is named in it.
    pub fn words_of(&self, author: &str, id: MessageId) -> Result<Option<(String, String)>> {
        let list = |g: &GroupId| -> Result<String> { Ok(self.roster(*g)?.name) };
        let Some((words, group, muted)) = self.words(author, id)? else {
            return Ok(None);
        };
        let name = group.as_ref().map(list).transpose()?;
        let named = match &group {
            Some(id) if muted => self.names_me(*id, &words)?,
            _ => false,
        };
        Ok((!muted || named).then(|| (words, name.unwrap_or_default())))
    }
    /// Whether this one says that its author left.
    pub fn is_leaving(&self, author: &str, id: MessageId) -> Result<bool> {
        Ok((self.0).query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE author=? AND id=? AND kind=4)",
            params![author, id],
            |r| r.get(0),
        )?)
    }
    #[allow(clippy::type_complexity)]
    fn words(
        &self,
        author: &str,
        id: MessageId,
    ) -> Result<Option<(String, Option<GroupId>, bool)>> {
        Ok((self.0)
            .query_row(
                "SELECT CASE kind WHEN 2 THEN 'Voice note' ELSE text END,grp,
                 coalesce((SELECT muted FROM groups g WHERE g.id=grp),0)
                 FROM messages WHERE author=? AND id=? AND kind IN(0,2)",
                params![author, id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?)
    }
}

/// Saved as they were received, already checked. One column has what a message
/// brings beside its text, whichever kind it is.
fn files(kind: u8, saved: Option<Vec<u8>>) -> Option<Files> {
    postcard::from_bytes(&saved.filter(|_| kind == Content::FILES)?).ok()
}
fn change(kind: u8, saved: Option<Vec<u8>>) -> Option<Change> {
    postcard::from_bytes(&saved.filter(|_| kind == Content::CHANGE)?).ok()
}
fn left(kind: u8, saved: Option<Vec<u8>>) -> Option<u32> {
    postcard::from_bytes(&saved.filter(|_| kind == Content::LEFT)?).ok()
}
fn send_to(t: &Transaction, devices: &[String], content: &Content, now: u64) -> Result<i64> {
    for device in devices {
        let waiting: i64 = t.query_row(
            "SELECT count(*) FROM deliveries WHERE device=? AND state=0",
            [device],
            |r| r.get(0),
        )?;
        ensure!(
            waiting < WAITING as i64,
            "Too many messages are already waiting for this person."
        );
    }
    let seq = insert(t, "", content, now)?;
    let expires = now.saturating_add(EXPIRY.as_millis() as u64);
    for device in devices {
        t.execute(
            "INSERT INTO deliveries(message,device,expires) VALUES(?,?,?)",
            params![seq, device, expires as i64],
        )?;
    }
    Ok(seq)
}
/// What `by` does to the message `id` of `author`. For edits and deletions the
/// two must be the same, which the callers see to.
fn apply(t: &Transaction, by: &str, author: &str, id: MessageId, change: &Change) -> Result<()> {
    match change {
        Change::React { emoji, on } => {
            let seq: Option<i64> = t
                .query_row(
                    "SELECT seq FROM messages WHERE author=? AND id=? AND kind NOT IN(3,255)",
                    params![author, id],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(seq) = seq else { return Ok(()) };
            if *on {
                t.execute(
                    "INSERT OR IGNORE INTO reactions SELECT ?1,?2,?3,
                     (SELECT coalesce(max(n),0)+1 FROM reactions WHERE message=?1)
                     WHERE (SELECT count(*) FROM reactions WHERE message=?1 AND by=?2)<?4",
                    params![seq, by, emoji, SIGNS],
                )?;
            } else {
                t.execute(
                    "DELETE FROM reactions WHERE message=? AND by=? AND emoji=?",
                    params![seq, by, emoji],
                )?;
            }
        }
        // One that was deleted stays that.
        Change::Edit { text } => {
            t.execute(
                "INSERT INTO edits VALUES(?,?,?) ON CONFLICT DO UPDATE SET text=excluded.text
                 WHERE text IS NOT NULL",
                params![author, id, text],
            )?;
            settle(t, author, id)?;
        }
        Change::Delete => {
            t.execute(
                "INSERT OR REPLACE INTO edits VALUES(?,?,NULL)",
                params![author, id],
            )?;
            settle(t, author, id)?;
        }
    }
    Ok(())
}
/// Bring a message to what was heard about it, if it is here and anything was.
fn settle(t: &Transaction, author: &str, id: MessageId) -> Result<()> {
    let now: Option<Option<String>> = t
        .query_row(
            "SELECT text FROM edits WHERE author=? AND id=?",
            params![author, id],
            |r| r.get(0),
        )
        .optional()?;
    match now {
        None => {}
        Some(Some(text)) => {
            t.execute(
                "UPDATE messages SET text=? WHERE author=? AND id=? AND kind IN(0,1)",
                params![text, author, id],
            )?;
        }
        Some(None) => {
            t.execute(
                "DELETE FROM reactions WHERE message IN
                 (SELECT seq FROM messages WHERE author=? AND id=?)",
                params![author, id],
            )?;
            t.execute(
                "UPDATE messages SET kind=255,text='',name='',files=NULL,re=NULL,
                 read=max(read,1) WHERE author=? AND id=? AND kind<>3",
                params![author, id],
            )?;
            // The pieces stay as names, so that a repeat of one is known.
            t.execute(
                "UPDATE voice SET sound=x'' WHERE author=? AND note=?",
                params![author, id],
            )?;
        }
    }
    Ok(())
}
fn own(t: &Transaction) -> Result<Keys> {
    let saved: Vec<u8> = t.query_row("SELECT keys FROM own", [], |r| r.get(0))?;
    Keys::load(&saved)
}
fn insert(t: &Transaction, author: &str, c: &Content, now: u64) -> Result<i64> {
    t.execute(
        "INSERT INTO messages(author,id,kind,text,re,at,written,name,files,read,grp)
         VALUES(?,?,?,?,?,?,?,?,?,?,?)",
        params![
            author,
            c.id,
            c.kind,
            c.text,
            c.re,
            now as i64,
            c.at as i64,
            c.files.as_ref().map_or("", |f| &f.name),
            match (&c.files, &c.change, &c.left) {
                (Some(files), ..) => Some(postcard::to_stdvec(files)?),
                (_, Some(change), _) => Some(postcard::to_stdvec(change)?),
                (.., Some(turn)) => Some(postcard::to_stdvec(turn)?),
                _ => None,
            },
            // Nobody has to look at those by themselves.
            [Content::CHANGE, Content::LEFT, NEWS].contains(&c.kind),
            c.group
        ],
    )?;
    let seq = t.last_insert_rowid();
    if c.kind != Content::CHANGE {
        settle(t, author, c.id)?;
    }
    Ok(seq)
}
/// Keep a piece of a voice note. The first to arrive lists the note.
fn keep_piece(t: &Transaction, author: &str, c: &Content, v: &Voice, now: u64) -> Result<()> {
    // A second piece for the same place is not used, but it did arrive.
    t.execute(
        "INSERT OR IGNORE INTO voice(author,id,note,part,last,ms,sound) VALUES(?,?,?,?,?,?,?)",
        params![author, c.id, v.note, v.part, v.last, v.ms, v.bytes],
    )?;
    let listed: bool = t.query_row(
        "SELECT EXISTS(SELECT 1 FROM messages WHERE author=? AND id=?)",
        params![author, v.note],
        |r| r.get(0),
    )?;
    if listed {
        // Of a deleted note nothing more is kept.
        settle(t, author, v.note)?;
    } else {
        let note = Content {
            id: v.note,
            text: String::new(),
            voice: None,
            ..c.clone()
        };
        insert(t, author, &note, now)?;
    }
    Ok(())
}
/// The line used last, which the other side has most surely kept.
fn newest(t: &Transaction, device: &str) -> Result<Option<Line>> {
    t.query_row(
        "SELECT state FROM lines WHERE device=? ORDER BY used DESC LIMIT 1",
        [device],
        |r| r.get::<_, Vec<u8>>(0),
    )
    .optional()?
    .map(|state| Line::load(&state))
    .transpose()
}
/// Save a line as the one used last, and forget the oldest beyond [`LINES`].
fn keep_line(t: &Transaction, device: &str, line: &Line) -> Result<()> {
    t.execute(
        "INSERT OR REPLACE INTO lines SELECT ?1,?2,?3,
         (SELECT coalesce(max(used),0)+1 FROM lines WHERE device=?1)",
        params![device, line.id(), line.save()?],
    )?;
    t.execute(
        "DELETE FROM lines WHERE device=?1 AND id NOT IN(
         SELECT id FROM lines WHERE device=?1 ORDER BY used DESC LIMIT ?2)",
        params![device, LINES as i64],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content(n: u8, text: &str) -> Content {
        Content {
            kind: Content::TEXT,
            id: [n; 16],
            at: 1,
            re: None,
            text: text.into(),
            files: None,
            voice: None,
            ..Default::default()
        }
    }
    fn piece(n: u8, part: u16, last: bool, bytes: &[u8]) -> Content {
        Content {
            kind: Content::VOICE,
            voice: Some(Voice {
                note: [n; 16],
                part,
                last,
                ms: 1000 * (u32::from(part) + 1),
                bytes: bytes.into(),
            }),
            ..content(n + part as u8, "")
        }
    }
    fn chat(of: &str) -> Chat {
        Chat::Person(names(of))
    }
    fn names(d: &str) -> Vec<String> {
        vec![d.into()]
    }
    /// Two stores, with a line from `a` to `b`.
    fn pair() -> (tempfile::TempDir, Store, Store) {
        let dir = tempfile::tempdir().unwrap();
        let open = |n: &str| {
            let at = dir.path().join(n);
            std::fs::create_dir(&at).unwrap();
            std::fs::write(at.join("identity"), n).unwrap();
            Store::open(&at).unwrap()
        };
        let (mut a, mut b) = (open("a"), open("b"));
        let (identity, one) = b.give_keys().unwrap();
        a.start("b", identity, one).unwrap();
        (dir, a, b)
    }

    #[test]
    fn nothing_readable_is_on_disk_and_only_this_user_may_look() {
        let (dir, mut a, _b) = pair();
        a.write(&names("b"), &content(1, "zebra crossing"), 1)
            .unwrap();
        a.next("b", 0, true, Which::All).unwrap();
        let mut seen = 0;
        for f in std::fs::read_dir(dir.path().join("a")).unwrap() {
            let f = f.unwrap();
            let bytes = std::fs::read(f.path()).unwrap();
            for word in [&b"zebra"[..], b"SQLite format", b"deliveries"] {
                assert!(!bytes.windows(word.len()).any(|w| w == word), "{f:?}");
            }
            #[cfg(unix)]
            if f.file_name() != "identity" {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(
                    f.metadata().unwrap().permissions().mode() & 0o077,
                    0,
                    "{f:?}"
                );
            }
            seen += 1;
        }
        assert!(seen >= 3);
    }

    #[test]
    #[cfg(not(windows))]
    fn a_lost_or_wrong_key_never_costs_the_messages() {
        let (dir, mut a, _b) = pair();
        a.write(&names("b"), &content(1, "kept"), 1).unwrap();
        drop(a);
        let at = dir.path().join("a");
        let (db, key) = (at.join(FILE), at.join("message.key"));
        let (before, saved) = (std::fs::read(&db).unwrap(), std::fs::read(&key).unwrap());
        std::fs::remove_file(&key).unwrap();
        assert!(Store::open(&at).is_err());
        assert!(!key.exists(), "a new key would hide the loss");
        std::fs::write(&key, [1; 32]).unwrap();
        assert!(Store::open(&at).is_err());
        assert_eq!(std::fs::read(&db).unwrap(), before);
        std::fs::write(&key, saved).unwrap();
        let a = Store::open(&at).unwrap();
        assert_eq!(a.thread(&chat("b"), i64::MAX, 9).unwrap()[0].text, "kept");
    }

    #[test]
    fn a_message_is_sealed_once_and_kept_once() {
        let (_dir, mut a, mut b) = pair();
        a.write(&names("b"), &content(1, "hi"), 1).unwrap();
        let first = a.next("b", 0, true, Which::All).unwrap().unwrap();
        let sealed = first.sealed.unwrap();
        // Another try sends the very same bytes.
        assert_eq!(
            a.next("b", 0, true, Which::All)
                .unwrap()
                .unwrap()
                .sealed
                .unwrap(),
            sealed
        );
        assert_eq!(
            b.take("a", first.id, &sealed, false, false, 2).unwrap(),
            Taken::New
        );
        assert_eq!(
            b.take("a", first.id, &sealed, false, false, 3).unwrap(),
            Taken::Again
        );
        // Under another id it is not kept, and not opened a second time.
        assert_eq!(
            b.take("a", [9; 16], &sealed, false, false, 3).unwrap(),
            Taken::Unreadable
        );
        assert_eq!(b.thread(&chat("a"), i64::MAX, 9).unwrap().len(), 1);
        a.mark(first.seq, "b", State::Delivered, Why::Away).unwrap();
        assert!(
            a.next("b", 0, true, Which::All).unwrap().is_none() && a.waiting(9).unwrap().is_empty()
        );
        // Nothing takes back that it arrived.
        a.mark(first.seq, "b", State::Unsure, Why::Away).unwrap();
        assert_eq!(a.expire(u64::MAX >> 1).unwrap(), 0);
        let mine = &a.thread(&chat("b"), i64::MAX, 9).unwrap()[0];
        assert_eq!(mine.to[0].state, State::Delivered);
    }

    /// Everything that waits in `from` for `to` arrives there.
    fn bring(from: &mut Store, to: &mut Store, names: (&str, &str)) -> Vec<u8> {
        let mut kinds = vec![];
        while let Some(next) = from.next(names.1, 0, true, Which::All).unwrap() {
            kinds.push(next.kind);
            let Some(sealed) = next.sealed else { continue };
            let got = to.take(names.0, next.id, &sealed, false, false, 2).unwrap();
            assert_eq!(got, Taken::New);
            from.mark(next.seq, names.1, State::Delivered, Why::Away)
                .unwrap();
        }
        kinds
    }
    fn react(emoji: &str, on: bool) -> Change {
        Change::React {
            emoji: emoji.into(),
            on,
        }
    }
    fn edit(text: &str) -> Change {
        Change::Edit { text: text.into() }
    }
    #[test]
    fn reactions_edits_and_deletions_are_the_same_at_both_ends() {
        let (_dir, mut a, mut b) = pair();
        for s in [&mut a, &mut b] {
            s.able("a", msg::CHANGES).unwrap();
            s.able("b", msg::CHANGES).unwrap();
        }
        let seq = a.write(&names("b"), &content(1, "helo zebra"), 1).unwrap();
        bring(&mut a, &mut b, ("a", "b"));
        let one = |s: &Store, with: &str| {
            let all = s.thread(&chat(with), i64::MAX, 9).unwrap();
            assert_eq!(all.len(), 1, "a change is no message");
            all[0].clone()
        };
        // Both react, and one takes it back.
        let there = one(&b, "a").seq;
        assert_eq!(
            b.alter(there, [50; 16], react("👍", true), 2).unwrap(),
            ["a"]
        );
        b.alter(there, [51; 16], react("🎉", true), 2).unwrap();
        b.alter(there, [52; 16], react("👍", false), 2).unwrap();
        bring(&mut b, &mut a, ("b", "a"));
        a.alter(seq, [53; 16], react("🎉", true), 2).unwrap();
        a.alter(seq, [54; 16], edit("hello lion"), 2).unwrap();
        bring(&mut a, &mut b, ("a", "b"));
        let (here, there) = (one(&a, "b"), one(&b, "a"));
        for (m, by) in [(&here, ["b", ""]), (&there, ["", "a"])] {
            assert_eq!(
                (m.text.as_str(), m.edited, m.gone),
                ("hello lion", true, false)
            );
            assert_eq!(m.reactions.len(), 1);
            assert_eq!(m.reactions[0].by, by);
        }
        assert_eq!(here.follows[0].state, State::Delivered);
        // Search knows the new words and not the old ones.
        for (s, with) in [(&a, "b"), (&b, "a")] {
            assert_eq!(s.search(&chat(with), "lion", 9).unwrap().len(), 1);
            assert!(s.search(&chat(with), "zebra", 9).unwrap().is_empty());
        }
        assert_eq!(b.unread().unwrap(), [("a".to_owned(), 1)]);
        // Nobody changes what another one wrote.
        assert!(b.alter(there.seq, [55; 16], edit("no"), 3).is_err());
        assert!(b.alter(there.seq, [55; 16], Change::Delete, 3).is_err());
        a.alter(seq, [56; 16], Change::Delete, 3).unwrap();
        bring(&mut a, &mut b, ("a", "b"));
        for m in [one(&a, "b"), one(&b, "a")] {
            assert!(m.gone && m.text.is_empty() && m.reactions.is_empty() && !m.edited);
        }
        assert!(b.unread().unwrap().is_empty());
        assert!(b.search(&chat("a"), "lion", 9).unwrap().is_empty());
        // Gone stays gone.
        assert!(a.alter(seq, [57; 16], edit("back"), 4).is_err());
    }
    /// The other one says it wants to change a message that is not its own.
    #[test]
    fn a_device_changes_only_its_own_messages() {
        let (_dir, mut a, mut b) = pair();
        a.able("b", msg::CHANGES).unwrap();
        b.write(&names("a"), &content(1, "mine"), 1).unwrap();
        for (n, change) in [(2, Change::Delete), (3, edit("yours"))] {
            let forged = Content {
                kind: Content::CHANGE,
                re: Some([1; 16]),
                change: Some(change),
                ..content(n, "")
            };
            a.write(&names("b"), &forged, 1).unwrap();
        }
        bring(&mut a, &mut b, ("a", "b"));
        let all = b.thread(&chat("a"), i64::MAX, 9).unwrap();
        assert_eq!((all[0].text.as_str(), all[0].edited), ("mine", false));
    }
    #[test]
    fn a_deletion_that_comes_first_still_counts() {
        let (_dir, mut a, mut b) = pair();
        a.able("b", msg::CHANGES).unwrap();
        let seq = a.write(&names("b"), &content(1, "secret"), 1).unwrap();
        let late = a.next("b", 0, true, Which::All).unwrap().unwrap();
        a.alter(seq, [2; 16], Change::Delete, 1).unwrap();
        let first = a.next("b", seq, true, Which::All).unwrap().unwrap();
        for n in [first, late] {
            let got = b
                .take("a", n.id, &n.sealed.unwrap(), false, false, 2)
                .unwrap();
            assert_eq!(got, Taken::New);
        }
        let all = b.thread(&chat("a"), i64::MAX, 9).unwrap();
        assert!(all.len() == 1 && all[0].gone && all[0].text.is_empty());
    }
    #[test]
    fn an_older_bloop_gets_words_and_nothing_it_cannot_read() {
        let (_dir, mut a, mut b) = pair();
        let seq = a.write(&names("b"), &content(1, "helo"), 1).unwrap();
        bring(&mut a, &mut b, ("a", "b"));
        a.alter(seq, [2; 16], edit("hello"), 2).unwrap();
        // Not sealed before it is known what the device understands.
        assert!(a.puzzles("b").unwrap());
        assert!(
            a.next("b", 0, true, Which::All)
                .unwrap()
                .unwrap()
                .sealed
                .is_none()
        );
        a.able("b", 0).unwrap();
        a.alter(seq, [3; 16], react("👍", true), 2).unwrap();
        a.alter(seq, [4; 16], react("👍", false), 2).unwrap();
        a.alter(seq, [5; 16], Change::Delete, 2).unwrap();
        assert_eq!(bring(&mut a, &mut b, ("a", "b")), [0, 0, GONE, GONE]);
        let got = b.thread(&chat("a"), i64::MAX, 9).unwrap();
        let said: Vec<_> = got.iter().map(|m| (m.text.as_str(), m.re)).collect();
        let one = Some([1; 16]);
        assert_eq!(
            said,
            [("helo", None), ("Edited: hello", one), ("Reacted 👍", one)]
        );
        let mine = &a.thread(&chat("b"), i64::MAX, 9).unwrap()[0];
        assert!(mine.gone && mine.follows[0].state == State::Unable);
    }
    /// What did not go out yet goes out as it is now, or not at all.
    #[test]
    fn what_still_waits_is_changed_before_it_goes() {
        let (_dir, mut a, mut b) = pair();
        let first = a.write(&names("b"), &content(1, "helo"), 1).unwrap();
        let second = a.write(&names("b"), &content(2, "oops"), 1).unwrap();
        assert!(
            a.alter(first, [3; 16], edit("hello"), 2)
                .unwrap()
                .is_empty()
        );
        assert!(
            a.alter(second, [4; 16], Change::Delete, 2)
                .unwrap()
                .is_empty()
        );
        assert_eq!(bring(&mut a, &mut b, ("a", "b")), [0]);
        let got = b.thread(&chat("a"), i64::MAX, 9).unwrap();
        assert_eq!((got.len(), got[0].text.as_str()), (1, "hello"));
    }

    /// Bloop was killed while a note was on its way. It may have arrived.
    #[test]
    fn a_note_cut_off_by_a_crash_is_unsure_and_not_sent_again() {
        let (dir, mut a, _b) = pair();
        let seq = a.write(&names("b"), &content(1, "hi"), 1).unwrap();
        a.mark(seq, "b", State::Noting, Why::Away).unwrap();
        drop(a);
        let mut a = Store::open(&dir.path().join("a")).unwrap();
        let state = |a: &Store| a.thread(&chat("b"), i64::MAX, 9).unwrap()[0].to[0].state;
        assert_eq!(state(&a), State::Unsure);
        assert!(a.waiting(9).unwrap().is_empty());
        // The answer may still reach the copy that asked.
        a.mark(seq, "b", State::Noted, Why::Away).unwrap();
        assert_eq!(state(&a), State::Noted);
    }

    #[test]
    fn a_lying_id_changes_nothing() {
        let (_dir, mut a, mut b) = pair();
        a.write(&names("b"), &content(1, "hi"), 1).unwrap();
        let next = a.next("b", 0, true, Which::All).unwrap().unwrap();
        let sealed = next.sealed.unwrap();
        assert!(b.take("a", [9; 16], &sealed, false, false, 2).is_err());
        assert!(b.thread(&chat("a"), i64::MAX, 9).unwrap().is_empty());
        assert_eq!(
            b.take("a", next.id, &sealed, false, false, 2).unwrap(),
            Taken::New
        );
    }

    #[test]
    fn both_sides_may_start_at_once_and_a_lost_line_is_replaced() {
        let (_dir, mut a, mut b) = pair();
        let (identity, one) = a.give_keys().unwrap();
        b.start("a", identity, one).unwrap();
        for n in 1..20u8 {
            for turn in 0..2 {
                let (x, y, from, to) = match turn {
                    0 => (&mut a, &mut b, "a", "b"),
                    _ => (&mut b, &mut a, "b", "a"),
                };
                x.write(&names(to), &content(n, "hi"), 1).unwrap();
                let next = x.next(to, 0, true, Which::All).unwrap().unwrap();
                let got = y
                    .take(from, next.id, &next.sealed.unwrap(), false, false, 2)
                    .unwrap();
                assert_eq!(got, Taken::New, "{n} {from}");
                x.mark(next.seq, to, State::Delivered, Why::Away).unwrap();
            }
        }
        // `b` loses everything: what `a` sealed is of no use, until resealed.
        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join("identity"), "c").unwrap();
        let mut b = Store::open(other.path()).unwrap();
        a.write(&names("b"), &content(50, "again"), 1).unwrap();
        let next = a.next("b", 0, true, Which::All).unwrap().unwrap();
        let got = b
            .take("a", next.id, &next.sealed.unwrap(), false, false, 2)
            .unwrap();
        assert_eq!(got, Taken::Unreadable);
        let line = a
            .next("b", 0, true, Which::All)
            .unwrap()
            .unwrap()
            .sealed
            .unwrap()
            .line;
        a.unseal("b", &line).unwrap();
        assert!(
            a.next("b", 0, false, Which::All)
                .unwrap()
                .unwrap()
                .sealed
                .is_none()
        );
        let (identity, one) = b.give_keys().unwrap();
        a.start("b", identity, one).unwrap();
        let next = a.next("b", 0, true, Which::All).unwrap().unwrap();
        assert_eq!(
            b.take("a", next.id, &next.sealed.unwrap(), false, false, 2)
                .unwrap(),
            Taken::New
        );
    }

    #[test]
    fn waiting_is_bounded_and_ends_visibly() {
        let (_dir, mut a, _b) = pair();
        for n in 0..WAITING {
            let mut c = content(0, "x");
            c.id[..8].copy_from_slice(&(n as u64).to_le_bytes());
            a.write(&names("b"), &c, 1).unwrap();
        }
        assert!(a.write(&names("b"), &content(9, "x"), 1).is_err());
        // The refused one left nothing behind.
        assert_eq!(a.thread(&chat("b"), i64::MAX, 9999).unwrap().len(), WAITING);
        let day = EXPIRY.as_millis() as u64;
        assert_eq!(a.expire(day).unwrap(), 0);
        assert_eq!(a.expire(day + 1).unwrap(), WAITING);
        let last = a.thread(&chat("b"), i64::MAX, 1).unwrap();
        assert_eq!(last[0].to[0].state, State::Expired);
        assert!(a.waiting(9).unwrap().is_empty());
    }

    /// Its answer was on the way when the time ran out.
    #[test]
    fn a_message_that_did_arrive_never_stays_expired() {
        let (_dir, mut a, _b) = pair();
        let seq = a.write(&names("b"), &content(1, "hi"), 1).unwrap();
        a.next("b", 0, true, Which::All).unwrap();
        assert_eq!(a.expire(u64::MAX >> 1).unwrap(), 1);
        let state = |a: &Store| a.thread(&chat("b"), i64::MAX, 9).unwrap()[0].to[0].state;
        // Only an arrival changes it: it does not start waiting again.
        a.mark(seq, "b", State::Waiting, Why::Refused).unwrap();
        assert_eq!(state(&a), State::Expired);
        a.mark(seq, "b", State::Delivered, Why::Away).unwrap();
        assert_eq!(state(&a), State::Delivered);
    }

    /// What leaves this computer says nothing to whoever sees it, and that
    /// includes a person's own computer holding it.
    #[test]
    fn what_is_sent_has_no_readable_text() {
        use protocol::msg::Ask;
        let (_dir, mut a, mut m) = pair();
        a.write(&names("b"), &content(1, "zebra crossing"), 1)
            .unwrap();
        let next = a.next("b", 0, true, Which::All).unwrap().unwrap();
        let (id, sealed) = (next.id, next.sealed.unwrap());
        let (to, from) = ([1; 32], [2; 32]);
        for ask in [
            Ask::Take {
                id,
                sealed: sealed.clone(),
            },
            Ask::Hold {
                to,
                id,
                sealed: sealed.clone(),
                left: 9,
            },
            Ask::Carry {
                from,
                id,
                sealed: sealed.clone(),
            },
        ] {
            let bytes = postcard::to_stdvec(&ask).unwrap();
            assert!(!bytes.windows(5).any(|w| w == b"zebra" || w == b"cross"));
        }
        m.set_mirror(true).unwrap();
        m.hold_for("a", "c", id, &sealed, 9, false).unwrap();
        assert!(m.search(&chat("c"), "zebra", 9).unwrap().is_empty());
    }

    #[test]
    fn holding_is_off_until_asked_for_bounded_and_ends() {
        let (_dir, mut a, mut m) = pair();
        a.write(&names("b"), &content(1, "hi"), 1).unwrap();
        let sealed = a
            .next("b", 0, true, Which::All)
            .unwrap()
            .unwrap()
            .sealed
            .unwrap();
        let hold = |m: &mut Store, n: u64| {
            let mut id = [0; 16];
            id[..8].copy_from_slice(&n.to_le_bytes());
            m.hold_for("a", "c", id, &sealed, 100, false).unwrap()
        };
        assert_eq!(hold(&mut m, 0), Held::No);
        m.set_mirror(true).unwrap();
        assert_eq!(hold(&mut m, 0), Held::New);
        assert_eq!(hold(&mut m, 0), Held::Already);
        assert_eq!(m.waiting(9).unwrap(), ["c"]);
        let seq = m.parcel("c").unwrap().unwrap().seq;
        m.drop_parcel(seq, true).unwrap();
        assert_eq!(hold(&mut m, 0), Held::Delivered);
        assert!(m.parcel("c").unwrap().is_none() && m.waiting(9).unwrap().is_empty());
        for n in 1..=WAITING as u64 {
            assert_eq!(hold(&mut m, n), Held::New);
        }
        assert_eq!(hold(&mut m, 9999), Held::No);
        assert_eq!(m.expire(99).unwrap(), 0);
        assert!(m.parcel("c").unwrap().is_some());
        m.expire(100).unwrap();
        assert!(m.parcel("c").unwrap().is_none());
        assert_eq!(hold(&mut m, 1), Held::New);
        m.set_mirror(false).unwrap();
        assert!(m.parcel("c").unwrap().is_none() && !m.mirror().unwrap());
    }

    /// A computer that carries a message cannot make one up in the name of
    /// the author: only a line the author itself opened counts.
    #[test]
    fn a_carried_message_never_opens_a_line() {
        let (_dir, mut a, mut b) = pair();
        for n in [1, 2] {
            a.write(&names("b"), &content(n, "hi"), 1).unwrap();
        }
        let first = a.next("b", 0, true, Which::All).unwrap().unwrap();
        let second = a.next("b", first.seq, true, Which::All).unwrap().unwrap();
        let (one, two) = (first.sealed.unwrap(), second.sealed.unwrap());
        assert!(one.first && two.first);
        let got = b.take("a", first.id, &one, true, false, 2).unwrap();
        assert_eq!(got, Taken::Unreadable);
        assert_eq!(
            b.take("a", first.id, &one, false, false, 2).unwrap(),
            Taken::New
        );
        assert_eq!(
            b.take("a", second.id, &two, true, false, 2).unwrap(),
            Taken::New
        );
    }

    #[test]
    fn a_page_can_be_opened_around_any_message() {
        let (_dir, mut a, _b) = pair();
        for n in 1..=9 {
            a.write(&names(["b", "c"][n as usize % 2]), &content(n, "x"), 1)
                .unwrap();
        }
        // With `b`: 2, 4, 6 and 8.
        let page = |seq, after| {
            let end = a.page_with(&chat("b"), seq, after).unwrap();
            let all = a.thread(&chat("b"), end, 3).unwrap();
            all.into_iter().map(|m| m.id[0]).collect::<Vec<_>>()
        };
        assert_eq!(page(4, 1), [2, 4, 6]);
        assert_eq!(page(4, 0), [2, 4]);
        assert_eq!(page(4, 50), [4, 6, 8]);
    }

    #[test]
    fn files_are_kept_found_by_name_and_quoted() {
        let (_dir, mut a, mut b) = pair();
        let files = Files {
            transfer: [5; 32],
            to: [6; 32],
            name: "Holiday plan.pdf".into(),
            count: 2,
            total: 9,
            preview: vec![0xff, 0xd8, 0xff, 0xe0],
        };
        let sent = Content {
            kind: Content::FILES,
            files: Some(files.clone()),
            ..content(1, "")
        };
        a.write(&names("b"), &sent, 1).unwrap();
        let next = a.next("b", 0, true, Which::All).unwrap().unwrap();
        let sealed = next.sealed.unwrap();
        assert_eq!(
            b.take("a", next.id, &sealed, false, false, 2).unwrap(),
            Taken::New
        );
        assert_eq!(b.words_of("a", next.id).unwrap(), None);
        let answer = Content {
            re: Some(next.id),
            ..content(2, "nice")
        };
        b.write(&names("a"), &answer, 3).unwrap();
        let all = b.thread(&chat("a"), i64::MAX, 9).unwrap();
        assert_eq!(all[0].files, Some(files));
        let quote = all[1].quote.clone().unwrap();
        assert_eq!(
            (quote.author.as_str(), quote.text.as_str()),
            ("a", "Holiday plan.pdf")
        );
        let found = b.search(&chat("a"), "holi", 9).unwrap();
        assert_eq!(found.len(), 1);
    }

    const WEBM: [u8; 5] = [0x1a, 0x45, 0xdf, 0xa3, 0];

    /// A phone sends a note while it is being spoken.
    #[test]
    fn a_voice_note_grows_and_is_one_message() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("identity"), "b").unwrap();
        let mut b = Store::open(dir.path()).unwrap();
        let mut phone = protocol::lines::Lines::new().unwrap();
        let (identity, one) = b.give_keys().unwrap();
        phone.start("b", identity, one).unwrap();
        let mut take = |b: &mut Store, c: &Content| {
            let sealed = phone.seal("b", &c.encode().unwrap()).unwrap().unwrap();
            let got = b.take("p", c.id, &sealed, false, false, 2).unwrap();
            assert_eq!(
                b.take("p", c.id, &sealed, false, false, 2).unwrap(),
                Taken::Again
            );
            got
        };
        let spoken = |b: &Store| {
            let all = b.thread(&chat("p"), i64::MAX, 9).unwrap();
            assert_eq!(all.len(), 1);
            let v = all[0].voice.unwrap();
            (v.parts, v.ms, v.whole)
        };
        assert_eq!(take(&mut b, &piece(10, 0, false, &WEBM)), Taken::New);
        assert_eq!(spoken(&b), (1, 1000, false));
        assert_eq!(b.words_of("p", [10; 16]).unwrap().unwrap().0, "Voice note");
        // One is missing: what comes after it is kept, and not played yet.
        take(&mut b, &piece(10, 2, true, &[3]));
        assert_eq!(spoken(&b), (1, 1000, false));
        assert_eq!(b.voice("p", [10; 16]).unwrap(), WEBM);
        take(&mut b, &piece(10, 1, false, &[2]));
        assert_eq!(b.words_of("p", [11; 16]).unwrap(), None);
        assert_eq!(spoken(&b), (3, 3000, true));
        assert_eq!(
            b.voice("p", [10; 16]).unwrap(),
            [&WEBM[..], &[2, 3]].concat()
        );
        assert_eq!(b.unread().unwrap(), [("p".to_owned(), 1)]);
        // Nobody else's note is under that name, and an answer quotes it.
        assert!(b.voice("q", [10; 16]).unwrap().is_empty());
        let answer = Content {
            re: Some([10; 16]),
            ..content(50, "ok")
        };
        b.write(&names("p"), &answer, 3).unwrap();
        let all = b.thread(&chat("p"), i64::MAX, 9).unwrap();
        assert_eq!(all[1].quote.as_ref().unwrap().text, "Voice note");
    }

    /// A phone keeps its lines another way (`protocol::lines`). Whoever starts,
    /// both open what the other sealed, also after the phone's page was closed.
    #[test]
    fn a_computer_and_a_phone_open_what_the_other_sealed() {
        use protocol::lines::Lines;
        for phone_starts in [true, false] {
            let (_dir, mut pc, _) = pair();
            let mut phone = Lines::new().unwrap();
            if phone_starts {
                let (identity, one) = pc.give_keys().unwrap();
                phone.start("pc", identity, one).unwrap();
            } else {
                let (identity, one) = phone.give_keys().unwrap();
                pc.start("p", identity, one).unwrap();
            }
            for turn in 0..6u8 {
                phone = Lines::load(&phone.save().unwrap()).unwrap();
                if (turn % 2 == 0) == phone_starts {
                    let sent = content(100 + turn, "from the phone");
                    let sealed = (phone.seal("pc", &sent.encode().unwrap()))
                        .unwrap()
                        .unwrap();
                    let got = pc.take("p", sent.id, &sealed, false, false, 2).unwrap();
                    assert_eq!(got, Taken::New);
                } else {
                    let sent = content(100 + turn, "from the computer");
                    pc.write(&names("p"), &sent, 2).unwrap();
                    let next = pc.next("p", 0, true, Which::All).unwrap().unwrap();
                    let text = phone.open("pc", &next.sealed.unwrap()).unwrap().unwrap();
                    let got = Content::decode(&text).unwrap();
                    assert_eq!((got.id, got.text), (sent.id, sent.text));
                    pc.mark(next.seq, "p", State::Delivered, Why::Away).unwrap();
                }
            }
            assert_eq!(pc.thread(&chat("p"), i64::MAX, 9).unwrap().len(), 6);
        }
    }

    #[test]
    fn a_note_whose_first_piece_comes_later_is_still_whole() {
        let (_dir, _a, mut b) = pair();
        let t = |b: &mut Store, c: Content| {
            b.change(|t| keep_piece(t, "p", &c, c.voice.as_ref().unwrap(), 1))
        };
        t(&mut b, piece(10, 1, true, &[2])).unwrap();
        let v = b.thread(&chat("p"), i64::MAX, 9).unwrap()[0].voice.unwrap();
        assert_eq!((v.parts, v.whole), (0, false));
        t(&mut b, piece(10, 0, false, &WEBM)).unwrap();
        let v = b.thread(&chat("p"), i64::MAX, 9).unwrap()[0].voice.unwrap();
        assert_eq!((v.parts, v.whole), (2, true));
    }

    #[test]
    fn a_phone_is_rung_only_when_asked_and_not_over_and_over() {
        let (dir, mut a, _b) = pair();
        let push = Push {
            endpoint: "https://web.push.apple.com/x".into(),
            public: vec![4; 65],
            private: [1; 32],
        };
        let hour = RING_APART.as_millis() as u64;
        // Off at first: nothing is even remembered.
        assert!(!a.rings().unwrap() && !a.set_ring("b", Some(&push)).unwrap());
        a.set_rings(true).unwrap();
        assert!(a.set_ring("b", Some(&push)).unwrap());
        assert!(a.ring("b", hour).unwrap().is_none(), "nothing waits");
        a.write(&names("b"), &content(1, "hi"), 1).unwrap();
        assert!(a.ring("c", hour).unwrap().is_none());
        assert_eq!(a.ring("b", hour).unwrap(), Some(push.clone()));
        // Bloop starting again is no reason to ring again.
        drop(a);
        let mut a = Store::open(&dir.path().join("a")).unwrap();
        a.write(&names("b"), &content(2, "more"), 1).unwrap();
        assert!(a.ring("b", hour + 1).unwrap().is_none(), "too soon");
        assert!(a.ring("b", 2 * hour).unwrap().is_some());
        assert!(a.ring("b", 9 * hour).unwrap().is_none(), "nothing new");
        a.came("b").unwrap();
        assert!(a.ring("b", 9 * hour).unwrap().is_some());
        a.came("b").unwrap();
        a.set_ring("b", None).unwrap();
        assert!(a.ring("b", 20 * hour).unwrap().is_none());
        a.set_ring("b", Some(&push)).unwrap();
        a.set_rings(false).unwrap();
        a.set_rings(true).unwrap();
        assert!(a.ring("b", 20 * hour).unwrap().is_none(), "forgotten");
    }

    #[test]
    fn reading_is_told_once_and_only_when_asked_to() {
        let (_dir, mut a, mut b) = pair();
        let arrive = |a: &mut Store, b: &mut Store, n: u8| {
            let seq = a.write(&names("b"), &content(n, "hi"), 1).unwrap();
            let next = a.next("b", seq - 1, true, Which::All).unwrap().unwrap();
            b.take("a", next.id, &next.sealed.unwrap(), false, false, 2)
                .unwrap();
            next.seq
        };
        let one = arrive(&mut a, &mut b, 1);
        a.mark(one, "b", State::Delivered, Why::Away).unwrap();
        arrive(&mut a, &mut b, 2);
        assert_eq!(b.unread().unwrap(), [("a".to_owned(), 2)]);
        assert!(b.waiting(9).unwrap().is_empty());
        // Read without telling: nothing goes out, also not later.
        assert!(b.read(&chat("a"), 1, false).unwrap());
        assert!(!b.read(&chat("a"), 1, true).unwrap());
        assert!(b.untold("a", 9).unwrap().is_empty());
        assert!(b.read(&chat("a"), i64::MAX, true).unwrap());
        assert!(b.unread().unwrap().is_empty());
        assert_eq!(b.waiting(9).unwrap(), ["a"]);
        let told = b.untold("a", 9).unwrap();
        assert_eq!(told, [(2, [2; 16])]);
        b.told("a", 2).unwrap();
        assert!(b.waiting(9).unwrap().is_empty());
        // The second never got its answer, so this is how it is known to have
        // arrived. A stranger's word, or a wrong id, changes nothing.
        assert!(!a.was_read("c", &[[2; 16]]).unwrap());
        assert!(!a.was_read("b", &[[9; 16]]).unwrap());
        assert!(a.was_read("b", &[[2; 16]]).unwrap());
        assert!(!a.was_read("b", &[[2; 16]]).unwrap());
        let states: Vec<_> = (a.thread(&chat("b"), i64::MAX, 9).unwrap().iter())
            .map(|m| m.to[0].state)
            .collect();
        assert_eq!(states, [State::Delivered, State::Read]);
        assert!(a.waiting(9).unwrap().is_empty());
        // Nothing takes it back.
        a.mark(2, "b", State::Delivered, Why::Away).unwrap();
        assert_eq!(
            a.thread(&chat("b"), i64::MAX, 1).unwrap()[0].to[0].state,
            State::Read
        );
    }

    #[test]
    fn telling_what_was_read_is_given_up_in_the_end() {
        let (_dir, mut a, mut b) = pair();
        a.write(&names("b"), &content(1, "hi"), 1).unwrap();
        let next = a.next("b", 0, true, Which::All).unwrap().unwrap();
        b.take("a", next.id, &next.sealed.unwrap(), false, false, 5)
            .unwrap();
        b.read(&chat("a"), i64::MAX, true).unwrap();
        let month = EXPIRY.as_millis() as u64;
        b.expire(month + 4).unwrap();
        assert_eq!(b.waiting(9).unwrap(), ["a"]);
        b.expire(month + 5).unwrap();
        assert!(b.waiting(9).unwrap().is_empty());
    }

    #[test]
    fn threads_and_search_find_the_right_messages() {
        let (_dir, mut a, _b) = pair();
        a.write(&names("b"), &content(1, "Lunch at the café?"), 1)
            .unwrap();
        a.write(&names("c"), &content(2, "cafeteria \"quotes\" OR -x"), 2)
            .unwrap();
        a.write(&["b".into(), "c".into()], &content(3, "both"), 3)
            .unwrap();
        let texts = |all: Vec<Message>| all.into_iter().map(|m| m.id[0]).collect::<Vec<_>>();
        assert_eq!(texts(a.thread(&chat("b"), i64::MAX, 9).unwrap()), [1, 3]);
        assert_eq!(texts(a.thread(&chat("c"), i64::MAX, 1).unwrap()), [3]);
        assert_eq!(texts(a.thread(&chat("c"), 3, 9).unwrap()), [2]);
        let both = a
            .thread(&Chat::Person(vec!["b".into(), "c".into()]), i64::MAX, 9)
            .unwrap();
        assert_eq!(texts(both), [1, 2, 3]);
        let everyone = ["b".to_owned(), "c".to_owned()];
        let find = |typed: &str| a.search(&Chat::Person(everyone.to_vec()), typed, 9);
        assert_eq!(texts(find("CAFE").unwrap()), [1, 2]);
        assert_eq!(texts(find("lunch café").unwrap()), [1]);
        // Typed punctuation is never a search command.
        assert_eq!(texts(find("\"quotes\" OR").unwrap()), [2]);
        for odd in ["\"", "*", "(", "text:x", "NEAR(", "' --", "^"] {
            find(odd).unwrap();
        }
        assert!(find("  ").unwrap().is_empty());
        // Only what was said with that person.
        assert_eq!(texts(a.search(&chat("c"), "cafe", 9).unwrap()), [2]);
    }
}
