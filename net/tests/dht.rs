//! Rendezvous on a local Mainline DHT: a contact is found and reached by identity alone, and an
//! outsider can neither find nor read the record.
//!
//! The DHT is a [`Testnet`] of nodes on 127.0.0.1, so nothing leaves this machine.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use bloop_net::{
    ALPN, Board, CodePairing, IdentityKey, MemoryStore, PairCode, Record, RecordError,
    RendezvousLookup, Slot, Trust, Vault, builder, day_of,
};
use iroh::endpoint::PortmapperConfig;
use iroh::{Endpoint, EndpointAddr, PublicKey, RelayMode, SecretKey};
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
/// A rendezvous lookup on the test DHT only.
fn on_dht(testnet: &Testnet, me: PublicKey, endpoint: PublicKey) -> RendezvousLookup {
    RendezvousLookup::new(vec![Board::dht(dht(testnet))], me, endpoint)
}

async fn device(testnet: &Testnet, me: &IdentityKey) -> (Endpoint, RendezvousLookup) {
    let key = SecretKey::generate();
    let lookup = on_dht(testnet, me.public(), key.public());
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

/// Every way an address could show up readable: raw IP bytes with and without the port (both
/// byte orders of the port), and its text forms.
fn address_forms(addresses: &[SocketAddr]) -> Vec<Vec<u8>> {
    let mut forms = Vec::new();
    for address in addresses {
        let ip = match address.ip() {
            IpAddr::V4(ip) => ip.octets().to_vec(),
            IpAddr::V6(ip) => ip.octets().to_vec(),
        };
        let port = address.port();
        forms.push([ip.clone(), port.to_be_bytes().to_vec()].concat());
        forms.push([ip, port.to_le_bytes().to_vec()].concat());
        forms.push(address.ip().to_string().into_bytes());
        forms.push(address.to_string().into_bytes());
    }
    forms
}

fn assert_none_in(value: &[u8], readable: &[Vec<u8>]) {
    for bytes in readable {
        assert!(!value.windows(bytes.len()).any(|w| w == bytes.as_slice()), "{bytes:?} is readable");
    }
}

/// Reads a contact's record until one passes `ready` (publishing runs in the background).
async fn find_until(lookup: &RendezvousLookup, contact: &IdentityKey, ready: impl Fn(&Record) -> bool) -> Record {
    loop {
        if let Some(record) = lookup.find(&contact.public()).await.filter(&ready) {
            return record;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_contact_is_found_and_reached_by_identity_alone() {
    tokio::time::timeout(LIMIT, async {
        let testnet = Testnet::builder(10).bind_address(Ipv4Addr::LOCALHOST).build().expect("testnet");
        let (alice, bob) = (identity(), identity());
        let secret = pair(&alice, &bob);
        let (alice_ep, alice_lookup) = device(&testnet, &alice).await;
        let (bob_ep, bob_lookup) = device(&testnet, &bob).await;
        alice_lookup.add_contact(bob.public(), secret, Trust::Trusted);
        bob_lookup.add_contact(alice.public(), secret, Trust::Trusted);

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
        assert_eq!(record.endpoint, Some(alice_ep.id()));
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
        // Trusted, so the record holds her address: still none of it may be readable.
        alice_lookup.add_contact(bob.public(), secret, Trust::Trusted);

        // Bob finds Alice once her record is up (this also proves it is there to be found).
        let bob_lookup = on_dht(&testnet, bob.public(), SecretKey::generate().public());
        bob_lookup.add_contact(alice.public(), secret, Trust::Trusted);
        let record = loop {
            if let Some(record) = bob_lookup.find(&alice.public()).await {
                break record;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };

        // Eve knows Alice's identity key, even both, but not the pair secret: her guess finds nothing.
        let eve_lookup = on_dht(&testnet, eve.public(), SecretKey::generate().public());
        eve_lookup.add_contact(alice.public(), [7u8; 32], Trust::Trusted);
        assert!(eve_lookup.find(&alice.public()).await.is_none());
        let eve_as_bob = on_dht(&testnet, bob.public(), SecretKey::generate().public());
        eve_as_bob.add_contact(alice.public(), [7u8; 32], Trust::Trusted);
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
        let mut readable = address_forms(&record.direct);
        readable.extend([
            alice.public().as_bytes().to_vec(),
            bob.public().as_bytes().to_vec(),
            alice_ep.id().as_bytes().to_vec(),
        ]);
        readable.push(secret.to_vec());
        assert_none_in(value, &readable);
        // The DHT key is the slot's, unrelated to either device's keys.
        for key in [alice.public(), bob.public(), alice_ep.id()] {
            assert_ne!(item.key(), key.as_bytes());
        }
        alice_ep.close().await;
    })
    .await
    .expect("finishes in time");
}

const ONION: &str = "vww6ybal4bd7szmgncyruucpgfkqahzddi37ktceo3ah7ngmcopnpyyd.onion";

/// Alice publishes for Bob (Untrusted, as every new contact) and Carol (Trusted). Bob gets only
/// her onion address and cannot dial her; Carol gets everything. Trusting Bob gives him her
/// addresses, and taking it back removes them from the DHT at once.
#[tokio::test(flavor = "multi_thread")]
async fn records_follow_trust() {
    tokio::time::timeout(LIMIT, async {
        let testnet = Testnet::builder(10).bind_address(Ipv4Addr::LOCALHOST).build().expect("testnet");
        let (alice, bob, carol) = (identity(), identity(), identity());
        let (ab, ac) = (pair(&alice, &bob), pair(&alice, &carol));
        let (alice_ep, alice_lookup) = device(&testnet, &alice).await;
        alice_lookup.set_onion(Some(ONION.to_owned()));
        alice_lookup.add_contact(bob.public(), ab, Trust::default());
        alice_lookup.add_contact(carol.public(), ac, Trust::Trusted);
        assert_eq!(alice_lookup.trust(&bob.public()), Some(Trust::Untrusted));
        assert!(!alice_lookup.set_trust(&SecretKey::generate().public(), Trust::Trusted), "not a contact");

        let (bob_ep, bob_lookup) = device(&testnet, &bob).await;
        bob_lookup.add_contact(alice.public(), ab, Trust::Trusted);
        let carol_lookup = on_dht(&testnet, carol.public(), SecretKey::generate().public());
        carol_lookup.add_contact(alice.public(), ac, Trust::Trusted);

        // Carol, Trusted: endpoint id, addresses and the onion address.
        let full = find_until(&carol_lookup, &alice, |r| r.onion.is_some() && !r.direct.is_empty()).await;
        assert_eq!(full.endpoint, Some(alice_ep.id()));
        // Bob, Untrusted: the onion address and nothing that leads to an IP address.
        let onion_only = find_until(&bob_lookup, &alice, |r| r.onion.is_some()).await;
        assert_eq!(onion_only.onion.as_deref(), Some(ONION));
        assert_eq!((onion_only.endpoint, onion_only.relays.len(), onion_only.direct.len()), (None, 0, 0));
        // Even knowing her endpoint id from elsewhere, Bob's lookup has no address for it.
        let dial = bob_ep.connect(EndpointAddr::new(alice_ep.id()), ALPN);
        let dial = tokio::time::timeout(Duration::from_secs(10), dial).await;
        assert!(matches!(dial, Ok(Err(_))), "Bob must not reach Alice: {dial:?}");

        // On the DHT, neither record shows an address, the onion name or her endpoint id.
        let mut readable = address_forms(&full.direct);
        readable.extend([ONION.as_bytes()[..16].to_vec(), alice_ep.id().as_bytes().to_vec()]);
        let day = day_of(std::time::SystemTime::now());
        let reader = dht(&testnet).as_async();
        for (secret, them) in [(&ab, &bob), (&ac, &carol)] {
            let slot = Slot::outgoing(secret, &alice.public(), &them.public(), day);
            let item = reader.get_mutable_most_recent(slot.public().as_bytes(), None).await.expect("on the DHT");
            assert_none_in(item.value(), &readable);
        }

        // Alice trusts Bob: his record now holds her addresses.
        assert!(alice_lookup.set_trust(&bob.public(), Trust::Trusted));
        let trusted = find_until(&bob_lookup, &alice, |r| !r.direct.is_empty()).await;
        assert_eq!(trusted.endpoint, Some(alice_ep.id()));
        // She takes it back: the next record (published later, so it wins) is onion-only again.
        assert!(alice_lookup.set_trust(&bob.public(), Trust::Untrusted));
        let back = find_until(&bob_lookup, &alice, |r| r.published > trusted.published).await;
        assert_eq!((back.endpoint, back.relays.len(), back.direct.len()), (None, 0, 0));
        assert_eq!(back.onion.as_deref(), Some(ONION));
        tokio::join!(alice_ep.close(), bob_ep.close());
    })
    .await
    .expect("finishes in time");
}
