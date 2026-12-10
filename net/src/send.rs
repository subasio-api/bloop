//! The sending side of a transfer over iroh connections (wire format in `transfer.rs`).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::endpoint::{Connection, SendStream, VarInt};
use tokio::sync::mpsc;

use crate::disk_error::DiskError;
use bloop_file_layer::FileKey;
use crate::meter::Meter;
use crate::outgoing::{Outgoing, OutgoingFiles};
use crate::part::Part;
use crate::resume::Have;
use crate::transfer::{Abort, FAILED, LaneEnd, ahead, check_lanes, first_failure, head, lock};
use crate::transfer_error::TransferError;

/// What a lane's sealing thread hands to the network.
enum Out {
    Part(Part),
    Frame(Vec<u8>),
}

/// Sends `items` under the transfer key `key`, over one lane on each of `conns` (1 to
/// [`crate::MAX_LANES`], all to the same contact; the same connection may be given more than
/// once). Returns the number of files the other side saved, which is all of them: anything less
/// is an error. Every file is listed (and its size read) before anything is sent, so a missing
/// file fails without opening a stream.
pub async fn send_files(conns: &[Connection], key: &FileKey, items: Vec<Outgoing>) -> Result<u64, TransferError> {
    send_files_metered(conns, key, items, &Meter::new()).await
}

/// [`send_files`], counting the file bytes handed to the network on `meter` as they go.
pub async fn send_files_metered(
    conns: &[Connection],
    key: &FileKey,
    items: Vec<Outgoing>,
    meter: &Meter,
) -> Result<u64, TransferError> {
    send_resumed(conns, key, items, None, meter).await
}

/// [`send_files_metered`] to a receiver that may already have some of the files (`have`, from
/// a paused fetch of the same offer): no manifest goes, and only what it lacks. The meter starts
/// at the bytes it has.
pub(crate) async fn send_resumed(
    conns: &[Connection],
    key: &FileKey,
    items: Vec<Outgoing>,
    have: Option<Have>,
    meter: &Meter,
) -> Result<u64, TransferError> {
    check_lanes(conns.len())?;
    let mut files = OutgoingFiles::new(key, items)?;
    if let Some(have) = have {
        meter.set(files.resume(have));
    }
    let sent = files.file_count();
    let mut manifest = files.take_manifest();
    let files = Arc::new(Mutex::new(files));

    let mut streams = Vec::with_capacity(conns.len());
    for conn in conns {
        match conn.open_bi().await {
            Ok(stream) => streams.push(stream),
            Err(e) => {
                for (mut send, _) in streams {
                    let _ = send.reset(VarInt::from_u32(FAILED));
                }
                return Err(TransferError::network(e));
            }
        }
    }

    let abort = Abort::new();
    let mut lanes = Vec::with_capacity(streams.len());
    let mut replies = Vec::with_capacity(streams.len());
    for (lane, (send, recv)) in streams.into_iter().enumerate() {
        let head = head(key.as_bytes(), lane, conns.len());
        let manifest = std::mem::take(&mut manifest);
        let (files, key, abort, meter) = (files.clone(), key.clone(), abort.clone(), meter.clone());
        let ahead = ahead(conns.len());
        lanes.push(tokio::spawn(send_lane(send, head, manifest, files, key, ahead, abort, meter)));
        replies.push(recv);
    }
    let mut sends = Vec::with_capacity(lanes.len());
    let mut ends = Vec::with_capacity(lanes.len());
    for lane in lanes {
        let (send, end) = lane.await.expect("a lane doesn't panic");
        sends.push(send);
        ends.push(end);
    }
    if let Err(e) = first_failure(ends) {
        for send in &mut sends {
            let _ = send.reset(VarInt::from_u32(FAILED));
        }
        return Err(e);
    }
    for send in &mut sends {
        send.finish().map_err(TransferError::network)?;
    }
    let reply = replies[0].read_to_end(8).await.map_err(TransferError::network)?;
    let saved = u64::from_be_bytes(reply.try_into().map_err(|_| TransferError::Protocol("short reply"))?);
    if saved != sent {
        return Err(TransferError::Incomplete { sent, saved });
    }
    Ok(saved)
}

