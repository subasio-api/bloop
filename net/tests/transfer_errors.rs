//! Transfers that go wrong (C6): whatever breaks, on whichever connection, the receiver keeps
//! the files that checked out, deletes every one it was writing, never shows a partial file, and
//! both sides get an error.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bloop_net::{
    CHUNK_LEN, DiskError, FileError, FileKey, MAX_FRAME_LEN, Outgoing, PART_CHUNKS, Part, TransferError, receive_files,
    send_files,
};
use common::wire::{Rec, head, records, two_files};
use common::{Pair, TempDir, tree};
use iroh::endpoint::Connection;

const LIMIT: Duration = Duration::from_secs(30);

/// How a hand-written sender ends its lanes.
#[derive(Clone, Copy)]
enum End {
    Finish,
    Reset,
}

/// Writes `head` and `recs` on a new stream of `conn`, then ends as told; the answer, if any.
async fn send_lane(conn: Connection, head: Vec<u8>, recs: Vec<Rec>, end: End) -> Option<Vec<u8>> {
    let (mut send, mut recv) = conn.open_bi().await.expect("stream");
    send.write_all(&head).await.ok()?;
    for rec in recs {
        match rec {
            Rec::Part(part) => send.write_all(&part.to_bytes()).await.ok()?,
            Rec::Frame(frame) => {
                send.write_all(&(frame.len() as u32).to_be_bytes()).await.ok()?;
                send.write_all(&frame).await.ok()?;
            }
        }
    }
    match end {
        End::Finish => send.finish().ok()?,
        End::Reset => send.reset(9u32.into()).ok()?,
    }
    recv.read_to_end(8).await.ok()
}

type Received = Result<Vec<PathBuf>, TransferError>;

/// Feeds `receive_files` by hand over one lane per entry of `lanes` (its head and records),
/// each ending as told; what it returned and the answer the sender got on lane 0.
async fn receive_raw(dst: &Path, lanes: Vec<(Vec<u8>, Vec<Rec>)>, end: End) -> (Received, Option<Vec<u8>>) {
    tokio::time::timeout(LIMIT, async {
        let pair = Pair::lanes(lanes.len()).await;
        let receiving = {
            let (conns, root) = (pair.inc.clone(), dst.to_path_buf());
            tokio::spawn(async move { receive_files(&conns, root).await })
        };
        let writers: Vec<_> = lanes
            .into_iter()
            .zip(pair.out.clone())
            .map(|((head, recs), conn)| tokio::spawn(send_lane(conn, head, recs, end)))
            .collect();
        let mut answers = Vec::new();
        for writer in writers {
            answers.push(writer.await.unwrap());
        }
        let received = receiving.await.unwrap();
        pair.close().await;
        (received, answers.swap_remove(0))
    })
    .await
    .expect("finishes in time")
}

/// One lane with the right head.
fn one_lane(key: &FileKey, recs: Vec<Rec>) -> Vec<(Vec<u8>, Vec<Rec>)> {
    vec![(head(2, key, 0, 1), recs)]
}

fn refused(received: &Received) -> bool {
    matches!(received, Err(TransferError::Disk(DiskError::File(FileError::Refused))))
}

