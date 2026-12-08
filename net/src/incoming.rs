//! The receiving half of a transfer: takes the frames [`crate::OutgoingFrames`] makes, in
//! order, and saves the files into a download folder. Sans-IO apart from the disk, so any
//! transport can feed it; [`crate::receive_files`] feeds it from an iroh connection.
//!
//! The manifest comes first, then each file's frames in its order. Only the listing (folders,
//! names and sizes) and the file being written are held, so memory stays flat for any size.
//! Every file keeps a hidden partial name until its end frame checks out ([`FileSink`]); one
//! that doesn't finish is deleted, also when this is dropped.

use std::collections::VecDeque;
use std::path::PathBuf;

use crate::disk_error::DiskError;
use crate::file_error::FileError;
use crate::file_key::FileKey;
use crate::file_sink::FileSink;
use crate::manifest::ManifestOpener;
use crate::manifest_entry::EntryKind;
use crate::placement::Placer;

/// Saves one transfer's files as its frames arrive.
pub struct IncomingFiles {
    key: FileKey,
    placer: Placer,
    manifest: Option<ManifestOpener>,
    /// Files listed and not yet started: entry number, path, size.
    waiting: VecDeque<(u64, Vec<String>, u64)>,
    current: Option<FileSink>,
    saved: Vec<PathBuf>,
    stopped: bool,
}

impl IncomingFiles {
    /// Saves into `root` (the download folder, which must exist) under the transfer key `key`.
    pub fn new(root: impl Into<PathBuf>, key: &FileKey) -> Self {
        Self {
            key: key.clone(),
            placer: Placer::new(root),
            manifest: Some(ManifestOpener::new(key)),
            waiting: VecDeque::new(),
            current: None,
            saved: Vec::new(),
            stopped: false,
        }
    }

    /// Where each file was saved, in manifest order, so far.
    pub fn saved(&self) -> &[PathBuf] {
        &self.saved
    }

    /// True once the manifest is in and every file in it is saved.
    pub fn is_complete(&self) -> bool {
        self.manifest.is_none() && self.current.is_none() && self.waiting.is_empty()
    }

    /// Takes the next frame. Frames come over an ordered, reliable stream, so any error ends
    /// the transfer: the file being written is deleted and every later frame is refused.
    pub fn write(&mut self, frame: &[u8]) -> Result<(), DiskError> {
        if self.stopped {
            return Err(DiskError::Stopped);
        }
        let result = self.take(frame);
        if result.is_err() {
            self.stopped = true;
            self.drop_current();
        }
        result
    }

    /// The files saved, once the stream ended; [`FileError::Truncated`] if it ended early (the
    /// unfinished file is deleted, the ones before it stay).
    pub fn finish(mut self) -> Result<Vec<PathBuf>, DiskError> {
        if self.stopped {
            return Err(DiskError::Stopped);
        }
        if !self.is_complete() {
            return Err(FileError::Truncated.into());
        }
        Ok(std::mem::take(&mut self.saved))
    }

    fn take(&mut self, frame: &[u8]) -> Result<(), DiskError> {
        if let Some(manifest) = self.manifest.as_mut() {
            for (number, entry) in manifest.open(frame)? {
                match entry.kind {
                    EntryKind::File { size } => self.waiting.push_back((number, entry.path, size)),
                    EntryKind::Folder => drop(self.placer.make_folder(&entry.path)?),
                }
            }
            if manifest.is_complete() {
                self.manifest = None;
                self.start_next()?;
            }
            return Ok(());
        }
        let sink = self.current.as_mut().ok_or(FileError::AfterEnd)?;
        if let Some(path) = sink.write(frame)? {
            self.saved.push(path);
            self.current = None;
            self.start_next()?;
        }
        Ok(())
    }

    /// Opens the next listed file for writing.
    fn start_next(&mut self) -> Result<(), DiskError> {
        if let Some((number, path, size)) = self.waiting.pop_front() {
            let placement = self.placer.place_file(&path)?;
            self.current = Some(FileSink::create(placement, number, size, &self.key)?);
        }
        Ok(())
    }

    /// Deletes the partial file being written, if any. Best effort: a file that can't be
    /// deleted keeps its hidden partial name, so it never shows as a finished file.
    fn drop_current(&mut self) {
        if let Some(sink) = self.current.take() {
            if let Err(e) = sink.discard() {
                tracing::warn!("couldn't delete a partial file: {e}");
            }
        }
    }
}

impl Drop for IncomingFiles {
    fn drop(&mut self) {
        self.drop_current();
    }
}
