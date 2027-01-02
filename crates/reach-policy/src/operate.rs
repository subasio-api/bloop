//! Level 4: the person's own hands from afar, and a model that works for them.
//!
//! The lease lasts until it is taken back, but it is locked. A signature opens it
//! ([`OpenCard`]), and it locks again when nobody used it for a while. While it is
//! open, a line the person typed runs as they are, unless [`crate::risk`] finds
//! that it needs a yes of its own: then it is an [`ActionCard`] like any other.
//!
//! A model runs nothing here by itself. It works under a [`Task`], which only an
//! open session gives, and what it runs is in the sandbox: see [`Bound`]. A task goes
//! on when the session locks, and ends with the lease.
use crate::audit::Event;
use crate::card::{Signable, put};
use crate::path::{Folders, PRIVATE, Program, SECRET, WINDOWS, real, text_of};
use crate::run::{Bounds, Job, Keys, Listener, Works};
use crate::session::{Lease, Level4Operator, Session, Stop};
use crate::{ActionCard, Approval, Denied, LeaseId, Nonce, Owner, PeerKey, Shell, risk, text};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

/// Open this long after the last thing the person did.
const IDLE: Duration = Duration::from_secs(15 * 60);
/// However much they do, they are asked again after this.
const MOST_OPEN: Duration = Duration::from_secs(12 * 60 * 60);
pub(crate) const MOST_LINE: usize = text::MOST_ARG;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Opens {
    /// Everything but a terminal.
    Session,
    /// One terminal. What is typed into it is not looked at by anybody.
    Terminal,
}

/// "It is me, and I want this open." Signed like an action, and as little worth
/// to anybody else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenCard {
    pub host: PeerKey,
    pub peer: PeerKey,
    pub lease: LeaseId,
    pub nonce: Nonce,
    pub made_at: u64,
    pub expires_at: u64,
    pub opens: Opens,
}
impl OpenCard {
    /// A first line of its own, then every field in the order above, as
    /// [`ActionCard::signing_bytes`] writes them.
    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut out = b"bloop/reach/open/1\n".to_vec();
        out.extend(self.host.bytes());
        out.extend(self.peer.bytes());
        out.extend(self.lease.0);
        out.extend(self.nonce.0);
        out.extend(self.made_at.to_be_bytes());
        out.extend(self.expires_at.to_be_bytes());
        put(
            &mut out,
            match self.opens {
                Opens::Session => "session",
                Opens::Terminal => "terminal",
            },
        );
        out
    }
}
impl Signable for OpenCard {
    fn bytes_to_sign(&self) -> Vec<u8> {
        self.signing_bytes()
    }
}

/// Until when an open session stays open, on both clocks.
pub(crate) struct Open {
    idle: (u64, Duration),
    most: (u64, Duration),
}

/// One thing a model works on for the person. It holds the lease's session, so
/// everything it does is judged and written down there.
#[derive(Clone)]
pub struct Task {
    session: Arc<Session<Level4Operator>>,
    /// Places it cannot read, besides those everybody has.
    more: Arc<Vec<PathBuf>>,
}
/// What a model may do to files, while it works on one task.
#[derive(Clone, Debug)]
pub struct Bound {
    /// The one folder it may change. `None`: it only looks.
    pub folder: Option<PathBuf>,
    /// For what programs need for a moment. Must be there, and be nobody else's.
    pub scratch: PathBuf,
    pub net: bool,
}

