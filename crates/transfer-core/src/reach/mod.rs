//! Bloop Reach: the person's own devices look after this computer. Off by
//! default, and while it is on, nothing is allowed until the person at this
//! computer allows it, for one device and for a time.
//!
//! What may happen is decided and written down by `reach-policy` alone. This
//! module carries requests to it and answers back:
//!
//! - [`Reach`] is the side of the person here. It outlives a restart of the
//!   network and is given to the [`Node`] of the moment. While nothing is
//!   allowed it has no task, no thread and no open file.
//! - [`Node::take_reach`] is the side of the other device. It has no way to
//!   allow anything.
//!
//! A window is shown and touched only through `glass`, under a lease of its own.
//! `pilot` carries what an agent at this computer asks for: it holds a lease like
//! any device, and what it wants to do waits for the person's signature.
mod apart;
mod board;
mod far;
mod glass;
mod mind;
pub mod pilot;
mod place;
mod pulse;
mod rules;
#[cfg(test)]
mod tests;
mod timeline;
pub mod whole;
mod work;

use super::*;
pub(crate) use apart::Apart;
use board::{Board, Run};
pub use far::How;
pub(crate) use far::Lines;
pub use place::Place;
use protocol::reach::{self as wire, Answer, Ask, Key, Rules};
use reach_policy::{
    self as policy, Action as Command, Approval, ApproverKey, Denied, Folder, Gate, Given, Grant,
    KeyKind, KillSwitch, LeaseId, Level, Level0Observe, Level2SignedActionCards,
    Level3TimeBoxedGlass, Level4Operator, Nonce, Origin, Owner, PeerKey, Policy, Scope, Session,
    WatchedFile,
};
use std::{
    collections::HashMap,
    sync::{
        Weak,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst},
    },
    time::SystemTime,
};
use tokio::{
    sync::Semaphore,
    task::{JoinSet, spawn_blocking},
};
pub(crate) use whole::{hears, say};

/// Tells which programs have a window on the screen: their process numbers,
/// the front one first. The app has this, since only it talks to the screen.
pub type Windows = fn() -> Vec<u32>;

/// The log of everything that was asked, allowed and refused.
pub const RECORD: &str = "reach-log";

const TICK: Duration = Duration::from_secs(1);
/// Between two answers to `look`.
const LOOK_AGAIN: Duration = Duration::from_secs(2);
const ANSWER: Duration = Duration::from_secs(8);
const IDLE: Duration = Duration::from_secs(60);
const CONNECTIONS: usize = 8;
/// Asks answered at once on one connection.
const AT_ONCE: usize = 16;
const LOOKS: usize = 4;
const FILES: usize = 8;
/// What the window here had stays this long after it was closed.
const HERE_LASTS: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 60 });
/// A file that keeps changing is told of this often.
const FILE_AGAIN: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 10 });

/// Text from elsewhere on one short line, without what nobody can see.
fn plain(text: &str, most: usize) -> String {
    (text.chars().filter(|c| !policy::hidden(*c)))
        .take(most)
        .collect()
}
fn why(denied: Denied) -> Answer {
    let name = serde_json::to_value(denied).ok();
    Answer::no(name.as_ref().and_then(|n| n.as_str()).unwrap_or("broken"))
}
fn peer_key(device: &str) -> Result<PeerKey> {
    let id: EndpointId = device.parse()?;
    Ok(PeerKey::new(*id.as_bytes()))
}

/// What a person can allow a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum May {
    /// See how this computer is doing.
    Look,
    /// Ask to run commands in this folder, each approved by the person.
    Run(PathBuf),
    /// See one window at a time and use it, until twenty minutes after the last
    /// touch.
    Glass,
    /// Everything the person could do here themself, until they take it back. It is
    /// locked until they sign on that device that it is them.
    All,
}

/// What this computer's own window shows. `None` of it while Reach is off.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Overview {
    /// Only devices that are allowed something.
    pub devices: Vec<Allowed>,
    /// A command or a task goes on, also after the device that began it locked.
    pub works: bool,
    /// This computer could show a computer of the person's all of its screen.
    pub screen: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<Helper>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Allowed {
    pub key: String,
    pub leases: Vec<wire::Lease>,
    /// It has everything, and the person there said just now that it is them.
    pub open: bool,
    /// A key it wants to approve with, until the person here says yes or no.
    pub offer: Option<Key>,
    /// The page its approvals come from.
    pub approves: Option<String>,
    pub runs: Vec<wire::Run>,
    /// The program whose window it sees right now.
    pub sees: Option<String>,
    /// The person here said yes to all of the screen, too.
    pub screen: bool,
    /// It sees and uses all of this computer right now.
    pub uses: bool,
}
impl Overview {
    /// The devices for which something can happen here right now, and not only
    /// after an unlock there.
    pub fn live(&self) -> impl Iterator<Item = &Allowed> {
        self.devices
            .iter()
            .filter(|d| d.open || self.works || d.leases.iter().any(|l| l.may != "all"))
    }
}
/// The agent the person let work here.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Helper {
    /// The phone it needs a yes from.
    pub phone: String,
    pub name: String,
    /// `away`, `working`, `waiting` or `paused`.
    pub state: String,
    pub says: String,
    /// Milliseconds since 1970.
    pub until: u64,
    /// The programs that run for it now.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<wire::AgentRun>,
}

struct Offer {
    peer: PeerKey,
    key: Key,
    checked: ApproverKey,
    /// The person at this computer said yes.
    taken: bool,
}
struct Seen {
    peer: PeerKey,
    lease: LeaseId,
    session: Watcher,
    file: WatchedFile,
    last: Option<(SystemTime, u64)>,
    told: Option<Instant>,
}
/// Only a session of a lease with a folder can watch a file in it.
type Watcher = Arc<Session<Level2SignedActionCards>>;

