//! Folders picked or dropped in the app (item 29): the webview asks for the files inside one, so
//! each can go app to app on its own and keep the folders it sat in, and so a file that has to go
//! the old way (or wait in the outbox) still knows its place. Only a folder the person picked or
//! dropped is listed, and the files found are then allowed like picked ones.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::picked::Picked;

/// One file inside a picked folder.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    /// Absolute path on this computer.
    pub path: String,
    /// Where it sits, from the picked folder's own name down, with `/`: `Trip/day 1/a.jpg`.
    pub relative: String,
    pub size: u64,
}

/// Deepest folder walked, as the file layer's limit on a manifest path.
const MAX_DEPTH: usize = 63;

/// The files inside the picked folder `folder`, in a stable order, and allows each one to be
/// offered, hashed and read. Links are not followed, and anything that is neither a file nor a
/// folder is left out; what can't be read is skipped so the rest still goes.
pub fn list_picked(picked: &Picked, folder: &str) -> Result<Vec<Listed>, String> {
    let root = PathBuf::from(folder);
    if !picked.contains(&root) {
        return Err(format!("not picked: {}", root.display()));
    }
    if !std::fs::metadata(&root).map_err(|e| e.to_string())?.is_dir() {
        return Err(format!("not a folder: {}", root.display()));
    }
    let top = root.file_name().and_then(|name| name.to_str()).ok_or("this folder has no usable name")?.to_owned();
    let mut found = Vec::new();
    walk(&root, &top, 1, &mut found);
    picked.allow(found.iter().map(|file| PathBuf::from(&file.path)));
    Ok(found)
}

fn walk(dir: &Path, relative: &str, depth: usize, out: &mut Vec<Listed>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = read.filter_map(Result::ok).collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        // `file_type` does not follow links: a link is neither, and stays out.
        let Ok(kind) = entry.file_type() else { continue };
        let here = format!("{relative}/{name}");
        if kind.is_dir() {
            if depth < MAX_DEPTH {
                walk(&entry.path(), &here, depth + 1, out);
            }
        } else if kind.is_file() {
            let Ok(info) = entry.metadata() else { continue };
            out.push(Listed { path: entry.path().display().to_string(), relative: here, size: info.len() });
        }
    }
}

/// `into` (a folder path from a sender, like `Trip/day 1`) below `base`, if it cannot leave it:
/// no empty, `.` or `..` part, no absolute path, drive, backslash or control character, as
/// `folderParts` in the webview and `filelayer/src/manifest_entry.rs` refuse. An unsafe path is
/// refused whole, never cleaned into another one.
pub fn below(base: &Path, into: &str) -> Result<PathBuf, String> {
    let parts: Vec<&str> = into.split('/').collect();
    let bad = into.starts_with('/')
        || into.contains('\\')
        || into.as_bytes().get(1) == Some(&b':')
        || parts.len() > MAX_DEPTH
        || parts.iter().any(|p| p.is_empty() || *p == "." || *p == ".." || p.len() > 255 || p.chars().any(char::is_control));
    if bad {
        return Err(format!("not a safe folder: {into}"));
    }
    Ok(parts.iter().fold(base.to_path_buf(), |dir, part| dir.join(part)))
}

#[cfg(test)]
mod tests {
    use super::super::tests::TempDir;
    use super::*;

    #[test]
    fn lists_only_a_picked_folder_and_allows_what_is_in_it() {
        let dir = TempDir::new("folder-list");
        let trip = dir.0.join("Trip");
        std::fs::create_dir_all(trip.join("day 1").join("deep")).unwrap();
        std::fs::write(trip.join("b.txt"), b"bb").unwrap();
        std::fs::write(trip.join("day 1").join("a.jpg"), b"a").unwrap();
        std::fs::write(trip.join("day 1").join("deep").join("c.bin"), vec![1u8; 70_000]).unwrap();
        std::fs::create_dir_all(trip.join("empty")).unwrap();
        std::fs::write(dir.0.join("secret.txt"), b"no").unwrap();
        let picked = Picked::default();
        let named = trip.display().to_string();

        assert!(list_picked(&picked, &named).unwrap_err().starts_with("not picked"));
        picked.allow([trip.clone(), dir.0.join("secret.txt")]);
        assert!(list_picked(&picked, &dir.0.join("secret.txt").display().to_string()).unwrap_err().starts_with("not a folder"));

        let files = list_picked(&picked, &named).unwrap();
        let seen: Vec<(&str, u64)> = files.iter().map(|f| (f.relative.as_str(), f.size)).collect();
        assert_eq!(seen, [("Trip/b.txt", 2), ("Trip/day 1/a.jpg", 1), ("Trip/day 1/deep/c.bin", 70_000)]);
        for file in &files {
            assert!(picked.contains(Path::new(&file.path)), "{} is now allowed", file.path);
        }
        assert!(!picked.contains(&dir.0.join("Trip").join("empty")), "only files are allowed");
    }

    #[test]
    fn a_folder_path_from_a_sender_cannot_leave_the_save_folder() {
        let base = Path::new("Downloads");
        assert_eq!(below(base, "Trip/day 1").unwrap(), base.join("Trip").join("day 1"));
        for bad in ["", "/etc", "..", "Trip/../x", "a//b", "C:/x", "C:", "a\\b", "./a", "a/\u{7}"] {
            assert!(below(base, bad).is_err(), "{bad:?} refused");
        }
        assert!(below(base, &vec!["d"; 64].join("/")).is_err(), "too deep");
        assert!(below(base, &vec!["d"; 63].join("/")).is_ok());
    }
}
