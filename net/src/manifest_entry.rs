//! One manifest entry, a file or a folder, and its bytes inside the sealed manifest.
//!
//! An entry is `type (1) | size (8, files only) | depth (1) | depth × (length (2) | UTF-8 name)`,
//! all big-endian; type 0 ends the list. Names are checked only for what would make a path
//! ambiguous (empty, `.`, `..`, a separator or NUL); the receiver still cleans them for its own
//! file system before anything is written.

use crate::file_error::FileError;

/// Most folders an entry's path may go down, the name included.
pub const MAX_DEPTH: usize = 64;
/// Longest name in a path, in UTF-8 bytes.
pub const MAX_NAME_LEN: usize = 1024;

pub(crate) const TAG_END: u8 = 0;
const TAG_FILE: u8 = 1;
const TAG_FOLDER: u8 = 2;

/// Whether an entry is a file (and its length) or a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// A file of `size` bytes, sent as the stream with the entry's number.
    File {
        /// Length in bytes.
        size: u64,
    },
    /// A folder, sent so empty ones arrive too. It has no stream.
    Folder,
}

/// A file or folder in a transfer: where it goes, from the transfer's top, and what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Folder names, then the entry's own name.
    pub path: Vec<String>,
    /// File (with its size) or folder.
    pub kind: EntryKind,
}

impl Entry {
    /// A file at `path` of `size` bytes.
    pub fn file(path: &[&str], size: u64) -> Self {
        Self { path: path.iter().map(|name| (*name).to_owned()).collect(), kind: EntryKind::File { size } }
    }

    /// A folder at `path`.
    pub fn folder(path: &[&str]) -> Self {
        Self { path: path.iter().map(|name| (*name).to_owned()).collect(), kind: EntryKind::Folder }
    }
}

pub(crate) enum Item {
    Entry(Entry),
    End,
}

fn check_name(name: &str) -> Result<(), FileError> {
    let bad = name.is_empty()
        || name.len() > MAX_NAME_LEN
        || name == "."
        || name == ".."
        || name.contains(['/', '\\', '\0']);
    if bad { Err(FileError::BadManifest) } else { Ok(()) }
}

fn check_depth(depth: usize) -> Result<(), FileError> {
    if depth == 0 || depth > MAX_DEPTH { Err(FileError::BadManifest) } else { Ok(()) }
}

/// Appends `entry`'s bytes to `out`, or leaves `out` as it was if the entry isn't allowed.
pub(crate) fn encode(entry: &Entry, out: &mut Vec<u8>) -> Result<(), FileError> {
    check_depth(entry.path.len())?;
    entry.path.iter().try_for_each(|name| check_name(name))?;
    match entry.kind {
        EntryKind::File { size } => {
            out.push(TAG_FILE);
            out.extend_from_slice(&size.to_be_bytes());
        }
        EntryKind::Folder => out.push(TAG_FOLDER),
    }
    out.push(entry.path.len() as u8);
    for name in &entry.path {
        out.extend_from_slice(&(name.len() as u16).to_be_bytes());
        out.extend_from_slice(name.as_bytes());
    }
    Ok(())
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let taken = self.bytes.get(self.at..self.at + n)?;
        self.at += n;
        Some(taken)
    }
}

/// Reads the item at the start of `bytes` and how many bytes it used; `None` while it is
/// incomplete.
pub(crate) fn decode(bytes: &[u8]) -> Result<Option<(Item, usize)>, FileError> {
    let mut r = Reader { bytes, at: 0 };
    let Some(&[tag]) = r.take(1) else { return Ok(None) };
    let kind = match tag {
        TAG_END => return Ok(Some((Item::End, 1))),
        TAG_FILE => {
            let Some(size) = r.take(8) else { return Ok(None) };
            EntryKind::File { size: u64::from_be_bytes(size.try_into().expect("8 bytes")) }
        }
        TAG_FOLDER => EntryKind::Folder,
        _ => return Err(FileError::BadManifest),
    };
    let Some(&[depth]) = r.take(1) else { return Ok(None) };
    check_depth(depth.into())?;
    let mut path = Vec::with_capacity(depth.into());
    for _ in 0..depth {
        let Some(&[high, low]) = r.take(2) else { return Ok(None) };
        let len = u16::from_be_bytes([high, low]).into();
        if len == 0 || len > MAX_NAME_LEN {
            return Err(FileError::BadManifest);
        }
        let Some(name) = r.take(len) else { return Ok(None) };
        let name = std::str::from_utf8(name).map_err(|_| FileError::BadManifest)?;
        check_name(name)?;
        path.push(name.to_owned());
    }
    Ok(Some((Item::Entry(Entry { path, kind }), r.at)))
}