/// Everything there is while something is allowed.
struct Desk {
    owner: Owner,
    gate: Gate,
    board: Arc<Board>,
    looks: HashMap<LeaseId, Arc<Session<Level0Observe>>>,
    runs: HashMap<LeaseId, Watcher>,
    glasses: HashMap<LeaseId, Arc<Session<Level3TimeBoxedGlass>>>,
    all: HashMap<LeaseId, work::Operator>,
    work: Arc<work::Work>,
    /// While a Level 4 lease is open, one lease of a lower level may stand beside it,
    /// so that windows and the state of this computer are judged as ever.
    beside: Vec<(LeaseId, Scope, LeaseId)>,
    /// Devices whose first key counts by itself, since the person allowed them just
    /// now.
    fresh: HashMap<PeerKey, Instant>,
    /// Who sees a window now, and of which program.
    sees: Option<(PeerKey, String)>,
    /// Who may see all of the screen, for as long as they may use this computer.
    whole: HashMap<PeerKey, Arc<AtomicBool>>,
    /// Who does now.
    uses: Option<PeerKey>,
    offers: Vec<Offer>,
    files: Vec<Seen>,
    pilot: Option<pilot::Seat>,
    /// Gone with the desk, which ends the task that keeps watch on it.
    here: Arc<()>,
}
/// The sessions of one level, kept so that a lease is opened once.
trait Kept: Level + Sized {
    fn of(desk: &mut Desk) -> &mut HashMap<LeaseId, Arc<Session<Self>>>;
}
impl Kept for Level0Observe {
    fn of(desk: &mut Desk) -> &mut HashMap<LeaseId, Arc<Session<Self>>> {
        &mut desk.looks
    }
}
impl Kept for Level2SignedActionCards {
    fn of(desk: &mut Desk) -> &mut HashMap<LeaseId, Arc<Session<Self>>> {
        &mut desk.runs
    }
}
impl Kept for Level3TimeBoxedGlass {
    fn of(desk: &mut Desk) -> &mut HashMap<LeaseId, Arc<Session<Self>>> {
        &mut desk.glasses
    }
}
impl Kept for Level4Operator {
    fn of(desk: &mut Desk) -> &mut HashMap<LeaseId, Arc<Session<Self>>> {
        &mut desk.all
    }
}
impl Desk {
    fn has(&self, peer: PeerKey, scope: Scope) -> bool {
        (self.gate.leases_of(peer).iter()).any(|g| g.scope == scope)
    }
    /// The policy judges the first time and refuses what is not `peer`'s. An open
    /// lease of Level 4 stands for looking, and for windows.
    fn session<L: Kept>(&mut self, peer: PeerKey, lease: &str) -> Result<Arc<Session<L>>, Denied> {
        let mut id = LeaseId::parse(lease).ok_or(Denied::NoLease)?;
        if [Scope::Level0Observe, Scope::Level3TimeBoxedGlass].contains(&L::SCOPE)
            && (self.gate.leases_of(peer).iter())
                .any(|g| g.id == id && g.scope == Scope::Level4Operator)
        {
            self.kept::<Level4Operator>(peer, id)?.is_open()?;
            id = self.stand_beside(peer, id, L::SCOPE)?;
        }
        self.kept(peer, id)
    }
    fn stand_beside(
        &mut self,
        peer: PeerKey,
        id: LeaseId,
        scope: Scope,
    ) -> Result<LeaseId, Denied> {
        let given = self.owner.leases();
        let holds = |b: &(LeaseId, Scope, LeaseId)| given.iter().any(|g| g.id == b.2);
        self.beside.retain(holds);
        if let Some(b) = self.beside.iter().find(|b| (b.0, b.1) == (id, scope)) {
            return Ok(b.2);
        }
        let new = self.owner.grant(&Grant {
            peer,
            scope,
            folders: vec![],
            programs: vec![],
            touches: false,
            lasts: scope.longest(),
        })?;
        self.beside.push((id, scope, new));
        Ok(new)
    }
    /// What the device was really given, without what only stands beside it.
    fn given(&self, of: Option<PeerKey>) -> Vec<Given> {
        let mut all = self.owner.leases();
        all.retain(|g| of.is_none_or(|p| g.peer == p) && self.beside.iter().all(|b| b.2 != g.id));
        all
    }
    /// The key the person said yes to counts, in the place of the one before.
    fn accept(&mut self, peer: PeerKey, id: &str) -> Result<(), Denied> {
        for old in self.offers.iter().filter(|o| o.peer == peer && o.taken) {
            (self.owner).remove_approver(old.checked.kind, &old.checked.id)?;
        }
        self.offers.retain(|o| o.peer != peer || o.key.id == id);
        let offer = self.offers.iter_mut().find(|o| o.peer == peer);
        let offer = offer.ok_or(Denied::Broken)?;
        self.owner.add_approver(offer.checked.clone())?;
        offer.taken = true;
        Ok(())
    }
    fn kept<L: Kept>(&mut self, peer: PeerKey, id: LeaseId) -> Result<Arc<Session<L>>, Denied> {
        if let Some(s) = L::of(self).get(&id).filter(|s| s.peer() == peer) {
            s.check()?;
            return Ok(s.clone());
        }
        let session = Arc::new(self.gate.open::<L>(peer, id)?);
        L::of(self).insert(id, session.clone());
        Ok(session)
    }
    /// Let go of all that belongs to leases that ended. Whether any are left.
    fn tidy(&mut self) -> bool {
        // An agent works only while a phone can say yes to it.
        if let Some(seat) = &self.pilot {
            let answers =
                |g: &Given| g.peer == seat.pilot.phone && g.scope == Scope::Level2SignedActionCards;
            let given = self.owner.leases();
            if !given.iter().any(answers) || !given.iter().any(|g| g.id == seat.pilot.lease) {
                let _ = self.owner.revoke(seat.pilot.lease);
                self.pilot = None;
            }
        }
        // What stands beside a lease goes when that is locked.
        for b in std::mem::take(&mut self.beside) {
            match self.all.get(&b.0).is_some_and(|s| s.is_open().is_ok()) {
                true => self.beside.push(b),
                false => drop(self.owner.revoke(b.2)),
            }
        }
        let given = self.owner.leases();
        let all =
            |p: &PeerKey| (given.iter()).any(|g| g.peer == *p && g.scope == Scope::Level4Operator);
        self.whole.retain(|p, yes| {
            let keep = all(p);
            yes.fetch_and(keep, SeqCst);
            keep
        });
        let holds = |id: &LeaseId| given.iter().any(|g| g.id == *id);
        self.looks.retain(|id, _| holds(id));
        self.runs.retain(|id, _| holds(id));
        self.glasses.retain(|id, _| holds(id));
        self.all.retain(|id, _| holds(id));
        self.files.retain(|f| holds(&f.lease));
        self.board.forget(|run| !holds(&run.lease));
        let owner = &self.owner;
        self.offers.retain(|o| {
            let keep = given.iter().any(|g| g.peer == o.peer && signs(g));
            if !keep && o.taken {
                let _ = owner.remove_approver(o.checked.kind, &o.checked.id);
            }
            keep
        });
        !given.is_empty()
    }
    fn end_pilot(&mut self) {
        if let Some(seat) = self.pilot.take() {
            let _ = self.owner.revoke(seat.pilot.lease);
        }
    }
    fn watch(&mut self, now: Instant) {
        for f in &mut self.files {
            let Ok(new) = f.session.modified(&f.file) else {
                continue;
            };
            if new == f.last || f.told.is_some_and(|t| now - t < FILE_AGAIN) {
                continue;
            }
            (f.last, f.told) = (new, Some(now));
            let path = f.file.path().to_string_lossy();
            (self.board).tell(f.peer, "file", None, plain(&path, 1024));
        }
    }
}

