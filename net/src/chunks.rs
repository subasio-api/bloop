//! Sealing a file as a stream of 1 MiB chunks, and opening it (`docs/connectivity.md`, "File
//! layer"). Sans-IO: it turns bytes into frames and back, and any transport can carry them.
//!
//! A file is a run of chunk frames followed by one end frame. Each frame is
//! `kind (1) | suite (1) | random nonce | ciphertext | tag (16)`. The associated data binds the
//! kind, the cipher, the file's number and the frame's place in the file, so a frame moved
//! elsewhere, sent twice or taken from another file or transfer does not open. Every chunk but
//! the last is exactly [`CHUNK_LEN`] bytes. The end frame carries the chunk count, the length
//! and a BLAKE3 digest over the chunks' BLAKE3 hashes, so a file cut short or put together
//! wrong is refused instead of looking complete.

use crate::file_error::FileError;
use crate::file_key::{CONTEXT, Cipher, FileKey, Suite, TAG_LEN};

/// Plain bytes in every chunk but the last.
pub const CHUNK_LEN: usize = 1 << 20;
/// The longest frame: a full chunk with the longer (XChaCha20) nonce.
pub const MAX_FRAME_LEN: usize = 2 + 24 + CHUNK_LEN + TAG_LEN;
/// Most chunks in one file (4 PiB): with random 96-bit nonces one key seals at most 2^32 frames.
pub const MAX_CHUNKS: u64 = u32::MAX as u64;

const KIND_CHUNK: u8 = 1;
const KIND_END: u8 = 2;
const END_LEN: usize = 8 + 8 + 32;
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

/// One opened chunk.
#[derive(Debug)]
pub struct Chunk {
    /// Its place in the file, from 0.
    pub index: u64,
    /// Where its bytes start in the file.
    pub offset: u64,
    /// The plain bytes.
    pub data: Vec<u8>,
    /// BLAKE3 hash of `data`.
    pub hash: [u8; 32],
}

/// What [`Opener::open`] found.
#[derive(Debug)]
pub enum Frame {
    /// The next chunk of the file.
    Chunk(Chunk),
    /// The end: the file is complete and matches.
    End(Summary),
}

/// Running state both sides keep: where the file is, and its digest so far.
struct Progress {
    file: u64,
    next: u64,
    len: u64,
    short: bool,
    digest: blake3::Hasher,
}

impl Progress {
    fn new(file: u64) -> Self {
        Self { file, next: 0, len: 0, short: false, digest: blake3::Hasher::new_derive_key(DIGEST_CONTEXT) }
    }

    /// Checks a chunk of `len` bytes may come next.
    fn check(&self, len: usize) -> Result<(), FileError> {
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

    fn add(&mut self, len: usize, hash: &[u8; 32]) {
        self.digest.update(hash);
        self.next += 1;
        self.len += len as u64;
        self.short = len < CHUNK_LEN;
    }

    fn summary(&self) -> Summary {
        Summary { chunks: self.next, len: self.len, digest: *self.digest.finalize().as_bytes() }
    }

    fn aad(&self, kind: u8, suite: Suite) -> Vec<u8> {
        let mut aad = Vec::with_capacity(CONTEXT.len() + 18);
        aad.extend_from_slice(CONTEXT);
        aad.push(kind);
        aad.push(suite.byte());
        aad.extend_from_slice(&self.file.to_be_bytes());
        aad.extend_from_slice(&self.next.to_be_bytes());
        aad
    }
}

/// Seals one file of a transfer, chunk by chunk.
pub struct Sealer {
    suite: Suite,
    cipher: Cipher,
    progress: Progress,
}

impl Sealer {
    /// Seals file number `file` of the transfer under `key`, with this CPU's best cipher.
    pub fn new(key: &FileKey, file: u64) -> Self {
        Self::with_suite(key, file, Suite::for_this_cpu())
    }

    /// The same with a chosen cipher.
    pub fn with_suite(key: &FileKey, file: u64, suite: Suite) -> Self {
        Self { suite, cipher: key.cipher(suite, file), progress: Progress::new(file) }
    }

    /// The cipher in use.
    pub fn suite(&self) -> Suite {
        self.suite
    }

    /// Seals the next chunk: [`CHUNK_LEN`] bytes, or fewer for the last one.
    pub fn seal_chunk(&mut self, plain: &[u8]) -> Result<Vec<u8>, FileError> {
        self.progress.check(plain.len())?;
        let frame = self.seal(KIND_CHUNK, plain)?;
        self.progress.add(plain.len(), blake3::hash(plain).as_bytes());
        Ok(frame)
    }

