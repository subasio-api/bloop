//! Hostile networks (item 61a), one test each. Every test blocks the paths itself, then reaches
//! the contact the way the app does: [`connect_or_capsule`] with a Trusted contact's racer
//! settings and no route chosen, so the path racer finds the way that still works by itself.
//! The file then arrives and is checked byte for byte.
//!
//! - UDP fully blocked: the relay carries it.
//! - Only the relay's TCP port open (standing for 443; Tor blocked every way too): the relay.
//! - UDP, relays and plain Tor blocked: Tor through a bridge.
//! - No internet at all: the Nearby link.
//! - No live path at all: the racer offers a Capsule, which is carried by hand and opens.
//!
//! The Tor network and the censor are in-process stand-ins (`common/fake_tor.rs`,
//! `common/censor.rs`), the relay is an iroh relay on loopback (`common/relay_net.rs`), and the
//! Nearby network is loopback (as in `tests/nearby.rs`).

mod common;

use std::fs::{self, File};
use std::io::{BufReader, BufWriter};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{
    CapsuleKey, CodePairing, IdentityKey, KnownPaths, MemoryStore, Meter, NearbyHost, NearbyJoin, Outbox, Outgoing, PairCode,
    RacerConfig, Reached, Route, SendStatus, TorAccess, TorPaths, Vault, connect_or_capsule, export_capsule,
    fetch, import_capsule, nearby_builder, tor_starting, watch_routes,
};
use common::TempDir;
use common::censor::{Censor, reach_tor};
use common::fake_tor::{FakeTor, addr_of, cut_off, dead_relay, send_one, used};
use common::relay_net::{BlackHole, Relay};
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use tokio::sync::mpsc;

use TorAccess::{Plain, Snowflake, WebTunnel};

const LIMIT: Duration = Duration::from_secs(90);

/// A Trusted contact's racer settings, with Tor's turn and the Capsule sooner than in the app so
/// the tests are quick. Every route is allowed; none is chosen.
fn racer() -> RacerConfig {
    RacerConfig { tor_after: Duration::from_millis(500), capsule_after: Duration::from_secs(20), ..RacerConfig::trusted() }
}

/// `addr` with more ways in, as a contact's record lists them.
fn with(mut addr: EndpointAddr, more: impl IntoIterator<Item = TransportAddr>) -> EndpointAddr {
    addr.addrs.extend(more);
    addr
}

/// Reaches the owner at `addr` with the racer, sends a file from `outbox` and checks it; returns
/// the routes the racer put the connection on, in order.
async fn reach_and_send(outbox: &Outbox, contact: &Endpoint, addr: &EndpointAddr, tor: &TorPaths, name: &str) -> Vec<Route> {
    let probe = match connect_or_capsule(contact, addr.clone(), tor, racer(), KnownPaths::default()).await {
        Reached::Connected(connection) => connection,
        Reached::Capsule { error } => panic!("a live path should get through: {error:?}"),
    };
    let seen = Arc::new(Mutex::new(Vec::new()));
    let watch = tokio::spawn({
        let (probe, seen) = (probe.clone(), seen.clone());
        async move { watch_routes(&probe, racer(), &KnownPaths::default(), |action| seen.lock().unwrap().push(action)).await }
    });
    send_one(outbox, contact, addr, name, 1_500_000).await;
    while used(&seen).is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    probe.close(0u32.into(), b"done");
    watch.await.unwrap();
    used(&seen)
}

