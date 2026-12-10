//! Why a Capsule couldn't be made or opened.

use std::{fmt, io};

use crate::disk_error::DiskError;
use crate::file_error::FileError;

/// Why a Capsule couldn't be made or opened.
#[derive(Debug)]
pub enum CapsuleError {
    /// No key given opens it: it was made for someone else (or by someone who isn't a contact),
    /// or it isn't a Capsule.
    NotForYou,
    /// A record after the first doesn't open, or holds what no Capsule holds: it was changed.
    Damaged,
    /// It ends before its last record, or its contents end early.
    Truncated,
    /// Bytes after its contents or after its last record.
    Extra,
    /// Made by a newer version of Bloop.
    Newer,
    /// The OS random source couldn't be read.
    Random,
    /// Reading or writing the Capsule failed.
    Io(io::Error),
    /// A file in it couldn't be read, opened or saved.
    Disk(DiskError),
}

impl fmt::Display for CapsuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotForYou => f.write_str("this Capsule isn't for this device, or isn't a Capsule"),
            Self::Damaged => f.write_str("the Capsule was changed"),
            Self::Truncated => f.write_str("the Capsule is cut short"),
            Self::Extra => f.write_str("the Capsule has bytes after its end"),
            Self::Newer => f.write_str("the Capsule was made by a newer version of Bloop"),
            Self::Random => f.write_str("OS random source unavailable"),
            Self::Io(e) => write!(f, "capsule file: {e}"),
            Self::Disk(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for CapsuleError {}

impl From<io::Error> for CapsuleError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<DiskError> for CapsuleError {
    fn from(e: DiskError) -> Self {
        Self::Disk(e)
    }
}

impl From<FileError> for CapsuleError {
    fn from(e: FileError) -> Self {
        Self::Disk(e.into())
    }
}
