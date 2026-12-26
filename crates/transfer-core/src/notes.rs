//! Replies about a transfer and quick notes, kept in the history.
//!
//! They travel on their own connection under [`NOTE_ALPN`] (see
//! `protocol::note`), so transfers and v0.4.2 peers are untouched: a v0.4.2
//! peer refuses the handshake and the reply is reported as not delivered.
//!
//! Who may write here:
//! - a reply is kept only when this computer's history already has a transfer
//!   with that very device about that very manifest, so nobody can attach
//!   text to transfers they were not part of;
//! - a quick note is kept only from a saved device;
//! - blocked devices are never heard.
//!
//! Threads and quick notes are capped, so a peer cannot fill the history.
use super::*;
use anyhow::bail;
use protocol::{
    NOTE_ALPN, Note,
    note::{REFUSED, TAKEN, clean_text, is_id},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// One line of a transfer's reply thread.
#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct Reply {
    /// When it was written or arrived, in milliseconds since 1970.
    pub at: u64,
    /// Written on this computer, as opposed to by the other device.
    pub mine: bool,
    pub text: String,
}

/// The most replies one transfer keeps, from both sides together.
pub const REPLIES: usize = 20;
/// The most quick notes from one device the history keeps at once.
pub const QUICK_NOTES: usize = 10;
/// The most replies kept for transfers not yet in the history.
const EARLY: usize = 50;
/// The state of a history entry that is a quick note, not a transfer.
pub const NOTE: &str = "Note";
/// The largest note frame read, well above [`Note::TEXT`] characters.
const NOTE_BYTES: usize = 8 * 1024;

/// The history entry a reply from `peer` about the transfer `re` belongs to:
/// the newest one with that device about that manifest.
pub(crate) fn thread<'a>(
    history: &'a mut [Progress],
    peer: &str,
    re: &str,
) -> Option<&'a mut Progress> {
    if peer.is_empty() || !is_id(re) {
        return None;
    }
    (history.iter_mut().rev()).find(|p| p.peer == peer && p.transfer == re && p.state != NOTE)
}
/// Remove and return the early replies to `peer` about the transfer `re`,
/// oldest first. Replies about other transfers stay.
pub(crate) fn take_early(
    early: &mut Vec<(String, String, Reply)>,
    peer: &str,
    re: &str,
) -> Vec<Reply> {
    let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(early)
        .into_iter()
        .partition(|(p, r, _)| p == peer && r == re);
    *early = rest;
    mine.into_iter().map(|(_, _, r)| r).collect()
}
/// Hold a reply for a transfer that is not in the history yet, unless too
/// many are waiting, or that transfer's thread would be over [`REPLIES`].
pub(crate) fn park_early(
    early: &mut Vec<(String, String, Reply)>,
    peer: &str,
    re: &str,
    reply: Reply,
) -> bool {
    let same = early
        .iter()
        .filter(|(p, r, _)| p == peer && r == re)
        .count();
    if early.len() >= EARLY || same >= REPLIES {
        return false;
    }
    early.push((peer.into(), re.into(), reply));
    true
}
/// Add a reply to a thread, unless it is full.
pub(crate) fn add_reply(p: &mut Progress, mine: bool, text: String, at: u64) -> bool {
    if p.replies.len() >= REPLIES {
        return false;
    }
    p.replies.push(Reply { at, mine, text });
    true
}
/// A quick note as a history entry. `mine` when written here.
pub(crate) fn quick_entry(peer: &str, mine: bool, text: String) -> Progress {
    Progress {
        id: format!("note-{peer}-{:016x}", rand::random::<u64>()),
        peer: peer.into(),
        state: NOTE.into(),
        sending: mine,
        message: text,
        ..Default::default()
    }
}
/// Whether another quick note from `peer` fits in the history.
pub(crate) fn room_for_note(history: &[Progress], peer: &str) -> bool {
    (history.iter())
        .filter(|p| p.state == NOTE && !p.sending && p.peer == peer)
        .count()
        < QUICK_NOTES
}
/// The text as sent: cleaned, and never silently cut short.
fn outgoing(text: &str) -> Result<String> {
    ensure!(
        text.trim().chars().count() <= Note::TEXT,
        "Keep it under {} characters.",
        Note::TEXT
    );
    let text = clean_text(text);
    ensure!(!text.is_empty(), "Write something first.");
    Ok(text)
}

