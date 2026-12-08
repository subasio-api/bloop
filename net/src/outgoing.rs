//! The sending half of a transfer as one run of frames: the sealed manifest, then each file's
//! chunks and end frame, in manifest order. Sans-IO apart from reading the files, so any
//! transport can carry it; [`crate::send_files`] carries it over an iroh connection.
//!
//! Only the file being read is open, one chunk at a time, so memory stays flat for any size;
//! nothing limits the size or number of files.

use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;

use crate::disk_error::DiskError;
use crate::file_key::FileKey;
use crate::file_source::FileSource;
use crate::manifest::ManifestSealer;
use crate::manifest_entry::{Entry, EntryKind};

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

/// Turns a list of files and folders into the frames to send.
pub struct OutgoingFrames {
    key: FileKey,
    items: Vec<Outgoing>,
    /// Each file's entry number and listed size, in order, once the manifest is sealed.
    files: VecDeque<(usize, u64)>,
    manifest: VecDeque<Vec<u8>>,
    current: Option<FileSource>,
}

impl OutgoingFrames {
    /// Lists `items` under `key`. Each file's size is read now and put in the manifest; a file
    /// that has a different size when its turn comes stops the transfer ([`DiskError::Changed`]).
    pub fn new(key: &FileKey, items: Vec<Outgoing>) -> Result<Self, DiskError> {
        let mut sealer = ManifestSealer::new(key);
        let mut manifest = VecDeque::new();
        let mut files = VecDeque::new();
        for (number, item) in items.iter().enumerate() {
            let entry = match item {
                Outgoing::File { source, path } => {
                    let size = fs::metadata(source)?.len();
                    files.push_back((number, size));
                    Entry { path: path.clone(), kind: EntryKind::File { size } }
                }
                Outgoing::Folder { path } => Entry { path: path.clone(), kind: EntryKind::Folder },
            };
            manifest.extend(sealer.add(&entry)?);
        }
        manifest.extend(sealer.finish()?);
        Ok(Self { key: key.clone(), items, files, manifest, current: None })
    }

    /// The next frame to send, or `None` once everything has been.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, DiskError> {
        if let Some(frame) = self.manifest.pop_front() {
            return Ok(Some(frame));
        }
        loop {
            if let Some(source) = self.current.as_mut() {
                if let Some(frame) = source.next_frame()? {
                    return Ok(Some(frame));
                }
                self.current = None;
            }
            let Some((number, size)) = self.files.pop_front() else { return Ok(None) };
            let Outgoing::File { source, .. } = &self.items[number] else { unreachable!("only files are queued") };
            self.current = Some(FileSource::open(source, size, &self.key, number as u64)?);
        }
    }
}
