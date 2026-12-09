//! The sending half of a transfer: the sealed manifest, then every file cut into parts
//! ([`crate::Part`]), handed out one at a time so several connections can each take the next.
//! Sans-IO apart from reading the files, so any transport can carry it; [`crate::send_files`]
//! carries it over iroh connections.
//!
//! Only the files being read are open, one chunk at a time each, so memory stays flat for any
//! size; nothing limits the size or number of files.

use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;

use crate::chunks::CHUNK_LEN;
use crate::disk_error::DiskError;
use crate::file_key::FileKey;
use crate::file_source::FileSource;
use crate::manifest::ManifestSealer;
use crate::manifest_entry::{Entry, EntryKind};
use crate::part::{Part, part_count};
use crate::resume::{Have, Kept};

/// One file or folder to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outgoing {
    /// The file at `source`, arriving at `path` (folder names, then its name).
    File {
        /// Where it is read from on this device.
        source: PathBuf,
        /// Where it goes on the other side, inside the download folder.
        path: Vec<String>,
    },
    /// A folder, so empty ones arrive too.
    Folder {
        /// Folder names down to this one.
        path: Vec<String>,
    },
}

impl Outgoing {
    /// The file at `source`, arriving as `path`.
    pub fn file(source: impl Into<PathBuf>, path: &[&str]) -> Self {
        Self::File { source: source.into(), path: owned(path) }
    }

    /// The folder `path`.
    pub fn folder(path: &[&str]) -> Self {
        Self::Folder { path: owned(path) }
    }
}

fn owned(path: &[&str]) -> Vec<String> {
    path.iter().map(|name| (*name).to_owned()).collect()
}

/// A listed file still to send, or being sent.
struct Listed {
    source: PathBuf,
    number: u64,
    size: u64,
    next_part: u64,
}

/// A transfer's files and folders, listed and ready to send part by part.
pub struct OutgoingFiles {
    manifest: Vec<Vec<u8>>,
    files: VecDeque<Listed>,
    count: u64,
    /// What a resuming receiver already has.
    have: Have,
}

impl OutgoingFiles {
    /// Lists `items` under `key`. Each file's size is read now and put in the manifest; a file
    /// that has a different size when its turn comes stops the transfer ([`DiskError::Changed`]).
    pub fn new(key: &FileKey, items: Vec<Outgoing>) -> Result<Self, DiskError> {
        let mut sealer = ManifestSealer::new(key);
        let mut manifest = Vec::new();
        let mut files = VecDeque::new();
        for (number, item) in items.into_iter().enumerate() {
            let entry = match item {
                Outgoing::File { source, path } => {
                    let size = fs::metadata(&source)?.len();
                    files.push_back(Listed { source, number: number as u64, size, next_part: 0 });
                    Entry { path, kind: EntryKind::File { size } }
                }
                Outgoing::Folder { path } => Entry { path, kind: EntryKind::Folder },
            };
            manifest.extend(sealer.add(&entry)?);
        }
        manifest.extend(sealer.finish()?);
        Ok(Self { manifest, count: files.len() as u64, files, have: Have::new() })
    }

    /// For a receiver picking a paused transfer back up: it has the manifest already, so none is
    /// sent; parts it has whole are skipped and the others start at their kept chunk. Returns the
    /// file bytes it already has.
    pub fn resume(&mut self, have: Have) -> u64 {
        self.manifest.clear();
        let bytes = self.files.iter().map(|file| have.bytes_of(file.number, file.size)).sum();
        self.have = have;
        bytes
    }

    /// How many files are listed.
    pub fn file_count(&self) -> u64 {
        self.count
    }

    /// The sealed manifest's frames, to send first (on one connection only); empty after the
    /// first call.
    pub fn take_manifest(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.manifest)
    }

    /// The next part to send, in manifest order, or `None` once every part has been handed out.
    pub fn next_part(&mut self) -> Option<NextPart> {
        loop {
            let file = self.files.front_mut()?;
            let part = Part { file: file.number, index: file.next_part };
            let (source, size) = (file.source.clone(), file.size);
            file.next_part += 1;
            if file.next_part == part_count(file.size) {
                self.files.pop_front();
            }
            let kept = match self.have.get(part) {
                Some(Kept::Done) => continue,
                Some(Kept::Chunks(kept)) => kept,
                None => 0,
            };
            return Some(NextPart { source, size, part, kept });
        }
    }
}

/// One part to send.
pub struct NextPart {
    source: PathBuf,
    size: u64,
    /// Which part of which file.
    pub part: Part,
    /// Chunks of it the receiver already has.
    kept: u64,
}

impl NextPart {
    /// Opens the file to read and seal this part, after the chunks the receiver kept.
    pub fn open(&self, key: &FileKey) -> Result<FileSource, DiskError> {
        let span = self.part.span(self.size).expect("only listed parts are handed out");
        if self.kept.saturating_mul(CHUNK_LEN as u64) > span.end - span.start {
            return Err(DiskError::BadResume);
        }
        FileSource::part(&self.source, self.size, key, self.part.file, span, span.first + self.kept)
    }
}
