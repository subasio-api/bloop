//! Which groups this device is in, and with whom.
//!
//! `groups` has the newest list its maker signed. `away` has who left, which
//! they say themselves, and at which turn of the list. `fellows` is worked out
//! from the two: the other devices a message in that group goes to and may
//! come from. `told` is how new the list is that a device is known to have.
use super::*;
use protocol::group::{GroupId, List, Signed};

pub(super) const TABLES: &str = "
CREATE TABLE IF NOT EXISTS groups(
  id BLOB PRIMARY KEY, me TEXT NOT NULL, turn INTEGER NOT NULL, list BLOB NOT NULL,
  signature BLOB NOT NULL, at INTEGER NOT NULL, mine INTEGER NOT NULL,
  here INTEGER NOT NULL DEFAULT 0, muted INTEGER NOT NULL DEFAULT 0,
  hidden INTEGER NOT NULL DEFAULT 0) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS fellows(
  grp BLOB NOT NULL, device TEXT NOT NULL, PRIMARY KEY(grp,device)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS away(
  grp BLOB NOT NULL, device TEXT NOT NULL, turn INTEGER NOT NULL,
  PRIMARY KEY(grp,device)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS told(
  grp BLOB NOT NULL, device TEXT NOT NULL, turn INTEGER NOT NULL,
  PRIMARY KEY(grp,device)) WITHOUT ROWID;";
/// The most groups another device can put this one in.
const GROUPS: i64 = 100;

/// Whom a talk is with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chat {
    /// A person, by their devices.
    Person(Vec<String>),
    Group(GroupId),
}
impl Chat {
    /// What is true of the messages `m` in it, when [`Chat::key`] is `?1`.
    pub(super) fn with(&self) -> &'static str {
        match self {
            Self::Person(_) => {
                "m.grp IS NULL AND (m.author IN(SELECT value FROM json_each(?1))
                 OR (m.author='' AND EXISTS(SELECT 1 FROM deliveries d WHERE d.message=m.seq
                 AND d.device IN(SELECT value FROM json_each(?1)))))"
            }
            Self::Group(_) => "m.grp=?1",
        }
    }
    pub(super) fn key(&self) -> Result<rusqlite::types::Value> {
        Ok(match self {
            Self::Person(devices) => serde_json::to_string(devices)?.into(),
            Self::Group(id) => id.to_vec().into(),
        })
    }
}
/// Which of the messages waiting for a device are meant.
#[derive(Clone, Copy)]
pub enum Which<'a> {
    All,
    /// Those of groups. All that may go to somebody not known otherwise.
    Groups,
    /// Those of groups this other device is in too.
    With(&'a str),
}
impl Which<'_> {
    pub(super) fn sql(&self) -> &'static str {
        match self {
            Self::All => "?3=''",
            Self::Groups => "?3='' AND m.grp IS NOT NULL",
            Self::With(_) => "EXISTS(SELECT 1 FROM fellows f WHERE f.grp=m.grp AND f.device=?3)",
        }
    }
    pub(super) fn key(&self) -> &str {
        match self {
            Self::With(device) => device,
            _ => "",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fellow {
    /// What the group's maker calls them.
    pub name: String,
    pub devices: Vec<String>,
    /// This device is one of them.
    pub me: bool,
    pub maker: bool,
    /// They left, and the maker's list does not say so yet.
    pub left: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Group {
    #[serde(skip)]
    pub id: GroupId,
    pub name: String,
    pub turn: u32,
    /// This device made it, so it says who is in it.
    pub mine: bool,
    /// Whether this person is in it. One that is over stays to be read.
    pub here: bool,
    pub muted: bool,
    pub unread: u64,
    pub people: Vec<Fellow>,
}
/// What became of a list somebody brought.
#[derive(Debug, PartialEq, Eq)]
pub enum Joined {
    /// It is the one that holds here now. With `true` this device was just
    /// added to the group.
    Taken(bool),
    Same,
    /// The one here is newer.
    Newer(Signed),
    No,
}

impl Store {
    /// Keep a list somebody brought. `known` says whether its maker may write
    /// to this one, without which nobody is put in a new group.
    pub fn join(&mut self, me: &str, signed: &Signed, known: bool, now: u64) -> Result<Joined> {
        let Some(list) = signed.open() else {
            return Ok(Joined::No);
        };
        self.change(|t| join(t, me, signed, &list, known, now))
    }
    /// The groups that are to be shown, the newest first.
    pub fn groups(&self) -> Result<Vec<Group>> {
        let mut q = (self.0).prepare(
            "SELECT id,me,list,mine,here,muted,(SELECT count(*) FROM messages m
             WHERE m.grp=g.id AND m.read=0 AND m.author<>'') FROM groups g WHERE hidden=0 ORDER BY at DESC,id",
        )?;
        let mut rows = q.query([])?;
        let mut all = vec![];
        while let Some(r) = rows.next()? {
            let (id, me): (GroupId, String) = (r.get(0)?, r.get(1)?);
            let list = list(r.get(2)?)?;
            let (_, left) = standing(&self.0, id, &list)?;
            all.push(Group {
                id,
                turn: list.turn,
                mine: r.get(3)?,
                here: r.get(4)?,
                muted: r.get(5)?,
                unread: r.get::<_, i64>(6)? as u64,
                people: (list.people.iter().zip(left).enumerate())
                    .map(|(i, (m, left))| {
                        let devices: Vec<_> = m.devices.iter().map(hex).collect();
                        Fellow {
                            name: m.name.clone(),
                            me: devices.contains(&me),
                            devices,
                            maker: i == 0,
                            left,
                        }
                    })
                    .collect(),
                name: list.name,
            });
        }
        Ok(all)
    }
    /// The list that holds for a group, without those who left.
    pub fn roster(&self, id: GroupId) -> Result<List> {
        let mut list = list(self.0.query_row(
            "SELECT list FROM groups WHERE id=?",
            [id],
            |r| r.get(0),
        )?)?;
        let (_, left) = standing(&self.0, id, &list)?;
        let mut left = left.into_iter();
        list.people.retain(|_| !left.next().unwrap_or(false));
        Ok(list)
    }
    /// Whether somebody wrote `@` and what this person is called there.
    pub(super) fn names_me(&self, id: GroupId, words: &str) -> Result<bool> {
        let me: String =
            (self.0).query_row("SELECT me FROM groups WHERE id=?", [id], |r| r.get(0))?;
        let list = self.roster(id)?;
        let mine = (list.people.iter()).find(|m| m.devices.iter().any(|d| hex(d) == me));
        let words = words.to_lowercase();
        Ok(mine.is_some_and(|m| {
            [m.name.as_str(), "everyone"].iter().any(|name| {
                let at = format!("@{}", name.to_lowercase());
                words.match_indices(&at).any(|(i, _)| {
                    let next = words[i + at.len()..].chars().next();
                    !next.is_some_and(char::is_alphanumeric)
                })
            })
        }))
    }
    /// The other devices in a group this one is in.
    pub fn fellows(&self, id: GroupId) -> Result<Vec<String>> {
        fellows(&self.0, id)
    }
    /// Every device that shares a group, or is to hear of one, and whether what
    /// it writes there is taken.
    pub fn companions(&self) -> Result<Vec<(String, bool)>> {
        let mut q = (self.0).prepare(
            "SELECT device,max(here) FROM(
             SELECT device,here FROM fellows JOIN groups ON id=grp
             UNION ALL SELECT device,0 FROM told JOIN groups ON id=grp WHERE mine=1)
             GROUP BY device",
        )?;
        let all = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        Ok(all)
    }
    /// Whether both devices are in a group this one is in.
    pub fn together(&self, a: &str, b: &str) -> Result<bool> {
        Ok((self.0).query_row(
            "SELECT EXISTS(SELECT 1 FROM fellows x JOIN fellows y ON x.grp=y.grp
             JOIN groups ON id=x.grp WHERE here=1 AND x.device=? AND y.device=?)",
            [a, b],
            |r| r.get(0),
        )?)
    }
    /// The lists `device` has to have before what waits for it makes sense, and
    /// those of this device's own groups it does not have.
    pub fn untold_lists(&self, device: &str, since: u64) -> Result<Vec<(GroupId, u32, Signed)>> {
        let mut q = (self.0).prepare(
            "SELECT g.id,g.turn,list,signature FROM groups g
             LEFT JOIN told t ON t.grp=g.id AND t.device=?1
             WHERE coalesce(t.turn,0)<g.turn AND ((mine=1 AND t.turn IS NOT NULL AND at>?2)
             OR EXISTS(SELECT 1 FROM deliveries d JOIN messages m ON m.seq=d.message
             WHERE d.device=?1 AND d.state=0 AND m.grp=g.id))",
        )?;
        let all = q
            .query_map(params![device, since as i64], |r| {
                let signed = Signed {
                    list: r.get(2)?,
                    signature: r.get(3)?,
                };
                Ok((r.get(0)?, r.get(1)?, signed))
            })?
            .collect::<Result<_, _>>()?;
        Ok(all)
    }
    /// `device` has the list of this turn, or one that is newer.
    pub fn told_list(&mut self, device: &str, id: GroupId, turn: u32) -> Result<()> {
        self.change(|t| {
            t.execute(
                "INSERT INTO told VALUES(?,?,?) ON CONFLICT DO UPDATE SET
                 turn=max(turn,excluded.turn)",
                params![id, device, turn],
            )?;
            Ok(())
        })
    }
    /// `device` will not take what is written in this group.
    pub fn shut_out(&mut self, device: &str, id: GroupId) -> Result<()> {
        self.change(|t| {
            t.execute(
                "UPDATE deliveries SET state=8,sealed=NULL WHERE state=0 AND device=?
                 AND message IN(SELECT seq FROM messages WHERE grp=?)",
                params![device, id],
            )?;
            Ok(())
        })
    }
    /// Leave a group, and tell the others. Gives the devices that are to hear.
    pub fn leave(&mut self, id: GroupId, message: MessageId, now: u64) -> Result<Vec<String>> {
        self.change(|t| {
            let (me, turn, here): (String, u32, bool) =
                t.query_row("SELECT me,turn,here FROM groups WHERE id=?", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?;
            let others = fellows(t, id)?;
            if here {
                let content = Content {
                    kind: Content::LEFT,
                    id: message,
                    at: now,
                    left: Some(turn),
                    group: Some(id),
                    ..Default::default()
                };
                if !others.is_empty() {
                    send_to(t, &others, &content, now)?;
                }
                gone(t, id, &me, turn)?;
            }
            Ok(others)
        })
    }
    pub fn mute_group(&mut self, id: GroupId, on: bool) -> Result<()> {
        self.change(|t| {
            t.execute("UPDATE groups SET muted=? WHERE id=?", params![on, id])?;
            Ok(())
        })
    }
    /// Delete everything said in a group this device is no longer in.
    pub fn forget_group(&mut self, id: GroupId) -> Result<()> {
        self.change(|t| {
            let over = t.execute("UPDATE groups SET hidden=1 WHERE id=? AND here=0", [id])?;
            ensure!(over == 1, "Leave the group first.");
            // That one left still has to get there.
            for sql in [
                "DELETE FROM reactions WHERE message IN(SELECT seq FROM messages WHERE grp=?)",
                "DELETE FROM voice WHERE (author,note) IN(SELECT author,id FROM messages WHERE grp=?)",
                "DELETE FROM edits WHERE (author,id) IN(SELECT author,id FROM messages WHERE grp=?)",
                "DELETE FROM deliveries WHERE message IN
                 (SELECT seq FROM messages WHERE grp=? AND kind<>4)",
                "DELETE FROM messages WHERE grp=? AND NOT EXISTS
                 (SELECT 1 FROM deliveries WHERE message=seq)",
            ] {
                t.execute(sql, [id])?;
            }
            Ok(())
        })
    }
}

fn hex(key: &[u8; 32]) -> String {
    blake3::Hash::from(*key).to_hex().to_string()
}
/// A saved list. It was checked when it came.
fn list(bytes: Vec<u8>) -> Result<List> {
    Ok(postcard::take_from_bytes(&bytes)?.0)
}
fn fellows(t: &Connection, id: GroupId) -> Result<Vec<String>> {
    let mut q = t.prepare("SELECT device FROM fellows WHERE grp=?")?;
    let all = q.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(all)
}
/// The place of `device` in a list, if any, and who of it left.
fn standing(t: &Connection, id: GroupId, list: &List) -> Result<(Vec<u32>, Vec<bool>)> {
    let mut q = t.prepare("SELECT turn FROM away WHERE grp=? AND device=?")?;
    let mut turns = vec![];
    for m in &list.people {
        let mut last = None;
        for d in &m.devices {
            let turn: Option<u32> = q.query_row(params![id, hex(d)], |r| r.get(0)).optional()?;
            last = last.max(turn);
        }
        turns.push(last);
    }
    let left = (turns.iter().zip(&list.people))
        .map(|(turn, m)| turn.is_some_and(|t| t >= m.since))
        .collect();
    Ok((turns.into_iter().map(|t| t.unwrap_or(0)).collect(), left))
}
/// Work out who is in it from the list and who left.
fn settle(t: &Transaction, id: GroupId) -> Result<()> {
    let (me, bytes): (String, Vec<u8>) =
        t.query_row("SELECT me,list FROM groups WHERE id=?", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let list = list(bytes)?;
    let (_, left) = standing(t, id, &list)?;
    let mut here = false;
    let mut others = vec![];
    for (m, left) in list.people.iter().zip(left) {
        let devices: Vec<_> = m.devices.iter().map(hex).collect();
        let mine = devices.contains(&me);
        here |= mine && !left;
        if !left || mine {
            others.extend(devices.into_iter().filter(|d| *d != me));
        }
    }
    // Whoever was taken out has nobody there. Whoever left still says so.
    if !list
        .people
        .iter()
        .any(|m| m.devices.iter().any(|d| hex(d) == me))
    {
        others.clear();
    }
    t.execute("DELETE FROM fellows WHERE grp=?", [id])?;
    for d in &others {
        t.execute("INSERT INTO fellows VALUES(?,?)", params![id, d])?;
    }
    t.execute(
        "UPDATE groups SET here=?2,hidden=hidden AND NOT ?2 WHERE id=?1",
        params![id, here],
    )?;
    t.execute(
        "UPDATE deliveries SET state=8,sealed=NULL WHERE state=0
         AND message IN(SELECT seq FROM messages WHERE grp=?1)
         AND device NOT IN(SELECT device FROM fellows WHERE grp=?1)",
        [id],
    )?;
    Ok(())
}
/// The person of `device` left at `turn`.
pub(super) fn gone(t: &Transaction, id: GroupId, device: &str, turn: u32) -> Result<()> {
    let list = list(t.query_row("SELECT list FROM groups WHERE id=?", [id], |r| r.get(0))?)?;
    let theirs = list.people.iter().map(|m| &m.devices);
    let mut devices: Vec<_> = (theirs.map(|d| d.iter().map(hex).collect::<Vec<_>>()))
        .find(|d| d.iter().any(|d| d == device))
        .unwrap_or_default();
    if devices.is_empty() {
        devices.push(device.to_owned());
    }
    // Nobody leaves a list that is still to be made.
    for d in devices {
        t.execute(
            "INSERT INTO away VALUES(?,?,?) ON CONFLICT DO UPDATE SET turn=max(turn,excluded.turn)",
            params![id, d, turn.min(list.turn)],
        )?;
    }
    settle(t, id)
}
/// Whether what `device` writes in this group belongs there.
pub(super) fn writes_in(t: &Transaction, id: GroupId, device: &str) -> Result<bool> {
    Ok(t.query_row(
        "SELECT EXISTS(SELECT 1 FROM fellows JOIN groups ON id=grp
         WHERE here=1 AND grp=? AND device=?)",
        params![id, device],
        |r| r.get(0),
    )?)
}
pub(super) fn is_here(t: &Transaction, id: GroupId) -> Result<bool> {
    let here = t.query_row("SELECT here FROM groups WHERE id=?", [id], |r| r.get(0));
    Ok(here.optional()?.unwrap_or(false))
}
pub(super) fn others(t: &Transaction, id: GroupId) -> Result<Vec<String>> {
    fellows(t, id)
}

fn join(
    t: &Transaction,
    me: &str,
    signed: &Signed,
    new: &List,
    known: bool,
    now: u64,
) -> Result<Joined> {
    let id = new.id();
    let maker = hex(&new.maker);
    let had: Option<(u32, Vec<u8>, Vec<u8>, bool)> = t
        .query_row(
            "SELECT turn,list,signature,here FROM groups WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let named = (new.people.iter()).any(|m| m.devices.iter().any(|d| hex(d) == me));
    let (old, was_here) = match had {
        Some((turn, list, signature, _)) if turn > new.turn => {
            return Ok(Joined::Newer(Signed { list, signature }));
        }
        Some((turn, ..)) if turn == new.turn => return Ok(Joined::Same),
        Some((_, bytes, _, here)) => (Some(list(bytes)?), here),
        None => {
            let many: i64 = t.query_row("SELECT count(*) FROM groups WHERE hidden=0", [], |r| {
                r.get(0)
            })?;
            if !named || !known || many >= GROUPS {
                return Ok(Joined::No);
            }
            (None, false)
        }
    };
    t.execute(
        "INSERT INTO groups(id,me,turn,list,signature,at,mine) VALUES(?,?,?,?,?,?,?)
         ON CONFLICT DO UPDATE SET turn=excluded.turn,list=excluded.list,
         signature=excluded.signature,at=excluded.at",
        params![
            id,
            me,
            new.turn,
            signed.list,
            signed.signature,
            now as i64,
            maker == me
        ],
    )?;
    let of_old = old.iter().flat_map(|l| &l.people);
    if maker == me {
        for d in of_old.chain(&new.people).flat_map(|m| &m.devices) {
            let d = hex(d);
            if d != me {
                t.execute("INSERT OR IGNORE INTO told VALUES(?,?,0)", params![id, d])?;
            }
        }
    }
    settle(t, id)?;
    let here = is_here(t, id)?;
    let added = here && !was_here;
    for line in news(old.as_ref(), new, me, added && maker != me) {
        say(t, id, if maker == me { "" } else { &maker }, &line, now)?;
    }
    if added && maker != me {
        // Something to look at, once.
        t.execute(
            "UPDATE messages SET read=0 WHERE seq=(SELECT max(seq) FROM messages WHERE grp=?)",
            [id],
        )?;
    }
    Ok(Joined::Taken(added && maker != me))
}
/// A line in this device's own copy of the talk. `by` did what it says.
fn say(t: &Transaction, id: GroupId, by: &str, text: &str, now: u64) -> Result<()> {
    let content = Content {
        kind: NEWS,
        id: rand::random(),
        at: now,
        text: text.to_owned(),
        group: Some(id),
        ..Default::default()
    };
    insert(t, by, &content, now).map(drop)
}
/// What the maker did, in words that follow their name.
fn news(old: Option<&List>, new: &List, me: &str, added: bool) -> Vec<String> {
    let mut out = vec![];
    let Some(old) = old else {
        out.push(match added {
            true => "added you to this group".to_owned(),
            false => "made this group".to_owned(),
        });
        return out;
    };
    let names = |all: Vec<&protocol::group::Member>| -> String {
        let names: Vec<_> = (all.iter())
            .map(|m| match m.devices.iter().any(|d| hex(d) == me) {
                true => "you",
                false => m.name.as_str(),
            })
            .collect();
        match names.split_last() {
            Some((last, [])) => (*last).to_owned(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
            None => String::new(),
        }
    };
    // A person is the same one as long as one of their devices is.
    let same = |a: &protocol::group::Member, b: &protocol::group::Member| {
        a.devices.iter().any(|d| b.devices.contains(d))
    };
    let missing: Vec<_> = (old.people.iter())
        .filter(|m| !new.people.iter().any(|n| same(m, n)))
        .collect();
    let came: Vec<_> = (new.people.iter()).filter(|m| m.since > old.turn).collect();
    if old.name != new.name {
        out.push(format!("named the group {}", new.name));
    }
    if !missing.is_empty() {
        out.push(format!("removed {}", names(missing)));
    }
    if !came.is_empty() {
        out.push(format!("added {}", names(came)));
    }
    out
}
