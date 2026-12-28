//! The only place where sessions are made, and where every request passes.
use crate::approval::{self, Approver};
use crate::audit::{Event, Head, Log};
use crate::card::{Action, ActionCard, Card, Signable};
use crate::id::base64url;
use crate::lease::Terms;
use crate::path::{Program, text_of};
use crate::run::{Bounds, Finish, Job, Keys, Listener, Runner, System};
use crate::{Approval, ApproverKey, Denied, Grant, KeyKind, LeaseId, Nonce, PeerKey};
use crate::{RunOutput, Scope, TouchCard, TouchPermit, Touching, text};
use std::{
    collections::HashMap,
    fmt,
    marker::PhantomData,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// How long a person has to approve a card.
pub(crate) const CARD_LASTS: u64 = 5 * 60;
pub(crate) const MOST_CARDS: usize = 16;
pub(crate) const MOST_REQUESTS: u32 = 2000;
/// However much somebody touches, a Level 3 lease ends after this.
pub(crate) const GLASS_LASTS: Duration = Duration::from_secs(4 * 60 * 60);
const MOST_RUNNING: u32 = 4;
const MOST_LEASES: usize = 64;
const MOST_APPROVERS: usize = 64;
/// Refusals written down for one lease, and for all that belong to none, before
/// silence. Otherwise a device could fill the disk with them.
pub(crate) const MOST_REFUSALS: u32 = MOST_REQUESTS + 100;

/// Two clocks: the one on the wall, which goes on while the computer sleeps, and
/// one that nobody can set back. A lease ends by whichever is first.
pub(crate) trait Clock: Send + Sync {
    fn wall(&self) -> u64;
    fn steady(&self) -> Duration;
}
struct Real(Instant);
impl Clock for Real {
    fn wall(&self) -> u64 {
        // Before 1970 the clock is broken, and then everything has ended.
        (SystemTime::now().duration_since(UNIX_EPOCH)).map_or(u64::MAX, |t| t.as_secs())
    }
    fn steady(&self) -> Duration {
        self.0.elapsed()
    }
}

struct Waiting {
    card: Card,
    steady_end: Duration,
}

pub(crate) struct Lease {
    pub(crate) terms: Arc<Terms>,
    expires_at: u64,
    steady_end: Duration,
    /// For Level 3: how long it lasts without a touch, and the ends that no
    /// touch moves.
    idle: Option<Idle>,
    ended: Option<Denied>,
    pub(crate) asked: u32,
    refused: u32,
    running: u32,
    input_began: bool,
    waiting: HashMap<Nonce, Waiting>,
    used: Vec<Nonce>,
    /// For Level 4: the person said that it is them, and since then.
    pub(crate) open: Option<crate::operate::Open>,
}

struct Idle {
    lasts: Duration,
    wall_end: u64,
    steady_end: Duration,
}

#[derive(Default)]
pub(crate) struct State {
    leases: HashMap<LeaseId, Lease>,
    approvers: Vec<Approver>,
    /// Refusals that belong to no lease.
    strangers: u32,
}

pub(crate) struct Shared {
    pub(crate) host: PeerKey,
    pub(crate) private: PathBuf,
    killed: AtomicBool,
    pub(crate) clock: Box<dyn Clock>,
    pub(crate) runner: Box<dyn Runner>,
    /// Taken before `log` when both are needed.
    state: Mutex<State>,
    log: Mutex<Log>,
}

impl Shared {
    pub(crate) fn state(&self) -> Result<MutexGuard<'_, State>, Denied> {
        // After a panic nobody knows what is still true.
        self.state.lock().map_err(|_| Denied::Broken)
    }
    pub(crate) fn write(&self, event: Event, surely: bool) -> Result<(), Denied> {
        let mut log = self.log.lock().map_err(|_| Denied::Audit)?;
        log.add(self.clock.wall(), event, surely)
    }
    fn alive(&self) -> Result<(), Denied> {
        match self.killed.load(Ordering::SeqCst) {
            true => Err(Denied::Killed),
            false => Ok(()),
        }
    }
    pub(crate) fn lease<'a>(
        &self,
        state: &'a mut State,
        id: &LeaseId,
    ) -> Result<&'a mut Lease, Denied> {
        self.alive()?;
        let lease = state.leases.get_mut(id).ok_or(Denied::NoLease)?;
        if let Some(why) = lease.ended {
            return Err(why);
        }
        if self.clock.wall() >= lease.expires_at || self.clock.steady() >= lease.steady_end {
            lease.ended = Some(Denied::Expired);
            return Err(Denied::Expired);
        }
        Ok(lease)
    }
    /// The leases that hold now and that `which` wants.
    fn given(&self, which: impl Fn(&Terms) -> bool) -> Vec<Given> {
        let Ok(mut state) = self.state() else {
            return vec![];
        };
        let ids: Vec<LeaseId> = state.leases.keys().copied().collect();
        let mut given: Vec<Given> = (ids.into_iter())
            .filter_map(|id| {
                let lease = self.lease(&mut state, &id).ok()?;
                which(&lease.terms).then(|| Given {
                    id,
                    peer: lease.terms.peer,
                    scope: lease.terms.scope,
                    expires_at: lease.expires_at,
                    folders: lease.terms.folders.0.iter().map(|f| text_of(f)).collect(),
                })
            })
            .collect();
        given.sort_by_key(|g| (g.expires_at, g.id.0));
        given
    }
    /// Writes down a refusal, also after the lease has ended.
    fn refuse(
        &self,
        state: &mut State,
        lease: LeaseId,
        peer: PeerKey,
        why: Denied,
        about: (Option<&Action>, Option<Nonce>),
    ) -> Result<(), Denied> {
        let count = match state.leases.get_mut(&lease) {
            // Others may not use up what is written about this lease.
            Some(l) if l.terms.peer == peer => &mut l.refused,
            _ => &mut state.strangers,
        };
        *count = count.saturating_add(1);
        let event = match (*count).cmp(&MOST_REFUSALS) {
            std::cmp::Ordering::Less => Event::Refused {
                lease,
                peer,
                why,
                action: about.0.map(Action::clipped),
                nonce: about.1,
            },
            std::cmp::Ordering::Equal => Event::RefusalsNotRecorded { lease, peer },
            std::cmp::Ordering::Greater => return Ok(()),
        };
        self.write(event, false)
    }
    fn check(&self, id: &LeaseId) -> Result<(), Denied> {
        self.alive()?;
        self.lease(&mut *self.state()?, id).map(|_| ())
    }
}

