//! Why reading a file to send, or saving a received one, failed.

use std::{fmt, io};

use bloop_file_layer::FileError;

/// Why a file couldn't be read for sending or saved on arrival.
#[derive(Debug)]
pub enum DiskError {
    /// The file system refused (no space, no permission, a folder in the way...).
    Io(io::Error),
    /// A frame didn't open or check out ([`FileError`]).
    File(FileError),
    /// The sender sent more or fewer bytes than the manifest said.
    WrongSize,
    /// The file to send no longer has the size it was listed with.
    Changed,
    /// The other side asked to resume past the end of the file.
    BadResume,
    /// A path that names nothing, or would leave the download folder.
    BadPath,
    /// Every numbered variant of the name is taken.
    NoFreeName,
    /// An earlier write failed, so this file can only be resumed or discarded.
    Stopped,
    /// A part the manifest doesn't list, one sent twice, or one before the manifest.
    BadPart,
    /// The manifest lists more files, folders or bytes than the offer the receiver accepted.
    OverOffer,
}

impl fmt::Display for DiskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "file system: {e}"),
            Self::File(e) => write!(f, "{e}"),
            Self::WrongSize => f.write_str("file size differs from the manifest"),
            Self::Changed => f.write_str("file changed since it was listed"),
            Self::BadResume => f.write_str("resume point past the end of the file"),
            Self::BadPath => f.write_str("path names nothing or leaves the download folder"),
            Self::NoFreeName => f.write_str("no free name for the file"),
            Self::Stopped => f.write_str("file stopped after an earlier error"),
            Self::BadPart => f.write_str("a part the manifest doesn't list, or sent twice"),
            Self::OverOffer => f.write_str("the sender sent more than it offered"),
        }
    }
}

impl std::error::Error for DiskError {}

impl From<io::Error> for DiskError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<FileError> for DiskError {
    fn from(e: FileError) -> Self {
        Self::File(e)
    }
}