    /// Seals the end frame and returns it with what the receiver will check.
    pub fn finish(self) -> Result<(Vec<u8>, Summary), FileError> {
        let summary = self.progress.summary();
        let mut end = [0u8; END_LEN];
        end[..8].copy_from_slice(&summary.chunks.to_be_bytes());
        end[8..16].copy_from_slice(&summary.len.to_be_bytes());
        end[16..].copy_from_slice(&summary.digest);
        Ok((self.seal(KIND_END, &end)?, summary))
    }

    fn seal(&self, kind: u8, plain: &[u8]) -> Result<Vec<u8>, FileError> {
        let nonce_len = self.suite.nonce_len();
        let body = 2 + nonce_len;
        let mut frame = vec![0u8; body + plain.len() + TAG_LEN];
        frame[0] = kind;
        frame[1] = self.suite.byte();
        getrandom::fill(&mut frame[2..body]).map_err(|_| FileError::Random)?;
        let (head, rest) = frame.split_at_mut(body);
        let (data, tag) = rest.split_at_mut(plain.len());
        data.copy_from_slice(plain);
        tag.copy_from_slice(&self.cipher.seal(&head[2..], &self.progress.aad(kind, self.suite), data));
        Ok(frame)
    }
}

/// Opens one file of a transfer, frame by frame, in order. A refused frame changes nothing, so
/// the right frame can still follow (for example, sent again over another path).
pub struct Opener {
    key: FileKey,
    cipher: Option<(Suite, Cipher)>,
    progress: Progress,
    end: Option<Summary>,
}

impl Opener {
    /// Opens file number `file` of the transfer under `key`.
    pub fn new(key: &FileKey, file: u64) -> Self {
        Self { key: key.clone(), cipher: None, progress: Progress::new(file), end: None }
    }

    /// The index of the chunk expected next.
    pub fn next_index(&self) -> u64 {
        self.progress.next
    }

    /// Opens the next frame.
    pub fn open(&mut self, frame: &[u8]) -> Result<Frame, FileError> {
        if self.end.is_some() {
            return Err(FileError::AfterEnd);
        }
        let [kind, suite, ..] = *frame else { return Err(FileError::Malformed) };
        let suite = Suite::from_byte(suite).ok_or(FileError::Malformed)?;
        let nonce_len = suite.nonce_len();
        if !matches!(kind, KIND_CHUNK | KIND_END) || frame.len() < 2 + nonce_len + TAG_LEN {
            return Err(FileError::Malformed);
        }
        let (nonce, sealed) = frame[2..].split_at(nonce_len);
        let (ciphertext, tag) = sealed.split_at(sealed.len() - TAG_LEN);
        if kind == KIND_CHUNK {
            self.progress.check(ciphertext.len())?;
        } else if ciphertext.len() != END_LEN {
            return Err(FileError::Refused);
        }
        let aad = self.progress.aad(kind, suite);
        let mut data = ciphertext.to_vec();
        self.open_with(suite, nonce, &aad, &mut data, tag)?;
        if kind == KIND_END {
            return self.end(&data);
        }
        let hash = *blake3::hash(&data).as_bytes();
        let index = self.progress.next;
        let offset = self.progress.len;
        self.progress.add(data.len(), &hash);
        Ok(Frame::Chunk(Chunk { index, offset, data, hash }))
    }

    /// The file's summary once its end frame has opened; [`FileError::Truncated`] before that.
    pub fn finish(self) -> Result<Summary, FileError> {
        self.end.ok_or(FileError::Truncated)
    }

    /// Opens with the file's cipher. The first frame that opens fixes the cipher for the rest
    /// of the file; a refused frame claiming another one doesn't.
    fn open_with(
        &mut self,
        suite: Suite,
        nonce: &[u8],
        aad: &[u8],
        data: &mut [u8],
        tag: &[u8],
    ) -> Result<(), FileError> {
        match &self.cipher {
            Some((used, _)) if *used != suite => Err(FileError::Malformed),
            Some((_, cipher)) => cipher.open(nonce, aad, data, tag).then_some(()).ok_or(FileError::Refused),
            None => {
                let cipher = self.key.cipher(suite, self.progress.file);
                if !cipher.open(nonce, aad, data, tag) {
                    return Err(FileError::Refused);
                }
                self.cipher = Some((suite, cipher));
                Ok(())
            }
        }
    }

    fn end(&mut self, data: &[u8]) -> Result<Frame, FileError> {
        let theirs = Summary {
            chunks: u64::from_be_bytes(data[..8].try_into().expect("8 bytes")),
            len: u64::from_be_bytes(data[8..16].try_into().expect("8 bytes")),
            digest: data[16..].try_into().expect("32 bytes"),
        };
        let ours = self.progress.summary();
        if theirs != ours {
            return Err(FileError::Mismatch);
        }
        self.end = Some(ours);
        Ok(Frame::End(ours))
    }
}

#[cfg(test)]
#[path = "chunks_tests.rs"]
mod tests;