/// The start of everything.
pub struct Policy;

impl Policy {
    /// `host` is this computer's own key. The log is made if it is not there; a
    /// log that was changed by somebody is an error, and then nothing can start.
    /// The folder it is in can never be granted.
    pub fn start(host: PeerKey, log: &Path) -> Result<(Owner, Gate, KillSwitch), Denied> {
        Self::start_with(
            host,
            log,
            Box::new(Real(Instant::now())),
            Box::new(System),
            true,
        )
    }
    pub(crate) fn start_with(
        host: PeerKey,
        log: &Path,
        clock: Box<dyn Clock>,
        runner: Box<dyn Runner>,
        waits_for_disk: bool,
    ) -> Result<(Owner, Gate, KillSwitch), Denied> {
        let private = crate::path::real(log.parent().ok_or(Denied::Audit)?)?;
        let shared = Arc::new(Shared {
            host,
            private,
            killed: AtomicBool::new(false),
            log: Mutex::new(Log::open(log, clock.wall(), waits_for_disk)?),
            clock,
            runner,
            state: Mutex::default(),
        });
        shared.write(Event::Started { host }, true)?;
        Ok((
            Owner(shared.clone()),
            Gate(shared.clone()),
            KillSwitch(shared),
        ))
    }
}

/// A lease that holds, as a person or its device may see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    pub id: LeaseId,
    pub peer: PeerKey,
    pub scope: Scope,
    /// Seconds since 1970.
    pub expires_at: u64,
    pub folders: Vec<String>,
}

/// The person at this computer. Only code that acts on their own click may
/// have this; nothing that reads from another device.
pub struct Owner(pub(crate) Arc<Shared>);

