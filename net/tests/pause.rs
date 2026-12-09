//! Pausing, resuming and cancelling a fetched offer (item 40): a paused receiver keeps its
//! partial files and later gets only the rest; a cancel from either side leaves no partial file.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bloop_net::{CHUNK_LEN, Fetch, FetchControl, Fetched, Meter, Outbox, SendStatus, TransferError};
use common::{TempDir, bind, tree};
use tokio::sync::watch;

const LIMIT: Duration = Duration::from_secs(120);
const MIB: usize = 1 << 20;

fn write_file(path: &Path, len: usize, seed: u8) {
    let data: Vec<u8> = (0..len).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed) ^ (i >> 20) as u8).collect();
    fs::write(path, data).unwrap();
}

/// A big file (10 parts, the last short) and a folder with a small file and a 3 MiB one.
fn picked(src: &Path) -> Vec<PathBuf> {
    let big = src.join("big.bin");
    write_file(&big, 150 * MIB + 7, 1);
    let album = src.join("Album");
    fs::create_dir_all(&album).unwrap();
    write_file(&album.join("a.txt"), 10, 2);
    write_file(&album.join("c.bin"), 3 * MIB, 3);
    vec![big, album]
}

fn partials(dir: &Path) -> Vec<String> {
    tree(dir).into_iter().filter(|name| name.contains(".bloop-")).collect()
}

