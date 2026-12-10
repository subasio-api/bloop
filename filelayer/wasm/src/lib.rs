//! Bloop's file layer for browsers: thin bindings over `bloop-file-layer`, so a browser seals and
//! opens exactly the frames the apps do. Errors are thrown with the `FileError` variant's name
//! as their message (`Refused`, `Mismatch`, ...).

mod manifest;

use bloop_file_layer::{FILE_KEY_LEN, FileError, FileKey, Frame, Opener, Sealer, Suite, Summary};
use wasm_bindgen::prelude::*;

pub use manifest::{ManifestEntry, ManifestReader, ManifestWriter};

pub(crate) fn thrown(error: FileError) -> JsError {
    JsError::new(&format!("{error:?}"))
}

pub(crate) fn file_key(bytes: &[u8]) -> Result<FileKey, JsError> {
    let bytes: [u8; FILE_KEY_LEN] = bytes.try_into().map_err(|_| JsError::new("BadKey"))?;
    Ok(FileKey::from_bytes(bytes))
}

/// 1 for AES-256-GCM, 2 for XChaCha20-Poly1305, 0 for this device's best (XChaCha20-Poly1305 in
/// a browser: WebAssembly has no AES instructions).
pub(crate) fn suite(byte: u8) -> Result<Suite, JsError> {
    match byte {
        0 => Ok(Suite::for_this_cpu()),
        byte => Suite::from_byte(byte).ok_or_else(|| JsError::new("BadSuite")),
    }
}

/// Hashes of full chunks already kept, 32 bytes each, one after another.
fn hashes(earlier: &[u8]) -> Result<Vec<[u8; 32]>, JsError> {
    if earlier.len() % 32 != 0 {
        return Err(JsError::new("BadHashes"));
    }
    Ok(earlier.chunks_exact(32).map(|h| h.try_into().expect("32 bytes")).collect())
}

/// A new random 32-byte transfer key.
#[wasm_bindgen(js_name = randomFileKey)]
pub fn random_file_key() -> Result<Vec<u8>, JsError> {
    FileKey::random().map(|key| key.as_bytes().to_vec()).ok_or_else(|| thrown(FileError::Random))
}

/// BLAKE3 hash of a chunk's plain bytes: what a resumed sealer or opener takes for kept chunks.
#[wasm_bindgen(js_name = chunkHash)]
pub fn chunk_hash(plain: &[u8]) -> Vec<u8> {
    bloop_file_layer::chunk_hash(plain).to_vec()
}

/// What a finished file was: its chunk count, length and digest.
#[wasm_bindgen]
pub struct FileSummary(Summary);

#[wasm_bindgen]
impl FileSummary {
    /// Number of chunks.
    #[wasm_bindgen(getter)]
    pub fn chunks(&self) -> u64 {
        self.0.chunks
    }

    /// Length in bytes.
    #[wasm_bindgen(getter)]
    pub fn len(&self) -> u64 {
        self.0.len
    }

    /// BLAKE3 over every chunk's hash, in order.
    #[wasm_bindgen(getter)]
    pub fn digest(&self) -> Vec<u8> {
        self.0.digest.to_vec()
    }
}

/// Seals one file of a transfer, chunk by chunk (1 MiB each, the last may be shorter).
#[wasm_bindgen]
pub struct FileSealer(Option<Sealer>);

#[wasm_bindgen]
impl FileSealer {
    /// Seals file number `file` under the 32-byte `key` with `suite` (see above), from chunk
    /// `earlier.length / 32` on, after the full chunks whose hashes `earlier` holds.
    #[wasm_bindgen(constructor)]
    pub fn new(key: &[u8], file: u64, suite_byte: u8, earlier: &[u8]) -> Result<FileSealer, JsError> {
        let sealer = Sealer::resume(&file_key(key)?, file, suite(suite_byte)?, &hashes(earlier)?).map_err(thrown)?;
        Ok(Self(Some(sealer)))
    }

    /// The index of the chunk sealed next.
    #[wasm_bindgen(js_name = nextIndex)]
    pub fn next_index(&self) -> u64 {
        self.0.as_ref().map_or(0, Sealer::next_index)
    }

    /// Seals the next chunk.
    #[wasm_bindgen(js_name = sealChunk)]
    pub fn seal_chunk(&mut self, plain: &[u8]) -> Result<Vec<u8>, JsError> {
        self.0.as_mut().ok_or_else(|| thrown(FileError::AfterEnd))?.seal_chunk(plain).map_err(thrown)
    }

    /// Seals the end frame; nothing can be sealed after it.
    pub fn finish(&mut self) -> Result<Vec<u8>, JsError> {
        let sealer = self.0.take().ok_or_else(|| thrown(FileError::AfterEnd))?;
        Ok(sealer.finish().map_err(thrown)?.0)
    }
}

/// Opens one file of a transfer, frame by frame, in order. A refused frame changes nothing.
#[wasm_bindgen]
pub struct FileOpener(Option<Opener>);

#[wasm_bindgen]
impl FileOpener {
    /// Opens file number `file` under `key`, after the full chunks whose hashes `earlier` holds.
    #[wasm_bindgen(constructor)]
    pub fn new(key: &[u8], file: u64, earlier: &[u8]) -> Result<FileOpener, JsError> {
        Ok(Self(Some(Opener::resume(&file_key(key)?, file, &hashes(earlier)?).map_err(thrown)?)))
    }

    /// The index of the chunk expected next.
    #[wasm_bindgen(js_name = nextIndex)]
    pub fn next_index(&self) -> u64 {
        self.0.as_ref().map_or(0, Opener::next_index)
    }

    /// Opens the next frame: a chunk's plain bytes, or `undefined` for the end frame (the file
    /// is then complete and matches; `finish` gives its summary).
    pub fn open(&mut self, frame: &[u8]) -> Result<Option<Vec<u8>>, JsError> {
        let opener = self.0.as_mut().ok_or_else(|| thrown(FileError::AfterEnd))?;
        match opener.open(frame).map_err(thrown)? {
            Frame::Chunk(chunk) => Ok(Some(chunk.data)),
            Frame::End(_) => Ok(None),
        }
    }

    /// The file's summary once its end frame has opened (`Truncated` before that).
    pub fn finish(&mut self) -> Result<FileSummary, JsError> {
        let opener = self.0.take().ok_or_else(|| thrown(FileError::AfterEnd))?;
        opener.finish().map(FileSummary).map_err(thrown)
    }
}