impl Owner {
    /// Allows one device something, from now on.
    pub fn grant(&self, grant: &Grant) -> Result<LeaseId, Denied> {
        self.0.alive()?;
        let terms = Terms::check(grant, &self.0.private)?;
        let id = LeaseId::random()?;
        let mut state = self.0.state()?;
        if state.approvers.iter().any(|a| a.is_device(&grant.peer)) {
            return Err(Denied::BadGrant);
        }
        let ids: Vec<LeaseId> = state.leases.keys().copied().collect();
        for old in ids {
            if self.0.lease(&mut state, &old).is_err()
                && state.leases.get(&old).is_some_and(|l| l.running == 0)
            {
                state.leases.remove(&old);
            }
        }
        if state.leases.len() >= MOST_LEASES {
            return Err(Denied::BadGrant);
        }
        let expires_at = (self.0.clock.wall())
            .checked_add(grant.lasts.as_secs())
            .ok_or(Denied::BadGrant)?;
        self.0.write(
            Event::Granted {
                lease: id,
                peer: grant.peer,
                scope: grant.scope,
                expires_at,
                folders: terms.folders.0.iter().map(|f| text_of(f)).collect(),
                programs: (terms.rules.iter())
                    .map(|r| text_of(&r.program.path))
                    .collect(),
                touches: terms.touches,
            },
            true,
        )?;
        state.strangers = 0;
        state.leases.insert(
            id,
            Lease {
                terms: Arc::new(terms),
                expires_at,
                steady_end: self.0.clock.steady() + grant.lasts,
                idle: (grant.scope == Scope::Level3TimeBoxedGlass).then(|| Idle {
                    lasts: grant.lasts,
                    wall_end: self.0.clock.wall().saturating_add(GLASS_LASTS.as_secs()),
                    steady_end: self.0.clock.steady() + GLASS_LASTS,
                }),
                ended: None,
                asked: 0,
                refused: 0,
                running: 0,
                input_began: false,
                waiting: HashMap::new(),
                used: Vec::new(),
                open: None,
            },
        );
        Ok(id)
    }
    /// Takes a lease back. What runs under it ends at once. It counts even if
    /// the log then cannot be written, which is the only error.
    pub fn revoke(&self, lease: LeaseId) -> Result<(), Denied> {
        let mut state = self.0.state()?;
        match state.leases.get_mut(&lease) {
            Some(l) if l.ended.is_none() => l.ended = Some(Denied::Revoked),
            _ => return Ok(()),
        }
        let why = Denied::Revoked;
        self.0.write(Event::Revoked { lease, why }, true)
    }
    /// Takes back everything a device has, for when it is removed.
    pub fn revoke_device(&self, peer: PeerKey) -> Result<(), Denied> {
        let theirs: Vec<LeaseId> = (self.0.state()?.leases.iter())
            .filter(|(_, l)| l.terms.peer == peer)
            .map(|(id, _)| *id)
            .collect();
        // Every one of them, even if the log fails at the first.
        let mut all = Ok(());
        for id in theirs {
            all = all.and(self.revoke(id));
        }
        all
    }
    /// From now on this key's signature counts as the person's approval.
    pub fn add_approver(&self, key: ApproverKey) -> Result<(), Denied> {
        self.0.alive()?;
        let approver = Approver::new(key)?;
        let mut state = self.0.state()?;
        let key = &approver.key;
        let known = (state.approvers.iter())
            .any(|a| a.key.key == key.key || (a.key.kind, &a.key.id) == (key.kind, &key.id));
        let device = approver.is_device(&self.0.host)
            || (state.leases.values()).any(|l| approver.is_device(&l.terms.peer));
        if known || device || state.approvers.len() >= MOST_APPROVERS {
            return Err(Denied::BadGrant);
        }
        self.0.write(
            Event::ApproverAdded {
                id: base64url::encode(&key.id),
                kind: key.kind,
                origin: key.origin.as_str().into(),
            },
            true,
        )?;
        state.approvers.push(approver);
        Ok(())
    }
    pub fn remove_approver(&self, kind: KeyKind, id: &[u8]) -> Result<(), Denied> {
        let mut state = self.0.state()?;
        let before = state.approvers.len();
        (state.approvers).retain(|a| (a.key.kind, a.key.id.as_slice()) != (kind, id));
        if state.approvers.len() == before {
            return Ok(());
        }
        let id = base64url::encode(id);
        self.0.write(Event::ApproverRemoved { id }, true)
    }
    /// Everything that is allowed now, the first to end first.
    pub fn leases(&self) -> Vec<Given> {
        self.0.given(|_| true)
    }
    /// Where the log ends now, to compare with later.
    pub fn log_head(&self) -> Result<Head, Denied> {
        Ok(self.0.log.lock().map_err(|_| Denied::Audit)?.head())
    }
}

/// Ends everything at once, and for good: only [`Policy::start`] and new leases
/// begin again.
#[derive(Clone)]
pub struct KillSwitch(Arc<Shared>);