/// The program that reads a line, and what it is given: the person's own shell for
/// a line of theirs, a bare one for a model's.
pub fn line_program(line: &str, own: bool) -> Option<(String, Vec<String>)> {
    if cfg!(windows) {
        let shell = powershell()?;
        let args = ["-NoLogo", "-NonInteractive", "-Command", line];
        // Asked a question, it must be able to answer.
        let args = args.into_iter().filter(|a| !own || *a != "-NonInteractive");
        return Some((shell, args.map(Into::into).collect()));
    }
    let shell = unix_shell(own);
    let first = match (own, shell.ends_with("zsh")) {
        (true, _) => "-lc",
        (false, true) => "-fc",
        (false, false) => "-c",
    };
    Some((shell, vec![first.into(), line.into()]))
}
fn unix_shell(own: bool) -> String {
    let theirs = std::env::var("SHELL").ok().filter(|_| own);
    let known = |s: &String| ["/zsh", "/bash"].iter().any(|end| s.ends_with(end));
    let there = |s: &&str| Path::new(s).is_file();
    (theirs.filter(known).filter(|s| there(&s.as_str())))
        .or_else(|| {
            ["/bin/zsh", "/bin/bash", "/bin/sh"]
                .into_iter()
                .find(there)
                .map(Into::into)
        })
        .unwrap_or_else(|| "/bin/sh".into())
}
fn powershell() -> Option<String> {
    let root = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.into());
    let new = root("ProgramFiles", "C:\\Program Files") + "\\PowerShell\\7\\pwsh.exe";
    let old =
        root("SystemRoot", "C:\\Windows") + "\\System32\\WindowsPowerShell\\v1.0\\powershell.exe";
    [new, old].into_iter().find(|p| Path::new(p).is_file())
}

fn check_line(line: &str) -> Result<(), Denied> {
    if line.trim().is_empty() || line.len() > MOST_LINE {
        return Err(Denied::Text);
    }
    text::visible(line)
}

impl Owner {
    /// The person at this computer opens a session of their own here, which has no
    /// device but this one.
    pub fn open_here(&self, lease: LeaseId) -> Result<(), Denied> {
        let mut state = self.0.state()?;
        let found = self.0.lease(&mut state, &lease)?;
        if found.terms.peer != self.0.host {
            return Err(Denied::WrongDevice);
        }
        if found.open.is_none() {
            self.0.write(Event::Unlocked { lease, here: true }, true)?;
        }
        // Nobody else can use it, so it does not lock.
        found.open = Some(Open {
            idle: (u64::MAX, Duration::MAX),
            most: (u64::MAX, Duration::MAX),
        });
        found.asked = 0;
        Ok(())
    }
}

