//! A transfer's encrypted manifest (names, sizes, folders) for browsers. Frames queue inside
//! and are taken one at a time, so nothing but bytes crosses into JavaScript.

use std::collections::VecDeque;

use bloop_file_layer::{Entry, EntryKind, FileError, ManifestOpener, ManifestSealer};
use wasm_bindgen::prelude::*;

use crate::{file_key, suite, thrown};

/// Writes a manifest entry by entry; take the sealed frames with `nextFrame`.
#[wasm_bindgen]
pub struct ManifestWriter {
    sealer: Option<ManifestSealer>,
    ready: VecDeque<Vec<u8>>,
}

#[wasm_bindgen]
impl ManifestWriter {
    /// A manifest under the 32-byte transfer `key`, sealed with `suite` (0: this device's best).
    #[wasm_bindgen(constructor)]
    pub fn new(key: &[u8], suite_byte: u8) -> Result<ManifestWriter, JsError> {
        let sealer = ManifestSealer::with_suite(&file_key(key)?, suite(suite_byte)?);
        Ok(Self { sealer: Some(sealer), ready: VecDeque::new() })
    }

    /// Adds a file of `size` bytes at `path` (folder names, then its own name). Its number is
    /// the count of entries added before it.
    #[wasm_bindgen(js_name = addFile)]
    pub fn add_file(&mut self, path: Vec<String>, size: u64) -> Result<(), JsError> {
        self.add(Entry { path, kind: EntryKind::File { size } })
    }

    /// Adds a folder at `path` (so empty folders arrive too).
    #[wasm_bindgen(js_name = addFolder)]
    pub fn add_folder(&mut self, path: Vec<String>) -> Result<(), JsError> {
        self.add(Entry { path, kind: EntryKind::Folder })
    }

    /// Ends the list; the last frames, the end frame last, are then ready.
    pub fn finish(&mut self) -> Result<(), JsError> {
        let sealer = self.sealer.take().ok_or_else(|| thrown(FileError::AfterEnd))?;
        self.ready.extend(sealer.finish().map_err(thrown)?);
        Ok(())
    }

    /// The next sealed frame to send, or `undefined` if none is ready.
    #[wasm_bindgen(js_name = nextFrame)]
    pub fn next_frame(&mut self) -> Option<Vec<u8>> {
        self.ready.pop_front()
    }

    fn add(&mut self, entry: Entry) -> Result<(), JsError> {
        let sealer = self.sealer.as_mut().ok_or_else(|| thrown(FileError::AfterEnd))?;
        self.ready.extend(sealer.add(&entry).map_err(thrown)?);
        Ok(())
    }
}

/// One entry of a received manifest.
#[wasm_bindgen]
pub struct ManifestEntry {
    number: u64,
    entry: Entry,
}

#[wasm_bindgen]
impl ManifestEntry {
    /// Its number: for a file, the stream its bytes come in.
    #[wasm_bindgen(getter)]
    pub fn number(&self) -> u64 {
        self.number
    }

    /// Folder names, then its own name (checked: no empty, `.`, `..` or separator).
    #[wasm_bindgen(getter)]
    pub fn path(&self) -> Vec<String> {
        self.entry.path.clone()
    }

    /// True for a folder.
    #[wasm_bindgen(getter, js_name = isFolder)]
    pub fn is_folder(&self) -> bool {
        self.entry.kind == EntryKind::Folder
    }

    /// A file's length in bytes (0 for a folder).
    #[wasm_bindgen(getter)]
    pub fn size(&self) -> u64 {
        match self.entry.kind {
            EntryKind::File { size } => size,
            EntryKind::Folder => 0,
        }
    }
}

/// Reads a manifest from its frames, in order; take the entries with `nextEntry`.
#[wasm_bindgen]
pub struct ManifestReader {
    opener: Option<ManifestOpener>,
    ready: VecDeque<ManifestEntry>,
}

#[wasm_bindgen]
impl ManifestReader {
    /// Reads a manifest sealed under the 32-byte transfer `key`.
    #[wasm_bindgen(constructor)]
    pub fn new(key: &[u8]) -> Result<ManifestReader, JsError> {
        Ok(Self { opener: Some(ManifestOpener::new(&file_key(key)?)), ready: VecDeque::new() })
    }

    /// Opens the next frame. A frame that doesn't open changes nothing; an entry the format
    /// doesn't allow ends the manifest (`BadManifest` from then on).
    pub fn open(&mut self, frame: &[u8]) -> Result<(), JsError> {
        let opener = self.opener.as_mut().ok_or_else(|| thrown(FileError::AfterEnd))?;
        let entries = opener.open(frame).map_err(thrown)?;
        self.ready.extend(entries.into_iter().map(|(number, entry)| ManifestEntry { number, entry }));
        Ok(())
    }

    /// The next entry read, or `undefined` if none is waiting.
    #[wasm_bindgen(js_name = nextEntry)]
    pub fn next_entry(&mut self) -> Option<ManifestEntry> {
        self.ready.pop_front()
    }

    /// True once the end frame has opened after a complete listing.
    #[wasm_bindgen(js_name = isComplete)]
    pub fn is_complete(&self) -> bool {
        self.opener.as_ref().is_some_and(ManifestOpener::is_complete)
    }

    /// The number of entries, once the whole manifest has opened (`Truncated` before that).
    pub fn finish(&mut self) -> Result<u64, JsError> {
        let opener = self.opener.take().ok_or_else(|| thrown(FileError::AfterEnd))?;
        opener.finish().map_err(thrown)
    }
}