impl KillSwitch {
    /// It waits for nothing: from here on every request is refused, and what
    /// runs is ended within moments. The error says only that this could not be
    /// written down.
    pub fn kill(&self) -> Result<(), Denied> {
        match self.0.killed.swap(true, Ordering::SeqCst) {
            true => Ok(()),
            false => self.0.write(Event::Killed, true),
        }
    }
    pub fn was_used(&self) -> bool {
        self.0.killed.load(Ordering::SeqCst)
    }
}

mod sealed {
    pub trait Sealed {}
}
/// A level, as a type. There are five, and no other crate can add one.
pub trait Level: sealed::Sealed {
    const SCOPE: Scope;
}
macro_rules! levels { ($($(#[$doc:meta])* $name:ident),*) => {$(
    $(#[$doc])*
    #[derive(Debug)]
    pub enum $name {}
    impl sealed::Sealed for $name {}
    impl Level for $name { const SCOPE: Scope = Scope::$name; }
)*}}
levels! {
    /// Looking, and nothing else.
    Level0Observe,
    /// Listed programs in the sandbox.
    Level1SandboxedOperator,
    /// Exact actions, each signed by a person.
    Level2SignedActionCards,
    /// Mouse and keyboard, for a short time.
    Level3TimeBoxedGlass,
    /// The person's own lines, and what a model does for them.
    Level4Operator
}

/// What code that talks to other devices gets.
#[derive(Clone)]
pub struct Gate(Arc<Shared>);

impl Gate {
    /// What this device is allowed now. `peer` must be the key the connection
    /// proved. It opens nothing.
    pub fn leases_of(&self, peer: PeerKey) -> Vec<Given> {
        self.0.given(|terms| terms.peer == peer)
    }
    /// Opens a lease for the device it was given to, at the level it was given.
    /// `peer` must be the key the connection proved.
    pub fn open<L: Level>(&self, peer: PeerKey, lease: LeaseId) -> Result<Session<L>, Denied> {
        let shared = &self.0;
        let mut state = shared.state()?;
        let terms = match shared.lease(&mut state, &lease) {
            Err(why) => Err(why),
            Ok(l) if l.terms.peer != peer => Err(Denied::WrongDevice),
            Ok(l) if l.terms.scope != L::SCOPE => Err(Denied::WrongLevel),
            Ok(l) => Ok(l.terms.clone()),
        };
        let opened = terms.and_then(|terms| {
            let scope = L::SCOPE;
            shared.write(Event::Opened { lease, peer, scope }, false)?;
            Ok(terms)
        });
        match opened {
            Ok(terms) => Ok(Session {
                shared: shared.clone(),
                lease,
                terms,
                level: PhantomData,
            }),
            Err(why) => {
                shared.refuse(&mut state, lease, peer, why, (None, None))?;
                Err(why)
            }
        }
    }
}

/// What one device may do now, at level `L`. The lease is looked at again for
/// every request, so an old session is worth nothing once the lease has ended.
pub struct Session<L: Level> {
    pub(crate) shared: Arc<Shared>,
    pub(crate) lease: LeaseId,
    pub(crate) terms: Arc<Terms>,
    level: PhantomData<L>,
}

impl<L: Level> fmt::Debug for Session<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Session({:?}, {})", L::SCOPE, self.lease)
    }
}

/// What came of asking a Level 1 session to run something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ran(RunOutput),
    /// It is on the list, but it can start other code, or this system has no
    /// sandbox. Nothing ran. It runs once if a person signs this card.
    NeedsApproval(ActionCard),
}

/// Permission for one event of the mouse or keyboard. Whatever makes such
/// events must take one of these by value.
#[derive(Debug)]
#[must_use]
pub struct InputPermit<'a>(PhantomData<&'a ()>);

impl<L: Level> Session<L> {
    pub fn peer(&self) -> PeerKey {
        self.terms.peer
    }
    pub fn scope(&self) -> Scope {
        L::SCOPE
    }
    /// Whether it still holds.
    pub fn check(&self) -> Result<(), Denied> {
        self.shared.check(&self.lease)
    }
    /// Asks to look at one kind of thing, and writes that down. It reads
    /// nothing: only after `Ok` may the caller. `subject` is a name in the
    /// program, never text from the other device.
    pub fn observe(&self, subject: &'static str) -> Result<(), Denied> {
        self.answer(None, None, self.asked()).and_then(|()| {
            let subject = subject.into();
            let lease = self.lease;
            (self.shared).write(Event::Observed { lease, subject }, false)
        })
    }

