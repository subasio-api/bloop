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

use bloop_file_layer::{EntryKind, FileError, FileKey, ManifestOpener};

use crate::disk_error::DiskError;
use crate::file_sink::{create_partial, put_in_place, remove_partial};
use crate::listing::Totals;
use crate::part::{Part, part_count};
use crate::part_sink::PartSink;
use crate::placement::{Placement, Placer};
use crate::resume::{Have, Kept, full_chunks};

/// Where a started part is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PartState {
    Writing,
    /// Paused with this many full chunks written and checked; picked up from there.
    Kept(u64),
    Done,
}

/// A listed file not saved yet.
struct Listed {
    path: Vec<String>,
    size: u64,
    /// Parts not finished yet.
    left: u64,
    /// The parts started so far, and where each is. Grows with the parts that arrive, never
    /// with the size the manifest claims.
    parts: BTreeMap<u64, PartState>,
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
    /// Each saved file's number, parts and size, for [`IncomingFiles::have`].
    saved_parts: Vec<(u64, u64, u64)>,
    stopped: bool,
    /// What the person accepted (the offer's totals): the manifest may list no more.
    limit: Option<Totals>,
    /// What the manifest has listed so far.
    listed: Totals,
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
            saved_parts: Vec::new(),
            stopped: false,
            limit: None,
            listed: Totals::default(),
        }
    }

    /// The same for an offer the person accepted as `offered`: a manifest listing more files,
    /// folders or bytes than that is refused ([`DiskError::OverOffer`]) before anything is saved,
    /// so a sender can't show "1 file, 1 KB" and then fill the disk.
    pub fn within(root: impl Into<PathBuf>, key: &FileKey, offered: Totals) -> Self {
        let mut files = Self::new(root, key);
        files.limit = Some(offered);
        files
    }

    /// Records that `part` was paused after its first `opened` chunks (counted in the whole file,
    /// as [`PartSink::next_index`] gives them), its writes synced. Only its full chunks are kept.
    pub fn pause_part(&mut self, part: Part, next_index: u64) {
        let Some(file) = self.files.get_mut(&part.file) else { return };
        let (Some(span), Some(state)) = (part.span(file.size), file.parts.get_mut(&part.index)) else { return };
        if *state == PartState::Writing {
            *state = PartState::Kept(full_chunks(span, next_index.saturating_sub(span.first)));
        }
    }

    /// What this side has, for resuming: parts done and full chunks kept. A part still marked
    /// as being written (its lane ended without pausing it) starts again from nothing.
    pub fn have(&mut self) -> Have {
        let mut have = Have::new();
        for &(file, parts, _) in &self.saved_parts {
            for index in 0..parts {
                have.insert(Part { file, index }, Kept::Done);
            }
        }
        for (&file, listed) in &mut self.files {
            listed.parts.retain(|_, state| *state != PartState::Writing);
            for (&index, state) in &listed.parts {
                let kept = if let PartState::Kept(n) = state { Kept::Chunks(*n) } else { Kept::Done };
                have.insert(Part { file, index }, kept);
            }
        }
        have
    }

    /// File bytes this side has, as [`IncomingFiles::have`] counts them.
    pub fn have_bytes(&mut self) -> u64 {
        let have = self.have();
        let saved: u64 = self.saved_parts.iter().map(|&(_, _, size)| size).sum();
        saved + self.files.iter().map(|(&number, listed)| have.bytes_of(number, listed.size)).sum::<u64>()
    }

    /// Takes the key of a resumed fetch of the same offer: its parts come sealed under it.
    pub fn rekey(&mut self, key: &FileKey) {
        self.key = key.clone();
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
        // Folders the manifest made are only wanted if the transfer got to finish.
        if !self.is_complete() {
            self.placer.prune_empty();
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
            count(&mut self.listed, entry.kind, self.limit)?;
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
            Some(state @ PartState::Writing) => *state = PartState::Done,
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
        self.saved_parts.push((number, part_count(file.size), file.size));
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
        // A part starts once, or once more after a pause.
        let kept = match file.parts.insert(part.index, PartState::Writing) {
            None => 0,
            Some(PartState::Kept(kept)) => kept,
            Some(_) => return Err(DiskError::BadPart),
        };
        let handle = match &file.partial {
            Some((_, partial)) => File::options().read(true).write(true).open(partial)?,
            None => {
                let placement = self.placer.place_file(&file.path)?;
                let (partial, handle) = create_partial(&placement.dir)?;
                file.partial = Some((placement, partial));
                handle
            }
        };
        if kept > 0 { PartSink::resume(handle, &self.key, part.file, span, kept) } else { PartSink::new(handle, &self.key, part.file, span) }
    }
}

/// Adds one manifest entry to `listed`; refused if that goes past `limit`.
fn count(listed: &mut Totals, kind: EntryKind, limit: Option<Totals>) -> Result<(), DiskError> {
    let Some(limit) = limit else { return Ok(()) };
    match kind {
        EntryKind::File { size } => {
            listed.files += 1;
            listed.bytes = listed.bytes.checked_add(size).ok_or(DiskError::OverOffer)?;
        }
        EntryKind::Folder => listed.folders += 1,
    }
    let over = listed.files > limit.files || listed.folders > limit.folders || listed.bytes > limit.bytes;
    if over { Err(DiskError::OverOffer) } else { Ok(()) }
}

impl Drop for IncomingFiles {
    fn drop(&mut self) {
        self.stop();
    }
}
