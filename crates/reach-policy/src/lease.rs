//! What the person at this computer may allow, checked when they allow it.
use crate::path::{Folders, Program};
use crate::{Denied, PeerKey, text};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    Level0Observe,
    Level1SandboxedOperator,
    Level2SignedActionCards,
    Level3TimeBoxedGlass,
    /// The person's own hands from afar: see [`crate::operate`].
    Level4Operator,
}

impl Scope {
    /// The longest a lease of this level can last. For Level 3 that is without a
    /// touch: each one begins the time again, up to four hours in all.
    pub const fn longest(self) -> Duration {
        Duration::from_secs(match self {
            Scope::Level0Observe => 12 * 60 * 60,
            Scope::Level1SandboxedOperator => 4 * 60 * 60,
            Scope::Level2SignedActionCards => 60 * 60,
            Scope::Level3TimeBoxedGlass => 20 * 60,
            // Until it is taken back. It is locked nearly all of that time.
            Scope::Level4Operator => 100 * 365 * 24 * 60 * 60,
        })
    }
}

/// A folder with everything in it.
#[derive(Clone, Debug)]
pub enum Folder {
    Any(PathBuf),
    /// Refused unless it is the top of a Git repository or worktree. A
    /// worktree's repository is somewhere else and is not included.
    GitWorktree(PathBuf),
}

/// One argument that a listed program may get.
#[derive(Clone, Debug)]
pub enum Arg {
    /// Exactly this.
    Is(String),
    /// Exactly one of these.
    OneOf(Vec<String>),
    /// An existing file or folder in the lease's folders. The program gets the
    /// real, full path, whatever was asked, so it can never be an option.
    Path,
}

/// A program and the arguments it may get, in this order.
#[derive(Clone, Debug)]
pub struct ProgramRule {
    pub program: PathBuf,
    pub args: Vec<Arg>,
    /// Any number of [`Arg::Path`] may follow.
    pub more_paths: bool,
}

/// What the person allows one device.
#[derive(Clone, Debug)]
pub struct Grant {
    pub peer: PeerKey,
    pub scope: Scope,
    pub folders: Vec<Folder>,
    /// For Level 1 only, which needs at least one.
    pub programs: Vec<ProgramRule>,
    /// For Level 2 only: it may also propose touches of windows.
    pub touches: bool,
    pub lasts: Duration,
}

#[derive(Debug)]
pub(crate) struct Rule {
    pub program: Program,
    args: Vec<Arg>,
    more_paths: bool,
}

/// A checked [`Grant`]. It never changes.
#[derive(Debug)]
pub(crate) struct Terms {
    pub peer: PeerKey,
    pub scope: Scope,
    pub folders: Folders,
    pub rules: Vec<Rule>,
    pub touches: bool,
}

impl Terms {
    pub fn check(grant: &Grant, private: &Path) -> Result<Terms, Denied> {
        let (folders, programs) = (!grant.folders.is_empty(), !grant.programs.is_empty());
        let fits = match grant.scope {
            Scope::Level0Observe => !programs,
            Scope::Level1SandboxedOperator => folders && programs,
            Scope::Level2SignedActionCards => folders && !programs,
            Scope::Level3TimeBoxedGlass | Scope::Level4Operator => !folders && !programs,
        };
        let fits = fits && (!grant.touches || grant.scope == Scope::Level2SignedActionCards);
        let lasts = grant.lasts.as_secs() > 0 && grant.lasts <= grant.scope.longest();
        if !fits || !lasts || grant.folders.len() > 32 || grant.programs.len() > 64 {
            return Err(Denied::BadGrant);
        }
        let folder = |f: &Folder| match f {
            Folder::Any(path) => Folders::check(path, private),
            Folder::GitWorktree(path) => {
                let found = Folders::check(path, private)?;
                match std::fs::symlink_metadata(found.join(".git")) {
                    Ok(git) if !git.is_symlink() => Ok(found),
                    _ => Err(Denied::BadGrant),
                }
            }
        };
        let rule = |r: &ProgramRule| {
            let texts = r.args.iter().flat_map(|a| match a {
                Arg::Is(one) => std::slice::from_ref(one),
                Arg::OneOf(some) => some,
                Arg::Path => &[],
            });
            text::args(&texts.cloned().collect::<Vec<_>>())?;
            Ok(Rule {
                program: Program::read(&r.program)?,
                args: r.args.clone(),
                more_paths: r.more_paths,
            })
        };
        Ok(Terms {
            peer: grant.peer,
            scope: grant.scope,
            touches: grant.touches,
            folders: Folders(
                (grant.folders.iter())
                    .map(folder)
                    .collect::<Result<_, _>>()?,
            ),
            rules: (grant.programs.iter())
                .map(rule)
                .collect::<Result<_, Denied>>()?,
        })
    }
}

impl Rule {
    /// The arguments to really use, if what was asked fits this rule.
    pub fn fit(&self, asked: &[String], cwd: &Path, folders: &Folders) -> Option<Vec<String>> {
        let extra = asked.len().checked_sub(self.args.len())?;
        if extra > 0 && !self.more_paths {
            return None;
        }
        let more = std::iter::repeat_n(&Arg::Path, extra);
        (asked.iter().zip(self.args.iter().chain(more)))
            .map(|(asked, arg)| match arg {
                Arg::Is(one) => (asked == one).then(|| asked.clone()),
                Arg::OneOf(some) => some.contains(asked).then(|| asked.clone()),
                Arg::Path => {
                    (folders.find(asked, Some(cwd)).ok()).map(|p| crate::path::text_of(&p))
                }
            })
            .collect()
    }
}