/// Waits until `meter` has passed `bytes`, then runs `then`.
async fn once_past(meter: &Meter, bytes: usize, then: impl FnOnce()) {
    while meter.bytes() < bytes as u64 {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    then();
}

async fn until(status: &mut watch::Receiver<SendStatus>, want: SendStatus) {
    status.wait_for(|now| *now == want).await.unwrap();
}

#[tokio::test]
async fn a_paused_fetch_resumes_from_what_it_kept() {
    tokio::time::timeout(LIMIT, async {
        let (src, dst) = (TempDir::new("pause-src"), TempDir::new("pause-dst"));
        let paths = picked(src.path());
        let (sender, receiver) = (bind().await, bind().await);
        let outbox = Outbox::new(sender.clone());
        let mut offered = outbox.offer(&paths, 4).unwrap();
        let total = offered.ticket.totals.bytes;
        let mut fetch = Fetch::new(offered.ticket.clone(), dst.path());
        let meter = Meter::new();

        // Paused part way through.
        let control = FetchControl::new();
        let (ran, ()) = tokio::join!(fetch.run(&receiver, &meter, &control), once_past(&meter, 40 * MIB, || control.pause()));
        assert_eq!(ran.unwrap(), Fetched::Paused);
        until(&mut offered.status, SendStatus::Paused).await;
        let kept = fetch.kept_bytes();
        assert!(kept >= 30 * MIB as u64 && kept < total, "kept {kept} of {total}");
        assert!(!partials(dst.path()).is_empty(), "the partial files stay while paused");

        // Paused again straight after resuming, then resumed to the end.
        let control = FetchControl::new();
        let (ran, ()) = tokio::join!(fetch.run(&receiver, &meter, &control), once_past(&meter, kept as usize + 20 * MIB, || control.pause()));
        assert_eq!(ran.unwrap(), Fetched::Paused);
        assert!(fetch.kept_bytes() > kept, "the second run added to what was kept");
        until(&mut offered.status, SendStatus::Paused).await;

        let saved = fetch.run(&receiver, &meter, &FetchControl::new()).await.unwrap();
        let Fetched::Saved(saved) = saved else { panic!("saved") };
        assert_eq!(saved.len(), 3);
        for path in ["big.bin", "Album/a.txt", "Album/c.bin"] {
            assert_eq!(fs::read(src.path().join(path)).unwrap(), fs::read(dst.path().join(path)).unwrap(), "{path}");
        }
        assert!(partials(dst.path()).is_empty());
        // Each run started the count at what was kept and added only what came: a chunk sent
        // again would have pushed it past the total.
        assert_eq!(meter.bytes(), total);
        until(&mut offered.status, SendStatus::Sent { files: 3 }).await;
        assert_eq!(offered.meter.bytes(), total);
        drop(outbox);
        tokio::join!(sender.close(), receiver.close());
    })
    .await
    .expect("finishes in time");
}

#[tokio::test]
async fn a_cancel_from_either_side_leaves_no_partial_file() {
    tokio::time::timeout(LIMIT, async {
        let src = TempDir::new("cancel-src");
        let paths = picked(src.path());
        let (sender, receiver) = (bind().await, bind().await);
        let outbox = Outbox::new(sender.clone());

        // The receiver cancels while files are arriving.
        let dst = TempDir::new("cancel-dst-1");
        let mut offered = outbox.offer(&paths, 4).unwrap();
        let (mut fetch, meter, control) = (Fetch::new(offered.ticket.clone(), dst.path()), Meter::new(), FetchControl::new());
        let (ran, ()) = tokio::join!(fetch.run(&receiver, &meter, &control), once_past(&meter, 20 * MIB, || control.cancel()));
        assert!(matches!(ran, Err(TransferError::Cancelled)), "{ran:?}");
        assert!(partials(dst.path()).is_empty(), "{:?}", tree(dst.path()));
        assert!(!fetch.is_paused());
        until(&mut offered.status, SendStatus::Cancelled).await;

        // The sender cancels while files are going.
        let dst = TempDir::new("cancel-dst-2");
        let mut offered = outbox.offer(&paths, 4).unwrap();
        let token = offered.ticket.token;
        let (mut fetch, meter, control) = (Fetch::new(offered.ticket.clone(), dst.path()), Meter::new(), FetchControl::new());
        let (ran, ()) = tokio::join!(fetch.run(&receiver, &meter, &control), once_past(&meter, 20 * MIB, || assert!(outbox.cancel(&token))));
        assert!(matches!(ran, Err(TransferError::Cancelled)), "{ran:?}");
        assert!(partials(dst.path()).is_empty(), "{:?}", tree(dst.path()));
        until(&mut offered.status, SendStatus::Cancelled).await;
        assert!(!outbox.cancel(&token), "over already");

        // The sender cancels a paused offer: resuming finds nothing, and the partial files go.
        let dst = TempDir::new("cancel-dst-3");
        let mut offered = outbox.offer(&paths, 4).unwrap();
        let token = offered.ticket.token;
        let (mut fetch, meter, control) = (Fetch::new(offered.ticket.clone(), dst.path()), Meter::new(), FetchControl::new());
        let (ran, ()) = tokio::join!(fetch.run(&receiver, &meter, &control), once_past(&meter, 20 * MIB, || control.pause()));
        assert_eq!(ran.unwrap(), Fetched::Paused);
        until(&mut offered.status, SendStatus::Paused).await;
        assert!(!partials(dst.path()).is_empty());
        assert!(outbox.cancel(&token));
        until(&mut offered.status, SendStatus::Cancelled).await;
        let again = fetch.run(&receiver, &meter, &FetchControl::new()).await;
        assert!(matches!(again, Err(TransferError::NoOffer)), "{again:?}");
        assert!(partials(dst.path()).is_empty(), "{:?}", tree(dst.path()));

        // The receiver gives up a paused fetch.
        let dst = TempDir::new("cancel-dst-4");
        let offered = outbox.offer(&paths, 4).unwrap();
        let (mut fetch, meter, control) = (Fetch::new(offered.ticket.clone(), dst.path()), Meter::new(), FetchControl::new());
        let (ran, ()) = tokio::join!(fetch.run(&receiver, &meter, &control), once_past(&meter, 20 * MIB, || control.pause()));
        assert_eq!(ran.unwrap(), Fetched::Paused);
        fetch.discard();
        assert!(partials(dst.path()).is_empty(), "{:?}", tree(dst.path()));
        assert!(outbox.cancel(&offered.ticket.token), "the paused offer is still there to cancel");

        drop(outbox);
        tokio::join!(sender.close(), receiver.close());
    })
    .await
    .expect("finishes in time");
}

#[test]
fn kept_counts_whole_chunks() {
    assert_eq!(CHUNK_LEN, MIB, "the sizes above assume 1 MiB chunks");
}