/// Runs one lane until its parts run out, it fails, or another lane does.
#[allow(clippy::too_many_arguments)]
async fn send_lane(
    mut send: SendStream,
    head: [u8; crate::transfer::HEAD_LEN],
    manifest: Vec<Vec<u8>>,
    files: Arc<Mutex<OutgoingFiles>>,
    key: FileKey,
    ahead: usize,
    abort: Abort,
    meter: Meter,
) -> (SendStream, LaneEnd) {
    let end = tokio::select! {
        written = write_lane(&mut send, &head, manifest, files, key, ahead, &meter) => match written {
            Ok(()) => LaneEnd::Done,
            Err(e) => {
                abort.fire();
                LaneEnd::Failed(e)
            }
        },
        () = abort.fired() => LaneEnd::Aborted,
    };
    (send, end)
}

async fn write_lane(
    send: &mut SendStream,
    head: &[u8],
    manifest: Vec<Vec<u8>>,
    files: Arc<Mutex<OutgoingFiles>>,
    key: FileKey,
    ahead: usize,
    meter: &Meter,
) -> Result<(), TransferError> {
    let (tx, mut rx) = mpsc::channel::<Result<Out, DiskError>>(ahead);
    // Stops by itself once the parts run out, fail, or nobody is listening any more.
    tokio::task::spawn_blocking(move || seal_lane(&tx, manifest, &files, &key));
    // Small things (heads, lengths, small frames) are gathered into writes of at least `FILL`
    // bytes. Written as they come, small files would go out as a full packet then a tiny one,
    // over and over; while the receiver is busy saving, QUIC (noq 1.6) holds what it hasn't read
    // as separate pieces, and over 1,024 pieces of a stream it can't merge (a tiny one between
    // full ones stays apart) close the connection. Full packets keep a stream's whole receive
    // window (1.25 MB) well under that.
    let mut batch = Vec::with_capacity(BATCH);
    batch.extend_from_slice(head);
    // The manifest's frames (lane 0, before any part) carry no file bytes.
    let mut in_part = false;
    loop {
        let next = if batch.is_empty() {
            rx.recv().await
        } else {
            match tokio::time::timeout(LINGER, rx.recv()).await {
                Ok(next) => next,
                // Nothing more for a while: send what there is.
                Err(_) => {
                    write(send, &mut batch).await?;
                    continue;
                }
            }
        };
        let Some(next) = next else { break };
        match next? {
            Out::Part(part) => {
                in_part = true;
                batch.extend_from_slice(&part.to_bytes());
            }
            Out::Frame(frame) => {
                let len = u32::try_from(frame.len()).expect("frames are at most MAX_FRAME_LEN");
                batch.extend_from_slice(&len.to_be_bytes());
                if frame.len() < BATCH {
                    batch.extend_from_slice(&frame);
                } else {
                    write(send, &mut batch).await?;
                    send.write_all(&frame).await.map_err(TransferError::network)?;
                }
                if in_part {
                    meter.count(&frame);
                }
            }
        }
        if batch.len() >= FILL {
            write(send, &mut batch).await?;
        }
    }
    write(send, &mut batch).await
}

/// A frame this big or bigger is written on its own, not copied into a batch.
const BATCH: usize = 64 * 1024;
/// Small things are written once this many bytes have gathered...
const FILL: usize = 16 * 1024;
/// ...or once nothing more has come for this long.
const LINGER: Duration = Duration::from_millis(5);

async fn write(send: &mut SendStream, batch: &mut Vec<u8>) -> Result<(), TransferError> {
    if !batch.is_empty() {
        send.write_all(batch).await.map_err(TransferError::network)?;
        batch.clear();
    }
    Ok(())
}

/// Reads and seals this lane's share: the manifest (lane 0 only), then whichever part is next
/// until none are left. Returns early once the lane has stopped listening or a part fails (the
/// error is the last thing sent).
fn seal_lane(tx: &mpsc::Sender<Result<Out, DiskError>>, manifest: Vec<Vec<u8>>, files: &Mutex<OutgoingFiles>, key: &FileKey) {
    for frame in manifest {
        if tx.blocking_send(Ok(Out::Frame(frame))).is_err() {
            return;
        }
    }
    loop {
        let Some(next) = lock(files).next_part() else { return };
        if tx.blocking_send(Ok(Out::Part(next.part))).is_err() {
            return;
        }
        let mut source = match next.open(key) {
            Ok(source) => source,
            Err(e) => {
                let _ = tx.blocking_send(Err(e));
                return;
            }
        };
        loop {
            match source.next_frame() {
                Ok(Some(frame)) => {
                    if tx.blocking_send(Ok(Out::Frame(frame))).is_err() {
                        return;
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    let _ = tx.blocking_send(Err(e));
                    return;
                }
            }
        }
    }
}
