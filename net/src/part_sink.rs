//! Writing one part of a received file (`crate::Part`) into its partial file, chunk by chunk.
//! Several parts of one file can be written at once, each through its own handle, since parts
//! never overlap. Putting the finished file in place is up to the caller ([`crate::FileSink`]
//! for a file sent whole, [`crate::IncomingFiles`] for a transfer).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

use crate::chunk_progress::chunk_hash;
use crate::chunks::{CHUNK_LEN, Frame, Opener};
use crate::disk_error::DiskError;
use crate::file_key::FileKey;
use crate::part::Span;

/// Saves one part of one file.
pub struct PartSink {
    file: Option<File>,
    opener: Opener,
    end: u64,
    stopped: bool,
}

impl PartSink {
    /// Writes the part `span` of entry `number` through `file`, the partial file open for
    /// writing.
    pub fn new(mut file: File, key: &FileKey, number: u64, span: Span) -> Result<Self, DiskError> {
        file.seek(SeekFrom::Start(span.start))?;
        Ok(Self::with(file, Opener::part(key, number, span.first, &[])?, span))
    }

    /// Picks the part up again after its first `kept` chunks, which are read back from `file`
    /// (open for reading and writing) and hashed, so a changed byte fails the part's end check.
    /// The sender resumes from [`PartSink::next_index`].
    pub fn resume(mut file: File, key: &FileKey, number: u64, span: Span, kept: u64) -> Result<Self, DiskError> {
        let from = span.first.checked_add(kept).ok_or(DiskError::BadResume)?;
        if from.checked_mul(CHUNK_LEN as u64).is_none_or(|start| start > span.end) {
            return Err(DiskError::BadResume);
        }
        file.seek(SeekFrom::Start(span.start))?;
        let mut chunk = vec![0u8; CHUNK_LEN];
        let mut hashes = Vec::new();
        for _ in 0..kept {
            file.read_exact(&mut chunk)?;
            hashes.push(chunk_hash(&chunk));
        }
        Ok(Self::with(file, Opener::part(key, number, span.first, &hashes)?, span))
    }

    fn with(file: File, opener: Opener, span: Span) -> Self {
        Self { file: Some(file), opener, end: span.end, stopped: false }
    }

    /// The chunk (of the whole file) to ask the sender for next.
    pub fn next_index(&self) -> u64 {
        self.opener.next_index()
    }

    /// Stops here to be resumed later: syncs what was written and returns
    /// [`PartSink::next_index`]. Nothing is deleted.
    pub fn pause(mut self) -> Result<u64, DiskError> {
        if let Some(file) = self.file.take() {
            file.sync_all()?;
        }
        Ok(self.opener.next_index())
    }

    /// Writes the next frame. Once the part is complete and checked, hands back the file handle
    /// (written, not yet synced). A frame that doesn't open changes nothing; after any other
    /// error the part can only be resumed or discarded.
    pub fn write(&mut self, frame: &[u8]) -> Result<Option<File>, DiskError> {
        if self.stopped {
            return Err(DiskError::Stopped);
        }
        let result = self.write_frame(frame);
        self.stopped = matches!(result, Err(ref e) if !matches!(e, DiskError::File(_)));
        result
    }

    fn write_frame(&mut self, frame: &[u8]) -> Result<Option<File>, DiskError> {
        match self.opener.open(frame)? {
            Frame::Chunk(chunk) => {
                if chunk.offset + chunk.data.len() as u64 > self.end {
                    return Err(DiskError::WrongSize);
                }
                self.file.as_mut().ok_or(DiskError::Stopped)?.write_all(&chunk.data)?;
                Ok(None)
            }
            Frame::End(summary) => {
                if summary.len != self.end {
                    return Err(DiskError::WrongSize);
                }
                self.file.take().ok_or(DiskError::Stopped).map(Some)
            }
        }
    }
}
