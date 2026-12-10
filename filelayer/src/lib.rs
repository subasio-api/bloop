//! Bloop's file layer (`docs/connectivity.md`, "File layer"): a random key per transfer, 1 MiB
//! chunks sealed one by one and checked with BLAKE3 ([`Sealer`], [`Opener`]), resumable from any
//! chunk, with names, sizes and folders in an encrypted manifest ([`ManifestSealer`],
//! [`ManifestOpener`]).
//!
//! Sans-IO and free of any runtime: `net/` carries it over iroh in the apps, and `wasm/` builds
//! the very same code for browsers, so both seal and open the same frames.

mod chunk_progress;
mod chunks;
mod file_error;
mod file_key;
mod manifest;
mod manifest_entry;

pub use chunk_progress::{Summary, chunk_hash};
pub use chunks::{CHUNK_LEN, Chunk, Frame, KIND_CHUNK, KIND_END, MAX_CHUNKS, MAX_FRAME_LEN, Opener, Sealer};
pub use file_error::FileError;
pub use file_key::{Cipher, FILE_KEY_LEN, FileKey, Stream, Suite, TAG_LEN};
pub use manifest::{MANIFEST_PAD, ManifestOpener, ManifestSealer};
pub use manifest_entry::{Entry, EntryKind, MAX_DEPTH, MAX_NAME_LEN};
