//! Native transfer speed on this machine (`npm run bench:native`): files sent between two
//! iroh endpoints on loopback with both encryption layers (QUIC's TLS and the file layer), next to
//! what the disk and QUIC manage on their own, so the slowest part shows. The same bytes go over
//! one connection, four streams of one connection, and four connections; as four files and as one
//! file cut into parts.
//!
//! `cargo run --release --manifest-path net/Cargo.toml --example native_bench -- [MiB]`
//! (default 1024). Needs about three times that much free disk; the files go in a
//! `bloop-net-bench-…` temp folder that is removed afterwards, even after a failure.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use bloop_net::{ALPN, FileKey, Outgoing, builder, receive_files, send_files};
use iroh::endpoint::{Connection, PortmapperConfig};
use iroh::{Endpoint, RelayMode};

const MIB: usize = 1 << 20;

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn temp_dir() -> TempDir {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    let dir = std::env::temp_dir().join(format!("bloop-net-bench-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("temp dir");
    TempDir(dir)
}

fn report(what: &str, bytes: usize, start: Instant) -> f64 {
    let secs = start.elapsed().as_secs_f64();
    let rate = bytes as f64 / 1e6 / secs;
    println!("{what:<44} {rate:>7.0} MB/s  ({:.2} s)", secs);
    rate
}

async fn bind() -> Endpoint {
    builder(RelayMode::Disabled)
        .portmapper_config(PortmapperConfig::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .expect("loopback address")
        .bind()
        .await
        .expect("endpoint binds")
}

async fn connect() -> (Endpoint, Endpoint, Connection, Connection) {
    let (a, b) = (bind().await, bind().await);
    let accept = {
        let b = b.clone();
        tokio::spawn(async move { b.accept().await.expect("incoming").await.expect("accepted") })
    };
    let out = a.connect(b.addr(), ALPN).await.expect("connects");
    let inc = accept.await.expect("accept task");
    (a, b, out, inc)
}

/// Sends `total` bytes from memory over `streams` streams of one connection, nothing on disk.
async fn raw_quic(total: usize, streams: usize) {
    let (a, b, out, inc) = connect().await;
    let per = total / streams;
    let start = Instant::now();
    let receiving = tokio::spawn(async move {
        let mut tasks = Vec::new();
        for _ in 0..streams {
            let mut recv = inc.accept_uni().await.expect("stream");
            tasks.push(tokio::spawn(async move {
                let mut got = 0;
                while let Some(chunk) = recv.read_chunk(usize::MAX).await.expect("read") {
                    got += chunk.len();
                }
                got
            }));
        }
        let mut got = 0;
        for task in tasks {
            got += task.await.expect("reader");
        }
        got
    });
    let block = vec![0x5au8; MIB];
    let mut tasks = Vec::new();
    for _ in 0..streams {
        let mut send = out.open_uni().await.expect("stream");
        let block = block.clone();
        tasks.push(tokio::spawn(async move {
            for _ in 0..per / MIB {
                send.write_all(&block).await.expect("write");
            }
            send.finish().expect("finish");
            send.stopped().await.expect("acknowledged");
        }));
    }
    for task in tasks {
        task.await.expect("writer");
    }
    assert_eq!(receiving.await.expect("receiver"), per / MIB * MIB * streams);
    report(&format!("QUIC alone, {streams} stream(s), memory to memory"), total, start);
    out.close(0u32.into(), b"done");
    tokio::join!(a.close(), b.close());
}

/// Sends `total` bytes from memory over `conns` connections between the same two endpoints.
async fn raw_quic_conns(total: usize, conns: usize) {
    let (a, b) = (bind().await, bind().await);
    let per = total / conns;
    let start = Instant::now();
    let mut tasks = Vec::new();
    for _ in 0..conns {
        let accept = {
            let b = b.clone();
            tokio::spawn(async move {
                let inc = b.accept().await.expect("incoming").await.expect("accepted");
                let mut recv = inc.accept_uni().await.expect("stream");
                let mut got = 0;
                while let Some(chunk) = recv.read_chunk(usize::MAX).await.expect("read") {
                    got += chunk.len();
                }
                got
            })
        };
        let out = a.connect(b.addr(), ALPN).await.expect("connects");
        tasks.push(tokio::spawn(async move {
            let mut send = out.open_uni().await.expect("stream");
            let block = vec![0x5au8; MIB];
            for _ in 0..per / MIB {
                send.write_all(&block).await.expect("write");
            }
            send.finish().expect("finish");
            send.stopped().await.expect("acknowledged");
            let got = accept.await.expect("reader");
            out.close(0u32.into(), b"done");
            got
        }));
    }
    let mut got = 0;
    for task in tasks {
        got += task.await.expect("writer");
    }
    assert_eq!(got, per / MIB * MIB * conns);
    report(&format!("QUIC alone, {conns} connection(s), memory to memory"), total, start);
    tokio::join!(a.close(), b.close());
}

/// How a transfer's lanes map onto connections.
#[derive(Clone, Copy)]
enum Lanes {
    /// This many connections, one lane each.
    Connections(usize),
    /// This many lanes (streams) on one connection.
    Streams(usize),
}

/// Sends the files in `sources` as one transfer, its parts shared by the lanes.
async fn file_to_file(sources: &[PathBuf], into: &Path, lanes: Lanes, total: usize) -> f64 {
    let (a, b) = (bind().await, bind().await);
    let (conns, label) = match lanes {
        Lanes::Connections(n) => (n, format!("{n} connection(s)")),
        Lanes::Streams(n) => (1, format!("{n} streams of 1 connection")),
    };
    let (mut out, mut inc) = (Vec::new(), Vec::new());
    for _ in 0..conns {
        let accept = {
            let b = b.clone();
            tokio::spawn(async move { b.accept().await.expect("incoming").await.expect("accepted") })
        };
        out.push(a.connect(b.addr(), ALPN).await.expect("connects"));
        inc.push(accept.await.expect("accept task"));
    }
    if let Lanes::Streams(n) = lanes {
        out = vec![out[0].clone(); n];
        inc = vec![inc[0].clone(); n];
    }
    let dir = into.join("in");
    fs::create_dir_all(&dir).expect("folder");
    let items: Vec<Outgoing> =
        sources.iter().enumerate().map(|(i, s)| Outgoing::file(s, &[&format!("file {i}.bin")])).collect();
    let files = sources.len();
    let start = Instant::now();
    let receiving = {
        let (inc, dir) = (inc.clone(), dir.clone());
        tokio::spawn(async move { receive_files(&inc, dir).await.expect("received") })
    };
    let key = FileKey::random().expect("random");
    send_files(&out, &key, items).await.expect("sent");
    receiving.await.expect("receiver");
    let rate = report(&format!("file to file, {files} file(s), {label}"), total, start);
    for conn in &out {
        conn.close(0u32.into(), b"done");
    }
    tokio::join!(a.close(), b.close());
    fs::remove_dir_all(&dir).expect("clean");
    rate
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let mib: usize = std::env::args().nth(1).map_or(1024, |a| a.parse().expect("MiB as a number"));
    let total = mib * MIB;
    let dir = temp_dir();
    let block: Vec<u8> = (0..MIB).map(|i| (i.wrapping_mul(2_654_435_761) >> 11) as u8).collect();

    // Four files of a quarter each, and one file of it all, so every run sends the same bytes.
    let start = Instant::now();
    let mut sources = Vec::new();
    for n in 0..4 {
        let path = dir.0.join(format!("source {n}.bin"));
        let mut file = File::create(&path).expect("create");
        for _ in 0..mib / 4 {
            file.write_all(&block).expect("write");
        }
        file.sync_all().expect("sync");
        sources.push(path);
    }
    report("disk write (with sync)", total, start);
    let start = Instant::now();
    let mut buf = vec![0u8; MIB];
    for path in &sources {
        let mut file = File::open(path).expect("open");
        while file.read(&mut buf).expect("read") > 0 {}
    }
    report("disk read (likely from the OS cache)", total, start);
    let one = dir.0.join("one source.bin");
    let mut file = File::create(&one).expect("create");
    for _ in 0..mib {
        file.write_all(&block).expect("write");
    }
    file.sync_all().expect("sync");
    drop(file);

    raw_quic(total, 1).await;
    raw_quic(total, 4).await;
    raw_quic_conns(total, 4).await;
    for lanes in [Lanes::Connections(1), Lanes::Streams(4), Lanes::Connections(4)] {
        file_to_file(&sources, &dir.0, lanes, total).await;
    }
    for lanes in [Lanes::Connections(1), Lanes::Connections(4)] {
        file_to_file(std::slice::from_ref(&one), &dir.0, lanes, total).await;
    }
}
