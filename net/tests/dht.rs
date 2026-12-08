//! Rendezvous on a local Mainline DHT: a contact is found and reached by identity alone, and an
//! outsider can neither find nor read the record.
//!
//! The DHT is a [`Testnet`] of nodes on 127.0.0.1, so nothing leaves this machine.

use std::net::Ipv4Addr;
use std::time::Duration;

use bloop_net::{
    ALPN, CodePairing, DhtLookup, IdentityKey, MemoryStore, PairCode, RecordError, Slot, Vault,
    builder, day_of,
};
use iroh::endpoint::PortmapperConfig;
use iroh::{Endpoint, EndpointAddr, RelayMode, SecretKey};
use mainline::{Dht, Testnet};

const LIMIT: Duration = Duration::from_secs(60);

fn identity() -> IdentityKey {
    IdentityKey::load_or_create(&Vault::new(MemoryStore::default(), MemoryStore::default()))
        .expect("identity")
}

fn pair(alice: &IdentityKey, bob: &IdentityKey) -> [u8; 32] {
    let code = PairCode::generate().expect("code");
    let (a, b) = (CodePairing::start(&code), CodePairing::start(&code));
    let (a_message, b_message) = (a.message().to_vec(), b.message().to_vec());
    let a = a.receive(&b_message, alice).expect("alice");
    let b = b.receive(&a_message, bob).expect("bob");
    let (a_sealed, b_sealed) = (a.message().to_vec(), b.message().to_vec());
    let a = a.finish(&b_sealed).expect("alice paired");
    let b = b.finish(&a_sealed).expect("bob paired");
    assert_eq!(*a.pair_secret, *b.pair_secret);
    *a.pair_secret
}

/// A DHT client on loopback that knows only the test network.
fn dht(testnet: &Testnet) -> Dht {
    Dht::builder()
        .bootstrap(&testnet.bootstrap)
        .bind_address(Ipv4Addr::LOCALHOST)
        .build()
        .expect("dht client")
}

/// An endpoint on loopback, no relay, with its rendezvous lookup.
async fn device(testnet: &Testnet, me: &IdentityKey) -> (Endpoint, DhtLookup) {
    let key = SecretKey::generate();
    let lookup = DhtLookup::new(dht(testnet), me.public(), key.public());
    let endpoint = builder(RelayMode::Disabled)
        .secret_key(key)
        .address_lookup(lookup.clone())
        .portmapper_config(PortmapperConfig::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .expect("loopback address")
        .bind()
        .await
        .expect("endpoint binds");
    (endpoint, lookup)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_contact_is_found_and_reached_by_identity_alone() {
    tokio::time::timeout(LIMIT, async {
        let testnet = Testnet::builder(10).bind_address(Ipv4Addr::LOCALHOST).build().expect("testnet");
        let (alice, bob) = (identity(), identity());
        let secret = pair(&alice, &bob);
        let (alice_ep, alice_lookup) = device(&testnet, &alice).await;
        let (bob_ep, bob_lookup) = device(&testnet, &bob).await;
        alice_lookup.add_contact(bob.public(), secret);
        bob_lookup.add_contact(alice.public(), secret);

        // Alice answers one echo.
        let server = alice_ep.clone();
        let echo = tokio::spawn(async move {
            let conn = server.accept().await.expect("incoming").await.expect("accepted");
            let (mut send, mut recv) = conn.accept_bi().await.expect("stream");
            let message = recv.read_to_end(64).await.expect("read");
            send.write_all(&message).await.expect("write");
            send.finish().expect("finish");
            conn.closed().await;
        });

        // iroh hands Alice's addresses to her lookup, which publishes them. Bob looks her up.
        let record = loop {
            if let Some(record) = bob_lookup.find(&alice.public()).await {
                break record;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };
        assert_eq!(record.endpoint, alice_ep.id());
        assert!(!record.direct.is_empty(), "the record holds Alice's loopback address");
        // Bob dials Alice's endpoint id with no address: iroh asks Bob's lookup, which answers
        // from her record.
        let conn = bob_ep.connect(EndpointAddr::new(alice_ep.id()), ALPN).await.expect("connects");        let (mut send, mut recv) = conn.open_bi().await.expect("stream");
        send.write_all(b"bloop").await.expect("write");
        send.finish().expect("finish");
        assert_eq!(recv.read_to_end(64).await.expect("echo"), b"bloop");
        conn.close(0u32.into(), b"done");
        echo.await.expect("echo task");
        tokio::join!(alice_ep.close(), bob_ep.close());
    })
    .await
    .expect("finishes in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_outsider_can_neither_find_nor_read_the_record() {
    tokio::time::timeout(LIMIT, async {
        let testnet = Testnet::builder(10).bind_address(Ipv4Addr::LOCALHOST).build().expect("testnet");
        let (alice, bob, eve) = (identity(), identity(), identity());
        let secret = pair(&alice, &bob);
        let (alice_ep, alice_lookup) = device(&testnet, &alice).await;
        alice_lookup.add_contact(bob.public(), secret);

        // Bob finds Alice once her record is up (this also proves it is there to be found).
        let bob_lookup = DhtLookup::new(dht(&testnet), bob.public(), SecretKey::generate().public());
        bob_lookup.add_contact(alice.public(), secret);
        let record = loop {
            if let Some(record) = bob_lookup.find(&alice.public()).await {
                break record;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };

        // Eve knows Alice's identity key, even both, but not the pair secret: her guess finds nothing.
        let eve_lookup = DhtLookup::new(dht(&testnet), eve.public(), SecretKey::generate().public());
        eve_lookup.add_contact(alice.public(), [7u8; 32]);
        assert!(eve_lookup.find(&alice.public()).await.is_none());
        let eve_as_bob = DhtLookup::new(dht(&testnet), bob.public(), SecretKey::generate().public());
        eve_as_bob.add_contact(alice.public(), [7u8; 32]);
        assert!(eve_as_bob.find(&alice.public()).await.is_none());

        // Even reading the item in the right slot (say she watched DHT traffic), she cannot open it,
        // and the bytes hold neither identity, nor Alice's endpoint id, nor her address.
        let day = day_of(std::time::SystemTime::now());
        let slot = Slot::outgoing(&secret, &alice.public(), &bob.public(), day);
        let item = dht(&testnet)
            .as_async()
            .get_mutable_most_recent(slot.public().as_bytes(), None)
            .await
            .expect("the item is on the DHT");
        let value = item.value();
        for guess in [[7u8; 32], [0u8; 32]] {
            let wrong = Slot::incoming(&guess, &bob.public(), &alice.public(), day);
            assert_eq!(wrong.open(value).map(|_| ()), Err(RecordError::BadRecord));
        }
        let address = record.direct[0];
        let ip = match address.ip() {
            std::net::IpAddr::V4(ip) => ip.octets().to_vec(),
            std::net::IpAddr::V6(ip) => ip.octets().to_vec(),
        };
        let mut readable = vec![
            alice.public().as_bytes().to_vec(),
            bob.public().as_bytes().to_vec(),
            alice_ep.id().as_bytes().to_vec(),
            [ip, address.port().to_be_bytes().to_vec()].concat(),
        ];
        readable.push(secret.to_vec());
        for bytes in readable {
            assert!(!value.windows(bytes.len()).any(|w| w == bytes.as_slice()));
        }
        // The DHT key is the slot's, unrelated to either device's keys.
        for key in [alice.public(), bob.public(), alice_ep.id()] {
            assert_ne!(item.key(), key.as_bytes());
        }
        alice_ep.close().await;
    })
    .await
    .expect("finishes in time");
}
