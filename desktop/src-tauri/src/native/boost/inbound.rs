//! Files a phone uploads through LAN Boost. The micro-app sends a transfer's sealed manifest,
//! then each file's sealed frames as separate requests, a few at a time. Frames may arrive out
//! of order, so each file keeps a small window of early ones and writes them strictly in order
//! through [`FileSink`] (a hidden partial file, checked whole, then put in place, never over
//! another file). A frame that doesn't open under the transfer's key fails that file: nothing
//! forged is ever written under a real name.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use bloop_net::{CHUNK_LEN, DiskError, EntryKind, FileError, FileKey, FileSink, ManifestOpener, Placer};

/// Frames a file may run ahead of the next one it can write (16 MiB of chunks).
pub const WINDOW: u64 = 16;

/// What became of one uploaded frame.
#[derive(Debug, PartialEq, Eq)]
pub enum Taken {
    /// Written, or held until the frames before it come.
    Kept,
    /// Already had it.
    Again,
    /// The file is complete and saved here.
    Saved(PathBuf),
}

/// Why a frame was turned away, with the HTTP status the server answers.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// No such file in this transfer, or an index past its end (404).
    Unknown,
    /// Too far ahead of what is written; send it again shortly (503).
    Busy,
    /// It didn't open, so the file failed (400); or it failed earlier (410).
    Forged,
    Failed,
    /// The disk refused (500).
    Disk(String),
}

struct Incoming {
    name: String,
    path: Vec<String>,
    size: u64,
    /// Frames in the file: its chunks and the end frame.
    frames: u64,
    next: u64,
    early: BTreeMap<u64, Vec<u8>>,
    sink: Option<FileSink>,
    state: State,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Open,
    Saved,
    Failed,
}

/// One upload: its key, where its files go, and each file's progress.
pub struct Inbound {
    key: FileKey,
    placer: Mutex<Placer>,
    files: HashMap<u64, Mutex<Incoming>>,
}

impl Inbound {
    /// Opens the sealed manifest (`frames`, in order) and makes its folders in `root`.
    pub fn open(key: FileKey, frames: &[Vec<u8>], root: &Path) -> Result<Self, String> {
        let mut opener = ManifestOpener::new(&key);
        let mut entries = Vec::new();
        for frame in frames {
            entries.extend(opener.open(frame).map_err(|e| format!("manifest: {e:?}"))?);
        }
        if !opener.is_complete() {
            return Err("manifest: cut short".into());
        }
        let mut placer = Placer::new(root);
        let mut files = HashMap::new();
        for (number, entry) in entries {
            match entry.kind {
                EntryKind::Folder => {
                    placer.make_folder(&entry.path).map_err(|e| e.to_string())?;
                }
                EntryKind::File { size } => {
                    let name = entry.path.last().cloned().unwrap_or_default();
                    let frames = size.div_ceil(CHUNK_LEN as u64) + 1;
                    let file = Incoming { name, path: entry.path, size, frames, next: 0, early: BTreeMap::new(), sink: None, state: State::Open };
                    files.insert(number, Mutex::new(file));
                }
            }
        }
        Ok(Self { key, placer: Mutex::new(placer), files })
    }

    /// Takes frame `index` of file `number`. Blocks on the disk: call it off the async threads.
    pub fn take(&self, number: u64, index: u64, frame: Vec<u8>) -> Result<Taken, Refused> {
        let file = self.files.get(&number).ok_or(Refused::Unknown)?;
        let mut file = file.lock().unwrap_or_else(PoisonError::into_inner);
        match file.state {
            State::Saved => return Ok(Taken::Again),
            State::Failed => return Err(Refused::Failed),
            State::Open => {}
        }
        if index >= file.frames {
            return Err(Refused::Unknown);
        }
        if index < file.next || file.early.contains_key(&index) {
            return Ok(Taken::Again);
        }
        if index >= file.next + WINDOW {
            return Err(Refused::Busy);
        }
        file.early.insert(index, frame);
        let result = self.write_ready(number, &mut file);
        if result.is_err() {
            file.state = State::Failed;
            file.early.clear();
            if let Some(sink) = file.sink.take() {
                let _ = sink.discard();
            }
        }
        result
    }

    fn write_ready(&self, number: u64, file: &mut Incoming) -> Result<Taken, Refused> {
        while let Some(frame) = file.early.remove(&file.next) {
            if file.sink.is_none() {
                let placement = self.placer.lock().unwrap_or_else(PoisonError::into_inner).place_file(&file.path).map_err(disk)?;
                file.sink = Some(FileSink::create(placement, number, file.size, &self.key).map_err(disk)?);
            }
            let sink = file.sink.as_mut().expect("made above");
            match sink.write(&frame) {
                Ok(None) => file.next += 1,
                Ok(Some(saved)) => {
                    file.next += 1;
                    file.sink = None;
                    file.state = State::Saved;
                    return Ok(Taken::Saved(saved));
                }
                Err(DiskError::File(_) | DiskError::WrongSize) => return Err(Refused::Forged),
                Err(e) => return Err(disk(e)),
            }
        }
        Ok(Taken::Kept)
    }

    /// The file's name as sent (for the screen).
    pub fn name(&self, number: u64) -> Option<String> {
        self.files.get(&number).map(|f| f.lock().unwrap_or_else(PoisonError::into_inner).name.clone())
    }

    /// Deletes what isn't finished, and the folders this upload made that stayed empty.
    pub fn discard(&self) {
        for file in self.files.values() {
            let mut file = file.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(sink) = file.sink.take() {
                let _ = sink.discard();
            }
            file.early.clear();
        }
        self.placer.lock().unwrap_or_else(PoisonError::into_inner).prune_empty();
    }
}

fn disk(error: DiskError) -> Refused {
    match error {
        DiskError::File(FileError::Refused | FileError::Malformed) => Refused::Forged,
        other => Refused::Disk(other.to_string()),
    }
}