impl Session<Level4Operator> {
    fn here(&self) -> bool {
        self.terms.peer == self.shared.host
    }
    /// How long it stays open if nobody does anything, in seconds since 1970, or
    /// `None` while it is locked.
    pub fn open_until(&self) -> Result<Option<u64>, Denied> {
        let mut state = self.shared.state()?;
        let lease = self.shared.lease(&mut state, &self.lease)?;
        Ok(self.still_open(lease).map(|o| o.idle.0))
    }
    fn still_open<'a>(&self, lease: &'a mut Lease) -> Option<&'a mut Open> {
        let (wall, steady) = (self.shared.clock.wall(), self.shared.clock.steady());
        let over = |end: (u64, Duration)| wall >= end.0 || steady >= end.1;
        if lease
            .open
            .as_ref()
            .is_some_and(|o| over(o.idle) || over(o.most))
        {
            lease.open = None;
            // That it is locked does not depend on whether this can be written.
            let _ = (self.shared).write(Event::Locked { lease: self.lease }, false);
        }
        lease.open.as_mut()
    }
    /// The person did something: open for a while again.
    pub fn used(&self) -> Result<(), Denied> {
        let (wall, steady) = (self.shared.clock.wall(), self.shared.clock.steady());
        let mut state = self.shared.state()?;
        let lease = self.shared.lease(&mut state, &self.lease)?;
        let open = self.still_open(lease).ok_or(Denied::Locked)?;
        if open.idle.0 != u64::MAX {
            open.idle = (wall + IDLE.as_secs(), steady + IDLE);
        }
        Ok(())
    }
    /// Only whether it is open.
    pub fn is_open(&self) -> Result<(), Denied> {
        self.open_until()?.map(|_| ()).ok_or(Denied::Locked)
    }
    pub fn lock(&self) -> Result<(), Denied> {
        let mut state = self.shared.state()?;
        let lease = self.shared.lease(&mut state, &self.lease)?;
        if lease.open.take().is_some() {
            self.shared
                .write(Event::Locked { lease: self.lease }, false)?;
        }
        Ok(())
    }
    /// Makes the card a person signs to open this, or one terminal.
    pub fn ask_open(&self, opens: Opens) -> Result<OpenCard, Denied> {
        let card = match opens {
            Opens::Session => self.asked(),
            Opens::Terminal => self.used().and_then(|()| self.asked()),
        };
        let card = card.and_then(|()| {
            self.wait_for(|nonce, made_at, expires_at| {
                let card = OpenCard {
                    host: self.shared.host,
                    peer: self.terms.peer,
                    lease: self.lease,
                    nonce,
                    made_at,
                    expires_at,
                    opens,
                };
                let lease = self.lease;
                (
                    card,
                    Event::OpenCardMade {
                        lease,
                        nonce,
                        expires_at,
                        opens,
                    },
                )
            })
        });
        self.answer(None, None, card)
    }
    pub fn open(&self, card: &OpenCard, approval: &Approval) -> Result<(), Denied> {
        let opened = self.redeem(card, approval).and_then(|()| {
            if card.opens != Opens::Session {
                return Err(Denied::WrongLevel);
            }
            let (wall, steady) = (self.shared.clock.wall(), self.shared.clock.steady());
            let after = |t: Duration| (wall + t.as_secs(), steady + t);
            let mut state = self.shared.state()?;
            let lease = self.shared.lease(&mut state, &self.lease)?;
            let id = self.lease;
            self.shared.write(
                Event::Unlocked {
                    lease: id,
                    here: false,
                },
                true,
            )?;
            lease.open = Some(Open {
                idle: after(IDLE),
                most: after(MOST_OPEN),
            });
            // Whoever has the key is no stranger that asks without end.
            lease.asked = 0;
            Ok(())
        });
        self.answer(None, Some(card.nonce), opened)
    }
    pub fn decline(&self, nonce: Nonce) -> Result<(), Denied> {
        self.answer(None, Some(nonce), self.refuse_card(nonce))
    }

    fn job(&self, line: &str, cwd: &Path) -> Result<Job, Denied> {
        check_line(line)?;
        let (program, args) = line_program(line, true).ok_or(Denied::CouldNotStart)?;
        self.plain_job(&program, args, cwd)
    }
    fn plain_job(&self, program: &str, args: Vec<String>, cwd: &Path) -> Result<Job, Denied> {
        let cwd = crate::path::real(cwd)?;
        if !cwd.is_dir() {
            return Err(Denied::OutsideFolders);
        }
        Ok(Job {
            program: Program::read(Path::new(program))?,
            args,
            cwd,
            bounds: Bounds::None,
            typed: true,
        })
    }
    /// Starts one line of the person, if nothing in it asks first. `sure`: the
    /// person at this computer was asked and said yes, which counts only for
    /// their own session.
    pub fn start(
        self: &Arc<Self>,
        line: &str,
        cwd: &Path,
        sure: bool,
        keys: Keys,
        to: Arc<dyn Listener>,
    ) -> Result<Stop, Denied> {
        let started = self.used().and_then(|()| self.asked()).and_then(|()| {
            check_line(line)?;
            if risk(line, Shell::HERE).is_some() && !(sure && self.here()) {
                return Err(Denied::AsksFirst);
            }
            self.go(self.job(line, cwd)?, None, keys, to)
        });
        self.answer(None, None, started)
    }
    /// The card for a line that asks first, or that a model may not run itself.
    pub fn propose(&self, line: &str, cwd: &Path) -> Result<ActionCard, Denied> {
        let card = self.used().and_then(|()| self.asked()).and_then(|()| {
            let job = self.job(line, cwd)?;
            self.make_card(job)
        });
        self.answer(None, None, card)
    }
    /// Starts the line of a card, once.
    pub fn start_signed(
        self: &Arc<Self>,
        card: &ActionCard,
        approval: &Approval,
        keys: Keys,
        to: Arc<dyn Listener>,
    ) -> Result<Stop, Denied> {
        let nonce = Some(card.nonce);
        let started = self.used().and_then(|()| self.asked()).and_then(|()| {
            self.redeem(card, approval)?;
            let job = self.plain_job(&card.program, card.args.clone(), Path::new(&card.cwd))?;
            if job.program.hash != card.program_hash || text_of(&job.program.path) != card.program {
                return Err(Denied::ProgramChanged);
            }
            if text_of(&job.cwd) != card.cwd {
                return Err(Denied::OutsideFolders);
            }
            self.go(job, nonce, keys, to)
        });
        self.answer(None, nonce, started)
    }
    /// Starts the person's shell with nothing to do but wait for them. `by` is the
    /// signed card, which the person at this computer does not need.
    pub fn start_terminal(
        self: &Arc<Self>,
        by: Option<(&OpenCard, &Approval)>,
        cwd: &Path,
        keys: Keys,
        to: Arc<dyn Listener>,
    ) -> Result<Stop, Denied> {
        let nonce = by.map(|(card, _)| card.nonce);
        let started = self.used().and_then(|()| self.asked()).and_then(|()| {
            match by {
                Some((card, approval)) => {
                    self.redeem(card, approval)?;
                    if card.opens != Opens::Terminal {
                        return Err(Denied::WrongLevel);
                    }
                }
                None if self.here() => {}
                None => return Err(Denied::AsksFirst),
            }
            let (program, args) = match cfg!(windows) {
                true => (
                    powershell().ok_or(Denied::CouldNotStart)?,
                    vec!["-NoLogo".into()],
                ),
                false => (unix_shell(true), vec!["-l".into()]),
            };
            self.go(self.plain_job(&program, args, cwd)?, nonce, keys, to)
        });
        self.answer(None, nonce, started)
    }
    /// Lets a model begin to work for the person, who is here now. It never reads
    /// what is in `private`: whoever calls this names Bloop's own files.
    pub fn task(self: &Arc<Self>, private: Vec<PathBuf>) -> Result<Task, Denied> {
        self.answer(None, None, self.used().and_then(|()| self.asked()))?;
        let real = |p: PathBuf| real(&p).unwrap_or(p);
        Ok(Task {
            session: self.clone(),
            more: Arc::new(private.into_iter().map(real).collect()),
        })
    }
}

