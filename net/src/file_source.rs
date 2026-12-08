//! Reading a file from disk to send, one chunk at a time, so memory stays flat for any size.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;

use crate::chunk_progress::chunk_hash;
use crate::chunks::{CHUNK_LEN, Sealer};
use crate::disk_error::DiskError;
use crate::file_key::{FileKey, Suite};

/// Seals one file from disk as frames.
pub struct FileSource {
    file: File,
    sealer: Option<Sealer>,
    size: u64,
    sent: u64,
    chunk: Vec<u8>,
}

impl FileSource {
    /// Sends entry `number`, listed in the manifest as `size` bytes, from `path`.
    pub fn open(path: &Path, size: u64, key: &FileKey, number: u64) -> Result<Self, DiskError> {
        Self::resume(path, size, key, number, 0)
    }

    /// The same from chunk `from` on, where the receiver asked to resume. The chunks before it
    /// are read and hashed again.
    pub fn resume(path: &Path, size: u64, key: &FileKey, number: u64, from: u64) -> Result<Self, DiskError> {
        let mut file = File::open(path)?;
        if file.metadata()?.len() != size {
            return Err(DiskError::Changed);
        }
        let start = from.checked_mul(CHUNK_LEN as u64).filter(|&start| start <= size).ok_or(DiskError::BadResume)?;
        let mut chunk = vec![0u8; CHUNK_LEN];
        let mut earlier = Vec::new();
        for _ in 0..from {
            read_exact(&mut file, &mut chunk)?;
            earlier.push(chunk_hash(&chunk));
        }
        let sealer = Sealer::resume(key, number, Suite::for_this_cpu(), &earlier)?;
        Ok(Self { file, sealer: Some(sealer), size, sent: start, chunk })
    }

    /// The next frame to send: the chunks, then the end frame, then `None`.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, DiskError> {
        let Some(sealer) = self.sealer.as_mut() else { return Ok(None) };
        let left = self.size - self.sent;
        if left == 0 {
            let sealer = self.sealer.take().expect("checked above");
            return Ok(Some(sealer.finish()?.0));
        }
        let len = left.min(CHUNK_LEN as u64) as usize;
        read_exact(&mut self.file, &mut self.chunk[..len])?;
        let frame = sealer.seal_chunk(&self.chunk[..len])?;
        self.sent += len as u64;
        Ok(Some(frame))
    }
}

/// Reads exactly `buf.len()` bytes; a file that ended early has changed.
fn read_exact(file: &mut File, buf: &mut [u8]) -> Result<(), DiskError> {
    file.read_exact(buf).map_err(|e| if e.kind() == ErrorKind::UnexpectedEof { DiskError::Changed } else { e.into() })
}