/// Whether the lease is for something the person signs.
fn signs(g: &Given) -> bool {
    [Scope::Level2SignedActionCards, Scope::Level4Operator].contains(&g.scope)
}

/// This computer's side of Reach, in the hands of the person at it. Drop it,
/// or [`Reach::stop`] it, and nothing of it is left.
pub struct Reach {
    host: PeerKey,
    store: PathBuf,
    windows: Option<Windows>,
    desk: Mutex<Option<Desk>>,
    /// Beside the desk, so that stopping never waits for work on it.
    kill: Mutex<Option<KillSwitch>>,
    /// How often it was stopped.
    stops: AtomicU64,
    /// What was saved was read.
    restored: AtomicBool,
    /// When the window here last wanted something.
    here_at: Mutex<Option<Instant>>,
    changed: watch::Sender<u64>,
    looks: Semaphore,
    connections: Semaphore,
    /// What can see and use this computer's windows, if anything here can.
    glass: Mutex<Option<glass::Way>>,
    /// What can show all of this computer, if anything here can.
    stage: Mutex<Option<Arc<dyn whole::Stage>>>,
    /// How many see all of it, or let go of it right now.
    playing: AtomicUsize,
    /// One window for one device at a time: there is one mouse.
    showing: Arc<Semaphore>,
    reader: Mutex<Option<Arc<dyn screen::tree::Reader>>>,
    /// Who has the mouse and keyboard now, if anybody.
    grip: Mutex<Weak<glass::Holding>>,
    /// The agent at work, beside the desk so that taking over never waits.
    pilot: Mutex<Weak<pilot::Pilot>>,
}

impl Reach {
    /// `device` is this computer's own key. Nothing starts, and no file is made
    /// in `store`, until something is allowed.
    pub fn new(device: &EndpointId, store: PathBuf, windows: Option<Windows>) -> Arc<Reach> {
        Arc::new(Reach {
            host: PeerKey::new(*device.as_bytes()),
            store,
            windows,
            desk: Mutex::default(),
            kill: Mutex::default(),
            stops: AtomicU64::new(0),
            restored: AtomicBool::new(false),
            here_at: Mutex::default(),
            changed: watch::channel(0).0,
            looks: Semaphore::new(LOOKS),
            connections: Semaphore::new(CONNECTIONS),
            glass: Mutex::default(),
            stage: Mutex::default(),
            playing: AtomicUsize::new(0),
            showing: Arc::new(Semaphore::new(1)),
            reader: Mutex::default(),
            grip: Mutex::default(),
            pilot: Mutex::default(),
        })
    }
    /// Counts up whenever [`Reach::overview`] or a device's view changes.
    pub fn changed(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }
    fn change(&self) {
        self.changed.send_modify(|n| *n += 1);
    }
    fn desk<T>(&self, f: impl FnOnce(&mut Desk) -> Result<T, Denied>) -> Result<T, Denied> {
        // After a panic nobody knows what is still true.
        let mut desk = self.desk.lock().map_err(|_| Denied::Broken)?;
        f(desk.as_mut().ok_or(Denied::NoLease)?)
    }
    fn record(&self) -> PathBuf {
        self.store.join(RECORD).join("reach.log")
    }
    /// Whether the record was changed by somebody else, so that nothing can be
    /// allowed until a new one is begun.
    pub fn record_damaged(&self) -> bool {
        self.record().exists() && policy::audit::read(&self.record()).is_err()
    }
    /// Puts a damaged record aside, for the person to look into, and lets a
    /// new one begin. A good one is never moved.
    pub fn new_record(&self) -> Result<()> {
        let _desk = self.desk.lock().map_err(|_| Denied::Broken)?;
        if self.record_damaged() {
            let aside = format!("damaged-{}.log", now_ms());
            fs::rename(self.record(), self.store.join(RECORD).join(aside))?;
        }
        Ok(())
    }

