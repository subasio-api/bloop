//! Trust enforced (item 52): an Untrusted contact is given only the shielded endpoint (Tor only,
//! no socket, no relay) in its record, reached only over Tor and Nearby, offered files with
//! tickets that hold no address, and never shown an IP address; once Trusted, it gets the open
//! endpoint and its addresses.
//!
//! Records go through a real local Nostr relay. Tor is the in-process stand-in
//! (`common/fake_tor.rs`). A UDP socket and a TCP listener stand where an IP path and a relay
//! would be: if anything tried a direct or relay path, they would see it.

mod common;

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{
    Board, Face, KnownPaths, Meter, NostrRelays, Outbox, RendezvousLookup, SendStatus, Shield, TOR_TRANSPORT_ID, Trust, builder,
    connect_racing, face_for, fetch, onion_id, private_builder, racer_for, tor_addr,
};
use common::TempDir;
use common::fake_tor::FakeTor;
use common::nostr_relay::{RelayState, identity, pair, start_relay};
use iroh::address_lookup::EndpointData;
use iroh::endpoint::PortmapperConfig;
use iroh::{EndpointAddr, RelayMode, RelayUrl, SecretKey, TransportAddr};
use tokio::net::{TcpListener, UdpSocket};

const LIMIT: Duration = Duration::from_secs(60);
/// The shielded endpoint's onion service (any valid v3 address will do).
const SHIELD_ONION: &str = "duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion";
/// The open endpoint's own onion service, for Trusted contacts.
const OPEN_ONION: &str = "2gzyxa5ihm7nsggfxnu52rck2vv4rvmdlkiu3zzui5du4xyclen53wid.onion";

