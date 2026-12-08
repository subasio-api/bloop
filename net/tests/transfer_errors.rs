//! Transfers that go wrong (C6): whatever breaks, the receiver keeps the files that checked out,
//! deletes the one it was writing, never shows a partial file, and both sides get an error.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bloop_net::{
    CHUNK_LEN, DiskError, FileError, FileKey, IncomingFiles, MAX_FRAME_LEN, Outgoing, OutgoingFrames, TransferError,
    receive_files, send_files,
};
use common::{Pair, TempDir, tree};
use iroh::endpoint::Connection;

const LIMIT: Duration = Duration::from_secs(30);

/// How a hand-written sender ends its stream.
#[derive(Clone, Copy)]
enum End {
    Finish,
    Reset,
}

/// Sends a version byte, `key` and `frames` the way `send_files` does, then ends as told; the
/// answer, if any.
async fn send_raw(conn: &Connection, version: u8, key: &FileKey, frames: &[Vec<u8>], end: End) -> Option<Vec<u8>> {
    let (mut send, mut recv) = conn.open_bi().await.expect("stream");
    send.write_all(&[version]).await.ok()?;
    send.write_all(key.as_bytes()).await.ok()?;
    for frame in frames {
        send.write_all(&(frame.len() as u32).to_be_bytes()).await.ok()?;
        send.write_all(frame).await.ok()?;
    }
    match end {
        End::Finish => send.finish().ok()?,
        End::Reset => send.reset(9u32.into()).ok()?,
    }
    recv.read_to_end(8).await.ok()
}

/// A short file `first.txt`, then 3 MiB+ in `second.bin`, and every frame of both.
fn two_files(src: &Path, key: &FileKey) -> Vec<Vec<u8>> {
    fs::write(src.join("first"), b"saved before the trouble").unwrap();
    fs::write(src.join("second"), vec![7u8; 3 * CHUNK_LEN + 5]).unwrap();
    let items = vec![Outgoing::file(src.join("first"), &["first.txt"]), Outgoing::file(src.join("second"), &["second.bin"])];
    let mut frames = OutgoingFrames::new(key, items).unwrap();
    std::iter::from_fn(|| frames.next_frame().unwrap()).collect()
}

type Received = Result<Vec<PathBuf>, TransferError>;

/// Feeds `receive_files` by hand (version byte, `key`, `frames`, then `end`); what it returned
/// and the answer the sender got.
async fn receive_raw(dst: &Path, version: u8, key: &FileKey, frames: Vec<Vec<u8>>, end: End) -> (Received, Option<Vec<u8>>) {
    tokio::time::timeout(LIMIT, async {
        let pair = Pair::connect().await;
        let receiving = {
            let (conn, root) = (pair.from_sender.clone(), dst.to_path_buf());
            tokio::spawn(async move { receive_files(&conn, root).await })
        };
        let answer = send_raw(&pair.to_receiver, version, key, &frames, end).await;
        let received = receiving.await.unwrap();
        pair.close().await;
        (received, answer)
    })
    .await
    .expect("finishes in time")
}

#[tokio::test]
async fn a_sender_that_stops_mid_file_leaves_only_the_finished_files() {
    for end in [End::Reset, End::Finish] {
        let (src, dst) = (TempDir::new("cut-src"), TempDir::new("cut-dst"));
        let key = FileKey::random().unwrap();
        let mut frames = two_files(src.path(), &key);
        // Manifest (1), first file (2), then 2 of the second file's 4 chunks and no end frame.
        frames.truncate(1 + 2 + 2);
        let (received, answer) = receive_raw(dst.path(), 1, &key, frames, end).await;
        match received {
            Err(TransferError::Network(_)) | Err(TransferError::Disk(DiskError::File(FileError::Truncated))) => {}
            other => panic!("expected the transfer to fail, got {other:?}"),
        }
        assert_eq!(answer, None, "no count of saved files is sent");
        let left = tree(dst.path());
        match end {
            // The stream ended cleanly, so everything sent was read: the first file stays.
            End::Finish => assert_eq!(left, ["first.txt"], "the first file stays, the cut one is gone"),
            // A reset drops what wasn't read yet, so the first file may not have arrived.
            End::Reset => assert!(left.is_empty() || left == ["first.txt"], "{left:?}"),
        }
        if !left.is_empty() {
            assert_eq!(fs::read(dst.path().join("first.txt")).unwrap(), b"saved before the trouble");
        }
    }
}

#[tokio::test]
async fn a_changed_frame_stops_the_transfer() {
    let (src, dst) = (TempDir::new("flip-src"), TempDir::new("flip-dst"));
    let key = FileKey::random().unwrap();
    let mut frames = two_files(src.path(), &key);
    // A bit flipped in the second file's second chunk.
    let frame = &mut frames[1 + 2 + 1];
    let last = frame.len() - 1;
    frame[last / 2] ^= 0x10;
    let (received, answer) = receive_raw(dst.path(), 1, &key, frames, End::Finish).await;
    assert!(matches!(received, Err(TransferError::Disk(DiskError::File(FileError::Refused)))), "{received:?}");
    assert_eq!(answer, None);
    assert_eq!(tree(dst.path()), ["first.txt"]);
}

