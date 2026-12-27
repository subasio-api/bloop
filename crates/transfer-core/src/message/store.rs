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
    msg::{Content, Files, MessageId},
    ratchet::{Keys, Line, Sealed},
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Serialize;
use std::{path::Path, time::Duration};

pub const FILE: &str = "messages.db";
/// How long a message waits for a device before it is given up, visibly.
pub const EXPIRY: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The most messages waiting for one device.
pub const WAITING: usize = 500;
/// The lines kept with one device. Both sides may start one at once, and a
/// late message can still arrive on an earlier one.
const LINES: usize = 5;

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
    [Waiting, Delivered, Expired, Noting, Unsure, Noted, Read]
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
    /// When it was written here, or arrived here.
    pub at: u64,
    /// For a message of mine: how it stands with each device.
    pub to: Vec<Delivery>,
}
/// The next message for a device.
pub struct Next {
    pub seq: i64,
    pub id: MessageId,
    pub kind: u8,
    pub text: String,
    pub expires: u64,
    /// `None` until there is a line to that device.
    pub sealed: Option<Sealed>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Taken {
    New,
    /// It was here already.
    Again,
    Unreadable,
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

/// The messages with a person, whose devices are the JSON list `?1`.
const WITH: &str = "(m.author IN(SELECT value FROM json_each(?1)) OR (m.author='' AND EXISTS(
  SELECT 1 FROM deliveries d WHERE d.message=m.seq AND d.device IN
  (SELECT value FROM json_each(?1)))))";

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
        })
    }
    /// The devices something waits for.
    pub fn waiting(&self) -> Result<Vec<String>> {
        let mut q = (self.0).prepare(
            "SELECT device FROM deliveries WHERE state=0
             UNION SELECT device FROM held WHERE sealed IS NOT NULL
             UNION SELECT author FROM messages WHERE read=2",
        )?;
        let all = q.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(all)
    }
    /// The oldest message waiting for `device` after the one at `after`. With
    /// `seal`, it is sealed here, once, if there is a line to that device. Ask
    /// for that only when it is about to be sent: sealed means it may have
    /// been.
    pub fn next(&mut self, device: &str, after: i64, seal: bool) -> Result<Option<Next>> {
        self.change(|t| {
            let found = t
                .query_row(
                    "SELECT m.seq,m.id,m.text,m.kind,m.re,m.written,d.first,d.line,d.sealed,d.expires,
                            m.files
                     FROM deliveries d JOIN messages m ON m.seq=d.message
                     WHERE d.device=? AND d.state=0 AND d.message>? ORDER BY d.message LIMIT 1",
                    params![device, after],
                    |r| {
                        let content = Content {
                            id: r.get(1)?,
                            text: r.get(2)?,
                            kind: r.get(3)?,
                            re: r.get(4)?,
                            at: r.get::<_, i64>(5)? as u64,
                            files: files(r.get(10)?),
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
            let Some((seq, content, expires, mut sealed)) = found else {
                return Ok(None);
            };
            if seal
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
    pub fn read(&mut self, devices: &[String], seq: i64, tell: bool) -> Result<bool> {
        self.change(|t| {
            Ok(t.execute(
                "UPDATE messages SET read=?1 WHERE read=0 AND seq<=?2 AND author<>'' AND author IN
                 (SELECT value FROM json_each(?3))",
                params![1 + u8::from(tell), seq, serde_json::to_string(devices)?],
            )? > 0)
        })
    }
    /// How many messages of each device nobody has looked at.
    pub fn unread(&self) -> Result<Vec<(String, u64)>> {
        let mut q = (self.0).prepare(
            "SELECT author,count(*) FROM messages WHERE read=0 AND author<>'' GROUP BY author",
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
    /// Hold what `author` sealed for `device` until `expires`.
    pub fn hold_for(
        &mut self,
        author: &str,
        device: &str,
        id: MessageId,
        sealed: &Sealed,
        expires: u64,
    ) -> Result<Held> {
        self.change(|t| {
            if !t.query_row("SELECT mirror FROM own", [], |r| r.get::<_, bool>(0))? {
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
    /// line, so it never opens a new one.
    pub fn take(
        &mut self,
        device: &str,
        id: MessageId,
        sealed: &Sealed,
        carried: bool,
        now: u64,
    ) -> Result<Taken> {
        self.change(|t| {
            let here: bool = t.query_row(
                "SELECT EXISTS(SELECT 1 FROM messages WHERE author=? AND id=?)",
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
            let Some(content) = content else {
                // Rolled back: the line stays as it was.
                anyhow::bail!("Not a message");
            };
            keep_line(t, device, &line)?;
            insert(t, device, &content, now)?;
            Ok(Taken::New)
        })
    }

    /// The newest `limit` messages with any of `devices` before `before`,
    /// oldest first.
    pub fn thread(&self, devices: &[String], before: i64, limit: usize) -> Result<Vec<Message>> {
        self.list(
            &format!(
                "SELECT m.seq,m.id,m.author,m.kind,m.text,m.re,m.at,m.files FROM messages m
                 WHERE m.seq<?2 AND {WITH} ORDER BY m.seq DESC LIMIT ?3"
            ),
            params![serde_json::to_string(devices)?, before, limit as i64],
        )
    }
    /// Where a page of `thread` ends that shows up to `after` messages newer
    /// than the one at `seq`.
    pub fn page_with(&self, devices: &[String], seq: i64, after: usize) -> Result<i64> {
        let end = (self.0)
            .query_row(
                &format!(
                    "SELECT m.seq FROM messages m WHERE m.seq>?2 AND {WITH}
                     ORDER BY m.seq LIMIT 1 OFFSET ?3"
                ),
                params![serde_json::to_string(devices)?, seq, after as i64],
                |r| r.get(0),
            )
            .optional()?;
        Ok(end.unwrap_or(i64::MAX))
    }
    /// The newest messages with any of `devices` that contain every word typed,
    /// or its beginning, in their text or in the name of the files they bring.
    pub fn search(&self, devices: &[String], typed: &str, limit: usize) -> Result<Vec<Message>> {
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
                 JOIN messages m ON m.seq=words.rowid WHERE words MATCH ?2 AND {WITH}
                 ORDER BY m.seq DESC LIMIT ?3"
            ),
            params![
                serde_json::to_string(devices)?,
                words.join(" "),
                limit as i64
            ],
        )
    }
    fn list(&self, sql: &str, with: impl rusqlite::Params) -> Result<Vec<Message>> {
        let mut q = self.0.prepare(sql)?;
        let mut all = q
            .query_map(with, |r| {
                Ok(Message {
                    seq: r.get(0)?,
                    id: r.get(1)?,
                    author: r.get(2)?,
                    kind: r.get(3)?,
                    text: r.get(4)?,
                    re: r.get(5)?,
                    quote: None,
                    files: files(r.get(7)?),
                    at: r.get::<_, i64>(6)? as u64,
                    to: vec![],
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        all.reverse();
        let mut q = (self.0).prepare(
            "SELECT author,CASE text WHEN '' THEN name ELSE substr(text,1,140) END
             FROM messages WHERE id=? LIMIT 1",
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
        for m in all.iter_mut().filter(|m| m.author.is_empty()) {
            m.to = q
                .query_map([m.seq], |r| {
                    Ok(Delivery {
                        device: r.get(0)?,
                        state: state(r.get(1)?),
                        why: why(r.get(2)?),
                        expires: r.get::<_, i64>(3)? as u64,
                    })
                })?
                .collect::<Result<_, _>>()?;
        }
        Ok(all)
    }
    /// The words of a message of `author`, for a notice. `None` for files,
    /// which have their own, and for what this version cannot show.
    pub fn words_of(&self, author: &str, id: MessageId) -> Result<Option<String>> {
        Ok((self.0)
            .query_row(
                "SELECT text FROM messages WHERE author=? AND id=? AND kind=0",
                params![author, id],
                |r| r.get(0),
            )
            .optional()?)
    }
}

/// Saved as they were received, already checked.
fn files(saved: Option<Vec<u8>>) -> Option<Files> {
    postcard::from_bytes(&saved?).ok()
}
fn own(t: &Transaction) -> Result<Keys> {
    let saved: Vec<u8> = t.query_row("SELECT keys FROM own", [], |r| r.get(0))?;
    Keys::load(&saved)
}
fn insert(t: &Transaction, author: &str, c: &Content, now: u64) -> Result<i64> {
    t.execute(
        "INSERT INTO messages(author,id,kind,text,re,at,written,name,files)
         VALUES(?,?,?,?,?,?,?,?,?)",
        params![
            author,
            c.id,
            c.kind,
            c.text,
            c.re,
            now as i64,
            c.at as i64,
            c.files.as_ref().map_or("", |f| &f.name),
            c.files.as_ref().map(postcard::to_stdvec).transpose()?
        ],
    )?;
    Ok(t.last_insert_rowid())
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
        }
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
        a.next("b", 0, true).unwrap();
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
        assert_eq!(a.thread(&names("b"), i64::MAX, 9).unwrap()[0].text, "kept");
    }

    #[test]
    fn a_message_is_sealed_once_and_kept_once() {
        let (_dir, mut a, mut b) = pair();
        a.write(&names("b"), &content(1, "hi"), 1).unwrap();
        let first = a.next("b", 0, true).unwrap().unwrap();
        let sealed = first.sealed.unwrap();
        // Another try sends the very same bytes.
        assert_eq!(
            a.next("b", 0, true).unwrap().unwrap().sealed.unwrap(),
            sealed
        );
        assert_eq!(
            b.take("a", first.id, &sealed, false, 2).unwrap(),
            Taken::New
        );
        assert_eq!(
            b.take("a", first.id, &sealed, false, 3).unwrap(),
            Taken::Again
        );
        // Under another id it is not kept, and not opened a second time.
        assert_eq!(
            b.take("a", [9; 16], &sealed, false, 3).unwrap(),
            Taken::Unreadable
        );
        assert_eq!(b.thread(&names("a"), i64::MAX, 9).unwrap().len(), 1);
        a.mark(first.seq, "b", State::Delivered, Why::Away).unwrap();
        assert!(a.next("b", 0, true).unwrap().is_none() && a.waiting().unwrap().is_empty());
        // Nothing takes back that it arrived.
        a.mark(first.seq, "b", State::Unsure, Why::Away).unwrap();
        assert_eq!(a.expire(u64::MAX >> 1).unwrap(), 0);
        let mine = &a.thread(&names("b"), i64::MAX, 9).unwrap()[0];
        assert_eq!(mine.to[0].state, State::Delivered);
    }

    /// Bloop was killed while a note was on its way. It may have arrived.
    #[test]
    fn a_note_cut_off_by_a_crash_is_unsure_and_not_sent_again() {
        let (dir, mut a, _b) = pair();
        let seq = a.write(&names("b"), &content(1, "hi"), 1).unwrap();
        a.mark(seq, "b", State::Noting, Why::Away).unwrap();
        drop(a);
        let mut a = Store::open(&dir.path().join("a")).unwrap();
        let state = |a: &Store| a.thread(&names("b"), i64::MAX, 9).unwrap()[0].to[0].state;
        assert_eq!(state(&a), State::Unsure);
        assert!(a.waiting().unwrap().is_empty());
        // The answer may still reach the copy that asked.
        a.mark(seq, "b", State::Noted, Why::Away).unwrap();
        assert_eq!(state(&a), State::Noted);
    }

    #[test]
    fn a_lying_id_changes_nothing() {
        let (_dir, mut a, mut b) = pair();
        a.write(&names("b"), &content(1, "hi"), 1).unwrap();
        let next = a.next("b", 0, true).unwrap().unwrap();
        let sealed = next.sealed.unwrap();
        assert!(b.take("a", [9; 16], &sealed, false, 2).is_err());
        assert!(b.thread(&names("a"), i64::MAX, 9).unwrap().is_empty());
        assert_eq!(b.take("a", next.id, &sealed, false, 2).unwrap(), Taken::New);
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
                let next = x.next(to, 0, true).unwrap().unwrap();
                let got = y
                    .take(from, next.id, &next.sealed.unwrap(), false, 2)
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
        let next = a.next("b", 0, true).unwrap().unwrap();
        let got = b
            .take("a", next.id, &next.sealed.unwrap(), false, 2)
            .unwrap();
        assert_eq!(got, Taken::Unreadable);
        let line = a.next("b", 0, true).unwrap().unwrap().sealed.unwrap().line;
        a.unseal("b", &line).unwrap();
        assert!(a.next("b", 0, false).unwrap().unwrap().sealed.is_none());
        let (identity, one) = b.give_keys().unwrap();
        a.start("b", identity, one).unwrap();
        let next = a.next("b", 0, true).unwrap().unwrap();
        assert_eq!(
            b.take("a", next.id, &next.sealed.unwrap(), false, 2)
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
        assert_eq!(
            a.thread(&names("b"), i64::MAX, 9999).unwrap().len(),
            WAITING
        );
        let day = EXPIRY.as_millis() as u64;
        assert_eq!(a.expire(day).unwrap(), 0);
        assert_eq!(a.expire(day + 1).unwrap(), WAITING);
        let last = a.thread(&names("b"), i64::MAX, 1).unwrap();
        assert_eq!(last[0].to[0].state, State::Expired);
        assert!(a.waiting().unwrap().is_empty());
    }

    /// Its answer was on the way when the time ran out.
    #[test]
    fn a_message_that_did_arrive_never_stays_expired() {
        let (_dir, mut a, _b) = pair();
        let seq = a.write(&names("b"), &content(1, "hi"), 1).unwrap();
        a.next("b", 0, true).unwrap();
        assert_eq!(a.expire(u64::MAX >> 1).unwrap(), 1);
        let state = |a: &Store| a.thread(&names("b"), i64::MAX, 9).unwrap()[0].to[0].state;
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
        let next = a.next("b", 0, true).unwrap().unwrap();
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
        m.hold_for("a", "c", id, &sealed, 9).unwrap();
        assert!(m.search(&names("c"), "zebra", 9).unwrap().is_empty());
    }

    #[test]
    fn holding_is_off_until_asked_for_bounded_and_ends() {
        let (_dir, mut a, mut m) = pair();
        a.write(&names("b"), &content(1, "hi"), 1).unwrap();
        let sealed = a.next("b", 0, true).unwrap().unwrap().sealed.unwrap();
        let hold = |m: &mut Store, n: u64| {
            let mut id = [0; 16];
            id[..8].copy_from_slice(&n.to_le_bytes());
            m.hold_for("a", "c", id, &sealed, 100).unwrap()
        };
        assert_eq!(hold(&mut m, 0), Held::No);
        m.set_mirror(true).unwrap();
        assert_eq!(hold(&mut m, 0), Held::New);
        assert_eq!(hold(&mut m, 0), Held::Already);
        assert_eq!(m.waiting().unwrap(), ["c"]);
        let seq = m.parcel("c").unwrap().unwrap().seq;
        m.drop_parcel(seq, true).unwrap();
        assert_eq!(hold(&mut m, 0), Held::Delivered);
        assert!(m.parcel("c").unwrap().is_none() && m.waiting().unwrap().is_empty());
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
        let first = a.next("b", 0, true).unwrap().unwrap();
        let second = a.next("b", first.seq, true).unwrap().unwrap();
        let (one, two) = (first.sealed.unwrap(), second.sealed.unwrap());
        assert!(one.first && two.first);
        let got = b.take("a", first.id, &one, true, 2).unwrap();
        assert_eq!(got, Taken::Unreadable);
        assert_eq!(b.take("a", first.id, &one, false, 2).unwrap(), Taken::New);
        assert_eq!(b.take("a", second.id, &two, true, 2).unwrap(), Taken::New);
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
            let end = a.page_with(&names("b"), seq, after).unwrap();
            let all = a.thread(&names("b"), end, 3).unwrap();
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
        let next = a.next("b", 0, true).unwrap().unwrap();
        let sealed = next.sealed.unwrap();
        assert_eq!(b.take("a", next.id, &sealed, false, 2).unwrap(), Taken::New);
        assert_eq!(b.words_of("a", next.id).unwrap(), None);
        let answer = Content {
            re: Some(next.id),
            ..content(2, "nice")
        };
        b.write(&names("a"), &answer, 3).unwrap();
        let all = b.thread(&names("a"), i64::MAX, 9).unwrap();
        assert_eq!(all[0].files, Some(files));
        let quote = all[1].quote.clone().unwrap();
        assert_eq!(
            (quote.author.as_str(), quote.text.as_str()),
            ("a", "Holiday plan.pdf")
        );
        let found = b.search(&names("a"), "holi", 9).unwrap();
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn reading_is_told_once_and_only_when_asked_to() {
        let (_dir, mut a, mut b) = pair();
        let arrive = |a: &mut Store, b: &mut Store, n: u8| {
            let seq = a.write(&names("b"), &content(n, "hi"), 1).unwrap();
            let next = a.next("b", seq - 1, true).unwrap().unwrap();
            b.take("a", next.id, &next.sealed.unwrap(), false, 2)
                .unwrap();
            next.seq
        };
        let one = arrive(&mut a, &mut b, 1);
        a.mark(one, "b", State::Delivered, Why::Away).unwrap();
        arrive(&mut a, &mut b, 2);
        assert_eq!(b.unread().unwrap(), [("a".to_owned(), 2)]);
        assert!(b.waiting().unwrap().is_empty());
        // Read without telling: nothing goes out, also not later.
        assert!(b.read(&names("a"), 1, false).unwrap());
        assert!(!b.read(&names("a"), 1, true).unwrap());
        assert!(b.untold("a", 9).unwrap().is_empty());
        assert!(b.read(&names("a"), i64::MAX, true).unwrap());
        assert!(b.unread().unwrap().is_empty());
        assert_eq!(b.waiting().unwrap(), ["a"]);
        let told = b.untold("a", 9).unwrap();
        assert_eq!(told, [(2, [2; 16])]);
        b.told("a", 2).unwrap();
        assert!(b.waiting().unwrap().is_empty());
        // The second never got its answer, so this is how it is known to have
        // arrived. A stranger's word, or a wrong id, changes nothing.
        assert!(!a.was_read("c", &[[2; 16]]).unwrap());
        assert!(!a.was_read("b", &[[9; 16]]).unwrap());
        assert!(a.was_read("b", &[[2; 16]]).unwrap());
        assert!(!a.was_read("b", &[[2; 16]]).unwrap());
        let states: Vec<_> = (a.thread(&names("b"), i64::MAX, 9).unwrap().iter())
            .map(|m| m.to[0].state)
            .collect();
        assert_eq!(states, [State::Delivered, State::Read]);
        assert!(a.waiting().unwrap().is_empty());
        // Nothing takes it back.
        a.mark(2, "b", State::Delivered, Why::Away).unwrap();
        assert_eq!(
            a.thread(&names("b"), i64::MAX, 1).unwrap()[0].to[0].state,
            State::Read
        );
    }

    #[test]
    fn telling_what_was_read_is_given_up_in_the_end() {
        let (_dir, mut a, mut b) = pair();
        a.write(&names("b"), &content(1, "hi"), 1).unwrap();
        let next = a.next("b", 0, true).unwrap().unwrap();
        b.take("a", next.id, &next.sealed.unwrap(), false, 5)
            .unwrap();
        b.read(&names("a"), i64::MAX, true).unwrap();
        let month = EXPIRY.as_millis() as u64;
        b.expire(month + 4).unwrap();
        assert_eq!(b.waiting().unwrap(), ["a"]);
        b.expire(month + 5).unwrap();
        assert!(b.waiting().unwrap().is_empty());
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
        assert_eq!(texts(a.thread(&names("b"), i64::MAX, 9).unwrap()), [1, 3]);
        assert_eq!(texts(a.thread(&names("c"), i64::MAX, 1).unwrap()), [3]);
        assert_eq!(texts(a.thread(&names("c"), 3, 9).unwrap()), [2]);
        let both = a.thread(&["b".into(), "c".into()], i64::MAX, 9).unwrap();
        assert_eq!(texts(both), [1, 2, 3]);
        let everyone = ["b".to_owned(), "c".to_owned()];
        let find = |typed: &str| a.search(&everyone, typed, 9);
        assert_eq!(texts(find("CAFE").unwrap()), [1, 2]);
        assert_eq!(texts(find("lunch café").unwrap()), [1]);
        // Typed punctuation is never a search command.
        assert_eq!(texts(find("\"quotes\" OR").unwrap()), [2]);
        for odd in ["\"", "*", "(", "text:x", "NEAR(", "' --", "^"] {
            find(odd).unwrap();
        }
        assert!(find("  ").unwrap().is_empty());
        // Only what was said with that person.
        assert_eq!(texts(a.search(&names("c"), "cafe", 9).unwrap()), [2]);
    }
}