    /// Asks to be told when a file in the lease's folders changes, and writes
    /// that down. The file need not stay there: many programs replace a file
    /// instead of writing to it.
    pub fn watch_file(&self, path: &str) -> Result<WatchedFile, Denied> {
        self.answer(None, None, self.asked()).and_then(|()| {
            let found = self.terms.folders.find(path, None);
            let path = self.answer(None, None, found)?;
            let (lease, text) = (self.lease, text_of(&path));
            (self.shared).write(Event::Watching { lease, path: text }, false)?;
            Ok(WatchedFile { path })
        })
    }
    /// When it was last changed and how long it is, or `None` while it is not
    /// there, or is somewhere else through a link.
    pub fn modified(&self, file: &WatchedFile) -> Result<Option<(SystemTime, u64)>, Denied> {
        self.check()?;
        let found = self.terms.folders.find(&text_of(&file.path), None);
        let there = found.ok().filter(|p| *p == file.path);
        let meta = there.and_then(|p| std::fs::metadata(p).ok());
        Ok(meta.and_then(|m| Some((m.modified().ok()?, m.len()))))
    }

    /// Counts a request. A device that asks without end loses its lease.
    pub(crate) fn asked(&self) -> Result<(), Denied> {
        let mut state = self.shared.state()?;
        let lease = self.shared.lease(&mut state, &self.lease)?;
        lease.asked += 1;
        if lease.asked <= MOST_REQUESTS {
            return Ok(());
        }
        let why = Denied::TooManyRequests;
        lease.ended = Some(why);
        let lease = self.lease;
        self.shared.write(Event::Revoked { lease, why }, true)?;
        Err(why)
    }
    /// Writes down a refusal and passes it on.
    pub(crate) fn answer<T>(
        &self,
        action: Option<&Action>,
        nonce: Option<Nonce>,
        result: Result<T, Denied>,
    ) -> Result<T, Denied> {
        let Err(why) = result else { return result };
        let (lease, peer) = (self.lease, self.terms.peer);
        let mut state = self.shared.state()?;
        (self.shared).refuse(&mut state, lease, peer, why, (action, nonce))?;
        Err(why)
    }

    pub(crate) fn make_card(&self, job: Job) -> Result<ActionCard, Denied> {
        self.wait_for(|nonce, made_at, expires_at| {
            let card = ActionCard {
                host: self.shared.host,
                peer: self.terms.peer,
                lease: self.lease,
                nonce,
                made_at,
                expires_at,
                program: text_of(&job.program.path),
                program_hash: job.program.hash,
                args: job.args,
                cwd: text_of(&job.cwd),
            };
            let event = Event::CardMade {
                lease: self.lease,
                nonce,
                expires_at,
                action: card.action(),
            };
            (card, event)
        })
    }
    /// Makes a card with a nonce, a beginning and an end, writes it down and
    /// waits for it from now on.
    pub(crate) fn wait_for<C>(
        &self,
        make: impl FnOnce(Nonce, u64, u64) -> (C, Event),
    ) -> Result<C, Denied>
    where
        for<'a> &'a C: Into<Card>,
    {
        let shared = &self.shared;
        let nonce = Nonce::random()?;
        let (now, steady) = (shared.clock.wall(), shared.clock.steady());
        let mut state = shared.state()?;
        let lease = shared.lease(&mut state, &self.lease)?;
        (lease.waiting).retain(|_, w| now < w.card.expires_at() && steady < w.steady_end);
        if lease.waiting.len() >= MOST_CARDS {
            return Err(Denied::TooManyCards);
        }
        let end = now.saturating_add(CARD_LASTS).min(lease.expires_at);
        let (card, event) = make(nonce, now, end);
        shared.write(event, false)?;
        let waiting = Waiting {
            card: (&card).into(),
            steady_end: steady + Duration::from_secs(CARD_LASTS),
        };
        lease.waiting.insert(nonce, waiting);
        Ok(card)
    }

