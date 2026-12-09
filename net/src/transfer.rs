//! Sending files over iroh connections with the file layer (`docs/connectivity.md`, "File
//! layer"): the connection's TLS is the first layer, the sealed frames the second.
//!
//! One transfer runs over one or more lanes: a bidirectional QUIC stream on each of up to
//! [`MAX_LANES`] connections to the same contact (one connection is limited by its own
//! congestion control and packet processing; several share the work). Every lane starts with a
//! version byte, the transfer's random [`crate::FileKey`] (only ever inside a connection the
//! caller has already authenticated), the lane's number and the number of lanes. Lane 0 then
//! carries the sealed manifest. After that each lane carries whole parts ([`crate::Part`]),
//! whichever the sender's next free lane takes: a part header, then the part's frames as
//! `length (4, big-endian) | frame`, the last one an end frame. A lane ends with its stream,
//! between parts. Once every file has checked out the receiver answers on lane 0 with how many
//! it saved (8 bytes, big-endian); on any error it stops every lane instead.
//!
//! Reading and sealing, and opening and writing, run on blocking threads (one per lane), a few
//! frames ahead of the network at most, so the network, the crypto and the disk work at the
//! same time and memory stays flat for any size or number of files.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use iroh::endpoint::{ReadExactError, RecvStream};
use tokio::sync::watch;

use crate::chunks::{KIND_END, MAX_FRAME_LEN};
use crate::disk_error::DiskError;
use crate::file_key::FILE_KEY_LEN;
use crate::transfer_error::TransferError;

/// First byte of every lane.
pub(crate) const VERSION: u8 = 2;
/// Most lanes (connections) one transfer may use.
pub const MAX_LANES: usize = 16;
/// Length of a lane's head: version, key, lane number, number of lanes.
pub(crate) const HEAD_LEN: usize = 1 + FILE_KEY_LEN + 2;
/// Frames sealed or received ahead of the other end of the pipeline, at most, shared by the
/// lanes so memory doesn't grow with their number.
const AHEAD: usize = 2;

/// Frames one of `lanes` lanes may hold ahead: its share of [`AHEAD`], at least one.
pub(crate) fn ahead(lanes: usize) -> usize {
    (AHEAD / lanes).max(1)
}
/// Stream error code: the transfer failed on this side.
pub(crate) const FAILED: u32 = 1;
/// Connection close code: the receiver paused; the sender keeps the offer for it to resume.
pub(crate) const PAUSED: u32 = 4;
/// Connection close code: either side cancelled; the offer is gone and partial files deleted.
pub(crate) const CANCELLED: u32 = 5;

/// How one lane ended.
pub(crate) enum LaneEnd {
    Done,
    Failed(TransferError),
    /// Stopped because another lane failed.
    Aborted,
    /// Stopped because the receiver paused the transfer.
    Paused,
}

/// Tells every lane of a transfer to stop once one has failed.
#[derive(Clone)]
pub(crate) struct Abort(Arc<watch::Sender<bool>>);

impl Abort {
    pub(crate) fn new() -> Self {
        Self(Arc::new(watch::channel(false).0))
    }

    pub(crate) fn fire(&self) {
        self.0.send_replace(true);
    }

    pub(crate) fn is_fired(&self) -> bool {
        *self.0.borrow()
    }

    /// Resolves once [`Abort::fire`] has been called, by any lane.
    pub(crate) async fn fired(&self) {
        let mut rx = self.0.subscribe();
        // The sender lives in `self`, so this only returns once fired.
        let _ = rx.wait_for(|fired| *fired).await;
    }
}

/// The failure that stopped the transfer; `Ok` if every lane finished. A lane that failed only
/// because the files were already stopped (by another lane's error) is not the cause.
pub(crate) fn first_failure(ends: Vec<LaneEnd>) -> Result<(), TransferError> {
    let mut aborted = false;
    let mut after = None;
    for end in ends {
        match end {
            LaneEnd::Done | LaneEnd::Paused => {}
            LaneEnd::Failed(TransferError::Disk(DiskError::Stopped)) => {
                after.get_or_insert(TransferError::Disk(DiskError::Stopped));
            }
            LaneEnd::Failed(e) => return Err(e),
            LaneEnd::Aborted => aborted = true,
        }
    }
    if let Some(e) = after {
        return Err(e);
    }
    // Only a failed lane fires the abort, so `aborted` comes with a failure; never report success
    // for a lane that didn't finish, all the same.
    if aborted { Err(TransferError::Protocol("a lane stopped")) } else { Ok(()) }
}

/// Checks the number of lanes asked for.
pub(crate) fn check_lanes(lanes: usize) -> Result<(), TransferError> {
    if (1..=MAX_LANES).contains(&lanes) { Ok(()) } else { Err(TransferError::Protocol("1 to 16 connections")) }
}

/// A lane's head.
pub(crate) fn head(key: &[u8; FILE_KEY_LEN], lane: usize, lanes: usize) -> [u8; HEAD_LEN] {
    let mut head = [0u8; HEAD_LEN];
    head[0] = VERSION;
    head[1..=FILE_KEY_LEN].copy_from_slice(key);
    head[HEAD_LEN - 2] = lane as u8;
    head[HEAD_LEN - 1] = lanes as u8;
    head
}

/// True for a frame that ends a run (the manifest or a part).
pub(crate) fn is_end(frame: &[u8]) -> bool {
    frame.first() == Some(&KIND_END)
}

/// Reads the next `length | frame`; `None` if the stream ended cleanly just before it.
pub(crate) async fn read_frame(recv: &mut RecvStream) -> Result<Option<Vec<u8>>, TransferError> {
    let mut len = [0u8; 4];
    match recv.read_exact(&mut len).await {
        Ok(()) => {}
        Err(ReadExactError::FinishedEarly(0)) => return Ok(None),
        Err(e) => return Err(TransferError::network(e)),
    }
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_FRAME_LEN {
        return Err(TransferError::Protocol("frame too long"));
    }
    let mut frame = vec![0u8; len];
    recv.read_exact(&mut frame).await.map_err(TransferError::network)?;
    Ok(Some(frame))
}

/// Locks state shared between lanes. Nothing panics while holding it, but a poisoned lock
/// would still hold consistent state, so it is used as is.
pub(crate) fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}
