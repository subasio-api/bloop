//! Offers between two endpoints on loopback (item 38): nothing is sent or even connected until
//! the receiver comes for the offer with its token; then the files arrive over every connection
//! the ticket asks for, both meters count every byte, and the token can't be used again.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bloop_net::{ALPN, DiskError, Meter, Outbox, SendStatus, Ticket, Totals, TransferError, fetch, list_paths};
use common::{TempDir, bind, tree};
use iroh::endpoint::VarInt;

const LIMIT: Duration = Duration::from_secs(60);
const MIB: usize = 1 << 20;

/// A file of `len` bytes, different at every place, so a byte out of place shows.
fn write_file(path: &Path, len: usize, seed: u8) {
    let data: Vec<u8> = (0..len).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect();
    fs::write(path, data).unwrap();
}

/// A picked file of 20 MiB (two parts) and a picked folder with a nested folder, an empty one
/// and small files: the paths to offer.
fn picked(src: &Path) -> Vec<PathBuf> {
    let big = src.join("big.bin");
    write_file(&big, 20 * MIB + 7, 1);
    let album = src.join("Album");
    fs::create_dir_all(album.join("Inner")).unwrap();
    fs::create_dir_all(album.join("Empty")).unwrap();
    write_file(&album.join("a.txt"), 10, 2);
    write_file(&album.join("Inner").join("b.txt"), 3 * MIB, 3);
    write_file(&album.join("zero.txt"), 0, 4);
    vec![big, album]
}

/// Everything in the download folder after the offer arrived, sorted.
fn arrived() -> Vec<&'static str> {
    vec!["Album", "Album/Empty", "Album/Inner", "Album/Inner/b.txt", "Album/a.txt", "Album/zero.txt", "big.bin"]
}

async fn status_after(mut status: tokio::sync::watch::Receiver<SendStatus>) -> SendStatus {
    status.wait_for(SendStatus::is_over).await.unwrap().clone()
}

#[tokio::test]
async fn an_offer_arrives_over_every_lane_once_fetched_and_only_once() {
    tokio::time::timeout(LIMIT, async {
        let (src, dst) = (TempDir::new("offer-src"), TempDir::new("offer-dst"));
        let paths = picked(src.path());
        let (sender, receiver) = (bind().await, bind().await);
        let outbox = Outbox::new(sender.clone());
        let offered = outbox.offer(&paths, 4).unwrap();
        let totals = offered.ticket.totals;
        assert_eq!((totals.files, totals.folders, totals.bytes), (4, 3, (20 * MIB + 7 + 10 + 3 * MIB) as u64));

        // The ticket survives its trip as text.
        let ticket = Ticket::decode(&offered.ticket.encode()).unwrap();
        let meter = Meter::new();
        let saved = fetch(&receiver, &ticket, dst.path(), &meter).await.unwrap();
        assert_eq!(saved.len(), 4);
        assert_eq!(tree(dst.path()), arrived());
        for (path, arrived) in [("big.bin", "big.bin"), ("Album/Inner/b.txt", "Album/Inner/b.txt"), ("Album/a.txt", "Album/a.txt")] {
            assert_eq!(fs::read(src.path().join(path)).unwrap(), fs::read(dst.path().join(arrived)).unwrap(), "{path}");
        }
        assert_eq!(meter.bytes(), totals.bytes, "the receiver counted every byte saved");
        assert_eq!(offered.meter.bytes(), totals.bytes, "the sender counted every byte sent");
        assert_eq!(status_after(offered.status).await, SendStatus::Sent { files: 4 });

        // Used once: a second fetch is refused and adds nothing.
        let again = fetch(&receiver, &ticket, dst.path(), &Meter::new()).await;
        assert!(matches!(again, Err(TransferError::NoOffer)), "{again:?}");
        assert_eq!(tree(dst.path()), arrived());
        drop(outbox);
        tokio::join!(sender.close(), receiver.close());
    })
    .await
    .expect("finishes in time");
}

#[tokio::test]
async fn nothing_is_sent_or_connected_before_the_receiver_comes() {
    tokio::time::timeout(LIMIT, async {
        let (src, dst) = (TempDir::new("wait-src"), TempDir::new("wait-dst"));
        let paths = picked(src.path());
        let (sender, receiver) = (bind().await, bind().await);
        let outbox = Outbox::new(sender.clone());
        let offered = outbox.offer(&paths, 2).unwrap();

        // The sender never dials: the receiver's endpoint sees no connection at all.
        let incoming = tokio::time::timeout(Duration::from_secs(2), receiver.accept()).await;
        assert!(incoming.is_err(), "the sender made a connection on its own");
        assert_eq!(*offered.status.borrow(), SendStatus::Waiting);
        assert_eq!(offered.meter.bytes(), 0);

        // A wrong token is refused, and nothing is saved.
        let wrong = Ticket { token: [0; 32], ..offered.ticket.clone() };
        let refused = fetch(&receiver, &wrong, dst.path(), &Meter::new()).await;
        assert!(matches!(refused, Err(TransferError::NoOffer)), "{refused:?}");

        // A request that doesn't read gets the connection closed.
        let conn = receiver.connect(offered.ticket.addr.clone(), ALPN).await.unwrap();
        let mut send = conn.open_uni().await.unwrap();
        send.write_all(b"let me in").await.unwrap();
        send.finish().unwrap();
        let closed = conn.closed().await;
        assert!(matches!(closed, iroh::endpoint::ConnectionError::ApplicationClosed(ref c) if c.error_code == VarInt::from_u32(3)), "{closed:?}");

        // One lane of two arrives, then leaves: the offer keeps waiting, and frees its place.
        let half = Ticket { lanes: 1, ..offered.ticket.clone() };
        let lone = fetch(&receiver, &half, dst.path(), &Meter::new()).await;
        assert!(lone.is_err(), "a lane count the offer doesn't have is refused");
        let partial = receiver.connect(offered.ticket.addr.clone(), ALPN).await.unwrap();
        let mut send = partial.open_uni().await.unwrap();
        send.write_all(&request(&offered.ticket, 0, 2)).await.unwrap();
        send.finish().unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        partial.close(VarInt::from_u32(0), b"changed my mind");
        tokio::time::sleep(Duration::from_millis(300)).await;

        assert!(tree(dst.path()).is_empty(), "nothing arrived before the real fetch");
        assert_eq!(*offered.status.borrow(), SendStatus::Waiting);
        assert_eq!(offered.meter.bytes(), 0, "no file byte left the sender");

        // The real fetch still works.
        fetch(&receiver, &offered.ticket, dst.path(), &Meter::new()).await.unwrap();
        assert_eq!(tree(dst.path()), arrived());
        assert_eq!(status_after(offered.status).await, SendStatus::Sent { files: 4 });
        drop(outbox);
        tokio::join!(sender.close(), receiver.close());
    })
    .await
    .expect("finishes in time");
}

