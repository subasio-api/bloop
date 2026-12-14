//! Files this computer offers to the phone through LAN Boost. The person picks them here; the
//! micro-app fetches the sealed manifest, then each file as one response of length-prefixed
//! sealed frames, several files at once. Frames use XChaCha20-Poly1305: a browser opens it in
//! WebAssembly far faster than AES, which has no instructions there.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::PathBuf;

use bloop_net::{CHUNK_LEN, Entry, EntryKind, FileKey, ManifestSealer, Outgoing, Sealer, Suite, list_paths};

use super::keys::{BoostSecret, TRANSFER_ID_LEN};

/// The suite frames for a browser are sealed with.
pub const SUITE: Suite = Suite::XChaCha20Poly1305;
/// Bytes before each frame in a response: its length, big-endian.
pub const PREFIX: usize = 4;
const END_PLAIN: usize = 8 + 8 + 32;
/// The authentication tag on every sealed frame.
const TAG_LEN: usize = 16;

/// One offer: its id, key, sealed manifest and files by number.
pub struct Outbound {
    pub id: [u8; TRANSFER_ID_LEN],
    key: FileKey,
    pub manifest: Vec<u8>,
    files: Vec<(u64, PathBuf, u64)>,
    pub bytes: u64,
}

impl Outbound {
    /// Lists `paths` (files and folders, as picked) under a new transfer id.
    pub fn offer(secret: &BoostSecret, paths: &[PathBuf]) -> Result<Self, String> {
        let mut id = [0u8; TRANSFER_ID_LEN];
        getrandom::fill(&mut id).map_err(|e| format!("no random numbers: {e}"))?;
        let key = secret.transfer_key(&id);
        let (items, totals) = list_paths(paths).map_err(|e| e.to_string())?;
        let mut sealer = ManifestSealer::with_suite(&key, SUITE);
        let mut frames = Vec::new();
        let mut files = Vec::new();
        for (number, item) in items.into_iter().enumerate() {
            let entry = match item {
                Outgoing::File { source, path } => {
                    let size = std::fs::metadata(&source).map_err(|e| e.to_string())?.len();
                    files.push((number as u64, source, size));
                    Entry { path, kind: EntryKind::File { size } }
                }
                Outgoing::Folder { path } => Entry { path, kind: EntryKind::Folder },
            };
            frames.extend(sealer.add(&entry).map_err(|e| format!("{e:?}"))?);
        }
        frames.extend(sealer.finish().map_err(|e| format!("{e:?}"))?);
        Ok(Self { id, key, manifest: prefixed(&frames), files, bytes: totals.bytes })
    }

    /// File `number`'s source and listed size.
    pub fn file(&self, number: u64) -> Option<(PathBuf, u64)> {
        self.files.iter().find(|(n, ..)| *n == number).map(|(_, path, size)| (path.clone(), *size))
    }

    /// Reads and seals file `number`, handing each prefixed frame to `send` (which returns
    /// false once nobody is listening). Blocks on the disk: run it off the async threads.
    pub fn stream(&self, number: u64, mut send: impl FnMut(Vec<u8>) -> bool) -> Result<(), String> {
        let (path, size) = self.file(number).ok_or("no such file")?;
        let mut file = File::open(&path).map_err(|e| e.to_string())?;
        if file.metadata().map_err(|e| e.to_string())?.len() != size {
            return Err("the file changed since it was offered".into());
        }
        let mut sealer = Sealer::with_suite(&self.key, number, SUITE);
        let mut chunk = vec![0u8; CHUNK_LEN];
        let mut left = size;
        while left > 0 {
            let len = left.min(CHUNK_LEN as u64) as usize;
            file.read_exact(&mut chunk[..len]).map_err(|e| match e.kind() {
                ErrorKind::UnexpectedEof => "the file changed since it was offered".to_owned(),
                _ => e.to_string(),
            })?;
            let frame = sealer.seal_chunk(&chunk[..len]).map_err(|e| format!("{e:?}"))?;
            if !send(prefixed(&[frame])) {
                return Ok(());
            }
            left -= len as u64;
        }
        let (end, _) = sealer.finish().map_err(|e| format!("{e:?}"))?;
        send(prefixed(&[end]));
        Ok(())
    }
}

/// The exact length of file `size`'s response: every prefixed frame, the end frame last.
pub fn stream_len(size: u64) -> u64 {
    let overhead = (PREFIX + 2 + SUITE.nonce_len() + TAG_LEN) as u64;
    let chunks = size.div_ceil(CHUNK_LEN as u64);
    size + chunks * overhead + overhead + END_PLAIN as u64
}

/// Frames, each after its 4-byte big-endian length.
pub fn prefixed(frames: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(frames.iter().map(|f| f.len() + PREFIX).sum());
    for frame in frames {
        out.extend_from_slice(&(frame.len() as u32).to_be_bytes());
        out.extend_from_slice(frame);
    }
    out
}

/// Splits a body of prefixed frames; `None` if it is cut or a frame is over `max` bytes.
pub fn split(mut body: &[u8], max: usize) -> Option<Vec<Vec<u8>>> {
    let mut frames = Vec::new();
    while !body.is_empty() {
        let len = u32::from_be_bytes(body.get(..PREFIX)?.try_into().ok()?) as usize;
        if len > max {
            return None;
        }
        frames.push(body.get(PREFIX..PREFIX + len)?.to_vec());
        body = &body[PREFIX + len..];
    }
    Some(frames)
}
