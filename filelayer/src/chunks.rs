//! Sealing a file as a stream of 1 MiB chunks, and opening it (`docs/connectivity.md`, "File
//! layer"). Sans-IO: it turns bytes into frames and back, and any transport can carry them.
//!
//! A file is a run of chunk frames followed by one end frame. Each frame is
//! `kind (1) | suite (1) | random nonce | ciphertext | tag (16)`. The associated data binds the
//! kind, the cipher, the stream (which file, or the manifest) and the frame's place in it, so a
//! frame moved elsewhere, sent twice or taken from another file or transfer does not open. Every
//! chunk but the last is exactly [`CHUNK_LEN`] bytes. The end frame carries the chunk count, the
//! length and a BLAKE3 digest over the chunks' BLAKE3 hashes, so a file cut short or put
//! together wrong is refused instead of looking complete.
//!
//! An interrupted file resumes from any chunk, on any path: both sides start again from the
//! hashes of the full chunks the receiver kept ([`Sealer::resume`], [`Opener::resume`]), and the
//! end frame's digest proves they agreed on every one of them.

use crate::chunk_progress::{Progress, Summary, chunk_hash};
use crate::file_error::FileError;
use crate::file_key::{Cipher, FileKey, Stream, Suite, TAG_LEN};

/// Plain bytes in every chunk but the last.
pub const CHUNK_LEN: usize = 1 << 20;
/// The longest frame: a full chunk with the longer (XChaCha20) nonce.
pub const MAX_FRAME_LEN: usize = 2 + 24 + CHUNK_LEN + TAG_LEN;
/// Most chunks in one file (4 PiB): with random 96-bit nonces one key seals at most 2^32 frames.
pub const MAX_CHUNKS: u64 = u32::MAX as u64;

/// A frame's first byte for a chunk (a transport may read it to count bytes or spot the end).
pub const KIND_CHUNK: u8 = 1;
/// A frame's first byte for the end frame.
pub const KIND_END: u8 = 2;
const END_LEN: usize = 8 + 8 + 32;

/// One opened chunk.
#[derive(Debug)]
pub struct Chunk {
    /// Its place in the file, from 0.
    pub index: u64,
    /// Where its bytes start in the file.
    pub offset: u64,
    /// The plain bytes.
    pub data: Vec<u8>,
    /// BLAKE3 hash of `data`: keep it to resume later.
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

/// Seals one file of a transfer, chunk by chunk.
pub struct Sealer {
    suite: Suite,
    cipher: Cipher,
    pub(crate) progress: Progress,
}

impl Sealer {
    /// Seals file number `file` of the transfer under `key`, with this CPU's best cipher.
    pub fn new(key: &FileKey, file: u64) -> Self {
        Self::with_suite(key, file, Suite::for_this_cpu())
    }

    /// The same with a chosen cipher.
    pub fn with_suite(key: &FileKey, file: u64, suite: Suite) -> Self {
        Self::for_stream(key, Stream::File(file), suite, Progress::new(Stream::File(file)))
    }

    /// Seals file number `file` from chunk `earlier.len()` on: `earlier` holds the BLAKE3
    /// hashes ([`chunk_hash`]) of the chunks before it, each a full [`CHUNK_LEN`]. A short last
    /// chunk the receiver already has is sent again. The cipher may differ from the first try.
    pub fn resume(key: &FileKey, file: u64, suite: Suite, earlier: &[[u8; 32]]) -> Result<Self, FileError> {
        Self::part(key, file, suite, 0, earlier)
    }

    /// Seals the part of file number `file` that starts at chunk `first` (a `Span` in `net/`),
    /// from chunk `first + earlier.len()` on (`earlier` as for [`Sealer::resume`], from `first`).
    /// Its end frame covers only the part's chunks.
    pub fn part(key: &FileKey, file: u64, suite: Suite, first: u64, earlier: &[[u8; 32]]) -> Result<Self, FileError> {
        let progress = Progress::resume(Stream::File(file), first, earlier)?;
        Ok(Self::for_stream(key, Stream::File(file), suite, progress))
    }

    pub(crate) fn for_stream(key: &FileKey, stream: Stream, suite: Suite, progress: Progress) -> Self {
        Self { suite, cipher: key.cipher(suite, stream), progress }
    }

    /// The cipher in use.
    pub fn suite(&self) -> Suite {
        self.suite
    }

    /// The index of the chunk sealed next.
    pub fn next_index(&self) -> u64 {
        self.progress.next
    }

    /// Seals the next chunk: [`CHUNK_LEN`] bytes, or fewer for the last one.
    pub fn seal_chunk(&mut self, plain: &[u8]) -> Result<Vec<u8>, FileError> {
        self.progress.check(plain.len())?;
        let frame = self.seal(KIND_CHUNK, plain)?;
        self.progress.add(plain.len(), &chunk_hash(plain));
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

    pub(crate) fn seal(&self, kind: u8, plain: &[u8]) -> Result<Vec<u8>, FileError> {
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
        Self::for_stream(key, Progress::new(Stream::File(file)))
    }

    /// Opens file number `file` from chunk `earlier.len()` on, after the full chunks whose
    /// BLAKE3 hashes are `earlier` (kept from [`Chunk::hash`], or hashed again from disk).
    pub fn resume(key: &FileKey, file: u64, earlier: &[[u8; 32]]) -> Result<Self, FileError> {
        Self::part(key, file, 0, earlier)
    }

    /// Opens the part of file number `file` that starts at chunk `first`, after the full chunks
    /// of it whose hashes are `earlier`.
    pub fn part(key: &FileKey, file: u64, first: u64, earlier: &[[u8; 32]]) -> Result<Self, FileError> {
        Ok(Self::for_stream(key, Progress::resume(Stream::File(file), first, earlier)?))
    }

    pub(crate) fn for_stream(key: &FileKey, progress: Progress) -> Self {
        Self { key: key.clone(), cipher: None, progress, end: None }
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
        let hash = chunk_hash(&data);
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
                let cipher = self.key.cipher(suite, self.progress.stream);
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