    /// Uses up a card, if it is ours, unchanged, in time and signed by one of
    /// the person's keys. From then on it can never be used again, whatever
    /// happens next.
    pub(crate) fn redeem<C: Signable>(&self, card: &C, approval: &Approval) -> Result<(), Denied>
    where
        for<'a> &'a C: Into<Card>,
    {
        let claimed: Card = card.into();
        let nonce = claimed.nonce();
        let shared = &self.shared;
        let mut state = shared.state()?;
        let State {
            leases, approvers, ..
        } = &mut *state;
        shared.alive()?;
        let lease = leases.get_mut(&self.lease).ok_or(Denied::NoLease)?;
        if lease.used.contains(&nonce) {
            return Err(Denied::CardUsed);
        }
        let waiting = (lease.waiting.get(&nonce)).ok_or(Denied::UnknownCard)?;
        if waiting.card != claimed {
            return Err(Denied::CardChanged);
        }
        let late = shared.clock.wall() >= claimed.expires_at();
        if late || shared.clock.steady() >= waiting.steady_end {
            return Err(Denied::CardExpired);
        }
        let key = approval::verify(approvers, card, approval)?;
        let event = Event::Approved {
            lease: self.lease,
            nonce,
            approver: base64url::encode(&key.id),
            kind: key.kind,
        };
        lease.waiting.remove(&nonce);
        lease.used.push(nonce);
        shared.write(event, true)
    }

    /// Uses up a card without doing what it says.
    pub(crate) fn refuse_card(&self, nonce: Nonce) -> Result<(), Denied> {
        self.asked()?;
        let mut state = self.shared.state()?;
        let lease = self.shared.lease(&mut state, &self.lease)?;
        lease.waiting.remove(&nonce).ok_or(Denied::UnknownCard)?;
        lease.used.push(nonce);
        let lease = self.lease;
        self.shared.write(Event::Declined { lease, nonce }, true)
    }

    /// Uses up a card, and gives the job a person signed.
    fn signed(&self, card: &ActionCard, approval: &Approval) -> Result<Job, Denied> {
        self.asked()?;
        self.redeem(card, approval)?;
        // The disk may have changed since the card was made.
        let program = Program {
            starts_code: false,
            ..Program::read(Path::new(&card.program)).map_err(|_| Denied::ProgramChanged)?
        };
        if program.hash != card.program_hash || program.path != Path::new(&card.program) {
            return Err(Denied::ProgramChanged);
        }
        let cwd = self.terms.folders.find_folder(&card.cwd)?;
        if cwd != Path::new(&card.cwd) {
            return Err(Denied::OutsideFolders);
        }
        Ok(Job {
            program,
            args: card.args.clone(),
            cwd,
            bounds: Bounds::None,
            typed: false,
        })
    }

    /// Writes down that a job starts, and counts it until this is dropped.
    fn begin(&self, job: &Job, nonce: Option<Nonce>) -> Result<Running, Denied> {
        let shared = &self.shared;
        {
            let mut state = shared.state()?;
            let lease = shared.lease(&mut state, &self.lease)?;
            let most = match lease.terms.scope {
                Scope::Level4Operator => 2 * MOST_RUNNING,
                _ => MOST_RUNNING,
            };
            if lease.running >= most {
                return Err(Denied::TooManyRunning);
            }
            let event = Event::Running {
                lease: self.lease,
                action: Action {
                    program: text_of(&job.program.path),
                    args: job.args.clone(),
                    cwd: text_of(&job.cwd),
                },
                sandboxed: job.bounds != Bounds::None,
                nonce,
            };
            shared.write(event, true)?;
            lease.running += 1;
        }
        Ok(Running(shared.clone(), self.lease))
    }
    fn finish(&self, ran: Result<Finish, Denied>) -> Result<(), Denied> {
        let event = Event::Finished {
            lease: self.lease,
            how: ran.ok().map(|r| r.how),
            code: ran.ok().and_then(|r| r.code),
        };
        self.shared.write(event, false)
    }
    fn carry_out(&self, job: &Job, nonce: Option<Nonce>) -> Result<RunOutput, Denied> {
        let shared = &self.shared;
        let _running = self.begin(job, nonce)?;
        let stop = || shared.check(&self.lease).is_err();
        let ran = match self.check() {
            Err(why) => Err(why),
            Ok(()) => (shared.runner.run(job, &stop)).map_err(|_| Denied::CouldNotStart),
        };
        let finish = |r: &RunOutput| Finish {
            how: r.how,
            code: r.code,
        };
        self.finish(ran.as_ref().map(finish).map_err(|why| *why))?;
        ran
    }
}

