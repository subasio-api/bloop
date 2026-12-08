//! Files between two iroh endpoints with the file layer (C6): 1 GiB in one file (over one
//! connection, and cut into parts over four) and 10,000 small files in folders (over four)
//! arrive byte for byte, with no size or count limit, and the heap stays flat.
//!
//! Heap use is measured exactly by counting every allocation in this test binary, so the tests
//! here take turns (one lock) and only the heap the transfer itself adds is counted.

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use bloop_net::{FileKey, Outgoing, receive_files, send_files};
use common::{Pair, TempDir, free_bytes, tree};

struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call goes straight to the system allocator; only the counters are added.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            let now = NOW.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        NOW.fetch_sub(layout.size(), Ordering::Relaxed);
    }
}

#[global_allocator]
static HEAP: Counting = Counting;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

const MIB: u64 = 1 << 20;
/// Most extra heap one transfer may take, whatever its size: a few frames in flight on each
/// side, plus the connection's buffers.
const HEAP_LIMIT: usize = 48 << 20;

/// Sends `items` from a fresh endpoint to another saving into `root`, over `lanes`
/// connections; the saved paths and the most heap in use above where it started.
async fn send(items: Vec<Outgoing>, root: &Path, lanes: usize) -> (Vec<PathBuf>, usize) {
    let pair = Pair::lanes(lanes).await;
    let key = FileKey::random().expect("random");
    let files = items.iter().filter(|item| matches!(item, Outgoing::File { .. })).count() as u64;
    let before = NOW.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let receiving = {
        let (conns, root) = (pair.inc.clone(), root.to_path_buf());
        tokio::spawn(async move { receive_files(&conns, root).await })
    };
    let sent = send_files(&pair.out, &key, items).await.expect("sent");
    let saved = receiving.await.expect("receiver task").expect("received");
    let extra = PEAK.load(Ordering::Relaxed).saturating_sub(before);
    assert_eq!(sent, files);
    pair.close().await;
    (saved, extra)
}

/// Writes `len` bytes that differ by `seed` to `path`; their BLAKE3 hash.
fn write_file(path: &Path, len: u64, seed: u64) -> blake3::Hash {
    let mut out = BufWriter::new(File::create(path).expect("create"));
    let mut hasher = blake3::Hasher::new();
    let mut block = vec![0u8; len.min(MIB) as usize];
    let mut left = len;
    let mut n = seed;
    while left > 0 {
        let take = left.min(MIB) as usize;
        for byte in &mut block[..take] {
            n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            *byte = (n >> 56) as u8;
        }
        out.write_all(&block[..take]).expect("write");
        hasher.update(&block[..take]);
        left -= take as u64;
    }
    out.flush().expect("flush");
    hasher.finalize()
}

fn hash_file(path: &Path) -> blake3::Hash {
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(File::open(path).expect("open")).expect("read");
    hasher.finalize()
}

#[tokio::test(flavor = "multi_thread")]
async fn one_gibibyte_arrives_with_flat_memory() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (src, dst) = (TempDir::new("big-src"), TempDir::new("big-dst"));
    // The test writes 1 GiB and receives it again, and must still leave 15 GB free.
    let needed = 15_000_000_000 + 2 * 1024 * MIB;
    match free_bytes(src.path()) {
        Some(free) if free >= needed => {}
        free => {
            println!("skipped: {free:?} bytes free, the test needs {needed}");
            return;
        }
    }
    // One connection, then four sharing the file's parts (64 of them for the gigabyte).
    for lanes in [1, 4] {
        // A small transfer first: the big one may use no more heap than it, give or take a frame.
        let mut extras = Vec::new();
        for (len, name) in [(64 * MIB, "small.bin"), (1024 * MIB, "big.bin")] {
            let source = src.path().join(name);
            let hash = write_file(&source, len, len);
            let start = Instant::now();
            let (saved, extra) = send(vec![Outgoing::file(&source, &[name])], dst.path(), lanes).await;
            let secs = start.elapsed().as_secs_f64();
            let (rate, heap) = (len as f64 / 1e6 / secs, extra as f64 / MIB as f64);
            println!("{name}, {lanes} connection(s): {} MiB in {secs:.1} s ({rate:.0} MB/s), heap +{heap:.1} MiB", len / MIB);
            assert_eq!(saved, [dst.path().join(name)]);
            assert_eq!(fs::metadata(&saved[0]).expect("saved").len(), len);
            assert_eq!(hash_file(&saved[0]), hash, "{name} arrived changed");
            assert!(extra < HEAP_LIMIT, "{name}: heap grew by {extra} bytes");
            extras.push(extra);
            fs::remove_file(&source).expect("remove source");
            fs::remove_file(&saved[0]).expect("remove copy");
        }
        // Flat: 16 times the data (and 16 times the parts), and at most 4 MiB more heap per
        // connection: each has its own QUIC buffers, whose peak moves by a few MiB from run to
        // run. One connection keeps the tight bound, so a part that leaked would show there.
        let slack = lanes * (4 * MIB) as usize;
        assert!(extras[1] <= extras[0] + slack, "{lanes} connection(s): heap grew with size: {extras:?}");
        assert!(tree(dst.path()).is_empty(), "no partial file left: {:?}", tree(dst.path()));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ten_thousand_small_files_arrive_in_their_folders() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (src, dst) = (TempDir::new("many-src"), TempDir::new("many-dst"));
    let mut items = vec![Outgoing::folder(&["Album", "empty"])];
    let mut expected = Vec::new();
    for n in 0..10_000u64 {
        let folder = format!("part {}", n / 500);
        let name = format!("photo {n}.jpg");
        let source = src.path().join(format!("{n}.bin"));
        // Sizes from 0 to 4 KiB, all different in content.
        let hash = write_file(&source, n * 37 % 4097, n);
        items.push(Outgoing::file(&source, &["Album", &folder, &name]));
        expected.push((dst.path().join("Album").join(&folder).join(&name), hash));
    }
    let start = Instant::now();
    let (saved, extra) = send(items, dst.path(), 4).await;
    let secs = start.elapsed().as_secs_f64();
    println!("10,000 files over 4 connections in {secs:.1} s ({:.0} files/s), heap +{:.1} MiB", 10_000.0 / secs, extra as f64 / MIB as f64);
    assert_eq!(saved.len(), 10_000);
    for ((path, hash), saved) in expected.iter().zip(&saved) {
        assert_eq!(saved, path);
        assert_eq!(&hash_file(saved), hash, "{} arrived changed", path.display());
    }
    // The listing of 10,000 names is held, nothing per byte sent.
    assert!(extra < HEAP_LIMIT, "heap grew by {extra} bytes");
    let names = tree(dst.path());
    assert!(names.contains(&"Album/empty".to_owned()), "the empty folder arrived");
    assert_eq!(names.len(), 1 + 1 + 20 + 10_000, "only the album, its folders and the files");
    assert!(!names.iter().any(|n| n.ends_with(".part")), "no partial file left");
}