impl Node {
    /// Reply about the history entry that ended at `at`, to the device on the
    /// other end of it. The reply joins that entry's thread once the other
    /// device has kept it.
    pub async fn reply(&self, at: u64, text: &str) -> Result<Reply> {
        let text = outgoing(text)?;
        let (peer, re) = {
            let history = self.history.lock().unwrap();
            let p = (history.iter())
                .find(|p| p.at == at)
                .context("That transfer is no longer in the history")?;
            ensure!(
                p.state != NOTE && !p.peer.is_empty() && is_id(&p.transfer),
                "Replies need a transfer with another Bloop computer."
            );
            ensure!(p.replies.len() < REPLIES, "This thread is full.");
            (p.peer.clone(), p.transfer.clone())
        };
        let id: EndpointId = peer
            .parse()
            .ok()
            .context("Replies need a transfer with another Bloop computer.")?;
        self.deliver(EndpointAddr::new(id), Note::reply(&re, &text))
            .await?;
        let reply = Reply {
            at: now_ms(),
            mine: true,
            text,
        };
        let mut history = self.history.lock().unwrap();
        if let Some(p) = history.iter_mut().find(|p| p.at == at) {
            add_reply(p, true, reply.text.clone(), reply.at);
        }
        self.write_history(&history);
        Ok(reply)
    }
    /// Reply to the device `peer` about the transfer `re`, which may still be
    /// waiting for an answer and so have no history entry yet. The reply joins
    /// the entry's thread now, or when the entry is recorded.
    pub async fn reply_to(&self, peer: &str, re: &str, text: &str) -> Result<Reply> {
        let text = outgoing(text)?;
        ensure!(
            is_id(re),
            "Replies need a transfer with another Bloop computer."
        );
        let id: EndpointId = peer
            .parse()
            .ok()
            .context("Replies need a transfer with another Bloop computer.")?;
        ensure!(
            !self.blocked.lock().unwrap().iter().any(|b| b == peer),
            "This computer is blocked."
        );
        ensure!(
            thread(&mut self.history.lock().unwrap(), peer, re)
                .is_none_or(|p| p.replies.len() < REPLIES),
            "This thread is full."
        );
        self.deliver(EndpointAddr::new(id), Note::reply(re, &text))
            .await?;
        let reply = Reply {
            at: now_ms(),
            mine: true,
            text,
        };
        let mut history = self.history.lock().unwrap();
        if let Some(p) = thread(&mut history, peer, re) {
            add_reply(p, true, reply.text.clone(), reply.at);
            self.write_history(&history);
        } else {
            park_early(
                &mut self.early_replies.lock().unwrap(),
                peer,
                re,
                reply.clone(),
            );
        }
        Ok(reply)
    }
    /// Send a short note to a device, about no transfer. It is kept in both
    /// histories. Only saved devices keep notes from this one.
    pub async fn quick_note(&self, addr: EndpointAddr, text: &str) -> Result<()> {
        let text = outgoing(text)?;
        let peer = addr.id.to_string();
        self.deliver(addr, Note::quick(&text)).await?;
        self.record(quick_entry(&peer, true, text));
        Ok(())
    }
    /// Dial `addr` for notes, hand over one note, and wait for its answer.
    async fn deliver(&self, addr: EndpointAddr, note: Note) -> Result<()> {
        ensure!(addr.id != self.endpoint.id(), "Choose a different computer");
        let c = self
            .dial(addr, |a| async {
                Ok(self.endpoint.connect(a, NOTE_ALPN).await?)
            })
            .await
            .map_err(|_| {
                anyhow::anyhow!(
                    "Not delivered. The other computer is unreachable, or its Bloop is too old for replies."
                )
            })?;
        let exchange = async {
            let (mut s, mut r) = c.open_bi().await?;
            send(&mut s, &note).await?;
            s.finish()?;
            anyhow::Ok(r.read_u8().await?)
        };
        let answer = timeout(Duration::from_secs(20), exchange).await;
        c.close(0u32.into(), b"");
        match answer {
            Ok(Ok(TAKEN)) => Ok(()),
            Ok(Ok(_)) => bail!(
                "The other computer did not keep it. It may no longer have this transfer, or may not take notes from you."
            ),
            _ => bail!("Not delivered. Try again."),
        }
    }
    /// Read one note from a connection on [`NOTE_ALPN`] and answer whether
    /// it was kept.
    pub(super) async fn take_note(&self, c: &Connection) -> Result<()> {
        let peer = c.remote_id().to_string();
        let wait = Duration::from_secs(10);
        let (mut s, mut r) = timeout(wait, c.accept_bi()).await??;
        let bytes = timeout(wait, async {
            let n = r.read_u32().await? as usize;
            ensure!(n <= NOTE_BYTES, "Oversized note");
            let mut bytes = vec![0; n];
            r.read_exact(&mut bytes).await?;
            anyhow::Ok(bytes)
        })
        .await??;
        let kept = Note::decode(&bytes).is_some_and(|note| self.keep_note(&peer, note));
        s.write_u8(if kept { TAKEN } else { REFUSED }).await?;
        s.finish()?;
        // Let the answer arrive before the connection goes.
        let _ = timeout(Duration::from_secs(5), c.closed()).await;
        Ok(())
    }
    /// Keep a checked note from `peer` if it is allowed. See the module
    /// documentation for who may write here.
    pub(crate) fn keep_note(&self, peer: &str, note: Note) -> bool {
        if peer.is_empty() || self.blocked.lock().unwrap().iter().any(|b| b == peer) {
            return false;
        }
        let at = now_ms();
        let event = {
            let mut history = self.history.lock().unwrap();
            if note.re.is_empty() {
                if !self.saved(peer) || !room_for_note(&history, peer) {
                    return false;
                }
                drop(history);
                let mut p = quick_entry(peer, false, note.text);
                p.at = self.record(p.clone());
                p
            } else {
                let Some(p) = thread(&mut history, peer, &note.re) else {
                    drop(history);
                    // A transfer still in flight has no history entry yet.
                    // Keep the reply for it, but only when that very device
                    // is part of that very transfer right now.
                    let live = self.jobs.lock().unwrap().values().any(|j| {
                        let p = j.snapshot();
                        p.peer == peer && p.transfer == note.re && !ended(&p.state)
                    });
                    let reply = Reply {
                        at,
                        mine: false,
                        text: note.text,
                    };
                    return live
                        && park_early(
                            &mut self.early_replies.lock().unwrap(),
                            peer,
                            &note.re,
                            reply,
                        );
                };
                if !add_reply(p, false, note.text.clone(), at) {
                    return false;
                }
                // The notice reads the reply as the message.
                let mut event = p.clone();
                event.state = "Reply".into();
                event.message = note.text;
                self.write_history(&history);
                event
            }
        };
        let _ = self.events.send(event);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> String {
        format!("{n:064x}")
    }
    fn sent(peer: &str, transfer: &str, at: u64) -> Progress {
        Progress {
            id: format!("{peer}-{transfer}"),
            peer: peer.into(),
            transfer: transfer.into(),
            state: "Complete".into(),
            sending: true,
            at,
            ..Default::default()
        }
    }

    #[test]
    fn a_reply_finds_the_newest_transfer_with_that_device() {
        let mut history = vec![
            sent("alex", &id(1), 1),
            sent("sam", &id(1), 2),
            sent("alex", &id(1), 3),
            sent("alex", &id(2), 4),
        ];
        assert_eq!(thread(&mut history, "alex", &id(1)).map(|p| p.at), Some(3));
        assert_eq!(thread(&mut history, "sam", &id(1)).map(|p| p.at), Some(2));
        // Another device, another transfer, or a malformed id finds nothing.
        assert!(thread(&mut history, "sam", &id(2)).is_none());
        assert!(thread(&mut history, "kim", &id(1)).is_none());
        assert!(thread(&mut history, "alex", "").is_none());
        assert!(thread(&mut history, "alex", "../history").is_none());
        assert!(thread(&mut history, "", &id(1)).is_none());
    }

    #[test]
    fn early_replies_wait_for_their_own_transfer() {
        let r = |text: &str| Reply {
            at: 1,
            mine: true,
            text: text.into(),
        };
        let mut early = vec![
            ("alex".to_string(), id(1), r("one")),
            ("sam".to_string(), id(1), r("other device")),
            ("alex".to_string(), id(2), r("other transfer")),
            ("alex".to_string(), id(1), r("two")),
        ];
        let got = take_early(&mut early, "alex", &id(1));
        assert_eq!(
            got.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(),
            ["one", "two"]
        );
        assert_eq!(early.len(), 2);
        assert!(take_early(&mut early, "alex", &id(1)).is_empty());
    }

    /// Replies from both sides wait for the entry, are capped, and reach the
    /// thread in order with their sender kept.
    #[test]
    fn parked_replies_are_capped_and_keep_their_side() {
        let r = |mine: bool, text: &str| Reply {
            at: 1,
            mine,
            text: text.into(),
        };
        let mut early = vec![];
        assert!(park_early(
            &mut early,
            "alex",
            &id(1),
            r(false, "from them")
        ));
        assert!(park_early(&mut early, "alex", &id(1), r(true, "from me")));
        let got = take_early(&mut early, "alex", &id(1));
        assert_eq!(
            got.iter().map(|x| x.mine).collect::<Vec<_>>(),
            [false, true]
        );
        // The entry takes them as its thread.
        let mut p = sent("alex", &id(1), 1);
        for x in got {
            assert!(add_reply(&mut p, x.mine, x.text, x.at));
        }
        assert_eq!(p.replies.len(), 2);

        for _ in 0..REPLIES {
            assert!(park_early(&mut early, "sam", &id(2), r(false, "x")));
        }
        assert!(!park_early(&mut early, "sam", &id(2), r(false, "too many")));
        let mut early = vec![];
        for n in 0..EARLY {
            assert!(park_early(
                &mut early,
                &format!("p{n}"),
                &id(3),
                r(false, "x")
            ));
        }
        assert!(!park_early(&mut early, "late", &id(3), r(false, "x")));
    }

    #[test]
    fn a_quick_note_is_never_a_thread() {
        let mut note = quick_entry("alex", false, "hi".into());
        note.transfer = id(1);
        let mut history = vec![note];
        assert!(thread(&mut history, "alex", &id(1)).is_none());
    }

    #[test]
    fn threads_and_quick_notes_are_capped() {
        let mut p = sent("alex", &id(1), 1);
        for i in 0..REPLIES {
            assert!(add_reply(&mut p, i % 2 == 0, format!("{i}"), i as u64));
        }
        assert!(!add_reply(&mut p, false, "one too many".into(), 99));
        assert_eq!(p.replies.len(), REPLIES);
        assert_eq!(
            p.replies[1],
            Reply {
                at: 1,
                mine: false,
                text: "1".into()
            }
        );

        let mut history: Vec<Progress> = (0..QUICK_NOTES)
            .map(|_| quick_entry("alex", false, "hi".into()))
            .collect();
        assert!(!room_for_note(&history, "alex"));
        assert!(
            room_for_note(&history, "sam"),
            "each device has its own room"
        );
        // Notes written here never use up the other device's room.
        history.pop();
        history.push(quick_entry("alex", true, "mine".into()));
        assert!(room_for_note(&history, "alex"));
    }

    #[test]
    fn what_is_sent_is_checked_first() {
        assert_eq!(
            outgoing("  Got it, thanks \u{7}").unwrap(),
            "Got it, thanks"
        );
        assert!(outgoing("   ").is_err());
        assert!(
            outgoing(&"x".repeat(Note::TEXT + 1)).is_err(),
            "never cut short"
        );
        assert_eq!(outgoing(&"x".repeat(Note::TEXT)).unwrap().len(), Note::TEXT);
    }

    /// Threads are kept in `history.json` and survive a restart. A history
    /// written before replies existed still loads, with empty threads.
    #[test]
    fn threads_survive_a_restart_and_old_histories_load() {
        let mut p = sent("alex", &id(1), 5);
        add_reply(&mut p, false, "Missing slide 4".into(), 6);
        add_reply(&mut p, true, "Sent it again".into(), 7);
        let note = Progress {
            at: 8,
            ..quick_entry("alex", false, "Leaving in 5".into())
        };
        let saved = serde_json::to_vec(&vec![p.clone(), note.clone()]).unwrap();
        let back: Vec<Progress> = serde_json::from_slice(&saved).unwrap();
        assert_eq!(back[0].replies, p.replies);
        assert_eq!(back[0].transfer, id(1));
        assert_eq!(back[1].state, NOTE);
        assert_eq!(back[1].message, "Leaving in 5");

        let old = br#"[{"id":"x","file":"a.txt","count":1,"total":3,"done":3,
            "speed":0,"route":"Direct","rtt":1,"state":"Complete","peer":"alex",
            "sending":false,"path":null,"error":"","resumed":0,"stalled":false,
            "failed":0,"notes":[],"message":"hi","programs":0,"at":9}]"#;
        let old: Vec<Progress> = serde_json::from_slice(old).unwrap();
        assert!(old[0].replies.is_empty() && old[0].transfer.is_empty());
        assert!(old[0].received.is_empty() && old[0].sources.is_empty());
        assert_eq!(old[0].message, "hi");
    }

    /// The history's file list reveals only paths it recorded itself: what a
    /// send picked, or where a receive saved. Each entry's list survives a
    /// restart, and a file moved or deleted since is said to be so.
    #[test]
    fn listed_files_are_found_by_position_only() {
        let d = tempfile::tempdir().unwrap();
        let (a, b, gone) = (
            d.path().join("a.txt"),
            d.path().join("b.txt"),
            d.path().join("gone"),
        );
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();
        let out = Progress {
            sources: vec![a.clone(), gone.clone()],
            ..sent("alex", &id(1), 1)
        };
        let back = Progress {
            sending: false,
            received: vec![b.clone()],
            // A received entry never reveals what a send would list.
            sources: vec![a.clone()],
            ..sent("alex", &id(2), 2)
        };
        let saved = serde_json::to_vec(&vec![out, back]).unwrap();
        let history: Vec<Progress> = serde_json::from_slice(&saved).unwrap();

        assert_eq!(listed_file(&history, 1, 0).unwrap(), a);
        assert_eq!(listed_file(&history, 2, 0).unwrap(), b);
        let err = |at, i| listed_file(&history, at, i).unwrap_err().to_string();
        assert_eq!(err(1, 1), "That file was moved or deleted.");
        assert_eq!(err(1, 2), "That file is not listed");
        assert_eq!(err(2, 1), "That file is not listed");
        assert_eq!(err(3, 0), "That transfer is no longer in the history");
    }

    /// The history names how each transfer travelled. Older entries keep
    /// whatever they said.
    #[test]
    fn the_route_is_kept_with_the_entry() {
        let p = Progress {
            route: presence::LAN.into(),
            ..sent("alex", &id(1), 1)
        };
        let back: Progress = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(back.route, "LAN");
    }

    /// What one launch writes to `history.json` the next launch reads back
    /// whole: threads, quick notes, routes and both kinds of file list. Then
    /// "Send again" on the reloaded entry sends what is still there and names
    /// what was moved, deleted or left as a broken link.
    #[test]
    fn a_saved_history_reloads_and_can_be_sent_again() {
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("history.json");
        let file = |name: &str| {
            let p = d.path().join(name);
            fs::write(&p, name).unwrap();
            p
        };
        let (kept, moved, deleted) = (file("kept.txt"), file("moved.txt"), file("deleted.txt"));
        let saved_here = file("saved.txt");

        let mut out = Progress {
            route: presence::LAN.into(),
            sources: vec![kept.clone(), moved.clone(), deleted.clone()],
            ..sent("alex", &id(1), 10)
        };
        add_reply(&mut out, false, "Missing slide 4".into(), 11);
        add_reply(&mut out, true, "Sent it again".into(), 12);
        let back = Progress {
            sending: false,
            received: vec![saved_here.clone()],
            ..sent("sam", &id(2), 13)
        };
        let note = Progress {
            at: 14,
            ..quick_entry("alex", false, "Leaving in 5".into())
        };
        let first = vec![out, back, note];
        crate::files::atomic(&log, &serde_json::to_vec(&first).unwrap()).unwrap();

        // The next launch may already have recorded something before the
        // saved history is read; it comes after the saved entries.
        let fresh = sent("kim", &id(3), 15);
        let history = load_history(&log, vec![fresh]);
        assert_eq!(
            history.iter().map(|p| p.at).collect::<Vec<_>>(),
            [10, 13, 14, 15]
        );
        let (out, back, note) = (&history[0], &history[1], &history[2]);
        assert_eq!(
            (out.peer.as_str(), out.transfer.as_str()),
            ("alex", id(1).as_str())
        );
        assert!(out.sending && !back.sending);
        assert_eq!(out.route, "LAN");
        assert_eq!(
            out.replies
                .iter()
                .map(|r| (r.mine, r.text.as_str()))
                .collect::<Vec<_>>(),
            [(false, "Missing slide 4"), (true, "Sent it again")]
        );
        assert_eq!(out.sources, [kept.clone(), moved.clone(), deleted.clone()]);
        assert_eq!(back.received.as_slice(), std::slice::from_ref(&saved_here));
        assert!(back.replies.is_empty());
        assert_eq!(
            (note.state.as_str(), note.message.as_str()),
            (NOTE, "Leaving in 5")
        );
        assert_eq!(history[3].peer, "kim");

        // The file list still reveals what is there after the restart.
        assert_eq!(listed_file(&history, 10, 0).unwrap(), kept);
        assert_eq!(listed_file(&history, 13, 0).unwrap(), saved_here);

        // Everything intact goes again as it was.
        let all = crate::files::again(&history[0].sources);
        assert_eq!(all.present, history[0].sources);
        assert!(all.missing.is_empty());

        // Move one, delete one, and leave a broken link where the kept one was
        // picked from: only what is really there goes again.
        fs::rename(&moved, d.path().join("elsewhere.txt")).unwrap();
        fs::remove_file(&deleted).unwrap();
        #[cfg(unix)]
        let link = {
            let target = d.path().join("was-here.txt");
            let link = d.path().join("link.txt");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            link
        };
        #[cfg(unix)]
        let picked = [history[0].sources.clone(), vec![link]].concat();
        #[cfg(not(unix))]
        let picked = history[0].sources.clone();
        let some = crate::files::again(&picked);
        assert_eq!(some.present.as_slice(), std::slice::from_ref(&kept));
        #[cfg(unix)]
        assert_eq!(some.missing, ["moved.txt", "deleted.txt", "link.txt"]);
        #[cfg(not(unix))]
        assert_eq!(some.missing, ["moved.txt", "deleted.txt"]);
        assert_eq!(
            listed_file(&history, 10, 1).unwrap_err().to_string(),
            "That file was moved or deleted."
        );
        // What is left still prepares into a normal share.
        assert_eq!(
            crate::files::prepare(some.present)
                .unwrap()
                .manifest
                .0
                .len(),
            1
        );
    }

    /// A missing, unreadable or foreign log loads as empty and never loses
    /// what this launch has already recorded.
    #[test]
    fn a_damaged_history_file_is_not_fatal() {
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("history.json");
        let here = || vec![sent("alex", &id(1), 1)];
        assert_eq!(load_history(&log, here()).len(), 1, "no file yet");
        for junk in [&b""[..], b"{not json", b"{\"a\":1}", b"[{\"at\":\"soon\"}]"] {
            fs::write(&log, junk).unwrap();
            let got = load_history(&log, here());
            assert_eq!(got.len(), 1);
            assert_eq!(got[0].peer, "alex");
        }
        assert!(load_history(&log, vec![]).is_empty());
    }

    /// An unreadable log is kept aside rather than overwritten by the next save.
    #[test]
    fn an_unreadable_history_is_set_aside_not_overwritten() {
        use crate::{Aside, set_aside_damaged};
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("history.json");
        assert_eq!(
            set_aside_damaged(&log),
            Aside::Sound,
            "missing file is not damage"
        );
        fs::write(&log, b"[]").unwrap();
        assert_eq!(set_aside_damaged(&log), Aside::Sound, "valid file stays");
        assert!(log.exists());
        fs::write(&log, b"{not json").unwrap();
        assert_eq!(
            set_aside_damaged(&log),
            Aside::Kept("history.damaged.json".into())
        );
        assert!(!log.exists());
        assert_eq!(
            fs::read(d.path().join("history.damaged.json")).unwrap(),
            b"{not json"
        );
    }

    /// An update that was undone: a newer Bloop wrote the history in a form
    /// this build cannot read, after an earlier damaged copy was already
    /// kept. Both are kept byte for byte; neither replaces the other, and a
    /// newer entry format with extra fields still loads.
    #[test]
    fn a_history_from_a_newer_bloop_never_replaces_an_earlier_kept_copy() {
        use crate::{Aside, set_aside_damaged};
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("history.json");
        fs::write(d.path().join("history.damaged.json"), b"{first").unwrap();
        let newer = br#"{"schema":2,"entries":[{"peer":"alex"}]}"#;
        fs::write(&log, newer).unwrap();
        assert_eq!(
            set_aside_damaged(&log),
            Aside::Kept("history.damaged-2.json".into())
        );
        assert_eq!(
            fs::read(d.path().join("history.damaged.json")).unwrap(),
            b"{first"
        );
        assert_eq!(
            fs::read(d.path().join("history.damaged-2.json")).unwrap(),
            newer
        );
        fs::write(&log, b"[oops").unwrap();
        assert_eq!(
            set_aside_damaged(&log),
            Aside::Kept("history.damaged-3.json".into())
        );
        assert!(!log.exists());

        // Entries a newer Bloop extended with fields this build does not
        // know are read as they are, not set aside.
        let mut v = serde_json::to_value(vec![sent("alex", &id(1), 1)]).unwrap();
        v[0]["module"] = serde_json::json!({"msg": true});
        fs::write(&log, serde_json::to_vec(&v).unwrap()).unwrap();
        assert_eq!(set_aside_damaged(&log), Aside::Sound);
        assert_eq!(load_history(&log, vec![])[0].peer, "alex");
    }

    /// Held transfers this build cannot read are announced once, plainly.
    #[test]
    fn unreadable_held_transfers_are_announced() {
        use crate::unreadable_held_warning as w;
        assert_eq!(w(0), None);
        assert!(w(1).unwrap().starts_with("One held transfer"));
        let two = w(2).unwrap();
        assert!(two.starts_with("2 held transfers") && two.contains("kept untouched"));
    }

    /// "Send again" names the entry, and may name another saved computer.
    #[test]
    fn send_again_asks_for_the_entry_and_maybe_another_computer() {
        assert_eq!(again_request("1700").unwrap(), (1700, None));
        assert_eq!(again_request(r#"{"at":5}"#).unwrap(), (5, None));
        assert_eq!(again_request(r#"{"at":5,"to":""}"#).unwrap(), (5, None));
        assert_eq!(
            again_request(r#"{"at":5,"to":"peer-b"}"#).unwrap(),
            (5, Some("peer-b".into()))
        );
        assert!(again_request(r#"{"to":"peer-b"}"#).is_err());
        assert!(again_request(r#"{"at":5,"to":7}"#).is_err());
        assert!(again_request("nonsense").is_err());
    }
}