#[tokio::test]
async fn the_wrong_key_saves_nothing() {
    let (src, dst) = (TempDir::new("key-src"), TempDir::new("key-dst"));
    let frames = two_files(src.path(), &FileKey::random().unwrap());
    let (received, _) = receive_raw(dst.path(), 1, &FileKey::random().unwrap(), frames, End::Finish).await;
    assert!(matches!(received, Err(TransferError::Disk(DiskError::File(FileError::Refused)))), "{received:?}");
    assert!(tree(dst.path()).is_empty());
}

#[tokio::test]
async fn another_version_or_an_oversized_frame_is_refused() {
    let (src, dst) = (TempDir::new("ver-src"), TempDir::new("ver-dst"));
    let key = FileKey::random().unwrap();
    let frames = two_files(src.path(), &key);
    let (received, _) = receive_raw(dst.path(), 2, &key, frames, End::Finish).await;
    assert!(matches!(received, Err(TransferError::Protocol(_))), "{received:?}");

    // A length over the largest frame is refused before anything that size is read or held.
    let (received, _) = receive_raw(dst.path(), 1, &key, vec![vec![0u8; MAX_FRAME_LEN + 1]], End::Finish).await;
    assert!(matches!(received, Err(TransferError::Protocol("frame too long"))), "{received:?}");
    assert!(tree(dst.path()).is_empty());
}

#[tokio::test]
async fn a_missing_file_fails_before_anything_is_sent() {
    tokio::time::timeout(LIMIT, async {
        let (src, dst) = (TempDir::new("miss-src"), TempDir::new("miss-dst"));
        let pair = Pair::connect().await;
        let key = FileKey::random().unwrap();
        fs::write(src.path().join("here"), b"here").unwrap();
        let items = vec![Outgoing::file(src.path().join("here"), &["here"]), Outgoing::file(src.path().join("gone"), &["gone"])];
        let sent = send_files(&pair.to_receiver, &key, items).await;
        assert!(matches!(sent, Err(TransferError::Disk(DiskError::Io(_)))), "{sent:?}");
        // No stream was opened, so the receiver is still waiting for one.
        let waiting = tokio::time::timeout(Duration::from_millis(300), pair.from_sender.accept_bi()).await;
        assert!(waiting.is_err(), "nothing reached the receiver");
        assert!(tree(dst.path()).is_empty());
        pair.close().await;
    })
    .await
    .expect("finishes in time");
}

#[tokio::test]
async fn a_receiver_that_cannot_save_tells_the_sender() {
    tokio::time::timeout(LIMIT, async {
        let (src, dst) = (TempDir::new("nosave-src"), TempDir::new("nosave-dst"));
        let pair = Pair::connect().await;
        let key = FileKey::random().unwrap();
        two_files(src.path(), &key);
        // The "download folder" is a file, so nothing can be saved in it.
        let root = dst.path().join("not a folder");
        fs::write(&root, b"").unwrap();
        let receiving = {
            let conn = pair.from_sender.clone();
            tokio::spawn(async move { receive_files(&conn, root).await })
        };
        let items = vec![Outgoing::file(src.path().join("first"), &["first.txt"]), Outgoing::file(src.path().join("second"), &["second.bin"])];
        let sent = send_files(&pair.to_receiver, &key, items).await;
        assert!(matches!(sent, Err(TransferError::Network(_))), "{sent:?}");
        let received = receiving.await.unwrap();
        assert!(matches!(received, Err(TransferError::Disk(DiskError::Io(_)))), "{received:?}");
        assert_eq!(tree(dst.path()), ["not a folder"]);
        pair.close().await;
    })
    .await
    .expect("finishes in time");
}

#[test]
fn a_file_that_changes_after_listing_stops_both_sides() {
    let (src, dst) = (TempDir::new("chg-src"), TempDir::new("chg-dst"));
    let key = FileKey::random().unwrap();
    fs::write(src.path().join("a"), vec![1u8; CHUNK_LEN + 10]).unwrap();
    let mut frames = OutgoingFrames::new(&key, vec![Outgoing::file(src.path().join("a"), &["a"])]).unwrap();
    let mut incoming = IncomingFiles::new(dst.path(), &key);
    incoming.write(&frames.next_frame().unwrap().unwrap()).unwrap(); // the manifest
    incoming.write(&frames.next_frame().unwrap().unwrap()).unwrap(); // the first chunk
    fs::write(src.path().join("a"), vec![1u8; CHUNK_LEN]).unwrap();
    assert!(matches!(frames.next_frame(), Err(DiskError::Changed)));
    // The stream ends there; the receiver deletes what it had.
    assert!(matches!(incoming.finish(), Err(DiskError::File(FileError::Truncated))));
    assert!(tree(dst.path()).is_empty(), "{:?}", tree(dst.path()));
}

#[test]
fn frames_after_the_last_file_or_after_an_error_are_refused() {
    let (src, dst) = (TempDir::new("after-src"), TempDir::new("after-dst"));
    let key = FileKey::random().unwrap();
    let frames = two_files(src.path(), &key);
    let mut incoming = IncomingFiles::new(dst.path(), &key);
    for frame in &frames {
        incoming.write(frame).unwrap();
    }
    assert!(incoming.is_complete());
    assert!(matches!(incoming.write(&frames[2]), Err(DiskError::File(FileError::AfterEnd))));
    assert!(matches!(incoming.write(&frames[0]), Err(DiskError::Stopped)), "nothing after an error");
    assert!(matches!(incoming.finish(), Err(DiskError::Stopped)));
    assert_eq!(tree(dst.path()), ["first.txt", "second.bin"], "files saved before stay");
}