#[tokio::test(flavor = "multi_thread")]
async fn an_untrusted_contact_gets_only_tor_and_never_an_ip_address() {
    tokio::time::timeout(LIMIT, async {
        let state = Arc::new(Mutex::new(RelayState::default()));
        let relay = start_relay(state.clone()).await;
        let board = || Board::nostr(NostrRelays::new([relay.clone()]).unwrap());
        let net = Arc::new(FakeTor::default());
        // Where a direct path and a relay would be: nothing may knock.
        let udp_trap = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let relay_trap = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let trap_relay: RelayUrl = format!("https://127.0.0.1:{}/", relay_trap.local_addr().unwrap().port()).parse().unwrap();

        // Alice runs an open endpoint (a real UDP socket on loopback) and a shielded one.
        let open = builder(RelayMode::Disabled)
            .portmapper_config(PortmapperConfig::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .bind()
            .await
            .unwrap();
        let shield_id = onion_id(SHIELD_ONION).expect("a v3 address");
        assert!(onion_id(OPEN_ONION).is_some());
        let shielded = private_builder(net.paths(Some(shield_id))).secret_key(SecretKey::generate()).bind().await.unwrap();
        assert!(shielded.bound_sockets().is_empty(), "the shielded endpoint holds no socket");

        // Bob is Alice's contact, not (yet) trusted.
        let (alice, bob) = (identity(), identity());
        let secret = pair(&alice, &bob);
        let lookup = RendezvousLookup::new(vec![board()], alice.public(), open.id());
        lookup.add_contact(bob.public(), secret, Trust::Untrusted);
        lookup.set_onion(Some(OPEN_ONION.to_owned()));
        lookup.set_shield(Some(Shield { endpoint: shielded.id(), onion: Some(SHIELD_ONION.to_owned()) }));
        let mut data = EndpointData::new(Vec::new());
        data.add_ip_addrs(open.addr().ip_addrs().copied().collect());
        data.add_relay_url(trap_relay.clone());
        assert!(data.ip_addrs().next().is_some(), "the open endpoint has an IP address to hide");
        assert_eq!(lookup.publish_now(&data).await.expect("stored"), 1);

        let bob_lookup = RendezvousLookup::new(vec![board()], bob.public(), SecretKey::generate().public());
        bob_lookup.add_contact(alice.public(), secret, Trust::Untrusted);
        let record = bob_lookup.find(&alice.public()).await.expect("Bob finds Alice's record");
        assert_eq!(record.endpoint, Some(shielded.id()), "the shielded endpoint, not the open one");
        assert_eq!(record.onion.as_deref(), Some(SHIELD_ONION));
        assert!(record.direct.is_empty() && record.relays.is_empty(), "no IP address or relay: {record:?}");

        // Alice's shielded endpoint answers through its outbox.
        let outbox = Outbox::new(shielded.clone());

        // Bob dials as his side's trust says (Alice is Untrusted to him too): from his own
        // shielded endpoint, Nearby and Tor only. Even handed an IP address and a relay for her,
        // it tries neither.
        assert_eq!(face_for(Trust::Untrusted, false), Face::Shielded);
        let bob_tor = net.paths(None);
        let bob_shielded = private_builder(bob_tor.clone()).secret_key(SecretKey::generate()).bind().await.unwrap();
        let tor_only = EndpointAddr::from_parts(shielded.id(), [TransportAddr::Custom(tor_addr(shield_id))]);
        let mut handed = tor_only.clone();
        handed.addrs.insert(TransportAddr::Ip(udp_trap.local_addr().unwrap()));
        handed.addrs.insert(TransportAddr::Relay(trap_relay.clone()));
        let probe = connect_racing(&bob_shielded, handed, &bob_tor, racer_for(Trust::Untrusted, false), KnownPaths::default())
            .await
            .expect("connects over Tor");

        // Alice offers from the shielded endpoint: the ticket Bob gets holds no address but Tor.
        let (src, dst) = (TempDir::new("trust-src"), TempDir::new("trust-dst"));
        let file = src.path().join("for an untrusted contact.bin");
        let bytes: Vec<u8> = (0..700_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        fs::write(&file, &bytes).unwrap();
        let mut offered = outbox.offer(&[file], 1).unwrap();
        let sent = offered.ticket.addr.addrs.iter().cloned().collect::<Vec<_>>();
        assert!(sent.iter().all(|a| matches!(a, TransportAddr::Custom(c) if c.id() == TOR_TRANSPORT_ID)), "ticket: {sent:?}");
        offered.ticket.addr = tor_only;
        fetch(&bob_shielded, &offered.ticket, dst.path(), &Meter::new()).await.expect("fetched");
        assert_eq!(fs::read(dst.path().join("for an untrusted contact.bin")).unwrap(), bytes, "the file arrives whole");
        offered.status.wait_for(|now| *now == SendStatus::Sent { files: 1 }).await.unwrap();

        for path in probe.paths().iter() {
            let kind = path.remote_addr();
            assert!(matches!(kind, TransportAddr::Custom(c) if c.id() == TOR_TRANSPORT_ID), "only Tor paths: {kind:?}");
        }
        assert!(bob_shielded.bound_sockets().is_empty() && shielded.bound_sockets().is_empty());
        let mut buf = [0u8; 2048];
        assert!(udp_trap.try_recv(&mut buf).is_err(), "no packet went to the IP address");
        let knocked = tokio::time::timeout(Duration::from_millis(200), relay_trap.accept()).await;
        assert!(knocked.is_err(), "nothing connected to the relay");

        // Once Bob is Trusted, his record names the open endpoint and its addresses.
        assert!(lookup.set_trust(&bob.public(), Trust::Trusted));
        tokio::time::sleep(Duration::from_secs(1)).await; // a later publish time replaces the record
        assert_eq!(lookup.publish_now(&data).await.expect("stored"), 1);
        let trusted = bob_lookup.find(&alice.public()).await.expect("found");
        assert_eq!(trusted.endpoint, Some(open.id()));
        assert_eq!(trusted.onion.as_deref(), Some(OPEN_ONION));
        assert!(!trusted.direct.is_empty(), "a Trusted contact gets the IP address");

        probe.close(0u32.into(), b"done");
        tokio::join!(open.close(), shielded.close(), bob_shielded.close());
    })
    .await
    .expect("in time");
}
