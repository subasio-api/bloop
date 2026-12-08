//! Finding Trusted contacts on the local network over mDNS, with no internet, no DHT and no
//! Nostr: two endpoints on this machine find each other only once one trusts the other, and an
//! outside listener hears nothing from a device whose contacts are all Untrusted.
//!
//! mDNS is real multicast here (224.0.0.251 / ff02::fb, port 5353), heard on this machine.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{
    ALPN, CodePairing, IdentityKey, LocalNetwork, MemoryStore, PairCode, RendezvousLookup, Trust,
    Vault, builder,
};
use data_encoding::{BASE32_NOPAD, HEXLOWER};
use iroh::address_lookup::EndpointInfo;
use iroh::endpoint::PortmapperConfig;
use iroh::{Endpoint, EndpointAddr, EndpointId, PublicKey, RelayMode, SecretKey};
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
use n0_future::StreamExt;

const LIMIT: Duration = Duration::from_secs(90);
/// Many mDNS rounds (one every 0.7 s): long enough to have heard anything that was announced.
const QUIET: Duration = Duration::from_secs(6);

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

/// An endpoint on loopback with no relay, whose lookup has no boards: only the local network.
async fn device(me: &IdentityKey) -> (Endpoint, RendezvousLookup, LocalNetwork) {
    let key = SecretKey::generate();
    let local = LocalNetwork::start(key.public()).expect("mdns starts");
    let lookup = RendezvousLookup::with_local_network(vec![], local.clone(), me.public(), key.public());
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
    (endpoint, lookup, local)
}

/// Everything an outside device on the network hears, by endpoint id.
async fn listen() -> (MdnsAddressLookup, Arc<Mutex<HashMap<EndpointId, EndpointInfo>>>) {
    let mdns = MdnsAddressLookup::builder().advertise(false).build(SecretKey::generate().public()).expect("listener");
    let heard = Arc::new(Mutex::new(HashMap::new()));
    let mut events = mdns.subscribe().await;
    let log = heard.clone();
    tokio::spawn(async move {
        while let Some(event) = events.next().await {
            if let DiscoveryEvent::Discovered { endpoint_info, .. } = event {
                log.lock().unwrap().insert(endpoint_info.endpoint_id, endpoint_info);
            }
        }
    });
    (mdns, heard)
}

fn key_forms(key: &PublicKey) -> Vec<String> {
    vec![HEXLOWER.encode(key.as_bytes()), BASE32_NOPAD.encode(key.as_bytes()).to_ascii_lowercase(), key.to_string()]
}

