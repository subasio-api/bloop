//! Saving a received file straight to disk, chunk by chunk.
//!
//! Bytes go to a hidden partial file with a random name (`.bloop-<random>.part`) next to where
//! the file belongs, so an unfinished file never shows under its real name, and the name says
//! nothing about it. Only once the end frame has checked the whole file is it synced and put in
//! place, never over an existing file: a hard link that fails if the name is taken (atomic on
//! NTFS, APFS, ext4 and the like), then trying `name (1)`, `name (2)`... On file systems without
//! hard links (FAT, exFAT) the name is checked just before a rename, so only another program on
//! this device could slip in between; the sender can't.

use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use bloop_file_layer::{CHUNK_LEN, FileError, FileKey};

use crate::disk_error::DiskError;
use crate::part::Span;
use crate::part_sink::PartSink;
use crate::placement::{MAX_TRIES, Placement};
use crate::safe_name::numbered;

/// Saves one file of a transfer, sent whole.
pub struct FileSink {
    placement: Placement,
    partial: PathBuf,
    sink: Option<PartSink>,
}

impl FileSink {
    /// Starts saving entry `number`, a file of `size` bytes, at `placement`.
    pub fn create(placement: Placement, number: u64, size: u64, key: &FileKey) -> Result<Self, DiskError> {
        let (partial, file) = create_partial(&placement.dir)?;
        match PartSink::new(file, key, number, Span::whole(size)) {
            Ok(sink) => Ok(Self { placement, partial, sink: Some(sink) }),
            Err(e) => {
                let _ = remove_partial(&partial);
                Err(e)
            }
        }
    }

    /// Picks up the partial file of an earlier try: keeps its full chunks (hashed again from
    /// disk, so a changed byte fails the end check) and drops the rest. The sender resumes from
    /// [`FileSink::next_index`].
    pub fn resume(placement: Placement, partial: PathBuf, number: u64, size: u64, key: &FileKey) -> Result<Self, DiskError> {
        let file = OpenOptions::new().read(true).write(true).open(&partial)?;
        let full = file.metadata()?.len().min(size) / CHUNK_LEN as u64;
        file.set_len(full * CHUNK_LEN as u64)?;
        let sink = PartSink::resume(file, key, number, Span::whole(size), full)?;
        Ok(Self { placement, partial, sink: Some(sink) })
    }

    /// The partial file, to keep for resuming after a restart.
    pub fn partial_path(&self) -> &Path {
        &self.partial
    }

    /// The chunk to ask the sender for next.
    pub fn next_index(&self) -> u64 {
        self.sink.as_ref().map_or(0, PartSink::next_index)
    }

    /// Writes the next frame. Returns where the file was saved once it is complete and checked.
    /// A frame that doesn't open changes nothing; after any other error the file can only be
    /// resumed or discarded.
    pub fn write(&mut self, frame: &[u8]) -> Result<Option<PathBuf>, DiskError> {
        let sink = self.sink.as_mut().ok_or(FileError::AfterEnd)?;
        let Some(file) = sink.write(frame)? else { return Ok(None) };
        self.sink = None;
        // Once per file, data only: its times needn't reach the disk first.
        file.sync_data()?;
        drop(file);
        put_in_place(&self.partial, &self.placement).map(Some)
    }

    /// Stops and deletes the partial file.
    pub fn discard(mut self) -> Result<(), DiskError> {
        drop(self.sink.take());
        remove_partial(&self.partial)
    }
}

/// Makes a new, empty partial file with a random name in `dir`, open for writing.
pub(crate) fn create_partial(dir: &Path) -> Result<(PathBuf, File), DiskError> {
    for _ in 0..16 {
        let partial = dir.join(partial_name()?);
        match OpenOptions::new().write(true).create_new(true).open(&partial) {
            Ok(file) => return Ok((partial, file)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(DiskError::NoFreeName)
}

/// Deletes a partial file; one already gone is fine.
pub(crate) fn remove_partial(partial: &Path) -> Result<(), DiskError> {
    match fs::remove_file(partial) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

fn partial_name() -> Result<String, DiskError> {
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).map_err(|_| DiskError::File(crate::FileError::Random))?;
    let hex: String = random.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!(".bloop-{hex}.part"))
}

/// Gives the finished partial file its real name, or the first free numbered one.
pub(crate) fn put_in_place(partial: &Path, placement: &Placement) -> Result<PathBuf, DiskError> {
    for n in 0..MAX_TRIES {
        let target = placement.dir.join(numbered(&placement.name, n, true));
        match fs::hard_link(partial, &target) {
            Ok(()) => {
                fs::remove_file(partial)?;
                return Ok(target);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            // No hard links here: check, then rename.
            Err(_) => match fs::symlink_metadata(&target) {
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    fs::rename(partial, &target)?;
                    return Ok(target);
                }
                Err(e) => return Err(e.into()),
                Ok(_) => continue,
            },
        }
    }
    Err(DiskError::NoFreeName)
}
