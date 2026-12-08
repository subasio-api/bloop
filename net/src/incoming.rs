//! The receiving half of a transfer: takes the manifest, then the parts of each file
//! ([`crate::Part`]) in any order, from any number of connections at once, and saves the files
//! into a download folder. Sans-IO apart from the disk, so any transport can feed it;
//! [`crate::receive_files`] feeds it from iroh connections.
//!
//! The manifest comes first. Each part is written through its own [`PartSink`], outside this
//! (callers sharing it across threads hold a lock only to start, end and place parts). Only the
//! listing (folders, names and sizes) is held, so memory stays flat for any size. A file keeps a
//! hidden partial name until every part has checked out; any error ends the transfer and deletes
//! every unfinished file, as does dropping this.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::path::PathBuf;

use crate::disk_error::DiskError;
use crate::file_error::FileError;
use crate::file_key::FileKey;
use crate::file_sink::{create_partial, put_in_place, remove_partial};
use crate::manifest::ManifestOpener;
use crate::manifest_entry::EntryKind;
use crate::part::{Part, part_count};
use crate::part_sink::PartSink;
use crate::placement::{Placement, Placer};

/// A listed file not saved yet.
struct Listed {
    path: Vec<String>,
    size: u64,
    /// Parts not finished yet.
    left: u64,
    /// The parts started so far, and whether each is done. Grows with the parts that arrive,
    /// never with the size the manifest claims.
    parts: BTreeMap<u64, bool>,
    /// Where it goes and its partial file, once a part has started.
    partial: Option<(Placement, PathBuf)>,
}

/// Saves one transfer's files as their parts arrive.
pub struct IncomingFiles {
    key: FileKey,
    placer: Placer,
    manifest: Option<ManifestOpener>,
    files: HashMap<u64, Listed>,
    saved: Vec<(u64, PathBuf)>,
    stopped: bool,
}

impl IncomingFiles {
    /// Saves into `root` (the download folder, which must exist) under the transfer key `key`.
    pub fn new(root: impl Into<PathBuf>, key: &FileKey) -> Self {
        Self {
            key: key.clone(),
            placer: Placer::new(root),
            manifest: Some(ManifestOpener::new(key)),
            files: HashMap::new(),
            saved: Vec::new(),
            stopped: false,
        }
    }

    /// True once the manifest is in.
    pub fn has_manifest(&self) -> bool {
        self.manifest.is_none()
    }

    /// True once the manifest is in and every file in it is saved.
    pub fn is_complete(&self) -> bool {
        self.has_manifest() && self.files.is_empty()
    }

    /// Takes the manifest's next frame, making the folders it lists.
    pub fn open_manifest(&mut self, frame: &[u8]) -> Result<(), DiskError> {
        let result = self.take_manifest(frame);
        self.stop_on_error(result)
    }

    /// Starts part `part`: checks the manifest lists it and it hasn't started before, and
    /// returns the sink to write its frames into.
    pub fn start(&mut self, part: Part) -> Result<PartSink, DiskError> {
        let result = self.start_part(part);
        self.stop_on_error(result)
    }

    /// Records that `part`'s sink handed back its file. True if that was the file's last part:
    /// the caller then syncs the handle and calls [`IncomingFiles::place`].
    pub fn part_done(&mut self, part: Part) -> Result<bool, DiskError> {
        let result = self.end_part(part);
        self.stop_on_error(result)
    }

    /// Gives file `number`, all its parts written and synced, its real name. Returns where.
    pub fn place(&mut self, number: u64) -> Result<PathBuf, DiskError> {
        let result = self.place_file(number);
        self.stop_on_error(result)
    }

    /// Ends the transfer here: deletes every unfinished file (files saved stay) and refuses
    /// everything after. Best effort: a file that can't be deleted keeps its hidden partial
    /// name, so it never shows as a finished file.
    pub fn stop(&mut self) {
        self.stopped = true;
        for file in self.files.values_mut() {
            if let Some((_, partial)) = file.partial.take() {
                if let Err(e) = remove_partial(&partial) {
                    tracing::warn!("couldn't delete a partial file: {e}");
                }
            }
        }
    }

    /// The files saved, in manifest order, once every part has arrived; [`FileError::Truncated`]
    /// if the transfer ended early (the unfinished files are deleted, the others stay).
    pub fn finish(mut self) -> Result<Vec<PathBuf>, DiskError> {
        if self.stopped {
            return Err(DiskError::Stopped);
        }
        if !self.is_complete() {
            return Err(FileError::Truncated.into());
        }
        self.saved.sort_unstable_by_key(|(number, _)| *number);
        Ok(std::mem::take(&mut self.saved).into_iter().map(|(_, path)| path).collect())
    }

    fn check(&self) -> Result<(), DiskError> {
        if self.stopped { Err(DiskError::Stopped) } else { Ok(()) }
    }

    fn stop_on_error<T>(&mut self, result: Result<T, DiskError>) -> Result<T, DiskError> {
        if result.is_err() {
            self.stop();
        }
        result
    }

    fn take_manifest(&mut self, frame: &[u8]) -> Result<(), DiskError> {
        self.check()?;
        let manifest = self.manifest.as_mut().ok_or(FileError::AfterEnd)?;
        for (number, entry) in manifest.open(frame)? {
            match entry.kind {
                EntryKind::File { size } => {
                    let listed = Listed { path: entry.path, size, left: part_count(size), parts: BTreeMap::new(), partial: None };
                    self.files.insert(number, listed);
                }
                EntryKind::Folder => drop(self.placer.make_folder(&entry.path)?),
            }
        }
        if manifest.is_complete() {
            self.manifest = None;
        }
        Ok(())
    }

    fn end_part(&mut self, part: Part) -> Result<bool, DiskError> {
        self.check()?;
        let file = self.files.get_mut(&part.file).ok_or(DiskError::BadPart)?;
        match file.parts.get_mut(&part.index) {
            Some(done @ false) => *done = true,
            _ => return Err(DiskError::BadPart),
        }
        file.left -= 1;
        Ok(file.left == 0)
    }

    fn place_file(&mut self, number: u64) -> Result<PathBuf, DiskError> {
        self.check()?;
        let file = self.files.get(&number).filter(|file| file.left == 0).ok_or(DiskError::BadPart)?;
        let (placement, partial) = file.partial.as_ref().expect("a file with every part done has a partial file");
        let path = put_in_place(partial, placement)?;
        self.files.remove(&number);
        self.saved.push((number, path.clone()));
        Ok(path)
    }

    fn start_part(&mut self, part: Part) -> Result<PartSink, DiskError> {
        self.check()?;
        if !self.has_manifest() {
            return Err(DiskError::BadPart);
        }
        let file = self.files.get_mut(&part.file).ok_or(DiskError::BadPart)?;
        let span = part.span(file.size).ok_or(DiskError::BadPart)?;
        if file.parts.insert(part.index, false).is_some() {
            return Err(DiskError::BadPart);
        }
        let handle = match &file.partial {
            Some((_, partial)) => File::options().write(true).open(partial)?,
            None => {
                let placement = self.placer.place_file(&file.path)?;
                let (partial, handle) = create_partial(&placement.dir)?;
                file.partial = Some((placement, partial));
                handle
            }
        };
        PartSink::new(handle, &self.key, part.file, span)
    }
}

impl Drop for IncomingFiles {
    fn drop(&mut self) {
        self.stop();
    }
}