#[tokio::test(flavor = "multi_thread")]
async fn trusted_contacts_find_each_other_on_the_local_network() {
    tokio::time::timeout(LIMIT, async {
        let (_listener, heard) = listen().await;
        let (alice, bob) = (identity(), identity());
        let secret = pair(&alice, &bob);
        let (alice_ep, alice_lookup, alice_local) = device(&alice).await;
        let (bob_ep, bob_lookup, bob_local) = device(&bob).await;
        // Every contact starts Untrusted, both ways.
        alice_lookup.add_contact(bob.public(), secret, Trust::default());
        bob_lookup.add_contact(alice.public(), secret, Trust::default());

        // Nothing is announced: the outside listener hears neither device, and Bob can't find Alice.
        tokio::time::sleep(QUIET).await;
        assert!(!alice_local.is_announcing() && !bob_local.is_announcing());
        assert!(bob_lookup.find(&alice.public()).await.is_none());
        {
            let heard = heard.lock().unwrap();
            assert!(!heard.contains_key(&alice_ep.id()) && !heard.contains_key(&bob_ep.id()), "{heard:?}");
        }

        // Alice trusts Bob: she announces herself, Bob finds her and connects with no address
        // given (iroh asks his lookup, which answers from what it heard).
        assert!(alice_lookup.set_trust(&bob.public(), Trust::Trusted));
        assert!(alice_local.is_announcing());
        let server = alice_ep.clone();
        let echo = tokio::spawn(async move {
            let conn = server.accept().await.expect("incoming").await.expect("accepted");
            let (mut send, mut recv) = conn.accept_bi().await.expect("stream");
            let message = recv.read_to_end(64).await.expect("read");
            send.write_all(&message).await.expect("write");
            send.finish().expect("finish");
            conn.closed().await;
        });
        let record = loop {
            if let Some(record) = bob_lookup.find(&alice.public()).await {
                break record;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };
        assert_eq!(record.endpoint, Some(alice_ep.id()));
        assert!(record.direct.iter().all(|a| a.ip().is_loopback()), "{record:?}");
        let conn = bob_ep.connect(EndpointAddr::new(alice_ep.id()), ALPN).await.expect("connects");
        let (mut send, mut recv) = conn.open_bi().await.expect("stream");
        send.write_all(b"bloop").await.expect("write");
        send.finish().expect("finish");
        assert_eq!(recv.read_to_end(64).await.expect("echo"), b"bloop");
        conn.close(0u32.into(), b"done");
        echo.await.expect("echo task");

        // What the outside listener heard from Alice: her addresses on this network, no relay,
        // and one tag that names nobody. Bob, who trusts nobody, is still silent.
        {
            let heard = heard.lock().unwrap();
            let info = heard.get(&alice_ep.id()).expect("the listener hears Alice once she announces");
            assert!(info.data.ip_addrs().all(|a| a.ip().is_loopback()), "{info:?}");
            assert_eq!(info.data.relay_urls().count(), 0);
            let tags: &str = info.data.user_data().expect("tags").as_ref();
            assert_eq!(tags.split_whitespace().count(), 1, "one Trusted contact, one tag: {tags}");
            for key in [alice.public(), bob.public()] {
                for form in key_forms(&key) {
                    assert!(!tags.contains(&form[..13]), "{tags} names a device");
                }
            }
            assert!(!heard.contains_key(&bob_ep.id()), "Bob trusts nobody and announces nothing");
        }

        // Bob trusts Alice back: now she finds him too.
        assert!(bob_lookup.set_trust(&alice.public(), Trust::Trusted));
        let record = loop {
            if let Some(record) = alice_lookup.find(&bob.public()).await {
                break record;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };
        assert_eq!(record.endpoint, Some(bob_ep.id()));

        // Alice takes the trust back: she stops announcing at once.
        assert!(alice_lookup.set_trust(&bob.public(), Trust::Untrusted));
        assert!(!alice_local.is_announcing());
        tokio::join!(alice_ep.close(), bob_ep.close());
    })
    .await
    .expect("finishes in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_announcement_for_someone_else_is_not_taken_for_a_contact() {
    tokio::time::timeout(LIMIT, async {
        let (alice, bob, carol) = (identity(), identity(), identity());
        let (ab, ac) = (pair(&alice, &bob), pair(&alice, &carol));
        // Alice trusts Carol only. Bob is her contact too, but Untrusted.
        let (alice_ep, alice_lookup, _alice_local) = device(&alice).await;
        alice_lookup.add_contact(bob.public(), ab, Trust::Untrusted);
        alice_lookup.add_contact(carol.public(), ac, Trust::Trusted);
        let (carol_ep, carol_lookup, _c) = device(&carol).await;
        carol_lookup.add_contact(alice.public(), ac, Trust::Untrusted);
        let (bob_ep, bob_lookup, _b) = device(&bob).await;
        bob_lookup.add_contact(alice.public(), ab, Trust::Trusted);

        // Carol finds Alice (Carol needn't trust Alice to read Alice's announcement for her).
        let found = loop {
            if let Some(record) = carol_lookup.find(&alice.public()).await {
                break record;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };
        assert_eq!(found.endpoint, Some(alice_ep.id()));
        // Bob hears the same announcement, but it carries no tag for him.
        tokio::time::sleep(QUIET).await;
        assert!(bob_lookup.find(&alice.public()).await.is_none(), "Alice doesn't trust Bob");
        tokio::join!(alice_ep.close(), bob_ep.close(), carol_ep.close());
    })
    .await
    .expect("finishes in time");
}
