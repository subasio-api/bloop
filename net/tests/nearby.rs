//! The Nearby link (item 54), with the Wi-Fi network simulated by loopback: the host's one-time
//! Nearby endpoint and its join code, a joiner that dials only the addresses in the code, pairing
//! and proof over that connection, and files both ways, fetched as offers over the link.
//!
//! Internet, relays, DHT and Nostr are all out of reach: no endpoint here has a relay, an
//! address lookup or router port mapping, and each listens on 127.0.0.1 only, so the only way
//! the two can meet is the code.

mod common;

use std::fs;
use std::time::Duration;

use bloop_net::{
    IdentityKey, MemoryStore, Meter, NearbyError, NearbyHost, NearbyJoin, NearbyLink, Outbox, PairError,
    SendStatus, Vault, fetch, nearby_builder,
};
use common::TempDir;
use iroh::endpoint::Connection;
use iroh::{Endpoint, TransportAddr};
use tokio::sync::mpsc;

const LIMIT: Duration = Duration::from_secs(60);

fn identity() -> IdentityKey {
    IdentityKey::load_or_create(&Vault::new(MemoryStore::default(), MemoryStore::default())).expect("identity")
}

/// A device's Nearby endpoint, on loopback (standing for the Nearby network), serving offers and
/// handing pairing connections to the returned channel.
async fn device() -> (Endpoint, Outbox, mpsc::UnboundedReceiver<Connection>) {
    let endpoint = nearby_builder()
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .expect("loopback address")
        .bind()
        .await
        .expect("endpoint binds");
    let (tx, rx) = mpsc::unbounded_channel();
    (endpoint.clone(), Outbox::with_nearby(endpoint, tx), rx)
}

fn bytes(len: u32, seed: u32) -> Vec<u8> {
    (0..len).map(|i| (i.wrapping_add(seed).wrapping_mul(2_654_435_761) >> 24) as u8).collect()
}

/// `from` offers a file on its Nearby endpoint and hands the ticket over the link; `to` takes
/// it off its side of the link and fetches it from `to_endpoint`. The file arrives whole.
async fn send_over(from: (&Outbox, &NearbyLink), to: (&Endpoint, &NearbyLink), name: &str, len: u32) {
    let (src, dst) = (TempDir::new("nearby-src"), TempDir::new("nearby-dst"));
    let file = src.path().join(name);
    let want = bytes(len, len);
    fs::write(&file, &want).unwrap();
    let mut offered = from.0.offer(&[file], 1).expect("offered");
    from.1.send_offer(&offered.ticket).await.expect("ticket over the link");
    let ticket = to.1.next_offer().await.expect("ticket arrives");
    assert!(ticket.addr.addrs.iter().all(|a| matches!(a, TransportAddr::Ip(ip) if ip.ip().is_loopback())), "{:?}", ticket.addr);
    fetch(to.0, &ticket, dst.path(), &Meter::new()).await.expect("fetched");
    assert_eq!(fs::read(dst.path().join(name)).unwrap(), want, "{name} arrives whole");
    offered.status.wait_for(|s| *s == SendStatus::Sent { files: 1 }).await.unwrap();
}