impl Task {
    /// Whether the lease still holds.
    pub fn check(&self) -> Result<(), Denied> {
        self.session.check()
    }
    pub fn boxed(&self) -> bool {
        self.session.shared.runner.has_sandbox()
    }
    /// A folder a model may change: not the whole home folder or a disk, and none
    /// with keys or with Bloop's own files in it.
    pub fn folder(&self, at: &Path) -> Result<PathBuf, Denied> {
        let found = Folders::check(at, &self.session.shared.private)?;
        match self.secret(&found) {
            true => Err(Denied::BadGrant),
            false => Ok(found),
        }
    }
    /// What it cannot read, whoever asks: keys, passwords, letters, and what lets
    /// others in.
    fn private(&self) -> Vec<PathBuf> {
        // All in the one form that paths are compared in, and where a link leads too.
        let plain = |p: PathBuf| real(&p).unwrap_or(p);
        let mut all = vec![plain(self.session.shared.private.clone())];
        all.extend(self.more.iter().cloned().map(plain));
        if let Some(home) = std::env::home_dir().map(plain) {
            for place in SECRET.iter().chain(PRIVATE).chain(WINDOWS) {
                let place = home.join(place);
                all.extend(real(&place).ok().filter(|r| *r != place));
                all.push(place);
            }
        }
        all
    }
    /// Whether a real path is, or is in, something private.
    pub fn secret(&self, path: &Path) -> bool {
        let small = |p: &Path| PathBuf::from(text_of(p).to_lowercase());
        let (path, name) = (small(path), path.file_name().unwrap_or_default());
        let name = name.to_string_lossy().to_lowercase();
        let ends = [
            ".pem",
            ".p12",
            ".pfx",
            ".key",
            ".keychain",
            ".keychain-db",
            ".kdbx",
        ];
        let example = [".env.example", ".env.sample", ".env.template"].contains(&name.as_str());
        ((name == ".env" || name.starts_with(".env.")) && !example)
            || ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].contains(&name.as_str())
            || ends.iter().any(|e| name.ends_with(e))
            || self.private().iter().any(|p| path.starts_with(small(p)))
    }
    /// Whether a line only looks. Where no sandbox holds it back, it also names all it
    /// reads, and nothing of that is private.
    pub fn looks(&self, line: &str, cwd: &Path) -> bool {
        if !crate::only_reads(line, Shell::HERE) {
            return false;
        }
        let hidden = |p: &Path| match p.symlink_metadata() {
            Ok(_) => real(p).map_or(true, |p| self.secret(&p)),
            Err(_) => self.secret(p),
        };
        let place = |named: &str| match named.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
                std::env::home_dir().map(|h| h.join(rest.trim_start_matches(['/', '\\'])))
            }
            _ => Some(cwd.join(named)),
        };
        self.boxed()
            || (!hidden(cwd)
                && crate::risk::names(line, Shell::HERE).is_some_and(|all| {
                    (all.iter()).all(|named| place(named).is_some_and(|p| !hidden(&p)))
                }))
    }
    /// The real place of a file to read, if a model may.
    pub fn readable(&self, path: &Path) -> Result<PathBuf, Denied> {
        let found = crate::path::real(path)?;
        match self.secret(&found) {
            true => Err(Denied::OutsideFolders),
            false => Ok(found),
        }
    }
    /// The real place of a file to change or make, if it is in the box's folder and
    /// nothing there starts later by itself.
    pub fn writable(&self, bound: &Bound, path: &Path) -> Result<PathBuf, Denied> {
        let folder = bound.folder.as_ref().ok_or(Denied::OutsideFolders)?;
        let name = path.file_name().ok_or(Denied::OutsideFolders)?;
        // The nearest folder that is there. What is made below it is plain names.
        let mut there = path.parent().ok_or(Denied::OutsideFolders)?;
        let mut new = vec![name];
        while !there.exists() {
            // A link to nothing: something could be there by the time it is used.
            if there.is_symlink() {
                return Err(Denied::OutsideFolders);
            }
            new.push(there.file_name().ok_or(Denied::OutsideFolders)?);
            there = there.parent().ok_or(Denied::OutsideFolders)?;
        }
        let mut place = crate::path::real(there)?;
        place.extend(new.iter().rev());
        text::path(&text_of(&place))?;
        // A link at the end would lead somewhere else.
        let link = std::fs::symlink_metadata(&place).is_ok_and(|m| m.is_symlink());
        let git = place.components().collect::<Vec<_>>().windows(2).any(|w| {
            let small = |i: usize| w[i].as_os_str().to_string_lossy().to_lowercase();
            small(0) == ".git" && ["hooks", "config", "info"].contains(&small(1).as_str())
        });
        if link || git || !place.starts_with(folder) || place == *folder || self.secret(&place) {
            return Err(Denied::OutsideFolders);
        }
        Ok(place)
    }
    /// Writes down what is about to be done, for what is no program. Only after `Ok`
    /// may the caller.
    pub fn doing(&self, what: &'static str, about: &str) -> Result<(), Denied> {
        self.check()?;
        let event = Event::Doing {
            lease: self.session.lease,
            act: what.into(),
            about: text::clip(about),
        };
        self.session.shared.write(event, true)
    }
    /// Starts a line in the box. Without a sandbox on this system only a line that
    /// is known to look, and otherwise [`Denied::AsksFirst`].
    pub fn start(
        &self,
        line: &str,
        cwd: &Path,
        bound: &Bound,
        keys: Keys,
        to: Arc<dyn Listener>,
    ) -> Result<Stop, Denied> {
        self.check()?;
        check_line(line)?;
        let boxed = self.boxed();
        if !boxed && !self.looks(line, cwd) {
            return Err(Denied::AsksFirst);
        }
        let (program, args) = line_program(line, false).ok_or(Denied::CouldNotStart)?;
        let cwd = crate::path::real(cwd)?;
        if !cwd.is_dir() || self.secret(&cwd) {
            return Err(Denied::OutsideFolders);
        }
        let folder = bound
            .folder
            .as_deref()
            .map(|f| self.folder(f))
            .transpose()?;
        let bounds = match boxed {
            true => Bounds::Works(Works {
                folder,
                scratch: crate::path::real(&bound.scratch)?,
                net: bound.net,
                private: self.private(),
            }),
            false => Bounds::None,
        };
        let job = Job {
            program: Program::read(Path::new(&program))?,
            args,
            cwd,
            bounds,
            typed: true,
        };
        self.session.go(job, None, keys, to)
    }
}
