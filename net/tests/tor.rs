//! Tor through Arti, on the live Tor network (C10, item 49): the app runs its own onion service in
//! restricted discovery mode, a contact holding a discovery secret connects to it and sends
//! 10 MB, and a client without one cannot reach it.
//!
//! Needs the internet and takes a minute or more (two clients bootstrap, the service publishes
//! its descriptor), so it is ignored by default:
//! `cargo test --manifest-path net/Cargo.toml --test tor -- --ignored --nocapture`.

mod common;

use std::time::{Duration, Instant};

use bloop_net::{BridgeLines, Bridges, DiscoverySecret, Helpers, Tor, TorAccess};
use common::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TEN_MB: usize = 10 * 1024 * 1024;
/// Generous: bootstrapping and publishing a descriptor can take minutes on a slow network.
const PATIENCE: Duration = Duration::from_secs(300);

#[test]
#[ignore = "uses the live Tor network; run with --ignored"]
fn a_contact_sends_10_mb_to_the_owners_onion_service_and_a_stranger_cannot_find_it() {
    let owner_dir = TempDir::new("tor-owner");
    let contact_dir = TempDir::new("tor-contact");
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("runtime");
    rt.block_on(async {
        let started = Instant::now();
        let (owner, contact) = tokio::join!(Tor::start(owner_dir.path()), Tor::start(contact_dir.path()));
        let (owner, contact) = (owner.expect("owner bootstraps"), contact.expect("contact bootstraps"));
        println!("both bootstrapped in {:.1?}", started.elapsed());
        tokio::time::timeout(PATIENCE, run(owner, contact, TEN_MB)).await.expect("in time");
    });
    // Arti's tasks keep files open in the folders until the runtime stops (then they go).
    rt.shutdown_timeout(Duration::from_secs(10));
}

/// "Always hide Tor use" on the live network (item 51): the contact never connects to a Tor relay
/// directly, only through a bridge, and still reaches the owner's onion service. Needs the helper
/// programs (lyrebird, snowflake-client) in the folder `BLOOP_TOR_HELPERS` names; WebTunnel is
/// tried only if `BLOOP_WEBTUNNEL` holds a bridge line, else Snowflake's built-in bridges.
#[test]
#[ignore = "uses the live Tor network and the bridge helper programs; run with --ignored"]
fn a_contact_hiding_tor_use_reaches_the_owner_through_a_bridge() {
    let helpers = std::env::var_os("BLOOP_TOR_HELPERS").expect("BLOOP_TOR_HELPERS names the helpers' folder");
    let mut bridges = Bridges { helpers: Helpers::beside(std::path::Path::new(&helpers)), lines: BridgeLines::builtin() };
    if let Ok(line) = std::env::var("BLOOP_WEBTUNNEL") {
        bridges.lines.add(&line).expect("a WebTunnel bridge line");
    }
    assert!(!bridges.usable().is_empty(), "no helper found in {helpers:?}");
    let owner_dir = TempDir::new("tor-owner");
    let contact_dir = TempDir::new("tor-bridge-contact");
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("runtime");
    rt.block_on(async {
        let started = Instant::now();
        let per_way = Duration::from_secs(120);
        let (owner, contact) =
            tokio::join!(Tor::start(owner_dir.path()), Tor::reach(contact_dir.path(), &bridges, true, per_way));
        let (owner, (contact, access)) = (owner.expect("owner bootstraps"), contact.expect("contact reaches Tor"));
        assert_ne!(access, TorAccess::Plain);
        println!("contact up through {access} in {:.1?}", started.elapsed());
        tokio::time::timeout(PATIENCE, run(owner, contact, 1024 * 1024)).await.expect("in time");
    });
    rt.shutdown_timeout(Duration::from_secs(10));
}

/// The contact sends `len` random bytes to the owner's onion service and gets back their hash;
/// a client without a listed secret cannot reach the service.
async fn run(owner: Tor, contact: Tor, len: usize) {
    let started = Instant::now();

    let secret = DiscoverySecret::random();
    let mut service = owner.serve("bloop", &[secret.public()]).expect("service starts");
    let address = service.address().to_owned();
    assert!(address.ends_with(".onion") && address.len() == 62, "v3 address: {address}");
    service.reachable().await.expect("descriptor published");
    println!("service reachable after {:.1?}", started.elapsed());

    // The owner receives one stream, reads the bytes and answers with its BLAKE3 hash.
    let receiving = tokio::spawn(async move {
        let mut stream = service.accept().await.expect("a stream");
        let mut hasher = blake3::Hasher::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut total = 0;
        while total < len {
            let want = (len - total).min(buf.len());
            let n = stream.read(&mut buf[..want]).await.expect("read");
            assert!(n > 0, "stream ended after {total} bytes");
            hasher.update(&buf[..n]);
            total += n;
        }
        stream.write_all(hasher.finalize().as_bytes()).await.expect("answer");
        stream.flush().await.expect("flush");
        service
    });

    let mut data = vec![0u8; len];
    getrandom::fill(&mut data).expect("random");
    let sent_hash = blake3::hash(&data);
    let mut stream = contact.connect(&address, &secret).await.expect("contact connects");
    println!("contact connected after {:.1?}", started.elapsed());
    let sending = Instant::now();
    stream.write_all(&data).await.expect("send");
    stream.flush().await.expect("flush");
    let mut answer = [0u8; 32];
    stream.read_exact(&mut answer).await.expect("hash back");
    let secs = sending.elapsed().as_secs_f64();
    assert_eq!(&answer, sent_hash.as_bytes(), "the owner got exactly the bytes sent");
    println!("{len} bytes over Tor in {secs:.1} s ({:.2} MB/s)", len as f64 / secs / 1e6);
    let _service = receiving.await.expect("owner side");

    // A client whose secret the service does not list cannot read its descriptor, so it never
    // learns where to connect (checked from the owner's own client, which holds no secret).
    let stranger = tokio::time::timeout(
        Duration::from_secs(120),
        owner.connect(&address, &DiscoverySecret::random()),
    )
    .await;
    match stranger {
        Ok(Ok(_)) => panic!("a client with an unlisted secret reached the service"),
        Ok(Err(error)) => println!("stranger refused: {error}"),
        Err(_) => println!("stranger still had no way in after 120 s"),
    }
}
