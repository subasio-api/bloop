//! What runs, what it wrote and what was noticed. It decides nothing, and holds
//! nothing of the policy, so that a program that takes a moment to end keeps no
//! permission alive.
use super::rules::{Seen, Watch};
use crate::now_ms;
use protocol::reach::{self as wire, Answer, Notice, PIECE};
use reach_policy::{Denied, Ended, Finish, LeaseId, Listener, PeerKey, Stop};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Instant,
};
use tokio::sync::watch;

/// The last of a program's output that is kept, in bytes. In memory only.
const KEPT: usize = 256 * 1024;
const NOTICES: usize = 40;
/// Programs that ended and are still listed, for one device.
const ENDED: usize = 8;
pub(super) const RUNNING: &str = "running";

struct Out {
    /// The number of the first byte still here.
    start: u64,
    bytes: VecDeque<u8>,
    state: &'static str,
    code: Option<i32>,
}
pub(super) struct Run {
    pub id: String,
    pub peer: PeerKey,
    pub lease: LeaseId,
    words: Vec<String>,
    folder: String,
    began: u64,
    out: Mutex<Out>,
    stop: Mutex<(Option<Stop>, bool)>,
    pub news: watch::Sender<()>,
}
impl Run {
    pub fn new(peer: PeerKey, lease: LeaseId, words: Vec<String>, folder: &str) -> Arc<Run> {
        Arc::new(Run {
            id: format!("{:016x}", rand::random::<u64>()),
            peer,
            lease,
            words,
            folder: folder.into(),
            began: now_ms(),
            out: Mutex::new(Out {
                start: 0,
                bytes: VecDeque::new(),
                state: RUNNING,
                code: None,
            }),
            stop: Mutex::default(),
            news: watch::channel(()).0,
        })
    }
    pub fn started(&self, stop: Stop) {
        let mut mine = self.stop.lock().unwrap();
        if mine.1 {
            stop.stop();
        }
        mine.0 = Some(stop);
    }
    pub fn stop(&self) {
        let mut mine = self.stop.lock().unwrap();
        mine.1 = true;
        if let Some(stop) = &mine.0 {
            stop.stop();
        }
    }
    /// It was told to end, whether or not it has.
    pub fn stopping(&self) -> bool {
        self.stop.lock().unwrap().1
    }
    pub fn view(&self) -> wire::Run {
        let out = self.out.lock().unwrap();
        self.seen(&out)
    }
    fn seen(&self, out: &Out) -> wire::Run {
        wire::Run {
            id: self.id.clone(),
            words: self.words.clone(),
            folder: self.folder.clone(),
            began: self.began,
            state: out.state.into(),
            code: out.code,
        }
    }
    /// What it wrote from byte `from` on.
    pub fn output(&self, from: u64) -> Answer {
        let out = self.out.lock().unwrap();
        let end = out.start + out.bytes.len() as u64;
        let from = from.clamp(out.start, end);
        let skip = (from - out.start) as usize;
        let mut piece: Vec<u8> = out.bytes.iter().skip(skip).take(PIECE).copied().collect();
        // A letter that is not whole yet waits for its rest.
        if let Err(e) = std::str::from_utf8(&piece) {
            let last = piece.len() - e.valid_up_to();
            let rest = out.state == RUNNING || skip + piece.len() < out.bytes.len();
            if e.error_len().is_none() && last < 4 && rest {
                piece.truncate(e.valid_up_to());
            }
        }
        let next = from + piece.len() as u64;
        Answer::Output {
            from,
            next,
            more: !piece.is_empty() && next < end,
            text: String::from_utf8_lossy(&piece).into_owned(),
            run: self.seen(&out),
        }
    }
}

