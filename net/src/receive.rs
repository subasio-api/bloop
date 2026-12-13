//! The receiving side of a transfer over iroh connections (wire format in `transfer.rs`).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use iroh::endpoint::{Connection, ReadExactError, RecvStream, SendStream, VarInt};
use tokio::sync::mpsc;
use zeroize::Zeroizing;

use bloop_file_layer::{FILE_KEY_LEN, FileError, FileKey};

use crate::disk_error::DiskError;
use crate::incoming::IncomingFiles;
use crate::listing::Totals;
use crate::meter::Meter;
use crate::part::{PART_HEAD_LEN, Part};
use crate::part_sink::PartSink;
use crate::transfer::{Abort, FAILED, HEAD_LEN, LaneEnd, PAUSED, VERSION, ahead, check_lanes, first_failure, is_end, lock, read_frame};
use crate::transfer_error::TransferError;

/// What a lane's reader hands to its writing thread.
enum In {
    Part(Part),
    Frame(Vec<u8>),
}

type Shared = Arc<Mutex<IncomingFiles>>;

/// Receives the next transfer into `root`, the download folder (which must exist), over one
/// lane on each of `conns`: the same connections, in the same order, as the sender gave
/// [`crate::send_files`]. Returns where each file was saved, in the sender's order. On any
/// failure every unfinished file is deleted (files already saved stay) and the sender is told.
pub async fn receive_files(conns: &[Connection], root: impl Into<PathBuf>) -> Result<Vec<PathBuf>, TransferError> {
    receive_files_metered(conns, root, &Meter::new()).await
}

/// [`receive_files`], counting the file bytes written to disk on `meter` as they go.
pub async fn receive_files_metered(
    conns: &[Connection],
    root: impl Into<PathBuf>,
    meter: &Meter,
) -> Result<Vec<PathBuf>, TransferError> {
    match receive_resumable(conns, root.into(), None, None, meter, &Abort::new()).await? {
        Received::Saved(saved) => Ok(saved),
        Received::Paused(_) => unreachable!("nothing pauses it"),
    }
}

/// How a resumable receive ended.
pub(crate) enum Received {
    Saved(Vec<PathBuf>),
    /// Paused: the partial files stay, and this picks them up again.
    Paused(IncomingFiles),
}

/// [`receive_files_metered`] that stops when `pause` fires, keeping what has arrived. `prior`,
/// from an earlier pause of the same offer, means the sender resumes it: no manifest comes and
/// the parts it has are not sent again. `offered` is what the person accepted: a manifest listing
/// more is refused ([`IncomingFiles::within`]).
pub(crate) async fn receive_resumable(
    conns: &[Connection],
    root: PathBuf,
    offered: Option<Totals>,
    prior: Option<IncomingFiles>,
    meter: &Meter,
    pause: &Abort,
) -> Result<Received, TransferError> {
    check_lanes(conns.len())?;
    let mut sends = Vec::with_capacity(conns.len());
    let mut recvs = Vec::with_capacity(conns.len());
    for conn in conns {
        let (send, recv) = conn.accept_bi().await.map_err(TransferError::network)?;
        sends.push(send);
        recvs.push(recv);
    }
    let result = receive_on(&mut recvs, root, offered, prior, meter, pause).await;
    match &result {
        Ok(Received::Saved(saved)) => {
            let reply = (saved.len() as u64).to_be_bytes();
            sends[0].write_all(&reply).await.map_err(TransferError::network)?;
            for send in &mut sends {
                send.finish().map_err(TransferError::network)?;
            }
            // Wait until the sender has the answer, so closing the connection can't lose it.
            sends[0].stopped().await.map_err(TransferError::network)?;
        }
        Ok(Received::Paused(_)) => stop_all(&mut sends, &mut recvs, PAUSED),
        Err(_) => stop_all(&mut sends, &mut recvs, FAILED),
    }
    result
}

fn stop_all(sends: &mut [SendStream], recvs: &mut [RecvStream], code: u32) {
    for recv in recvs {
        let _ = recv.stop(VarInt::from_u32(code));
    }
    for send in sends {
        let _ = send.reset(VarInt::from_u32(code));
    }
}

async fn receive_on(
    recvs: &mut Vec<RecvStream>,
    root: PathBuf,
    offered: Option<Totals>,
    prior: Option<IncomingFiles>,
    meter: &Meter,
    pause: &Abort,
) -> Result<Received, TransferError> {
    let key = read_heads(recvs).await?;
    let resumed = prior.is_some();
    let files = match (prior, offered) {
        (Some(mut files), _) => {
            files.rekey(&key);
            files
        }
        (None, Some(offered)) => IncomingFiles::within(root, &key, offered),
        (None, None) => IncomingFiles::new(root, &key),
    };
    let files: Shared = Arc::new(Mutex::new(files));
    let result = receive_lanes(recvs, &files, meter, resumed, pause).await;
    // Every lane's writer has ended, so this is the last reference.
    let files = Arc::into_inner(files).expect("lanes have ended").into_inner().unwrap_or_else(|e| e.into_inner());
    match result {
        Ok(()) if pause.is_fired() && !files.is_complete() => Ok(Received::Paused(files)),
        Ok(()) => Ok(Received::Saved(files.finish()?)),
        // Dropping `files` deletes every unfinished file.
        Err(e) => Err(e),
    }
}