    /// Allows a device of this person something, for a time. Only for code that
    /// acts on the click of the person at this computer. The same thing allowed
    /// before is replaced. It may take a moment, so not on a thread that
    /// answers others.
    pub fn allow(self: &Arc<Self>, device: &str, may: May, lasts: Duration) -> Result<()> {
        self.allow_since(device, may, lasts, self.stops.load(SeqCst))
    }
    /// `stops`: how often it was stopped when the person said this.
    fn allow_since(
        self: &Arc<Self>,
        device: &str,
        may: May,
        lasts: Duration,
        stops: u64,
    ) -> Result<()> {
        let peer = peer_key(device)?;
        let all = may == May::All;
        let (scope, folders) = match may {
            May::Look => (Scope::Level0Observe, vec![]),
            May::Run(at) => (Scope::Level2SignedActionCards, vec![Folder::Any(at)]),
            May::Glass => (Scope::Level3TimeBoxedGlass, vec![]),
            May::All => (Scope::Level4Operator, vec![]),
        };
        let lasts = if all { scope.longest() } else { lasts };
        // What the person clicked before a stop does not outlast it.
        let stopped = || self.stops.load(SeqCst) != stops;
        let mut desk = self.desk.lock().map_err(|_| Denied::Broken)?;
        if stopped() {
            return Err(Denied::Killed.into());
        }
        // Used by itself, or everything ended just now.
        if (self.kill.lock().unwrap().as_ref()).is_some_and(KillSwitch::was_used) {
            self.close(&mut desk);
        }
        let began = desk.is_none();
        let at = match &mut *desk {
            Some(at) => at,
            None => {
                let new = self.begin()?;
                // From here on a stop finds the switch. Before, it did not.
                if stopped() {
                    self.close(&mut desk);
                    return Err(Denied::Killed.into());
                }
                desk.insert(new)
            }
        };
        let grant = Grant {
            peer,
            scope,
            folders,
            programs: vec![],
            touches: false,
            lasts,
        };
        let mut given = at.owner.grant(&grant);
        // What cannot be saved would be gone after a restart without a word.
        if all
            && !self.is_here(peer)
            && let Ok(new) = given
        {
            match self.remember(device, None) {
                Ok(()) => drop(at.fresh.insert(peer, Instant::now())),
                Err(why) => {
                    let _ = at.owner.revoke(new);
                    given = Err(why);
                }
            }
        }
        if let Ok(new) = &given {
            let old = at.given(Some(peer));
            for g in old.iter().filter(|g| g.scope == scope && g.id != *new) {
                let _ = at.owner.revoke(g.id);
            }
        }
        let left = at.tidy();
        if !left {
            self.close(&mut desk);
        } else if began {
            tokio::spawn(keep(Arc::downgrade(self), Arc::downgrade(&at.here)));
        }
        drop(desk);
        self.change();
        given.map(|_| ()).map_err(Into::into)
    }
    /// Whether [`Reach::allow`] failed because the person stopped it meanwhile.
    pub fn was_stopped(why: &anyhow::Error) -> bool {
        why.downcast_ref() == Some(&Denied::Killed)
    }
    fn begin(&self) -> Result<Desk, Denied> {
        let folder = self.store.join(RECORD);
        fs::create_dir_all(&folder).map_err(|_| Denied::Audit)?;
        // What was stopped a moment ago may still be writing its last line.
        let until = Instant::now() + Duration::from_secs(3);
        let (owner, gate, kill) = loop {
            match Policy::start(self.host, &self.record()) {
                Err(Denied::Audit) if Instant::now() < until && !self.record_damaged() => {
                    std::thread::sleep(Duration::from_millis(50))
                }
                started => break started?,
            }
        };
        *self.kill.lock().unwrap() = Some(kill);
        let work = work::Work::new(&folder);
        Ok(Desk {
            owner,
            gate,
            board: Arc::new(Board::new(self.changed.clone())),
            looks: HashMap::new(),
            runs: HashMap::new(),
            glasses: HashMap::new(),
            all: HashMap::new(),
            work,
            beside: vec![],
            fresh: HashMap::new(),
            sees: None,
            whole: HashMap::new(),
            uses: None,
            offers: vec![],
            files: vec![],
            pilot: None,
            here: Arc::default(),
        })
    }
    fn close(&self, desk: &mut Option<Desk>) {
        if let Some(desk) = desk.take() {
            desk.work.mind.get_no_more();
            desk.work.line.close();
        }
        *self.kill.lock().unwrap() = None;
    }
    /// Takes back everything one device was allowed. What it runs ends.
    pub fn end(&self, device: &str) -> Result<()> {
        let peer = peer_key(device)?;
        let ended = {
            let mut desk = self.desk.lock().map_err(|_| Denied::Broken)?;
            self.forget(Some(device));
            desk.as_mut().map(|d| {
                let ended = d.owner.revoke_device(peer);
                d.fresh.remove(&peer);
                d.no_screen(peer);
                d.tidy();
                ended
            })
        };
        self.change();
        match ended {
            None | Some(Err(Denied::NoLease)) => Ok(()),
            Some(ended) => Ok(ended?),
        }
    }
    /// The same for every device that `own` does not know as the person's.
    pub fn keep_only(&self, own: impl Fn(&str) -> bool) {
        let given = self.desk(|d| {
            // The agent is no device. It ends with its phone.
            let agent = d.pilot.as_ref().map(|seat| seat.pilot.peer);
            let mut given = d.owner.leases();
            given.retain(|g| Some(g.peer) != agent && !self.is_here(g.peer));
            Ok(given)
        });
        for g in given.unwrap_or_default() {
            let device = g.peer.0.to_string();
            if !own(&device) {
                let _ = self.end(&device);
            }
        }
    }
    /// Everything ends now: all that was allowed, also what was saved, and all that
    /// runs. It asks nobody, and refusing begins before anything here can wait.
    pub fn stop(&self) {
        self.end_all(true);
    }
    /// `forget`: the person wants it. Otherwise only Bloop ends, and what they
    /// allowed until they say otherwise is there again when it begins.
    fn end_all(&self, forget: bool) {
        self.refuse();
        let mut desk = self.desk.lock().unwrap_or_else(|e| e.into_inner());
        // Whatever was being allowed at that moment.
        self.refuse();
        if forget {
            self.forget(None);
        }
        self.close(&mut desk);
        drop(desk);
        self.change();
    }
    /// The part of stopping that never waits for work on the desk: from here on
    /// everything is refused, and what runs is being ended.
    fn refuse(&self) {
        self.stops.fetch_add(1, SeqCst);
        let switch = self.kill.lock().unwrap_or_else(|e| e.into_inner());
        // It counts even if it could not be written down.
        let _ = switch.as_ref().map(KillSwitch::kill);
    }
    /// [`Reach::stop`], and wait until no program is left, for when Bloop itself
    /// is about to end. Whether they all ended in time.
    pub fn stop_and_wait(&self, most: Duration) -> bool {
        self.refuse();
        let busy = self.desk(|d| Ok((d.board.clone(), d.work.clone())));
        self.end_all(false);
        let until = Instant::now() + most;
        // Whoever uses this computer from afar may hold a key, and nobody would let go of
        // it any more.
        let used = || self.playing.load(SeqCst) > 0;
        while used() || (busy.as_ref()).is_ok_and(|(b, w)| b.running() + w.running() > 0) {
            if Instant::now() > until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }
    /// The person here says whether a device may approve with the key it
    /// offered. `id` is the key they saw.
    pub fn answer_offer(&self, device: &str, id: &str, yes: bool) -> Result<()> {
        let peer = peer_key(device)?;
        let done = self.desk(|d| {
            let at = (d.offers.iter())
                .position(|o| o.peer == peer && o.key.id == id && !o.taken)
                .ok_or(Denied::UnknownKey)?;
            if !yes {
                d.offers.remove(at);
                return Ok(());
            }
            // One key for each device: the new one stands for the old.
            d.accept(peer, id)?;
            if d.has(peer, Scope::Level4Operator) {
                let key = d.offers.iter().find(|o| o.peer == peer).map(|o| &o.key);
                self.remember(device, key)?;
            }
            Ok(())
        });
        self.change();
        Ok(done?)
    }
    /// Stops one program.
    pub fn stop_run(&self, run: &str) -> Result<()> {
        self.desk(|d| {
            d.board.find(run).ok_or(Denied::NoLease)?.stop();
            Ok(())
        })?;
        self.change();
        Ok(())
    }
    /// The same for a device: what it started itself, and what runs for the
    /// agent that works with its yes, while it may still give one.
    fn stop_run_of(&self, peer: PeerKey, run: &str) -> Result<Answer, Denied> {
        self.desk(|d| {
            let run = d.board.find(run).ok_or(Denied::NoLease)?;
            let runs = |g: &Given| g.scope == Scope::Level2SignedActionCards;
            let for_it = (d.pilot.as_ref())
                .is_some_and(|s| s.pilot.phone == peer && s.pilot.peer == run.peer);
            if run.peer != peer && !(for_it && d.gate.leases_of(peer).iter().any(runs)) {
                return Err(Denied::NoLease);
            }
            run.stop();
            Ok(())
        })?;
        self.change();
        Ok(Answer::Done)
    }
    /// Lets one agent at this computer work with the yes of this phone, in the
    /// phone's folder and for as long as the phone may approve commands. Only for
    /// code that acts on the click of the person here. An agent of before ends.
    pub fn allow_agent(self: &Arc<Self>, device: &str) -> Result<()> {
        let phone = peer_key(device)?;
        let done = self.desk(|d| {
            d.end_pilot();
            // Without a key that counts nobody could ever say yes.
            if !d.offers.iter().any(|o| o.peer == phone && o.taken) {
                return Err(Denied::UnknownKey);
            }
            let runs = |g: &Given| g.scope == Scope::Level2SignedActionCards;
            let given = d.gate.leases_of(phone).into_iter().find(runs);
            let given = given.ok_or(Denied::NoLease)?;
            // A key of its own, which nothing connects with.
            let peer = PeerKey::new(rand::random());
            let left = given.expires_at.saturating_sub(now_ms() / 1000);
            let lease = d.owner.grant(&Grant {
                peer,
                scope: Scope::Level2SignedActionCards,
                folders: given
                    .folders
                    .iter()
                    .map(|f| Folder::Any(f.into()))
                    .collect(),
                programs: vec![],
                touches: true,
                lasts: Duration::from_secs(left),
            })?;
            let seat = (d.gate.open(peer, lease)).and_then(|session| {
                let folder = given.folders.first().cloned().unwrap_or_default();
                let pilot = pilot::Pilot::new(self, session, lease, phone, folder, &d.board);
                pilot::Seat::take(pilot, &self.store).map_err(|_| Denied::CouldNotStart)
            });
            match seat {
                Ok(seat) => {
                    *self.pilot.lock().unwrap() = Arc::downgrade(&seat.pilot);
                    d.pilot = Some(seat);
                    Ok(())
                }
                Err(why) => {
                    let _ = d.owner.revoke(lease);
                    Err(why)
                }
            }
        });
        self.change();
        Ok(done?)
    }
    /// Takes back what the agent was allowed. What it runs ends.
    pub fn end_agent(&self) {
        let _ = self.desk(|d| {
            d.end_pilot();
            d.tidy();
            Ok(())
        });
        // Its line may take a moment to let go of it.
        *self.pilot.lock().unwrap() = Weak::new();
        self.change();
    }
    /// The person here takes over, or lets the agent go on.
    pub fn pause_agent(&self, on: bool) {
        if let Some(pilot) = self.pilot() {
            pilot.pause(on);
        }
    }
    fn pilot(&self) -> Option<Arc<pilot::Pilot>> {
        self.pilot.lock().unwrap().upgrade()
    }
    pub fn overview(&self) -> Overview {
        let view = self.desk(|d| {
            let mut devices: Vec<Allowed> = vec![];
            let mut agent = None;
            for g in d.given(None) {
                if self.is_here(g.peer) {
                    continue;
                }
                if let Some(seat) = d.pilot.as_ref().filter(|s| s.pilot.peer == g.peer) {
                    agent = Some(seat.pilot.helper(g.expires_at));
                    continue;
                }
                let key = g.peer.0.to_string();
                if let Some(a) = devices.iter_mut().find(|a| a.key == key) {
                    a.leases.push(lease(&g));
                    continue;
                }
                let of = |taken| (d.offers.iter()).find(|o| o.peer == g.peer && o.taken == taken);
                devices.push(Allowed {
                    key,
                    leases: vec![lease(&g)],
                    open: (d.all.values()).any(|s| s.peer() == g.peer && s.is_open().is_ok()),
                    offer: of(false).map(|o| o.key.clone()),
                    approves: of(true).map(|o| o.key.origin.clone()),
                    runs: d.board.runs_of(g.peer),
                    sees: (d.sees.as_ref())
                        .and_then(|(p, app)| (*p == g.peer).then(|| app.clone())),
                    screen: d.whole.contains_key(&g.peer),
                    uses: d.uses == Some(g.peer),
                });
            }
            let works = d.works();
            Ok(Overview {
                devices,
                works,
                screen: self.stage().is_some(),
                agent,
            })
        });
        view.unwrap_or_default()
    }

    // From here on, for the other device. Each of these may wait for the disk.

    fn hello(&self, peer: PeerKey) -> Answer {
        let view = self.desk(|d| {
            let approves = match d.offers.iter().filter(|o| o.peer == peer) {
                mut all if all.clone().any(|o| o.taken) => all.next().map(|_| "yes"),
                mut all => all.next().map(|_| "waiting"),
            };
            Ok(Answer::Allowed {
                leases: d.given(Some(peer)).iter().map(lease).collect(),
                approves: approves.unwrap_or("no").into(),
                runs: d.board.runs_of(peer),
                notices: d.board.notices_of(peer),
                agent: (d.pilot.as_ref())
                    .filter(|seat| seat.pilot.phone == peer)
                    .map(|seat| seat.pilot.view()),
                screen: (self.stage().is_some() && d.has(peer, Scope::Level4Operator))
                    .then(|| d.whole.contains_key(&peer)),
            })
        });
        view.unwrap_or_else(|_| Answer::Allowed {
            leases: vec![],
            approves: "no".into(),
            runs: vec![],
            notices: vec![],
            agent: None,
            screen: None,
        })
    }
    fn answer(self: &Arc<Self>, peer: PeerKey, ask: Ask) -> Answer {
        let answer = match ask {
            Ask::Hello
            | Ask::Look { .. }
            | Ask::Follow { .. }
            | Ask::Glass { .. }
            | Ask::Events { .. } => {
                return Answer::no("broken");
            }
            Ask::Windows { lease } => self.windows_for(peer, &lease),
            Ask::Watch { lease, path } => self.watch(peer, &lease, &path),
            Ask::Offer { key } => self.offer(peer, key),
            Ask::Propose {
                lease,
                words,
                folder,
            } => self.propose(peer, &lease, words, folder),
            Ask::Decline { lease, nonce } => self.run_session(peer, &lease).and_then(|s| {
                s.decline(Nonce::parse(&nonce).ok_or(Denied::UnknownCard)?)?;
                Ok(Answer::Done)
            }),
            Ask::Run {
                lease,
                card,
                approval,
                rules,
            } => self.run(peer, &lease, card, approval, rules),
            Ask::AgentApprove {
                lease,
                nonce,
                approval,
            } => (self.pilot_of(peer, &lease)).and_then(|p| p.approve(&nonce, approval)),
            Ask::AgentDecline { lease, nonce } => {
                (self.pilot_of(peer, &lease)).map(|p| p.decline(&nonce))
            }
            Ask::AgentPause { lease, on } => self.pilot_of(peer, &lease).map(|p| {
                p.pause(on);
                Answer::Done
            }),
            Ask::AgentShow {
                lease,
                window,
                text,
            } => self.show_agent(peer, &lease, window, &text),
            Ask::Stop { run } => self.stop_run_of(peer, &run),
            ask => self.operate(peer, ask),
        };
        answer.unwrap_or_else(why)
    }
    fn run_session(&self, peer: PeerKey, lease: &str) -> Result<Watcher, Denied> {
        self.desk(|d| d.session(peer, lease))
    }
    /// The agent that waits for this phone, which must still be allowed to say
    /// yes to commands.
    fn pilot_of(&self, peer: PeerKey, lease: &str) -> Result<Arc<pilot::Pilot>, Denied> {
        self.run_session(peer, lease)?.check()?;
        let pilot = self.pilot().filter(|p| p.phone == peer);
        pilot.ok_or(Denied::NoLease)
    }
    fn show_agent(
        &self,
        peer: PeerKey,
        lease: &str,
        window: u32,
        text: &str,
    ) -> Result<Answer, Denied> {
        // Only who may see the window can hand on what is in it.
        let session = self.desk(|d| d.session::<Level3TimeBoxedGlass>(peer, lease))?;
        session.observe("one picture of a window, for the agent")?;
        let pilot = self.pilot().filter(|p| p.phone == peer);
        pilot.ok_or(Denied::NoLease)?.shown(window, text)
    }
    fn watch(&self, peer: PeerKey, lease: &str, path: &str) -> Result<Answer, Denied> {
        let session = self.run_session(peer, lease)?;
        let file = session.watch_file(path)?;
        let last = session.modified(&file)?;
        let id = LeaseId::parse(lease).ok_or(Denied::NoLease)?;
        self.desk(|d| {
            if d.files
                .iter()
                .any(|f| f.lease == id && f.file.path() == file.path())
            {
                return Ok(Answer::Done);
            }
            if d.files.iter().filter(|f| f.peer == peer).count() >= FILES {
                return Ok(Answer::no("busy"));
            }
            d.files.push(Seen {
                peer,
                lease: id,
                session,
                file,
                last,
                told: None,
            });
            Ok(Answer::Done)
        })
    }
    fn offer(&self, peer: PeerKey, key: Key) -> Result<Answer, Denied> {
        let checked = check_key(&key)?;
        let said = self.desk(|d| {
            if !d.gate.leases_of(peer).iter().any(signs) {
                return Err(Denied::NoLease);
            }
            if d.offers.iter().any(|o| o.peer == peer && o.key == key) {
                return Ok(Answer::Done);
            }
            // The person here said yes to this device just now, and it had no key yet.
            let fresh = d.fresh.remove(&peer);
            if fresh.is_some_and(|at| at.elapsed() < work::FRESH)
                && !d.offers.iter().any(|o| o.peer == peer && o.taken)
            {
                let id = key.id.clone();
                self.remember(&peer.0.to_string(), Some(&key))?;
                d.offers.retain(|o| o.peer != peer);
                d.offers.push(Offer {
                    peer,
                    key,
                    checked,
                    taken: false,
                });
                d.accept(peer, &id)?;
                return Ok(Answer::Done);
            }
            // The last one asked for is the one the person here is asked about.
            d.offers.retain(|o| o.peer != peer || o.taken);
            d.offers.push(Offer {
                peer,
                key,
                checked,
                taken: false,
            });
            Ok(Answer::Done)
        })?;
        self.change();
        Ok(said)
    }
    fn propose(
        &self,
        peer: PeerKey,
        lease: &str,
        mut words: Vec<String>,
        folder: String,
    ) -> Result<Answer, Denied> {
        let session = self.run_session(peer, lease)?;
        if words.is_empty() {
            return Err(Denied::Text);
        }
        let Some(program) = find_program(&words.remove(0)) else {
            return Ok(Answer::no("program-not-found"));
        };
        let card = session.propose(&Command {
            program,
            args: words,
            cwd: folder,
        })?;
        let card = serde_json::to_value(card).map_err(|_| Denied::Broken)?;
        Ok(Answer::Card { card })
    }
    fn run(
        &self,
        peer: PeerKey,
        lease: &str,
        card: serde_json::Value,
        approval: serde_json::Value,
        rules: Rules,
    ) -> Result<Answer, Denied> {
        let session = self.run_session(peer, lease)?;
        // Before the card is used up.
        let Some(watch) = rules::Watch::new(&rules, Instant::now()) else {
            return Ok(Answer::no("bad-pattern"));
        };
        let card: policy::ActionCard =
            serde_json::from_value(card).map_err(|_| Denied::CardChanged)?;
        let approval: Approval =
            serde_json::from_value(approval).map_err(|_| Denied::BadSignature)?;
        let board = self.desk(|d| Ok(d.board.clone()))?;
        let words = std::iter::once(&card.program).chain(&card.args);
        let run = Run::new(peer, card.lease, words.cloned().collect(), &card.cwd);
        let to = board.add(run.clone(), watch);
        match session.start_signed(&card, &approval, to) {
            Ok(stop) => {
                run.started(stop);
                self.change();
                Ok(Answer::Started {
                    run: run.id.clone(),
                })
            }
            Err(why) => {
                board.remove(&run.id);
                Err(why)
            }
        }
    }
}
impl Reach {
    /// Only the window here had something, and it is closed and nothing runs for it.
    fn only_here(&self, d: &Desk) -> bool {
        let quiet = (self.here_at.lock().unwrap()).is_none_or(|at| at.elapsed() > HERE_LASTS);
        let busy = d.work.running() > 0 || d.work.mind.is_getting();
        quiet && !busy && d.owner.leases().iter().all(|g| self.is_here(g.peer))
    }
}
impl Drop for Reach {
    fn drop(&mut self) {
        self.end_all(false);
    }
}

/// The one task there is while something is allowed: it notices what ended, and
/// looks at the files somebody waits for.
async fn keep(reach: Weak<Reach>, desk: Weak<()>) {
    let mut before = None;
    loop {
        tokio::time::sleep(TICK).await;
        let Some(reach) = reach.upgrade().filter(|_| desk.strong_count() > 0) else {
            return;
        };
        let looked = spawn_blocking(move || {
            let mut desk = reach.desk.lock().ok()?;
            let at = desk.as_mut()?;
            at.watch(Instant::now());
            let more = at.tidy() && !reach.only_here(at);
            let open = |id: &LeaseId| at.all.get(id).is_some_and(|s| s.is_open().is_ok());
            let now = at.owner.leases().into_iter().map(|g| (g.id, open(&g.id)));
            let now: Vec<(LeaseId, bool)> = now.collect();
            let work = at.work.clone();
            // Its programs are given the time to end before it goes.
            if !more && at.board.running() + at.work.running() == 0 {
                reach.close(&mut desk);
                drop(desk);
                reach.change();
                return None;
            }
            drop(desk);
            work.line.save_sometimes();
            Some((now, reach))
        });
        let Ok(Some((now, reach))) = looked.await else {
            return;
        };
        if before.replace(now.clone()).is_some_and(|b| b != now) {
            reach.change();
        }
    }
}

fn lease(g: &Given) -> wire::Lease {
    wire::Lease {
        id: g.id.to_string(),
        may: match g.scope {
            Scope::Level2SignedActionCards => "run",
            Scope::Level3TimeBoxedGlass => "glass",
            Scope::Level4Operator => "all",
            _ => "look",
        }
        .into(),
        until: g.expires_at.saturating_mul(1000),
        folders: g.folders.clone(),
    }
}
/// A key a page offered. A passkey belongs to a name on the internet. A page
/// that a computer at home serves cannot have one, so only there a key made
/// with WebCrypto counts.
fn check_key(key: &Key) -> Result<ApproverKey, Denied> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let bytes = |text: &str| {
        let short = (text.len() <= 1400).then(|| URL_SAFE_NO_PAD.decode(text).ok());
        short.flatten().ok_or(Denied::BadGrant)
    };
    let kind = match key.kind.as_str() {
        "passkey" => KeyKind::Passkey,
        "web-crypto" => KeyKind::WebCrypto,
        "computer" => {
            let point = bytes(&key.point)?.try_into();
            return Ok(ApproverKey {
                id: bytes(&key.id)?,
                kind: KeyKind::Computer,
                key: policy::PublicKey::Ed25519(point.map_err(|_| Denied::BadGrant)?),
                origin: Origin::computer(),
            });
        }
        _ => return Err(Denied::BadGrant),
    };
    let origin = Origin::parse(&key.origin)?;
    if (kind == KeyKind::WebCrypto) != at_home(&key.origin) {
        return Err(Denied::WrongOrigin);
    }
    let point = bytes(&key.point)?
        .try_into()
        .map_err(|_| Denied::BadGrant)?;
    Ok(ApproverKey {
        id: bytes(&key.id)?,
        kind,
        key: policy::PublicKey::P256(point),
        origin,
    })
}
fn at_home(origin: &str) -> bool {
    let host = origin.strip_prefix("https://").unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    host.ends_with(".local")
        || (host.parse::<std::net::Ipv4Addr>())
            .is_ok_and(|ip| ip.is_private() || ip.is_link_local() || ip.is_loopback())
}
/// The program a word means: a full path, or a name in one of the system's
/// usual folders. Never one beside the files a command works on.
fn find_program(word: &str) -> Option<String> {
    if std::path::Path::new(word).is_absolute() {
        return Some(word.into());
    }
    if word.is_empty() || word.contains(['/', '\\', ':']) || word.starts_with('.') {
        return None;
    }
    let (folders, ends): (Vec<PathBuf>, &[&str]) = if cfg!(windows) {
        let system = std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into());
        let programs = std::env::var_os("ProgramFiles").unwrap_or("C:\\Program Files".into());
        let system = PathBuf::from(system).join("System32");
        let shell = system.join("WindowsPowerShell\\v1.0");
        let git = PathBuf::from(programs).join("Git\\cmd");
        (vec![system, shell, git], &["", ".exe"])
    } else {
        let usual = "/opt/homebrew/bin /usr/local/bin /usr/bin /bin /usr/sbin /sbin";
        (usual.split(' ').map(PathBuf::from).collect(), &[""])
    };
    let all = folders
        .iter()
        .flat_map(|f| (ends.iter()).map(move |end| f.join(format!("{word}{end}"))));
    all.filter(|p| p.is_file())
        .find_map(|p| p.into_os_string().into_string().ok())
}

