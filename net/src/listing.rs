//! Turning the paths a person picked (files and folders) into the items of a transfer, with a
//! count of what they hold. Reads only names and sizes, never file contents.

use std::fs;
use std::path::{Path, PathBuf};

use crate::disk_error::DiskError;
use crate::outgoing::Outgoing;

/// What a transfer holds, for asking the other side and showing progress.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// Files, in all folders.
    pub files: u64,
    /// Folders, including the picked ones.
    pub folders: u64,
    /// Bytes in all the files.
    pub bytes: u64,
}

/// The items for sending `paths`: each picked file arrives under its own name, each picked
/// folder with everything in it (empty folders too), in a stable order. Symbolic links and other
/// special entries are left out, so a folder can't lead outside itself or loop. A picked path
/// that is missing or names no file or folder fails the whole listing.
pub fn list_paths(paths: &[PathBuf]) -> Result<(Vec<Outgoing>, Totals), DiskError> {
    let mut items = Vec::new();
    let mut totals = Totals::default();
    for path in paths {
        let info = fs::metadata(path)?;
        let name = name_of(path)?;
        if info.is_file() {
            push_file(&mut items, &mut totals, path.clone(), vec![name], info.len());
        } else if info.is_dir() {
            list_folder(&mut items, &mut totals, path, vec![name])?;
        } else {
            return Err(DiskError::BadPath);
        }
    }
    Ok((items, totals))
}

fn push_file(items: &mut Vec<Outgoing>, totals: &mut Totals, source: PathBuf, path: Vec<String>, size: u64) {
    totals.files += 1;
    totals.bytes += size;
    items.push(Outgoing::File { source, path });
}

/// The folder at `dir`, arriving as `path`, and everything below it: each folder, then its files
/// by name, then its folders by name, depth first.
fn list_folder(items: &mut Vec<Outgoing>, totals: &mut Totals, dir: &Path, path: Vec<String>) -> Result<(), DiskError> {
    let mut stack = vec![(dir.to_path_buf(), path)];
    while let Some((dir, path)) = stack.pop() {
        totals.folders += 1;
        items.push(Outgoing::Folder { path: path.clone() });
        let mut entries = fs::read_dir(&dir)?.collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        let mut folders = Vec::new();
        for entry in entries {
            // Not followed: the entry's own type, so a link is a link.
            let kind = entry.file_type()?;
            let mut inner = path.clone();
            inner.push(entry.file_name().to_string_lossy().into_owned());
            if kind.is_file() {
                let size = entry.metadata()?.len();
                push_file(items, totals, entry.path(), inner, size);
            } else if kind.is_dir() {
                folders.push((entry.path(), inner));
            }
        }
        // Popped in name order.
        stack.extend(folders.into_iter().rev());
    }
    Ok(())
}

/// The last piece of a picked path, which names it on the other side.
fn name_of(path: &Path) -> Result<String, DiskError> {
    let name = path.file_name().ok_or(DiskError::BadPath)?;
    Ok(name.to_string_lossy().into_owned())
}