/// Reads every lane's head and checks they agree; the transfer key.
async fn read_heads(recvs: &mut [RecvStream]) -> Result<FileKey, TransferError> {
    let mut key = None::<Zeroizing<[u8; FILE_KEY_LEN]>>;
    let lanes = recvs.len();
    for (lane, recv) in recvs.iter_mut().enumerate() {
        let mut head = Zeroizing::new([0u8; HEAD_LEN]);
        recv.read_exact(head.as_mut_slice()).await.map_err(TransferError::network)?;
        if head[0] != VERSION {
            return Err(TransferError::Protocol("unknown version"));
        }
        if usize::from(head[HEAD_LEN - 2]) != lane || usize::from(head[HEAD_LEN - 1]) != lanes {
            return Err(TransferError::Protocol("lanes don't match"));
        }
        let this = Zeroizing::new(<[u8; FILE_KEY_LEN]>::try_from(&head[1..=FILE_KEY_LEN]).expect("key length"));
        match &key {
            None => key = Some(this),
            Some(first) if *first == this => {}
            Some(_) => return Err(TransferError::Protocol("lanes of different transfers")),
        }
    }
    Ok(FileKey::from_bytes(*key.expect("at least one lane")))
}

/// Takes the manifest from lane 0, then every lane's parts at once.
async fn receive_lanes(recvs: &mut Vec<RecvStream>, files: &Shared, meter: &Meter, resumed: bool, pause: &Abort) -> Result<(), TransferError> {
    if !resumed {
        receive_manifest(&mut recvs[0], files).await?;
    }
    let abort = Abort::new();
    let ahead = ahead(recvs.len());
    let tasks: Vec<_> = recvs
        .drain(..)
        .map(|recv| tokio::spawn(receive_lane(recv, files.clone(), ahead, abort.clone(), pause.clone(), meter.clone())))
        .collect();
    let mut ends = Vec::with_capacity(tasks.len());
    for task in tasks {
        let (recv, end) = task.await.expect("a lane doesn't panic");
        recvs.push(recv);
        ends.push(end);
    }
    first_failure(ends)
}

async fn receive_manifest(recv: &mut RecvStream, files: &Shared) -> Result<(), TransferError> {
    loop {
        let frame = read_frame(recv).await?.ok_or(FileError::Truncated)?;
        let end = is_end(&frame);
        let shared = files.clone();
        tokio::task::spawn_blocking(move || lock(&shared).open_manifest(&frame)).await.expect("doesn't panic")?;
        if end {
            return if lock(files).has_manifest() { Ok(()) } else { Err(FileError::Truncated.into()) };
        }
    }
}

/// Runs one lane until its stream ends, it fails, another lane does, or the receiver pauses.
async fn receive_lane(mut recv: RecvStream, files: Shared, ahead: usize, abort: Abort, pause: Abort, meter: Meter) -> (RecvStream, LaneEnd) {
    let (tx, rx) = mpsc::channel::<In>(ahead);
    let writer = tokio::task::spawn_blocking(move || write_lane(rx, &files, &meter));
    let mut paused = false;
    let read = tokio::select! {
        read = read_parts(&mut recv, tx) => Some(read),
        () = abort.fired() => None,
        () = pause.fired() => {
            paused = true;
            None
        }
    };
    // The writer ends once the reader (and its sender) is gone, closing its part's handle.
    let written = writer.await.expect("the writer doesn't panic");
    // The writer's own error counts even when the abort came first: it may be the cause.
    let end = match (read, written) {
        (_, Err(e)) => LaneEnd::Failed(e.into()),
        (None, Ok(())) if paused => LaneEnd::Paused,
        (None, Ok(())) => LaneEnd::Aborted,
        (Some(Err(e)), Ok(())) => LaneEnd::Failed(e),
        (Some(Ok(())), Ok(())) => LaneEnd::Done,
    };
    if matches!(end, LaneEnd::Failed(_)) {
        abort.fire();
    }
    (recv, end)
}

/// Reads parts until the stream ends cleanly between two, or the writer stops.
async fn read_parts(recv: &mut RecvStream, tx: mpsc::Sender<In>) -> Result<(), TransferError> {
    loop {
        let mut head = [0u8; PART_HEAD_LEN];
        match recv.read_exact(&mut head).await {
            Ok(()) => {}
            Err(ReadExactError::FinishedEarly(0)) => return Ok(()),
            Err(e) => return Err(TransferError::network(e)),
        }
        if tx.send(In::Part(Part::from_bytes(head))).await.is_err() {
            // The writer refused; its error is the one to report.
            return Ok(());
        }
        loop {
            let frame = read_frame(recv).await?.ok_or(FileError::Truncated)?;
            let end = is_end(&frame);
            if tx.send(In::Frame(frame)).await.is_err() {
                return Ok(());
            }
            if end {
                break;
            }
        }
    }
}

/// Writes this lane's parts as they come; syncs and places each file whose last part it wrote.
fn write_lane(mut rx: mpsc::Receiver<In>, files: &Mutex<IncomingFiles>, meter: &Meter) -> Result<(), DiskError> {
    let mut current: Option<(Part, PartSink)> = None;
    while let Some(next) = rx.blocking_recv() {
        match next {
            In::Part(part) => current = Some((part, lock(files).start(part)?)),
            In::Frame(frame) => {
                let (part, sink) = current.as_mut().ok_or(DiskError::BadPart)?;
                let written = sink.write(&frame)?;
                meter.count(&frame);
                let Some(handle) = written else { continue };
                let part = *part;
                current = None;
                if lock(files).part_done(part)? {
                    // Every other part's writes have returned, so syncing any handle covers them.
                    // Once per file, data only: its times needn't reach the disk first.
                    handle.sync_data()?;
                    drop(handle);
                    lock(files).place(part.file)?;
                }
            }
        }
    }
    // Stopped mid-part (paused, or another lane failed): keep what was written and checked.
    if let Some((part, sink)) = current {
        let next = sink.pause()?;
        lock(files).pause_part(part, next);
    }
    Ok(())
}