impl Node {
    /// Answer the person's own devices from this. Waits for nothing.
    pub fn set_reach(&self, reach: Arc<Reach>) {
        self.reach.send_replace(Some(reach));
        self.reach_only_own();
    }
    /// Gives the person's devices back what was allowed until they say otherwise.
    /// Waits for the disk.
    pub fn restore_reach(&self) {
        let reach = self.reach.borrow().clone();
        if let Some(reach) = reach {
            reach.restore(|device| self.own_device(device));
        }
    }
    /// Takes back what a device was allowed that is not the person's any more.
    pub fn reach_only_own(&self) {
        let reach = self.reach.borrow().clone();
        if let Some(reach) = reach {
            reach.keep_only(|device| self.own_device(device));
        }
    }
    /// A saved device of this person with nothing in doubt about it.
    fn own_device(&self, peer: &str) -> bool {
        !self.blocked.lock().unwrap().iter().any(|b| b == peer)
            && self.people.lock().unwrap().own(peer)
    }
    async fn the_reach(&self) -> Result<Arc<Reach>> {
        let mut given = self.reach.subscribe();
        // Until the app has started, everybody still looks like a stranger.
        let reach = timeout(ANSWER, given.wait_for(Option::is_some))
            .await
            .context("Still starting")??
            .clone();
        reach.context("Still starting")
    }
    /// Answer what a device asks on [`protocol::REACH_ALPN`] until it is done.
    pub(super) async fn take_reach(self: &Arc<Self>, c: &Connection) -> Result<()> {
        let device = c.remote_id().to_string();
        let peer = peer_key(&device)?;
        let reach = self.the_reach().await?;
        let _place = (reach.connections.try_acquire()).context("Too many devices at once")?;
        let mut asks = JoinSet::new();
        loop {
            let next = timeout(IDLE, c.accept_bi());
            tokio::select! {
                Some(_) = asks.join_next() => {}
                next = next => match next {
                    Ok(Ok((s, r))) if asks.len() < AT_ONCE => {
                        let (n, reach, device) = (self.clone(), reach.clone(), device.clone());
                        let c = c.clone();
                        asks.spawn(async move { n.reach_ask(&c, &reach, &device, peer, s, r).await });
                    }
                    // Dropping the stream refuses it.
                    Ok(Ok(_)) => {}
                    Err(_) if !asks.is_empty() => {}
                    _ => return Ok(()),
                }
            }
        }
    }
    async fn reach_ask(
        self: &Arc<Self>,
        c: &Connection,
        reach: &Arc<Reach>,
        device: &str,
        peer: PeerKey,
        mut s: iroh::endpoint::SendStream,
        mut r: iroh::endpoint::RecvStream,
    ) -> Result<()> {
        let ask = timeout(ANSWER, wire::take::<Ask>(&mut r)).await??;
        // Asked again for every request: a device can be removed while connected.
        if !self.own_device(device) {
            wire::put(&mut s, &Answer::no("not-yours")).await?;
        } else {
            match ask {
                None => wire::put(&mut s, &Answer::no("not-understood")).await?,
                Some(Ask::Hello) => self.say_hello(reach, device, peer, &mut s).await?,
                Some(Ask::Look { lease }) => self.look(reach, device, peer, &lease, &mut s).await?,
                Some(Ask::Follow { run, from }) => {
                    self.follow(reach, device, peer, &run, from, &mut s).await?
                }
                Some(Ask::Events { lease, book, after }) => {
                    let own = || self.own_device(device);
                    reach.tell(peer, &lease, book, after, own, &mut s).await?
                }
                Some(Ask::Glass { lease, window }) => {
                    return self
                        .glass(c, reach, device, peer, &lease, window, s, r)
                        .await;
                }
                Some(ask) => {
                    let reach = reach.clone();
                    let answer = spawn_blocking(move || reach.answer(peer, ask)).await?;
                    wire::put(&mut s, &answer).await?;
                }
            }
        }
        s.finish()?;
        // What was written last still has to get there.
        let _ = timeout(ANSWER, s.stopped()).await;
        Ok(())
    }
    async fn say_hello(
        &self,
        reach: &Reach,
        device: &str,
        peer: PeerKey,
        s: &mut iroh::endpoint::SendStream,
    ) -> Result<()> {
        let mut changed = reach.changed();
        let mut last = None;
        loop {
            changed.borrow_and_update();
            let mut answer = match self.own_device(device) {
                true => reach.hello(peer),
                false => Answer::no("not-yours"),
            };
            // Nothing a phone could do anything with.
            if let Answer::Allowed { screen, .. } = &mut answer
                && !self.own_computer(device)
            {
                *screen = None;
            }
            if last.as_ref() != Some(&answer) {
                timeout(ANSWER, wire::put(s, &answer)).await??;
            }
            if matches!(answer, Answer::No { .. }) {
                return Ok(());
            }
            last = Some(answer);
            tokio::select! {
                _ = s.stopped() => return Ok(()),
                more = changed.changed() => more?,
            }
            // Much can change at once.
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    async fn look(
        &self,
        reach: &Arc<Reach>,
        device: &str,
        peer: PeerKey,
        lease: &str,
        s: &mut iroh::endpoint::SendStream,
    ) -> Result<()> {
        let Ok(_place) = reach.looks.try_acquire() else {
            return wire::put(s, &Answer::no("busy")).await;
        };
        let (desk, lease) = (reach.clone(), lease.to_owned());
        // Nothing is read before the policy has said yes and written it down.
        let allowed = spawn_blocking(move || {
            let session = desk.desk(|d| d.session::<Level0Observe>(peer, &lease))?;
            session.observe("load, memory, disk, names of programs and of windows")?;
            Ok::<_, Denied>(session)
        });
        let session = match allowed.await? {
            Ok(session) => session,
            Err(no) => return wire::put(s, &why(no)).await,
        };
        let (store, windows) = (reach.store.clone(), reach.windows);
        let sampler = spawn_blocking(move || pulse::Sampler::new(store, windows)).await?;
        let Some(mut sampler) = sampler else {
            return wire::put(s, &Answer::no("broken")).await;
        };
        loop {
            let (back, seen) = spawn_blocking(move || {
                let seen = sampler.look();
                (sampler, seen)
            })
            .await?;
            sampler = back;
            // Asked last, so that nothing leaves after the end.
            let answer = match session.check() {
                Err(no) => why(no),
                Ok(()) if !self.own_device(device) => Answer::no("not-yours"),
                Ok(()) => Answer::Pulse(seen),
            };
            timeout(ANSWER, wire::put(s, &answer)).await??;
            if matches!(answer, Answer::No { .. }) {
                return Ok(());
            }
            tokio::select! {
                _ = s.stopped() => return Ok(()),
                _ = tokio::time::sleep(LOOK_AGAIN) => {}
            }
        }
    }
    async fn follow(
        &self,
        reach: &Reach,
        device: &str,
        peer: PeerKey,
        run: &str,
        mut from: u64,
        s: &mut iroh::endpoint::SendStream,
    ) -> Result<()> {
        let run = reach.desk(|d| {
            let run = d.board.find(run).filter(|r| r.peer == peer);
            let run = run.ok_or(Denied::NoLease)?;
            let session = d.session::<Level2SignedActionCards>(peer, &run.lease.to_string())?;
            Ok((run, session))
        });
        let (run, session) = match run {
            Ok(found) => found,
            Err(no) => return wire::put(s, &why(no)).await,
        };
        let mut news = run.news.subscribe();
        loop {
            news.borrow_and_update();
            let answer = match session.check() {
                Err(no) => why(no),
                Ok(()) if !self.own_device(device) => Answer::no("not-yours"),
                Ok(()) => run.output(from),
            };
            if let Answer::Output { next, .. } = &answer {
                from = *next;
            }
            timeout(ANSWER, wire::put(s, &answer)).await??;
            match &answer {
                Answer::No { .. } => return Ok(()),
                Answer::Output { more: true, .. } => continue,
                Answer::Output { run, .. } if run.state != board::RUNNING => return Ok(()),
                _ => {}
            }
            tokio::select! {
                _ = s.stopped() => return Ok(()),
                more = news.changed() => more?,
                // The lease may have ended without a word from the program.
                _ = tokio::time::sleep(TICK * 5) => continue,
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}