impl<L: Level + Send + Sync + 'static> Session<L> {
    /// Starts a job on a thread of its own.
    pub(crate) fn go(
        self: &Arc<Self>,
        job: Job,
        nonce: Option<Nonce>,
        keys: Keys,
        to: Arc<dyn Listener>,
    ) -> Result<Stop, Denied> {
        let running = self.begin(&job, nonce)?;
        let (session, stop) = (self.clone(), Stop::default());
        let asked = stop.clone();
        let work = move || {
            let end = || asked.0.load(Ordering::SeqCst) || session.check().is_err();
            let ran = match session.check() {
                Err(why) => Err(why),
                Ok(()) => (session.shared.runner)
                    .run_live(&job, &end, &keys, &to)
                    .map_err(|_| Denied::CouldNotStart),
            };
            drop(running);
            // It ran, whether or not that can still be written down.
            let _ = session.finish(ran);
            // Whoever hears of the end finds nothing of it left here.
            drop(session);
            to.ended(ran);
        };
        (std::thread::Builder::new().spawn(work)).map_err(|_| Denied::CouldNotStart)?;
        Ok(stop)
    }
}

/// Counts a running program down again, also after a panic.
struct Running(Arc<Shared>, LeaseId);
impl Drop for Running {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.state()
            && let Some(lease) = state.leases.get_mut(&self.1)
        {
            lease.running = lease.running.saturating_sub(1);
        }
    }
}

