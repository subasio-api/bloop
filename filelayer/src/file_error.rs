//! Why the file layer refused a frame or a file.

use std::fmt;

/// Why a frame or file was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileError {
    /// The frame doesn't open here: changed, out of place, repeated, or from another file,
    /// transfer or key.
    Refused,
    /// Not a frame: too short, an unknown kind or cipher, or a different cipher mid-file.
    Malformed,
    /// An empty chunk, or one over [`crate::CHUNK_LEN`].
    BadLength,
    /// A chunk after one shorter than [`crate::CHUNK_LEN`] (only the last may be short).
    AfterShort,
    /// More than [`crate::MAX_CHUNKS`] chunks.
    TooMany,
    /// A frame after the end frame.
    AfterEnd,
    /// The file stopped before its end frame.
    Truncated,
    /// The end frame's count, length or digest differ from the chunks received.
    Mismatch,
    /// The OS random source couldn't be read.
    Random,
    /// A manifest entry the format doesn't allow (empty, `.`, `..` or a separator in a name,
    /// too deep, unknown entry type, bytes after the end), or one cut off at the manifest's end.
    BadManifest,
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Refused => "chunk refused: changed, out of place, repeated or under another key",
            Self::Malformed => "not a file-layer frame",
            Self::BadLength => "chunk empty or longer than 1 MiB",
            Self::AfterShort => "chunk after a short chunk",
            Self::TooMany => "too many chunks in one file",
            Self::AfterEnd => "frame after the end of the file",
            Self::Truncated => "file cut short before its end",
            Self::Mismatch => "file doesn't match its end frame",
            Self::Random => "OS random source unavailable",
            Self::BadManifest => "manifest entry not allowed",
        })
    }
}

impl std::error::Error for FileError {}