#[tokio::test]
async fn a_sender_that_stops_mid_file_leaves_only_the_finished_files() {
    for end in [End::Reset, End::Finish] {
        let (src, dst) = (TempDir::new("cut-src"), TempDir::new("cut-dst"));
        let key = FileKey::random().unwrap();
        let (mut recs, _, second) = two_files(src.path(), &key);
        // The manifest, the first file, then the second's header and 2 of its 4 chunks.
        recs.truncate(second + 3);
        let (received, answer) = receive_raw(dst.path(), one_lane(&key, recs), end).await;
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
    let (mut recs, _, second) = two_files(src.path(), &key);
    // A bit flipped in the second file's second chunk.
    let Rec::Frame(frame) = &mut recs[second + 2] else { panic!("a frame") };
    let last = frame.len() - 1;
    frame[last / 2] ^= 0x10;
    let (received, answer) = receive_raw(dst.path(), one_lane(&key, recs), End::Finish).await;
    assert!(refused(&received), "{received:?}");
    assert_eq!(answer, None);
    assert_eq!(tree(dst.path()), ["first.txt"]);
}

#[tokio::test]
async fn the_wrong_key_saves_nothing() {
    let (src, dst) = (TempDir::new("key-src"), TempDir::new("key-dst"));
    let (recs, ..) = two_files(src.path(), &FileKey::random().unwrap());
    let (received, _) = receive_raw(dst.path(), one_lane(&FileKey::random().unwrap(), recs), End::Finish).await;
    assert!(refused(&received), "{received:?}");
    assert!(tree(dst.path()).is_empty());
}

#[tokio::test]
async fn another_version_or_an_oversized_frame_is_refused() {
    let (src, dst) = (TempDir::new("ver-src"), TempDir::new("ver-dst"));
    let key = FileKey::random().unwrap();
    let (recs, ..) = two_files(src.path(), &key);
    for version in [1, 3] {
        let (received, _) = receive_raw(dst.path(), vec![(head(version, &key, 0, 1), recs.clone())], End::Finish).await;
        assert!(matches!(received, Err(TransferError::Protocol("unknown version"))), "{received:?}");
    }

    // A length over the largest frame is refused before anything that size is read or held.
    let (received, _) = receive_raw(dst.path(), one_lane(&key, vec![Rec::Frame(vec![0u8; MAX_FRAME_LEN + 1])]), End::Finish).await;
    assert!(matches!(received, Err(TransferError::Protocol("frame too long"))), "{received:?}");
    assert!(tree(dst.path()).is_empty());
}

#[tokio::test]
async fn lanes_must_agree_on_their_number_and_transfer() {
    let (src, dst) = (TempDir::new("lanes-src"), TempDir::new("lanes-dst"));
    let key = FileKey::random().unwrap();
    let (recs, ..) = two_files(src.path(), &key);
    // A sender claiming two lanes to a receiver expecting one, and the other way around.
    let (received, _) = receive_raw(dst.path(), vec![(head(2, &key, 0, 2), recs.clone())], End::Finish).await;
    assert!(matches!(received, Err(TransferError::Protocol("lanes don't match"))), "{received:?}");
    let lanes = vec![(head(2, &key, 0, 1), recs.clone()), (head(2, &key, 1, 1), Vec::new())];
    let (received, _) = receive_raw(dst.path(), lanes, End::Finish).await;
    assert!(matches!(received, Err(TransferError::Protocol("lanes don't match"))), "{received:?}");
    // Lanes swapped, and a second lane under another transfer's key.
    let lanes = vec![(head(2, &key, 1, 2), recs.clone()), (head(2, &key, 0, 2), Vec::new())];
    let (received, _) = receive_raw(dst.path(), lanes, End::Finish).await;
    assert!(matches!(received, Err(TransferError::Protocol("lanes don't match"))), "{received:?}");
    let other = FileKey::random().unwrap();
    let lanes = vec![(head(2, &key, 0, 2), recs), (head(2, &other, 1, 2), Vec::new())];
    let (received, _) = receive_raw(dst.path(), lanes, End::Finish).await;
    assert!(matches!(received, Err(TransferError::Protocol("lanes of different transfers"))), "{received:?}");
    assert!(tree(dst.path()).is_empty());
}

#[tokio::test]
async fn a_part_sent_twice_unlisted_or_under_another_header_is_refused() {
    let (src, dst) = (TempDir::new("part-src"), TempDir::new("part-dst"));
    let key = FileKey::random().unwrap();
    let (recs, first, second) = two_files(src.path(), &key);
    let bad_part = |received: &Received| matches!(received, Err(TransferError::Disk(DiskError::BadPart)));

    // The first file's part again, after it was saved.
    let mut twice = recs.clone();
    twice.extend_from_slice(&recs[first..second]);
    let (received, answer) = receive_raw(dst.path(), one_lane(&key, twice), End::Finish).await;
    assert!(bad_part(&received), "{received:?}");
    assert_eq!(answer, None);
    assert_eq!(tree(dst.path()), ["first.txt", "second.bin"], "files saved before stay");
    fs::remove_file(dst.path().join("first.txt")).unwrap();
    fs::remove_file(dst.path().join("second.bin")).unwrap();

    // A file the manifest doesn't list, and a part past a file's last.
    for part in [Part { file: 9, index: 0 }, Part { file: 1, index: 1 }] {
        let mut unlisted = recs[..first].to_vec();
        unlisted.push(Rec::Part(part));
        unlisted.extend_from_slice(&recs[second + 1..]);
        let (received, _) = receive_raw(dst.path(), one_lane(&key, unlisted), End::Finish).await;
        assert!(bad_part(&received), "{part:?}: {received:?}");
        assert!(tree(dst.path()).is_empty());
    }

    // The second file's frames under the first file's header open nowhere.
    let mut swapped = recs[..=first].to_vec();
    swapped.extend_from_slice(&recs[second + 1..]);
    let (received, _) = receive_raw(dst.path(), one_lane(&key, swapped), End::Finish).await;
    assert!(refused(&received), "{received:?}");
    assert!(tree(dst.path()).is_empty());
}

#[tokio::test]
async fn a_bad_part_on_one_lane_deletes_the_file_another_lane_was_writing() {
    let (src, dst) = (TempDir::new("lane2-src"), TempDir::new("lane2-dst"));
    let key = FileKey::random().unwrap();
    // One file of two parts: lane 0 sends the manifest and part 0, lane 1 part 1.
    let len = PART_CHUNKS as usize * CHUNK_LEN + 5;
    fs::write(src.path().join("big"), vec![3u8; len]).unwrap();
    let recs = records(&key, vec![Outgoing::file(src.path().join("big"), &["big.bin"])]);
    let split = recs.iter().rposition(|rec| matches!(rec, Rec::Part(_))).unwrap();
    assert!(matches!(recs[split], Rec::Part(Part { file: 0, index: 1 })));
    let (first, mut second) = (recs[..split].to_vec(), recs[split..].to_vec());

    // Whole, the two lanes deliver the file.
    let lanes = vec![(head(2, &key, 0, 2), first.clone()), (head(2, &key, 1, 2), second.clone())];
    let (received, answer) = receive_raw(dst.path(), lanes, End::Finish).await;
    assert_eq!(received.unwrap(), [dst.path().join("big.bin")]);
    assert_eq!(answer, Some(1u64.to_be_bytes().to_vec()));
    assert_eq!(fs::read(dst.path().join("big.bin")).unwrap(), vec![3u8; len]);
    fs::remove_file(dst.path().join("big.bin")).unwrap();

    // A changed byte in part 1's chunk fails the whole file, though part 0 checked out.
    let Rec::Frame(frame) = &mut second[1] else { panic!("a frame") };
    let last = frame.len() - 1;
    frame[last] ^= 1;
    let lanes = vec![(head(2, &key, 0, 2), first.clone()), (head(2, &key, 1, 2), second)];
    let (received, answer) = receive_raw(dst.path(), lanes, End::Finish).await;
    assert!(refused(&received), "{received:?}");
    assert_eq!(answer, None);
    assert!(tree(dst.path()).is_empty(), "{:?}", tree(dst.path()));

    // Lane 1 never sends its part: the file never shows.
    let lanes = vec![(head(2, &key, 0, 2), first), (head(2, &key, 1, 2), Vec::new())];
    let (received, _) = receive_raw(dst.path(), lanes, End::Finish).await;
    assert!(matches!(received, Err(TransferError::Disk(DiskError::File(FileError::Truncated)))), "{received:?}");
    assert!(tree(dst.path()).is_empty(), "{:?}", tree(dst.path()));
}

#[tokio::test]
async fn a_missing_file_fails_before_anything_is_sent() {
    tokio::time::timeout(LIMIT, async {
        let (src, dst) = (TempDir::new("miss-src"), TempDir::new("miss-dst"));
        let pair = Pair::lanes(4).await;
        let key = FileKey::random().unwrap();
        fs::write(src.path().join("here"), b"here").unwrap();
        let items = vec![Outgoing::file(src.path().join("here"), &["here"]), Outgoing::file(src.path().join("gone"), &["gone"])];
        let sent = send_files(&pair.out, &key, items).await;
        assert!(matches!(sent, Err(TransferError::Disk(DiskError::Io(_)))), "{sent:?}");
        // No stream was opened, so the receiver is still waiting for one on every connection.
        for conn in &pair.inc {
            let waiting = tokio::time::timeout(Duration::from_millis(300), conn.accept_bi()).await;
            assert!(waiting.is_err(), "nothing reached the receiver");
        }
        assert!(tree(dst.path()).is_empty());
        pair.close().await;
    })
    .await
    .expect("finishes in time");
}

#[tokio::test]
async fn a_receiver_that_cannot_save_tells_the_sender() {
    for lanes in [1, 4] {
        tokio::time::timeout(LIMIT, async {
            let (src, dst) = (TempDir::new("nosave-src"), TempDir::new("nosave-dst"));
            let pair = Pair::lanes(lanes).await;
            let key = FileKey::random().unwrap();
            let _ = two_files(src.path(), &key);
            // The "download folder" is a file, so nothing can be saved in it.
            let root = dst.path().join("not a folder");
            fs::write(&root, b"").unwrap();
            let receiving = {
                let conns = pair.inc.clone();
                tokio::spawn(async move { receive_files(&conns, root).await })
            };
            let items = vec![Outgoing::file(src.path().join("first"), &["first.txt"]), Outgoing::file(src.path().join("second"), &["second.bin"])];
            let sent = send_files(&pair.out, &key, items).await;
            assert!(matches!(sent, Err(TransferError::Network(_))), "{lanes} lane(s): {sent:?}");
            let received = receiving.await.unwrap();
            assert!(matches!(received, Err(TransferError::Disk(DiskError::Io(_)))), "{lanes} lane(s): {received:?}");
            assert_eq!(tree(dst.path()), ["not a folder"]);
            pair.close().await;
        })
        .await
        .expect("finishes in time");
    }
}
