//! How fast one core seals and opens file-layer chunks (`docs/connectivity.md`, "File layer").
//!
//! Run with the release settings the desktop app uses:
//! `cargo run --release --manifest-path net/Cargo.toml --example seal_bench`
//! Optional argument: MiB per cipher (default 1024). Single-threaded, so the number is one core.
//! Each chunk counts the whole job: random nonce, encryption, tag, BLAKE3 chunk hash and the new
//! frame. Opening does the reverse and checks the end frame.

use std::hint::black_box;
use std::time::{Duration, Instant};

use bloop_net::{CHUNK_LEN, FileKey, Frame, Opener, Sealer, Suite};

fn main() {
    let mib: usize = std::env::args().nth(1).map_or(1024, |a| a.parse().expect("MiB as a number"));
    let key = FileKey::random().expect("OS random source");
    // Not all zeros, so nothing in the pipeline can take a shortcut.
    let plain: Vec<u8> = (0..CHUNK_LEN).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    println!("this CPU's cipher: {:?}", Suite::for_this_cpu());
    for suite in [Suite::Aes256Gcm, Suite::XChaCha20Poly1305] {
        // A short warm-up, so the first page faults and CPU clock ramp-up don't count.
        run(&key, suite, &plain, 32);
        let (seal, open) = run(&key, suite, &plain, mib);
        println!(
            "{suite:?}: seal {:.0} MB/s, open {:.0} MB/s ({mib} MiB, one core)",
            rate(mib, seal),
            rate(mib, open)
        );
    }
}

/// Seals `mib` chunks into frames, then opens them all; returns the time each half took.
/// Frames are opened one at a time as they're sealed in the real pipeline, but timing them
/// apart needs the frames kept, so they are sealed in batches small enough to stay in memory.
fn run(key: &FileKey, suite: Suite, plain: &[u8], mib: usize) -> (Duration, Duration) {
    const BATCH: usize = 64;
    let mut sealer = Sealer::with_suite(key, 0, suite);
    let mut opener = Opener::new(key, 0);
    let (mut seal, mut open) = (Duration::ZERO, Duration::ZERO);
    let mut left = mib;
    let mut frames = Vec::with_capacity(BATCH + 1);
    while left > 0 {
        let n = left.min(BATCH);
        left -= n;
        let start = Instant::now();
        for _ in 0..n {
            frames.push(sealer.seal_chunk(black_box(plain)).expect("seal"));
        }
        seal += start.elapsed();
        let start = Instant::now();
        for frame in frames.drain(..) {
            match opener.open(&frame).expect("open") {
                Frame::Chunk(chunk) => {
                    black_box(chunk);
                }
                Frame::End(_) => unreachable!("no end frame yet"),
            }
        }
        open += start.elapsed();
    }
    let (end, _) = sealer.finish().expect("end frame");
    assert!(matches!(opener.open(&end).expect("end opens"), Frame::End(_)));
    (seal, open)
}

fn rate(mib: usize, took: Duration) -> f64 {
    (mib * CHUNK_LEN) as f64 / 1e6 / took.as_secs_f64()
}