pub(super) struct Board {
    runs: Mutex<Vec<Arc<Run>>>,
    notices: Mutex<Vec<(PeerKey, Notice)>>,
    changed: watch::Sender<u64>,
}
impl Board {
    pub fn new(changed: watch::Sender<u64>) -> Board {
        Board {
            runs: Mutex::default(),
            notices: Mutex::default(),
            changed,
        }
    }
    pub fn add(self: &Arc<Self>, run: Arc<Run>, watch: Watch) -> Arc<dyn Listener> {
        let mut runs = self.runs.lock().unwrap();
        let ended = |r: &Arc<Run>| r.peer == run.peer && r.view().state != RUNNING;
        while runs.iter().filter(|r| ended(r)).count() >= ENDED {
            let first = runs.iter().position(ended).unwrap();
            runs.remove(first);
        }
        runs.push(run.clone());
        Arc::new(Ear {
            run,
            board: self.clone(),
            watch: Mutex::new(watch),
        })
    }
    pub fn remove(&self, id: &str) {
        self.runs.lock().unwrap().retain(|r| r.id != id);
    }
    pub fn find(&self, id: &str) -> Option<Arc<Run>> {
        (self.runs.lock().unwrap().iter())
            .find(|r| r.id == id)
            .cloned()
    }
    pub fn of(&self, peer: PeerKey) -> Vec<Arc<Run>> {
        (self.runs.lock().unwrap().iter())
            .filter(|r| r.peer == peer)
            .cloned()
            .collect()
    }
    pub fn runs_of(&self, peer: PeerKey) -> Vec<wire::Run> {
        self.of(peer).iter().map(|r| r.view()).collect()
    }
    pub fn notices_of(&self, peer: PeerKey) -> Vec<Notice> {
        (self.notices.lock().unwrap().iter())
            .filter(|(p, _)| *p == peer)
            .map(|(_, n)| n.clone())
            .collect()
    }
    pub fn running(&self) -> usize {
        let runs = self.runs.lock().unwrap();
        runs.iter().filter(|r| r.view().state == RUNNING).count()
    }
    /// Drops programs that `gone` names once they have ended.
    pub fn forget(&self, gone: impl Fn(&Run) -> bool) {
        (self.runs.lock().unwrap()).retain(|r| !gone(r) || r.view().state == RUNNING);
    }
    pub fn tell(&self, peer: PeerKey, what: &str, run: Option<String>, text: String) {
        let mut all = self.notices.lock().unwrap();
        all.push((
            peer,
            Notice {
                at: now_ms(),
                what: what.into(),
                run,
                text,
            },
        ));
        if all.iter().filter(|(p, _)| *p == peer).count() > NOTICES
            && let Some(first) = all.iter().position(|(p, _)| *p == peer)
        {
            all.remove(first);
        }
        drop(all);
        self.changed.send_modify(|n| *n += 1);
    }
}

/// Hears one program.
struct Ear {
    run: Arc<Run>,
    board: Arc<Board>,
    watch: Mutex<Watch>,
}
impl Ear {
    fn tell(&self, seen: impl IntoIterator<Item = Seen>) {
        for seen in seen {
            let (what, text) = match seen {
                Seen::Line(line) => ("line", line),
                Seen::Quiet(seconds) => ("quiet", seconds.to_string()),
                Seen::End(how) => ("end", how),
            };
            let run = Some(self.run.id.clone());
            self.board.tell(self.run.peer, what, run, text);
        }
    }
}
impl Listener for Ear {
    fn heard(&self, bytes: &[u8]) {
        {
            let mut out = self.run.out.lock().unwrap();
            out.bytes.extend(bytes);
            let over = out.bytes.len().saturating_sub(KEPT);
            out.bytes.drain(..over);
            out.start += over as u64;
        }
        self.run.news.send_replace(());
        let seen = (self.watch.lock().unwrap()).heard(bytes, Instant::now());
        self.tell(seen);
    }
    fn tick(&self) {
        let seen = self.watch.lock().unwrap().tick(Instant::now());
        self.tell(seen);
    }
    fn ended(&self, how: Result<Finish, Denied>) {
        {
            let mut out = self.run.out.lock().unwrap();
            (out.state, out.code) = match how {
                Err(_) => ("failed", None),
                Ok(f) if f.how == Ended::Itself => ("ended", f.code),
                Ok(f) => ("stopped", f.code),
            };
        }
        self.run.news.send_replace(());
        let seen = self.watch.lock().unwrap().ended(how.ok());
        self.tell(seen);
        self.board.changed.send_modify(|n| *n += 1);
    }
}
