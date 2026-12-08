//! The encrypted manifest: every file's and folder's name, size and place in the transfer,
//! sealed as its own chunk stream under the transfer key (`docs/connectivity.md`, "File layer").
//!
//! It uses the same frames as a file, under a key and associated data no file shares, so it gets
//! the same checks: changed, moved, repeated or missing frames are refused, and it is complete
//! only once its end frame opens. The listing is padded with zeros to a multiple of
//! [`MANIFEST_PAD`] bytes, so frame lengths say little about how long the names are. Entries are
//! written and read one at a time, so a transfer of any number of files needs no more memory
//! than one chunk. Entry `n` (from 0, folders counted) is the file sent as stream `n`.

use crate::chunk_progress::Progress;
use crate::chunks::{CHUNK_LEN, Frame, Opener, Sealer};
use crate::file_error::FileError;
use crate::file_key::{FileKey, Stream, Suite};
use crate::manifest_entry::{Entry, Item, TAG_END, decode, encode};

/// The manifest's plain length is rounded up to a multiple of this.
pub const MANIFEST_PAD: usize = 4096;

/// Writes a transfer's manifest, entry by entry, as sealed frames.
pub struct ManifestSealer {
    sealer: Sealer,
    pending: Vec<u8>,
    written: u64,
    entries: u64,
}

impl ManifestSealer {
    /// A manifest under `key`, with this CPU's best cipher.
    pub fn new(key: &FileKey) -> Self {
        Self::with_suite(key, Suite::for_this_cpu())
    }

    /// The same with a chosen cipher.
    pub fn with_suite(key: &FileKey, suite: Suite) -> Self {
        let progress = Progress::new(Stream::Manifest);
        let sealer = Sealer::for_stream(key, Stream::Manifest, suite, progress);
        Self { sealer, pending: Vec::new(), written: 0, entries: 0 }
    }

    /// Adds the next entry and returns the frames now ready to send (often none). Its number,
    /// the stream a file's bytes go in, is the count of entries added before it.
    pub fn add(&mut self, entry: &Entry) -> Result<Vec<Vec<u8>>, FileError> {
        encode(entry, &mut self.pending)?;
        self.entries += 1;
        self.seal_pending(false)
    }

    /// Entries added so far.
    pub fn entries(&self) -> u64 {
        self.entries
    }

    /// Ends the list, pads it and returns the last frames, the end frame last.
    pub fn finish(mut self) -> Result<Vec<Vec<u8>>, FileError> {
        self.pending.push(TAG_END);
        let pad = MANIFEST_PAD as u64;
        let total = self.written + self.pending.len() as u64;
        let padding = ((pad - total % pad) % pad) as usize;
        self.pending.resize(self.pending.len() + padding, 0);
        let mut frames = self.seal_pending(true)?;
        frames.push(self.sealer.finish()?.0);
        Ok(frames)
    }

    /// Seals every full chunk waiting, and with `all` the short rest too.
    fn seal_pending(&mut self, all: bool) -> Result<Vec<Vec<u8>>, FileError> {
        let mut frames = Vec::new();
        let mut start = 0;
        while self.pending.len() - start >= CHUNK_LEN || (all && start < self.pending.len()) {
            let end = (start + CHUNK_LEN).min(self.pending.len());
            frames.push(self.sealer.seal_chunk(&self.pending[start..end])?);
            start = end;
        }
        self.pending.drain(..start);
        self.written += start as u64;
        Ok(frames)
    }
}

/// Reads a transfer's manifest from its frames, in order.
pub struct ManifestOpener {
    opener: Opener,
    pending: Vec<u8>,
    next: u64,
    listed: bool,
    complete: bool,
    broken: bool,
}

impl ManifestOpener {
    /// Reads a manifest sealed under `key`.
    pub fn new(key: &FileKey) -> Self {
        Self {
            opener: Opener::for_stream(key, Progress::new(Stream::Manifest)),
            pending: Vec::new(),
            next: 0,
            listed: false,
            complete: false,
            broken: false,
        }
    }

    /// Opens the next frame and returns the entries it finished, each with its number. A frame
    /// that doesn't open changes nothing; an entry the format doesn't allow ends the manifest
    /// ([`FileError::BadManifest`] from then on), since only the key holder could have sealed it.
    pub fn open(&mut self, frame: &[u8]) -> Result<Vec<(u64, Entry)>, FileError> {
        if self.broken {
            return Err(FileError::BadManifest);
        }
        let read = match self.opener.open(frame)? {
            Frame::Chunk(chunk) => self.read(&chunk.data),
            Frame::End(_) if self.listed => {
                self.complete = true;
                Ok(Vec::new())
            }
            Frame::End(_) => Err(FileError::BadManifest),
        };
        self.broken = read.is_err();
        read
    }

    /// True once the end frame has opened after a complete listing.
    pub fn is_complete(&self) -> bool {
        self.complete && !self.broken
    }

    /// The number of entries, once the whole manifest has opened.
    pub fn finish(self) -> Result<u64, FileError> {
        if self.broken {
            Err(FileError::BadManifest)
        } else if !self.complete {
            Err(FileError::Truncated)
        } else {
            Ok(self.next)
        }
    }

    fn read(&mut self, data: &[u8]) -> Result<Vec<(u64, Entry)>, FileError> {
        if self.listed {
            return if data.iter().all(|&b| b == 0) { Ok(Vec::new()) } else { Err(FileError::BadManifest) };
        }
        self.pending.extend_from_slice(data);
        let mut used = 0;
        let mut entries = Vec::new();
        while let Some((item, len)) = decode(&self.pending[used..])? {
            used += len;
            match item {
                Item::Entry(entry) => {
                    entries.push((self.next, entry));
                    self.next += 1;
                }
                Item::End => {
                    if self.pending[used..].iter().any(|&b| b != 0) {
                        return Err(FileError::BadManifest);
                    }
                    self.listed = true;
                    self.pending = Vec::new();
                    return Ok(entries);
                }
            }
        }
        self.pending.drain(..used);
        Ok(entries)
    }
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
