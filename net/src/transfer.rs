//! Sending files over an iroh connection with the file layer (`docs/connectivity.md`, "File
//! layer"): the connection's TLS is the first layer, the sealed frames the second.
//!
//! One transfer is one bidirectional QUIC stream, opened by the sender. It carries a version
//! byte, the transfer's random [`FileKey`] (only ever inside the connection, which the caller has
//! already authenticated), then every frame of [`OutgoingFrames`] as `length (4, big-endian) |
//! frame`, and ends with the stream. The receiver answers with how many files it saved (8 bytes,
//! big-endian) once every one has checked out, and stops the stream on any error instead.
//!
//! Reading and sealing, and opening and writing, run on blocking threads, a few frames ahead of
//! the network at most, so the network, the crypto and the disk work at the same time and
//! memory stays flat for any size or number of files.

use std::path::PathBuf;

use iroh::endpoint::{Connection, ReadExactError, RecvStream, SendStream, VarInt};
use tokio::sync::mpsc;
use zeroize::Zeroizing;

use crate::chunks::MAX_FRAME_LEN;
use crate::disk_error::DiskError;
use crate::file_key::{FILE_KEY_LEN, FileKey};
use crate::incoming::IncomingFiles;
use crate::outgoing::{Outgoing, OutgoingFrames};
use crate::transfer_error::TransferError;

/// First byte of every transfer stream.
const VERSION: u8 = 1;
/// Frames sealed or received ahead of the other end of the pipeline, at most.
const AHEAD: usize = 4;
/// Stream error code: the transfer failed on this side.
const FAILED: u32 = 1;

/// Sends `items` over `conn` under the transfer key `key`. Returns the number of files the
/// other side saved, which is all of them: anything less is an error. Every file is listed (and
/// its size read) before anything is sent, so a missing file fails without opening a stream.
pub async fn send_files(conn: &Connection, key: &FileKey, items: Vec<Outgoing>) -> Result<u64, TransferError> {
    let sent = items.iter().filter(|item| matches!(item, Outgoing::File { .. })).count() as u64;
    let frames = OutgoingFrames::new(key, items)?;
    let (mut send, mut recv) = conn.open_bi().await.map_err(TransferError::network)?;
    if let Err(e) = send_frames(&mut send, key, frames).await {
        let _ = send.reset(VarInt::from_u32(FAILED));
        return Err(e);
    }
    send.finish().map_err(TransferError::network)?;
    let reply = recv.read_to_end(8).await.map_err(TransferError::network)?;
    let saved = u64::from_be_bytes(reply.try_into().map_err(|_| TransferError::Protocol("short reply"))?);
    if saved != sent {
        return Err(TransferError::Incomplete { sent, saved });
    }
    Ok(saved)
}

async fn send_frames(send: &mut SendStream, key: &FileKey, mut frames: OutgoingFrames) -> Result<(), TransferError> {
    let mut head = Zeroizing::new([0u8; 1 + FILE_KEY_LEN]);
    head[0] = VERSION;
    head[1..].copy_from_slice(key.as_bytes());
    send.write_all(head.as_slice()).await.map_err(TransferError::network)?;

    let (tx, mut rx) = mpsc::channel::<Result<Option<Vec<u8>>, DiskError>>(AHEAD);
    // Stops by itself once the frames run out, fail, or nobody is listening any more.
    tokio::task::spawn_blocking(move || {
        loop {
            let next = frames.next_frame();
            let last = !matches!(next, Ok(Some(_)));
            if tx.blocking_send(next).is_err() || last {
                break;
            }
        }
    });
    while let Some(next) = rx.recv().await {
        let Some(frame) = next? else { return Ok(()) };
        let len = u32::try_from(frame.len()).expect("frames are at most MAX_FRAME_LEN");
        send.write_all(&len.to_be_bytes()).await.map_err(TransferError::network)?;
        send.write_all(&frame).await.map_err(TransferError::network)?;
    }
    unreachable!("the reader always sends its last result before stopping")
}

/// Receives the next transfer on `conn` into `root`, the download folder (which must exist).
/// Returns where each file was saved, in the sender's order. On any failure the file being
/// written is deleted (files already saved stay) and the sender is told.
pub async fn receive_files(conn: &Connection, root: impl Into<PathBuf>) -> Result<Vec<PathBuf>, TransferError> {
    let (mut send, mut recv) = conn.accept_bi().await.map_err(TransferError::network)?;
    let result = receive_on(&mut recv, root.into()).await;
    match &result {
        Ok(saved) => {
            send.write_all(&(saved.len() as u64).to_be_bytes()).await.map_err(TransferError::network)?;
            send.finish().map_err(TransferError::network)?;
            // Wait until the sender has the answer, so closing the connection can't lose it.
            send.stopped().await.map_err(TransferError::network)?;
        }
        Err(_) => {
            let _ = recv.stop(VarInt::from_u32(FAILED));
            let _ = send.reset(VarInt::from_u32(FAILED));
        }
    }
    result
}

async fn receive_on(recv: &mut RecvStream, root: PathBuf) -> Result<Vec<PathBuf>, TransferError> {
    let mut head = Zeroizing::new([0u8; 1 + FILE_KEY_LEN]);
    recv.read_exact(head.as_mut_slice()).await.map_err(TransferError::network)?;
    if head[0] != VERSION {
        return Err(TransferError::Protocol("unknown version"));
    }
    let key = FileKey::from_bytes(head[1..].try_into().expect("key length"));

    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(AHEAD);
    let writer = tokio::task::spawn_blocking(move || {
        let mut files = IncomingFiles::new(root, &key);
        while let Some(frame) = rx.blocking_recv() {
            files.write(&frame)?;
        }
        files.finish()
    });
    let read = read_frames(recv, tx).await;
    // The writer ends once `tx` is gone: with the files, or having deleted the unfinished one.
    let written = writer.await.expect("the writer doesn't panic");
    read?;
    Ok(written?)
}

/// Reads frames until the stream ends cleanly between two frames, or the writer stops.
async fn read_frames(recv: &mut RecvStream, tx: mpsc::Sender<Vec<u8>>) -> Result<(), TransferError> {
    loop {
        let mut len = [0u8; 4];
        match recv.read_exact(&mut len).await {
            Ok(()) => {}
            Err(ReadExactError::FinishedEarly(0)) => return Ok(()),
            Err(e) => return Err(TransferError::network(e)),
        }
        let len = u32::from_be_bytes(len) as usize;
        if len > MAX_FRAME_LEN {
            return Err(TransferError::Protocol("frame too long"));
        }
        let mut frame = vec![0u8; len];
        recv.read_exact(&mut frame).await.map_err(TransferError::network)?;
        if tx.send(frame).await.is_err() {
            // The writer refused a frame; its error is the one to report.
            return Ok(());
        }
    }
}