/// A file that a session may be told about. See [`Session::watch_file`].
#[derive(Clone, Debug)]
pub struct WatchedFile {
    path: PathBuf,
}
impl WatchedFile {
    /// Its real place.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Ends one live program. It ends as well when its lease does, or by the kill
/// switch; dropping this does nothing.
#[derive(Clone, Debug, Default)]
pub struct Stop(pub(crate) Arc<AtomicBool>);
impl Stop {
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl Session<Level1SandboxedOperator> {
    /// Runs a listed program with listed arguments in the sandbox, or gives a
    /// card for it. Anything not on the list is refused, not offered to sign.
    pub fn run(&self, action: &Action) -> Result<Outcome, Denied> {
        let outcome = self.asked().and_then(|()| {
            let job = self.plan(action)?;
            match job.bounds {
                Bounds::None => self.make_card(job).map(Outcome::NeedsApproval),
                _ => self.carry_out(&job, None).map(Outcome::Ran),
            }
        });
        self.answer(Some(action), None, outcome)
    }
    /// Runs the action of a card that [`Session::run`] gave, once.
    pub fn run_signed(&self, card: &ActionCard, a: &Approval) -> Result<RunOutput, Denied> {
        let nonce = Some(card.nonce);
        let ran = (self.signed(card, a)).and_then(|job| self.carry_out(&job, nonce));
        self.answer(None, nonce, ran)
    }
    /// A person said no to a card. It can never be used again.
    pub fn decline(&self, nonce: Nonce) -> Result<(), Denied> {
        self.answer(None, Some(nonce), self.refuse_card(nonce))
    }

    fn plan(&self, action: &Action) -> Result<Job, Denied> {
        action.check_text()?;
        let Terms { folders, rules, .. } = &*self.terms;
        let path = crate::path::real(Path::new(&action.program)).map_err(|e| match e {
            Denied::Text => Denied::Text,
            _ => Denied::ProgramNotAllowed,
        })?;
        let mut rules = rules.iter().filter(|r| r.program.path == path).peekable();
        if rules.peek().is_none() {
            return Err(Denied::ProgramNotAllowed);
        }
        let cwd = folders.find_folder(&action.cwd)?;
        let (rule, args) = rules
            .find_map(|r| Some((r, r.fit(&action.args, &cwd, folders)?)))
            .ok_or(Denied::ArgumentsNotAllowed)?;
        rule.program.unchanged()?;
        let boxed = self.shared.runner.has_sandbox() && !rule.program.starts_code;
        Ok(Job {
            program: rule.program.clone(),
            args,
            cwd,
            bounds: match boxed {
                true => Bounds::Reads(folders.0.clone()),
                false => Bounds::None,
            },
            typed: false,
        })
    }
}

impl Session<Level2SignedActionCards> {
    /// Makes a card for one exact action in one of the folders. Nothing runs.
    pub fn propose(&self, action: &Action) -> Result<ActionCard, Denied> {
        let card = self.asked().and_then(|()| {
            action.check_text()?;
            self.make_card(Job {
                program: Program::read(Path::new(&action.program))?,
                args: action.args.clone(),
                cwd: self.terms.folders.find_folder(&action.cwd)?,
                bounds: Bounds::None,
                typed: false,
            })
        });
        self.answer(Some(action), None, card)
    }
    /// Runs the action of a card that [`Session::propose`] gave, once.
    pub fn run_signed(&self, card: &ActionCard, a: &Approval) -> Result<RunOutput, Denied> {
        let nonce = Some(card.nonce);
        let ran = (self.signed(card, a)).and_then(|job| self.carry_out(&job, nonce));
        self.answer(None, nonce, ran)
    }
    /// A person said no to a card. It can never be used again.
    pub fn decline(&self, nonce: Nonce) -> Result<(), Denied> {
        self.answer(None, Some(nonce), self.refuse_card(nonce))
    }
}

impl Session<Level2SignedActionCards> {
    /// Makes a card for one exact touch of a window, if this lease may propose
    /// those. Nothing is touched.
    pub fn propose_touch(&self, touch: &Touching) -> Result<TouchCard, Denied> {
        let card = self.asked().and_then(|()| {
            if !self.terms.touches {
                return Err(Denied::WrongLevel);
            }
            touch.check()?;
            self.wait_for(|nonce, made_at, expires_at| {
                let card = TouchCard {
                    host: self.shared.host,
                    peer: self.terms.peer,
                    lease: self.lease,
                    nonce,
                    made_at,
                    expires_at,
                    touch: touch.clone(),
                };
                let event = Event::TouchCardMade {
                    lease: self.lease,
                    nonce,
                    expires_at,
                    app: text::clip(&touch.app),
                    title: text::clip(&touch.title),
                    role: text::clip(&touch.role),
                    name: text::clip(&touch.name),
                    act: touch.act,
                    typed: touch.text.chars().count(),
                };
                (card, event)
            })
        });
        self.answer(None, None, card)
    }
    /// Whether a signature can still count for this card. After an error this
    /// says if the signature was used up; the name of the error does not.
    pub fn still_waits(&self, nonce: Nonce) -> bool {
        let state = self.shared.state();
        // If nobody knows what is still true, nothing can be used any more.
        state.is_ok_and(|s| {
            (s.leases.get(&self.lease)).is_some_and(|l| l.waiting.contains_key(&nonce))
        })
    }
    /// Uses up a card that [`Session::propose_touch`] gave, and gives the one
    /// permit for it.
    pub fn touch_signed(&self, card: &TouchCard, a: &Approval) -> Result<TouchPermit, Denied> {
        let permit = (self.asked())
            .and_then(|()| self.redeem(card, a))
            .map(|()| TouchPermit(card.touch.clone()));
        self.answer(None, Some(card.nonce), permit)
    }
    /// Starts the action of a card, once, and comes back while it runs. It
    /// runs until it ends by itself, is stopped, or the lease ends. An error
    /// here means that nothing was started.
    pub fn start_signed(
        self: &Arc<Self>,
        card: &ActionCard,
        approval: &Approval,
        to: Arc<dyn Listener>,
    ) -> Result<Stop, Denied> {
        let nonce = Some(card.nonce);
        let started = self
            .signed(card, approval)
            .and_then(|job| self.go(job, nonce, Keys::default(), to));
        self.answer(None, nonce, started)
    }
}

impl Session<Level3TimeBoxedGlass> {
    /// Permission for one event, to be asked for again before the next. The
    /// first is written down, and never which keys. The time without a touch
    /// after which the lease ends begins again, up to four hours in all.
    pub fn input(&self) -> Result<InputPermit<'_>, Denied> {
        self.answer(None, None, self.input_allowed())?;
        Ok(InputPermit(PhantomData))
    }
    fn input_allowed(&self) -> Result<(), Denied> {
        let mut state = self.shared.state()?;
        let lease = self.shared.lease(&mut state, &self.lease)?;
        if !lease.input_began {
            let event = Event::InputBegan { lease: self.lease };
            self.shared.write(event, true)?;
            lease.input_began = true;
        }
        if let Some(idle) = &lease.idle {
            let wall = (self.shared.clock.wall()).saturating_add(idle.lasts.as_secs());
            let steady = self.shared.clock.steady() + idle.lasts;
            lease.expires_at = wall.min(idle.wall_end);
            lease.steady_end = steady.min(idle.steady_end);
        }
        Ok(())
    }
}
