//! Reading a picked file for the webview, so it can still go the old way (sealed chunks through
//! the room's encrypted channel) to a device that isn't the app, or when iroh can't connect: its
//! BLAKE3 hash for the offer, then one piece at a time. Only files the person picked or dropped
//! can be read, as with offers, so a page in the webview can't read anything else.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::picked::Picked;

/// The most one read hands back (the old path's chunks are 256 KiB at most).
pub const MAX_PIECE: u64 = 1 << 20;

/// The picked file at `path`, or why it can't be read.
pub fn picked_file(picked: &Picked, path: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path);
    if !picked.contains(&path) {
        return Err(format!("not picked: {}", path.display()));
    }
    if !std::fs::metadata(&path).map_err(|e| e.to_string())?.is_file() {
        return Err(format!("not a file: {}", path.display()));
    }
    Ok(path)
}

/// What a picked or dropped path is, for listing it before it is sent.
#[derive(serde::Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PickedInfo {
    /// A file's size in bytes; 0 for a folder.
    pub size: u64,
    pub is_directory: bool,
}

/// What the picked path `path` is. The webview has no file system access of its own, so this is
/// how it learns a picked file's size; nothing that wasn't picked or dropped is answered.
pub fn stat_picked(picked: &Picked, path: &str) -> Result<PickedInfo, String> {
    let path = PathBuf::from(path);
    if !picked.contains(&path) {
        return Err(format!("not picked: {}", path.display()));
    }
    let info = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    Ok(PickedInfo { size: if info.is_dir() { 0 } else { info.len() }, is_directory: info.is_dir() })
}

/// The file's BLAKE3 hash in lowercase hex, as the webview's own hash of a `File` gives it.
pub fn hash_file(picked: &Picked, path: &str) -> Result<String, String> {
    hash_path(&picked_file(picked, path)?)
}

/// [`hash_file`] for a path already checked with [`picked_file`] (so it can run on another thread).
pub fn hash_path(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(file).map_err(|e| e.to_string())?;
    Ok(hasher.finalize().to_hex().to_string())
}

/// Up to `len` bytes (at most [`MAX_PIECE`]) from `offset`; fewer only at the end of the file.
pub fn read_piece(picked: &Picked, path: &str, offset: u64, len: u64) -> Result<Vec<u8>, String> {
    read_path(&picked_file(picked, path)?, offset, len)
}

/// [`read_piece`] for a path already checked with [`picked_file`] (so it can run on another thread).
pub fn read_path(path: &Path, offset: u64, len: u64) -> Result<Vec<u8>, String> {
    if len > MAX_PIECE {
        return Err(format!("at most {MAX_PIECE} bytes at a time"));
    }
    read_at(path, offset, len).map_err(|e| e.to_string())
}

fn read_at(path: &Path, offset: u64, len: u64) -> std::io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut out = Vec::with_capacity(len as usize);
    file.take(len).read_to_end(&mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// A file in a `bloop-…` temp folder (found by `npm run clean:temp`), removed on drop.
    struct Temp(PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp() -> Temp {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("bloop-desktop-read-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }

    #[test]
    fn reads_and_hashes_only_picked_files() {
        let dir = temp();
        let file = dir.0.join("a.bin");
        let bytes: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&file, &bytes).unwrap();
        let path = file.display().to_string();
        let picked = Picked::default();

        assert!(hash_file(&picked, &path).unwrap_err().starts_with("not picked"));
        assert!(read_piece(&picked, &path, 0, 10).unwrap_err().starts_with("not picked"));

        picked.allow([file.clone(), dir.0.clone()]);
        assert_eq!(hash_file(&picked, &path).unwrap(), blake3::hash(&bytes).to_hex().to_string());
        assert_eq!(read_piece(&picked, &path, 0, 10).unwrap(), bytes[..10]);
        assert_eq!(read_piece(&picked, &path, 1_000_000, MAX_PIECE).unwrap(), bytes[1_000_000..1_000_000 + MAX_PIECE as usize]);
        assert_eq!(read_piece(&picked, &path, 2_999_990, 100).unwrap(), bytes[2_999_990..], "short at the end");
        assert!(read_piece(&picked, &path, 3_000_000, 100).unwrap().is_empty(), "nothing past the end");
        assert!(read_piece(&picked, &path, 0, MAX_PIECE + 1).is_err(), "too much at once");

        // A picked folder isn't a file, and nothing inside it was picked.
        let folder = dir.0.display().to_string();
        assert!(hash_file(&picked, &folder).unwrap_err().starts_with("not a file"));
        std::fs::write(dir.0.join("inside.txt"), b"secret").unwrap();
        let inside = dir.0.join("inside.txt").display().to_string();
        assert!(read_piece(&picked, &inside, 0, 6).is_err());
    }

    #[test]
    fn describes_only_picked_paths() {
        let dir = temp();
        let file = dir.0.join("a.bin");
        std::fs::write(&file, [7u8; 1234]).unwrap();
        std::fs::write(dir.0.join("secret.txt"), b"secret").unwrap();
        let picked = Picked::default();
        let (path, folder) = (file.display().to_string(), dir.0.display().to_string());
        assert!(stat_picked(&picked, &path).unwrap_err().starts_with("not picked"));

        picked.allow([file.clone(), dir.0.clone()]);
        assert_eq!(stat_picked(&picked, &path), Ok(PickedInfo { size: 1234, is_directory: false }));
        assert_eq!(stat_picked(&picked, &folder), Ok(PickedInfo { size: 0, is_directory: true }));
        let inside = dir.0.join("secret.txt").display().to_string();
        assert!(stat_picked(&picked, &inside).unwrap_err().starts_with("not picked"), "nothing inside a picked folder");
    }

    #[test]
    fn an_empty_file_hashes_like_the_webview() {
        let dir = temp();
        let file = dir.0.join("empty");
        std::fs::write(&file, b"").unwrap();
        let picked = Picked::default();
        picked.allow([file.clone()]);
        // BLAKE3 of nothing, as hash-wasm gives it.
        assert_eq!(hash_file(&picked, &file.display().to_string()).unwrap(), "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262");
    }
}
