//! Tor through Arti, on the live Tor network (C10, item 49): the app runs its own onion service in
//! restricted discovery mode, a contact holding a discovery secret connects to it and sends
//! 10 MB, and a client without one cannot reach it.
//!
//! Needs the internet and takes a minute or more (two clients bootstrap, the service publishes
//! its descriptor), so it is ignored by default:
//! `cargo test --manifest-path net/Cargo.toml --test tor -- --ignored --nocapture`.

mod common;

use std::time::{Duration, Instant};

use bloop_net::{DiscoverySecret, Tor};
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
        tokio::time::timeout(PATIENCE, run(&owner_dir, &contact_dir)).await.expect("in time");
    });
    // Arti's tasks keep files open in the folders until the runtime stops (then they go).
    rt.shutdown_timeout(Duration::from_secs(10));
}

async fn run(owner_dir: &TempDir, contact_dir: &TempDir) {
    let started = Instant::now();
    let (owner, contact) = tokio::join!(Tor::start(owner_dir.path()), Tor::start(contact_dir.path()));
    let (owner, contact) = (owner.expect("owner bootstraps"), contact.expect("contact bootstraps"));
    println!("both bootstrapped in {:.1?}", started.elapsed());

    let secret = DiscoverySecret::random();
    let mut service = owner.serve("bloop", &[secret.public()]).expect("service starts");
    let address = service.address().to_owned();
    assert!(address.ends_with(".onion") && address.len() == 62, "v3 address: {address}");
    service.reachable().await.expect("descriptor published");
    println!("service reachable after {:.1?}", started.elapsed());

    // The owner receives one stream, reads 10 MB and answers with its BLAKE3 hash.
    let receiving = tokio::spawn(async move {
        let mut stream = service.accept().await.expect("a stream");
        let mut hasher = blake3::Hasher::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut total = 0;
        while total < TEN_MB {
            let want = (TEN_MB - total).min(buf.len());
            let n = stream.read(&mut buf[..want]).await.expect("read");
            assert!(n > 0, "stream ended after {total} bytes");
            hasher.update(&buf[..n]);
            total += n;
        }
        stream.write_all(hasher.finalize().as_bytes()).await.expect("answer");
        stream.flush().await.expect("flush");
        service
    });

    let mut data = vec![0u8; TEN_MB];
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
    assert_eq!(&answer, sent_hash.as_bytes(), "the owner got exactly the 10 MB sent");
    println!("10 MB over Tor in {secs:.1} s ({:.2} MB/s)", TEN_MB as f64 / secs / 1e6);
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