#[tokio::test(flavor = "multi_thread")]
async fn with_udp_fully_blocked_the_relay_carries_the_file() {
    tokio::time::timeout(LIMIT, async {
        let (relay, net, hole) = (Relay::start().await, Arc::new(FakeTor::default()), BlackHole::new());
        // The owner's network drops UDP, so it has no direct address of its own; its record names
        // one the contact tries, where every packet is dropped. The relay and Tor still work.
        let owner = relay.endpoint(net.paths(Some([1; 32])), false).await;
        let outbox = Outbox::new(owner.clone());
        let contact_tor = net.paths(None);
        let contact = relay.endpoint(contact_tor.clone(), true).await;
        let addr = with(addr_of(&owner, [1; 32]), [TransportAddr::Ip(hole.addr())]);

        let routes = reach_and_send(&outbox, &contact, &addr, &contact_tor, "udp blocked.bin").await;
        assert_eq!(routes.last(), Some(&Route::PublicRelay), "the relay carries it: {routes:?}");
        assert!(!routes.iter().any(|route| route.is_direct()), "nothing direct got through: {routes:?}");
        assert!(hole.swallowed() > 0, "UDP was tried and dropped");
        tokio::join!(owner.close(), contact.close());
        relay.stop().await;
    })
    .await
    .expect("in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn with_only_the_relay_port_open_the_relay_carries_the_file() {
    tokio::time::timeout(LIMIT, async {
        let (relay, net, hole) = (Relay::start().await, Arc::new(FakeTor::default()), BlackHole::new());
        let owner = relay.endpoint(net.paths(Some([2; 32])), false).await;
        let outbox = Outbox::new(owner.clone());
        // The contact's network lets through one TCP port, the relay's: UDP is dropped and Tor
        // is blocked every way, bridges included, so its Tor never comes up.
        let (dialer, ready) = tor_starting();
        let contact_tor = TorPaths::new(Arc::new(dialer), None);
        let censor = Censor::blocking(&[Plain, WebTunnel, Snowflake]);
        let tor_up = tokio::spawn(reach_tor(Arc::clone(&censor), Arc::clone(&net), false, ready, None));
        let contact = relay.endpoint(contact_tor.clone(), true).await;
        let addr = with(addr_of(&owner, [2; 32]), [TransportAddr::Ip(hole.addr())]);

        let routes = reach_and_send(&outbox, &contact, &addr, &contact_tor, "only 443.bin").await;
        assert_eq!(routes.last(), Some(&Route::PublicRelay), "the relay carries it: {routes:?}");
        assert!(!routes.iter().any(|route| route.is_direct()), "nothing direct got through: {routes:?}");
        assert!(hole.swallowed() > 0, "UDP was tried and dropped");
        assert!(tor_up.await.unwrap().is_err(), "Tor stays blocked");
        assert_eq!(censor.asked(), [Plain, WebTunnel, Snowflake], "every way to Tor was tried");
        assert!(!contact_tor.is_linked([2; 32]));
        tokio::join!(owner.close(), contact.close());
        relay.stop().await;
    })
    .await
    .expect("in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn with_udp_relays_and_plain_tor_blocked_a_bridge_carries_the_file() {
    tokio::time::timeout(LIMIT, async {
        let net = Arc::new(FakeTor::default());
        // UDP off and the only relay unreachable on both sides, and plain Tor blocked on both
        // networks; each side's Tor is still starting when the contact reaches out.
        let (owner_dialer, owner_ready) = tor_starting();
        let owner_tor = TorPaths::new(Arc::new(owner_dialer), Some([3; 32]));
        let owner = cut_off(owner_tor.clone()).await;
        let outbox = Outbox::new(owner.clone());
        let (contact_dialer, contact_ready) = tor_starting();
        let contact_tor = TorPaths::new(Arc::new(contact_dialer), None);
        let contact = cut_off(contact_tor.clone()).await;
        let (owner_net, contact_net) = (Censor::blocking(&[Plain]), Censor::blocking(&[Plain]));
        let owner_up = tokio::spawn(reach_tor(Arc::clone(&owner_net), Arc::clone(&net), false, owner_ready, Some(([3; 32], owner_tor))));
        let contact_up = tokio::spawn(reach_tor(Arc::clone(&contact_net), Arc::clone(&net), false, contact_ready, None));
        let addr = with(addr_of(&owner, [3; 32]), [TransportAddr::Relay(dead_relay())]);

        let routes = reach_and_send(&outbox, &contact, &addr, &contact_tor, "through a bridge.bin").await;
        assert_eq!(routes.last(), Some(&Route::Tor), "Tor carries it: {routes:?}");
        assert_eq!(owner_up.await.unwrap(), Ok(WebTunnel));
        assert_eq!(contact_up.await.unwrap(), Ok(WebTunnel));
        assert_eq!(contact_net.asked(), [Plain, WebTunnel], "plain Tor first, then a bridge, by itself");
        tokio::join!(owner.close(), contact.close());
    })
    .await
    .expect("in time");
}

fn identity() -> IdentityKey {
    IdentityKey::load_or_create(&Vault::new(MemoryStore::default(), MemoryStore::default())).expect("identity")
}

/// A Nearby endpoint on loopback (standing for the Nearby network), with no relay or lookup.
async fn nearby_device() -> (Endpoint, Outbox, mpsc::UnboundedReceiver<iroh::endpoint::Connection>) {
    let endpoint = nearby_builder().clear_ip_transports().bind_addr("127.0.0.1:0").unwrap().bind().await.expect("binds");
    let (tx, rx) = mpsc::unbounded_channel();
    (endpoint.clone(), Outbox::with_nearby(endpoint, tx), rx)
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_internet_the_nearby_link_carries_the_file() {
    tokio::time::timeout(LIMIT, async {
        let (alice, bob) = (identity(), identity());
        let (host_ep, host_outbox, mut pairing) = nearby_device().await;
        let (bob_ep, _bob_outbox, _) = nearby_device().await;
        let host = NearbyHost::new(&alice, "Bloop-TEST", "PQRS2345KLMN6789", &host_ep.addr()).expect("code");
        let join = NearbyJoin::parse(host.code()).expect("reads");
        let (bob_link, alice_link) = tokio::join!(join.connect(&bob_ep, &bob), async {
            host.accept(pairing.recv().await.expect("dialed in"), &alice).await
        });
        let (bob_link, alice_link) = (bob_link.expect("bob linked"), alice_link.expect("alice linked"));

        // Alice offers a file over the link.
        let (src, dst) = (TempDir::new("hostile-nearby-src"), TempDir::new("hostile-nearby-dst"));
        let file = src.path().join("no internet.bin");
        let want: Vec<u8> = (0..1_500_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        fs::write(&file, &want).unwrap();
        let mut offered = host_outbox.offer(&[file], 1).expect("offered");
        alice_link.send_offer(&offered.ticket).await.expect("ticket over the link");
        let ticket = bob_link.next_offer().await.expect("ticket arrives");

        // Alice's record also names a relay and her onion service, but there is no internet:
        // the relay and Tor are out of reach. The racer reaches her over the link by itself.
        let net = Arc::new(FakeTor::default());
        let tor = net.paths(None);
        let addr = with(ticket.addr.clone(), [TransportAddr::Relay(dead_relay()), TransportAddr::Custom(bloop_net::tor_addr([4; 32]))]);
        let probe = match connect_or_capsule(&bob_ep, addr, &tor, racer(), KnownPaths::default()).await {
            Reached::Connected(connection) => connection,
            Reached::Capsule { error } => panic!("the Nearby link should get through: {error:?}"),
        };
        let seen = Arc::new(Mutex::new(Vec::new()));
        let watch = tokio::spawn({
            let (probe, seen) = (probe.clone(), seen.clone());
            async move { watch_routes(&probe, racer(), &KnownPaths::default(), |action| seen.lock().unwrap().push(action)).await }
        });
        fetch(&bob_ep, &ticket, dst.path(), &Meter::new()).await.expect("fetched");
        assert_eq!(fs::read(dst.path().join("no internet.bin")).unwrap(), want, "the file arrives whole");
        offered.status.wait_for(|s| *s == SendStatus::Sent { files: 1 }).await.unwrap();
        while used(&seen).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let routes = used(&seen);
        // The link's path is an address on the Nearby network, which the racer counts as a
        // local-network path (see Known issues: nothing marks a path as Nearby yet).
        assert!(routes.last().is_some_and(|route| route.is_direct()), "the link carries it, not a relay or Tor: {routes:?}");
        for path in probe.paths().iter() {
            assert!(matches!(path.remote_addr(), TransportAddr::Ip(ip) if ip.ip().is_loopback()), "{:?}", path.remote_addr());
        }
        probe.close(0u32.into(), b"done");
        watch.await.unwrap();
        alice_link.close();
        tokio::join!(host_ep.close(), bob_ep.close());
    })
    .await
    .expect("in time");
}

/// Pairs two identities by code, as two devices do, and returns their pair secret.
fn pair(a: &IdentityKey, b: &IdentityKey) -> [u8; 32] {
    let code = PairCode::generate().expect("code");
    let (one, two) = (CodePairing::start(&code), CodePairing::start(&code));
    let (one_says, two_says) = (one.message().to_vec(), two.message().to_vec());
    let (one, two) = (one.receive(&two_says, a).expect("a"), two.receive(&one_says, b).expect("b"));
    let (one_says, two_says) = (one.message().to_vec(), two.message().to_vec());
    let (one, _) = (one.finish(&two_says).expect("a paired"), two.finish(&one_says).expect("b paired"));
    *one.pair_secret
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_live_path_at_all_a_capsule_is_offered_and_its_file_arrives() {
    tokio::time::timeout(LIMIT, async {
        let (owner_id, contact_id) = (identity(), identity());
        let secret = pair(&owner_id, &contact_id);
        // UDP off, the relay unreachable, Tor blocked (the onion service is in the record but
        // nobody reaches it) and no Nearby link: nothing live gets through.
        let net = Arc::new(FakeTor::default());
        let owner = cut_off(net.paths(None)).await;
        let contact_tor = net.paths(None);
        let contact = cut_off(contact_tor.clone()).await;
        let addr = with(addr_of(&owner, [5; 32]), [TransportAddr::Relay(dead_relay())]);
        let config = RacerConfig { capsule_after: Duration::from_secs(2), ..racer() };

        match connect_or_capsule(&contact, addr, &contact_tor, config, KnownPaths::default()).await {
            Reached::Capsule { error } => assert!(error.is_none(), "the racer offered it by itself: {error:?}"),
            Reached::Connected(_) => panic!("nothing should get through"),
        }
        assert!(*net.dials.lock().unwrap() > 0, "Tor had its turn first");

        // The contact makes the Capsule; it is carried over by hand and the owner opens it.
        let (src, dst) = (TempDir::new("hostile-capsule-src"), TempDir::new("hostile-capsule-dst"));
        let want: Vec<u8> = (0..1_500_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        fs::write(src.path().join("by hand.bin"), &want).unwrap();
        let key = || CapsuleKey::new(&secret, contact_id.public(), owner_id.public());
        let capsule = src.path().join("for owner.beam");
        let items = vec![Outgoing::file(src.path().join("by hand.bin"), &["by hand.bin"])];
        let out = export_capsule(BufWriter::new(File::create(&capsule).unwrap()), &key(), items).expect("exported");
        out.into_inner().unwrap().sync_all().unwrap();
        let imported = import_capsule(BufReader::new(File::open(&capsule).unwrap()), &[key()], dst.path()).expect("opens");
        assert_eq!(imported.from, contact_id.public());
        assert_eq!(imported.files, [dst.path().join("by hand.bin")]);
        assert_eq!(fs::read(dst.path().join("by hand.bin")).unwrap(), want, "the file arrives whole");
        tokio::join!(owner.close(), contact.close());
    })
    .await
    .expect("in time");
}
