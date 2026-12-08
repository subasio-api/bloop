//! Where a stream of chunks is, kept the same way by the sealing and the opening side: the next
//! chunk's place, the length so far, whether a short (last) chunk was seen, and the running
//! digest over the chunks' BLAKE3 hashes.

use crate::chunks::{CHUNK_LEN, MAX_CHUNKS};
use crate::file_error::FileError;
use crate::file_key::{CONTEXT, Stream, Suite};

const DIGEST_CONTEXT: &str = "bloop file layer v1 digest";

/// What a finished file was: checked by the receiver against the sender's end frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Number of chunks.
    pub chunks: u64,
    /// Length in bytes.
    pub len: u64,
    /// BLAKE3 (derive-key mode) over every chunk's BLAKE3 hash, in order.
    pub digest: [u8; 32],
}

/// BLAKE3 hash of one chunk's plain bytes: what [`crate::Chunk::hash`] holds, and what a
/// resumed [`crate::Sealer`] or [`crate::Opener`] takes for the chunks already sent.
pub fn chunk_hash(plain: &[u8]) -> [u8; 32] {
    *blake3::hash(plain).as_bytes()
}

pub(crate) struct Progress {
    pub(crate) stream: Stream,
    pub(crate) next: u64,
    pub(crate) len: u64,
    pub(crate) short: bool,
    pub(crate) digest: blake3::Hasher,
}

impl Progress {
    pub(crate) fn new(stream: Stream) -> Self {
        Self {
            stream,
            next: 0,
            len: 0,
            short: false,
            digest: blake3::Hasher::new_derive_key(DIGEST_CONTEXT),
        }
    }

    /// Starts at chunk `first` (a part of a file: the digest covers only its own chunks) and
    /// picks up after `earlier`, the hashes of its first chunks, all full ([`CHUNK_LEN`]).
    pub(crate) fn resume(stream: Stream, first: u64, earlier: &[[u8; 32]]) -> Result<Self, FileError> {
        let mut progress = Self::new(stream);
        if first.saturating_add(earlier.len() as u64) > MAX_CHUNKS {
            return Err(FileError::TooMany);
        }
        progress.next = first;
        progress.len = first * CHUNK_LEN as u64;
        for hash in earlier {
            progress.add(CHUNK_LEN, hash);
        }
        Ok(progress)
    }

    /// Checks a chunk of `len` bytes may come next.
    pub(crate) fn check(&self, len: usize) -> Result<(), FileError> {
        if len == 0 || len > CHUNK_LEN {
            Err(FileError::BadLength)
        } else if self.short {
            Err(FileError::AfterShort)
        } else if self.next >= MAX_CHUNKS {
            Err(FileError::TooMany)
        } else {
            Ok(())
        }
    }

    pub(crate) fn add(&mut self, len: usize, hash: &[u8; 32]) {
        self.digest.update(hash);
        self.next += 1;
        self.len += len as u64;
        self.short = len < CHUNK_LEN;
    }

    pub(crate) fn summary(&self) -> Summary {
        Summary { chunks: self.next, len: self.len, digest: *self.digest.finalize().as_bytes() }
    }

    /// Associated data of the next frame: the protocol, its kind and cipher, the stream and
    /// the frame's place in it.
    pub(crate) fn aad(&self, kind: u8, suite: Suite) -> Vec<u8> {
        let mut aad = Vec::with_capacity(CONTEXT.len() + 19);
        aad.extend_from_slice(CONTEXT);
        aad.push(kind);
        aad.push(suite.byte());
        aad.extend_from_slice(&self.stream.label());
        aad.extend_from_slice(&self.next.to_be_bytes());
        aad
    }
}
