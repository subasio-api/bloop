//! Where each entry of a received transfer goes inside the download folder.
//!
//! Every name is cleaned ([`clean_name`]) and checked to be one plain name, so no entry can
//! leave the folder. Each top-level folder of a transfer becomes a new folder (`Photos (1)` when
//! `Photos` is there already), so a transfer never mixes into what was already saved. Files are
//! never written over: see [`crate::FileSink`].

use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::disk_error::DiskError;
use crate::safe_name::{clean_name, numbered};

/// Most numbered names tried before giving up.
pub(crate) const MAX_TRIES: u32 = 10_000;

/// Where one received file goes: its folder (already made) and its cleaned name. Keep it with
/// the partial file's path to resume after a restart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    /// The folder, inside the download folder.
    pub dir: PathBuf,
    /// The cleaned name; a number is added if it is taken when the file is complete.
    pub name: String,
}

/// Places the entries of one transfer in a download folder.
pub struct Placer {
    root: PathBuf,
    tops: HashMap<String, String>,
}

impl Placer {
    /// Places entries inside `root`, the download folder (which must exist).
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), tops: HashMap::new() }
    }

    /// Makes the folders for a file at `path` (from the manifest) and says where it goes.
    pub fn place_file(&mut self, path: &[String]) -> Result<Placement, DiskError> {
        let (name, folders) = path.split_last().ok_or(DiskError::BadPath)?;
        let name = plain(clean_name(name))?;
        Ok(Placement { dir: self.folder(folders)?, name })
    }

    /// Makes the folder at `path` (an empty folder in the manifest) and returns it.
    pub fn make_folder(&mut self, path: &[String]) -> Result<PathBuf, DiskError> {
        if path.is_empty() {
            return Err(DiskError::BadPath);
        }
        self.folder(path)
    }

    fn folder(&mut self, folders: &[String]) -> Result<PathBuf, DiskError> {
        let Some((top, inside)) = folders.split_first() else { return Ok(self.root.clone()) };
        let top = self.top(plain(clean_name(top))?)?;
        let mut dir = self.root.join(top);
        for name in inside {
            dir.push(plain(clean_name(name))?);
        }
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// The new folder this transfer uses for its top-level folder `name`.
    fn top(&mut self, name: String) -> Result<String, DiskError> {
        if let Some(made) = self.tops.get(&name) {
            return Ok(made.clone());
        }
        for n in 0..MAX_TRIES {
            let candidate = numbered(&name, n, false);
            match fs::create_dir(self.root.join(&candidate)) {
                Ok(()) => {
                    self.tops.insert(name, candidate.clone());
                    return Ok(candidate);
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err(DiskError::NoFreeName)
    }
}

impl Placer {
    /// Removes the folders this transfer made that are still empty (innermost first), for a
    /// transfer that ended before it finished. A folder holding anything stays untouched.
    pub fn prune_empty(&self) {
        for top in self.tops.values() {
            prune(&self.root.join(top));
        }
    }
}

/// Removes `dir` and the empty folders inside it, if nothing else is in them.
fn prune(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            prune(&entry.path());
        }
    }
    // Fails, as wanted, if a file is still inside.
    let _ = fs::remove_dir(dir);
}

/// `name` if it is exactly one ordinary path component here.
fn plain(name: String) -> Result<String, DiskError> {
    let mut parts = Path::new(&name).components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(_)), None) => Ok(name),
        _ => Err(DiskError::BadPath),
    }
}