#[tokio::test]
async fn a_file_crosses_the_nearby_link_with_nothing_else_reachable() {
    tokio::time::timeout(LIMIT, async {
        let (alice, bob, mallory) = (identity(), identity(), identity());
        let (host_ep, host_outbox, mut pairing) = device().await;
        assert_eq!(host_ep.addr().relay_urls().count(), 0, "no relay");
        let host = NearbyHost::new(&alice, "Bloop-TEST", "PQRS2345KLMN6789", &host_ep.addr()).expect("code");

        // Someone on the network with a code for the same endpoint but not this one's secret
        // (another device's code): refused, and the host keeps waiting for the right one.
        let forged = NearbyHost::new(&mallory, "Bloop-TEST", "PQRS2345KLMN6789", &host_ep.addr()).unwrap();
        let (stranger_ep, _stranger_outbox, _) = device().await;
        let stranger = NearbyJoin::parse(forged.code()).unwrap();
        let (tried, refused) = tokio::join!(stranger.connect(&stranger_ep, &mallory), async {
            host.accept(pairing.recv().await.expect("dialed in"), &alice).await
        });
        assert!(tried.is_err(), "the stranger gets no link");
        assert_eq!(refused.err(), Some(NearbyError::Pair(PairError::WrongCode)));

        // Bob reads the real code: the network to join, and only the host's loopback address.
        let join = NearbyJoin::parse(host.code()).expect("reads");
        assert_eq!((join.ssid(), join.password()), ("Bloop-TEST", "PQRS2345KLMN6789"));
        assert_eq!(join.addr().id, host_ep.id());
        assert!(join.addr().addrs.iter().all(|a| matches!(a, TransportAddr::Ip(ip) if ip.ip().is_loopback())));
        let (bob_ep, bob_outbox, _) = device().await;
        let (bob_link, alice_link) = tokio::join!(join.connect(&bob_ep, &bob), async {
            host.accept(pairing.recv().await.expect("dialed in"), &alice).await
        });
        let (bob_link, alice_link) = (bob_link.expect("bob linked"), alice_link.expect("alice linked"));
        assert_eq!(bob_link.peer(), alice.public(), "Bob reached the device that showed the code");
        assert_eq!(alice_link.peer(), bob.public());
        assert_eq!(bob_link.pair_secret(), alice_link.pair_secret(), "both now share a pair secret");
        assert_eq!(bob_link.safety_number().digits(), alice_link.safety_number().digits());
        let paths = bob_link.connection().paths();
        assert!(paths.iter().next().is_some(), "the link has a path");
        for path in paths.iter() {
            assert!(matches!(path.remote_addr(), TransportAddr::Ip(ip) if ip.ip().is_loopback()), "{:?}", path.remote_addr());
        }

        // Files both ways, each fetched as an offer from the sender's Nearby endpoint.
        send_over((&host_outbox, &alice_link), (&bob_ep, &bob_link), "from alice.bin", 3_000_000).await;
        send_over((&bob_outbox, &bob_link), (&host_ep, &alice_link), "from bob.bin", 400_000).await;

        // A ticket for some other endpoint is not taken from the link.
        let (other_ep, other_outbox, _) = device().await;
        let (src, _) = (TempDir::new("nearby-other"), ());
        fs::write(src.path().join("x"), b"x").unwrap();
        let elsewhere = other_outbox.offer(&[src.path().join("x")], 1).unwrap();
        alice_link.send_offer(&elsewhere.ticket).await.unwrap();
        assert_eq!(bob_link.next_offer().await.err(), Some(NearbyError::BadOffer));

        alice_link.close();
        for ep in [host_ep, bob_ep, stranger_ep, other_ep] {
            ep.close().await;
        }
    })
    .await
    .expect("within the time limit");
}

#[tokio::test]
async fn a_used_code_pairs_only_its_own_device() {
    // The code names the host's identity: a device answering at that endpoint with another
    // identity (here, the host's own code shown by someone else) is refused by the joiner.
    tokio::time::timeout(LIMIT, async {
        let (alice, bob, eve) = (identity(), identity(), identity());
        let (eve_ep, _eve_outbox, mut pairing) = device().await;
        let real = NearbyHost::new(&alice, "Bloop-TEST", "PQRS2345KLMN6789", &eve_ep.addr()).unwrap();
        let join = NearbyJoin::parse(real.code()).unwrap();
        let (bob_ep, _bob_outbox, _) = device().await;
        // Eve holds Alice's code (she saw it) but not Alice's identity key.
        let (bob_side, eve_side) = tokio::join!(join.connect(&bob_ep, &bob), async {
            real.accept(pairing.recv().await.expect("dialed in"), &eve).await
        });
        assert_eq!(bob_side.err(), Some(NearbyError::Pair(PairError::WrongDevice)));
        assert!(eve_side.is_err());
        for ep in [eve_ep, bob_ep] {
            ep.close().await;
        }
    })
    .await
    .expect("within the time limit");
}