/// The request a receiver sends (its layout is checked by the unit tests in `ticket.rs`).
fn request(ticket: &Ticket, lane: u8, lanes: u8) -> Vec<u8> {
    let mut out = vec![1];
    out.extend_from_slice(&ticket.token);
    out.extend_from_slice(&[lane, lanes]);
    out
}

#[tokio::test]
async fn a_withdrawn_offer_cant_be_fetched() {
    tokio::time::timeout(LIMIT, async {
        let (src, dst) = (TempDir::new("withdraw-src"), TempDir::new("withdraw-dst"));
        let paths = picked(src.path());
        let (sender, receiver) = (bind().await, bind().await);
        let outbox = Outbox::new(sender.clone());
        let offered = outbox.offer(&paths, 1).unwrap();
        assert!(outbox.withdraw(&offered.ticket.token));
        assert!(!outbox.withdraw(&offered.ticket.token), "only once");
        assert_eq!(status_after(offered.status).await, SendStatus::Withdrawn);
        let fetched = fetch(&receiver, &offered.ticket, dst.path(), &Meter::new()).await;
        assert!(matches!(fetched, Err(TransferError::NoOffer)), "{fetched:?}");
        assert!(tree(dst.path()).is_empty());
        assert_eq!(offered.meter.bytes(), 0);
        drop(outbox);
        tokio::join!(sender.close(), receiver.close());
    })
    .await
    .expect("finishes in time");
}

/// A sender whose ticket says less than it sends (shown "3 files", sends 4) is refused: the
/// receiver holds the transfer to what its person accepted, and no file arrives.
#[tokio::test]
async fn a_transfer_bigger_than_its_ticket_said_is_refused() {
    tokio::time::timeout(LIMIT, async {
        let src = TempDir::new("over-src");
        let paths = picked(src.path());
        let (sender, receiver) = (bind().await, bind().await);
        let outbox = Outbox::new(sender.clone());
        // One file fewer, then one byte fewer, than what comes.
        let understated: [fn(Totals) -> Totals; 2] = [|t| Totals { files: t.files - 1, ..t }, |t| Totals { bytes: t.bytes - 1, ..t }];
        for understate in understated {
            let dst = TempDir::new("over-dst");
            let offered = outbox.offer(&paths, 2).unwrap();
            let ticket = Ticket { totals: understate(offered.ticket.totals), ..offered.ticket.clone() };
            let fetched = fetch(&receiver, &ticket, dst.path(), &Meter::new()).await;
            assert!(matches!(fetched, Err(TransferError::Disk(DiskError::OverOffer))), "{fetched:?}");
            let files: Vec<_> = tree(dst.path()).into_iter().filter(|p| dst.path().join(p).is_file()).collect();
            assert!(files.is_empty(), "no file arrived: {files:?}");
            assert!(matches!(status_after(offered.status).await, SendStatus::Failed(_)));
        }
        drop(outbox);
        tokio::join!(sender.close(), receiver.close());
    })
    .await
    .expect("finishes in time");
}

#[tokio::test]
async fn a_missing_path_fails_the_offer() {
    let src = TempDir::new("missing-src");
    let endpoint = bind().await;
    let outbox = Outbox::new(endpoint.clone());
    let mut paths = picked(src.path());
    paths.push(src.path().join("not there.txt"));
    assert!(outbox.offer(&paths, 1).is_err());
    drop(outbox);
    endpoint.close().await;
}

#[test]
fn listing_counts_and_orders_what_was_picked() {
    let src = TempDir::new("listing");
    let paths = picked(src.path());
    let (items, totals) = list_paths(&paths).unwrap();
    assert_eq!((totals.files, totals.folders), (4, 3));
    let names: Vec<String> = items
        .iter()
        .map(|item| match item {
            bloop_net::Outgoing::File { path, .. } => path.join("/"),
            bloop_net::Outgoing::Folder { path } => format!("{}/", path.join("/")),
        })
        .collect();
    // Each folder, then its files by name, then its folders by name.
    assert_eq!(names, ["big.bin", "Album/", "Album/a.txt", "Album/zero.txt", "Album/Empty/", "Album/Inner/", "Album/Inner/b.txt"]);
    // A drive root or other path with no name of its own can't be offered.
    assert!(list_paths(&[PathBuf::from("/")]).is_err());
}
