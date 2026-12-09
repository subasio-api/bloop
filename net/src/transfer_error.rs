//! Why sending or receiving files over a connection failed.

use std::fmt;

use crate::disk_error::DiskError;
use crate::file_error::FileError;

/// What stopped a transfer.
#[derive(Debug)]
pub enum TransferError {
    /// A file couldn't be read or saved, or a frame didn't check out.
    Disk(DiskError),
    /// The connection or stream failed, or the other side stopped the transfer.
    Network(Box<dyn std::error::Error + Send + Sync>),
    /// The other side doesn't speak this transfer protocol (or this version of it).
    Protocol(&'static str),
    /// The receiver saved a different number of files than were sent.
    Incomplete {
        /// Files sent.
        sent: u64,
        /// Files the receiver says it saved.
        saved: u64,
    },
    /// The sender has no such offer: withdrawn, already fetched, or never made.
    NoOffer,
    /// One side cancelled the transfer.
    Cancelled,
}

impl TransferError {
    pub(crate) fn network(e: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Network(Box::new(e))
    }
}

impl fmt::Display for TransferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disk(e) => write!(f, "{e}"),
            Self::Network(e) => write!(f, "connection: {e}"),
            Self::Protocol(what) => write!(f, "not a bloop transfer: {what}"),
            Self::Incomplete { sent, saved } => write!(f, "sent {sent} files, the other side saved {saved}"),
            Self::NoOffer => f.write_str("the sender has no such offer any more"),
            Self::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for TransferError {}

impl From<DiskError> for TransferError {
    fn from(e: DiskError) -> Self {
        Self::Disk(e)
    }
}

impl From<FileError> for TransferError {
    fn from(e: FileError) -> Self {
        Self::Disk(e.into())
    }
}
