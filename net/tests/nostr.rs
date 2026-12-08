//! Rendezvous over Nostr with UDP blocked: a contact's record is published to a local Nostr relay
//! over TCP and resolved from it, while the DHT (which needs UDP) gets no answer at all.
//!
//! The relay here is a minimal NIP-01 relay on 127.0.0.1 that checks each event's id and
//! signature as public relays do, keeps the newest event per author, and writes down every
//! message it receives, so the test can check that none of it is readable.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{
    Board, CodePairing, IdentityKey, MemoryStore, NOSTR_KIND, NOSTR_LIFETIME,
    NostrRelays, PairCode, Record, RendezvousLookup, Trust, Vault,
};
use data_encoding::{BASE64, HEXLOWER};
use futures_util::{SinkExt, StreamExt};
use iroh::address_lookup::{AddressLookup, EndpointData};
use iroh::{PublicKey, RelayUrl, SecretKey};
use k256::schnorr::{Signature, VerifyingKey};
use mainline::Dht;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::net::{TcpListener, TcpStream};
use tokio_websockets::{Message, ServerBuilder};

const LIMIT: Duration = Duration::from_secs(90);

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

/// What the relay received, and the events it keeps.
#[derive(Default)]
struct RelayState {
    received: Vec<String>,
    events: Vec<Value>,
}

/// A local Nostr relay. Returns its `ws://` address.
async fn start_relay(state: Arc<Mutex<RelayState>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("relay binds");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve(stream, state.clone()));
        }
    });
    format!("ws://{address}")
}

/// Checks an event the way a public relay does (id and BIP-340 signature), written separately
/// from the crate's own check.
fn valid(event: &Value) -> bool {
    let canonical = json!([0, event["pubkey"], event["created_at"], event["kind"], event["tags"], event["content"]]);
    let id: [u8; 32] = Sha256::digest(canonical.to_string().as_bytes()).into();
    let hex = |field: &str| HEXLOWER.decode(event[field].as_str().unwrap_or("").as_bytes()).unwrap_or_default();
    let (Ok(key), Ok(sig)) = (VerifyingKey::from_bytes(&hex("pubkey")), Signature::try_from(hex("sig").as_slice()))
    else {
        return false;
    };
    hex("id") == id && key.verify_raw(&id, &sig).is_ok()
}

async fn serve(stream: TcpStream, state: Arc<Mutex<RelayState>>) {
    let Ok((_, mut socket)) = ServerBuilder::new().accept(stream).await else { return };
    while let Some(Ok(message)) = socket.next().await {
        let Some(text) = message.as_text() else { continue };
        state.lock().unwrap().received.push(text.to_owned());
        let Ok(Value::Array(items)) = serde_json::from_str::<Value>(text) else { continue };
        let replies: Vec<Value> = match items.as_slice() {
            [kind, event] if kind == "EVENT" => {
                let ok = valid(event);
                if ok {
                    // Addressable: only the newest per author (and kind and `d`) is kept.
                    let mut state = state.lock().unwrap();
                    let same = |e: &Value| e["pubkey"] == event["pubkey"] && e["kind"] == event["kind"];
                    let newer = state.events.iter().any(|e| same(e) && e["created_at"].as_u64() >= event["created_at"].as_u64());
                    if !newer {
                        state.events.retain(|e| !same(e));
                        state.events.push(event.clone());
                    }
                }
                vec![json!(["OK", event["id"], ok, if ok { "" } else { "invalid: bad signature" }])]
            }
            [kind, sub, filter] if kind == "REQ" => {
                let state = state.lock().unwrap();
                let wanted = |e: &&Value| {
                    filter["authors"].as_array().is_some_and(|a| a.contains(&e["pubkey"]))
                        && filter["kinds"].as_array().is_some_and(|k| k.contains(&e["kind"]))
                };
                let mut replies: Vec<Value> = state.events.iter().filter(wanted).map(|e| json!(["EVENT", sub, e])).collect();
                replies.push(json!(["EOSE", sub]));
                replies
            }
            _ => Vec::new(),
        };
        for reply in replies {
            if socket.send(Message::text(reply.to_string())).await.is_err() {
                return;
            }
        }
    }
}

/// A DHT client whose only known node is a UDP socket that never answers: what the DHT looks
/// like when the network blocks UDP. The socket is returned to keep it open.
fn blocked_dht() -> (Dht, UdpSocket) {
    let black_hole = UdpSocket::bind("127.0.0.1:0").expect("udp socket");
    let address = black_hole.local_addr().expect("address").to_string();
    let dht = Dht::builder().bootstrap(&[address]).bind_address(Ipv4Addr::LOCALHOST).build().expect("dht client");
    (dht, black_hole)
}

/// A rendezvous lookup on the blocked DHT and the relays at `urls`.
fn lookup(urls: &[&str], me: PublicKey, endpoint: PublicKey) -> (RendezvousLookup, UdpSocket) {
    let (dht, black_hole) = blocked_dht();
    let relays = NostrRelays::new(urls).expect("relay urls");
    (RendezvousLookup::new(vec![Board::dht(dht), Board::nostr(relays)], me, endpoint), black_hole)
}

/// Every readable form of an address: raw IP bytes with the port either way round, and text.
fn address_forms(address: SocketAddr) -> Vec<Vec<u8>> {
    let ip = match address.ip() {
        IpAddr::V4(ip) => ip.octets().to_vec(),
        IpAddr::V6(ip) => ip.octets().to_vec(),
    };
    vec![
        [ip.clone(), address.port().to_be_bytes().to_vec()].concat(),
        [ip, address.port().to_le_bytes().to_vec()].concat(),
        address.ip().to_string().into_bytes(),
    ]
}

fn key_forms(key: &PublicKey) -> Vec<Vec<u8>> {
    vec![key.as_bytes().to_vec(), HEXLOWER.encode(key.as_bytes()).into_bytes(), key.to_string().into_bytes()]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_contact_resolves_over_nostr_with_udp_blocked() {
    tokio::time::timeout(LIMIT, async {
        let state = Arc::new(Mutex::new(RelayState::default()));
        let relay = start_relay(state.clone()).await;
        // A relay that is down comes first in the list: the live one must still be used.
        let down = TcpListener::bind("127.0.0.1:0").await.expect("bind").local_addr().expect("address");
        let urls = [format!("ws://{down}"), relay.clone()];
        let urls: Vec<&str> = urls.iter().map(String::as_str).collect();

        let (alice, bob) = (identity(), identity());
        let secret = pair(&alice, &bob);
        let alice_endpoint = SecretKey::generate().public();
        let (alice_lookup, _a) = lookup(&urls, alice.public(), alice_endpoint);
        let (bob_lookup, _b) = lookup(&urls, bob.public(), SecretKey::generate().public());
        alice_lookup.add_contact(bob.public(), secret, Trust::Trusted);
        bob_lookup.add_contact(alice.public(), secret, Trust::Trusted);

        // iroh would hand Alice's lookup her addresses; no endpoint (no UDP socket) is needed.
        let address: SocketAddr = "203.0.113.7:41641".parse().expect("address");
        let relay_url: RelayUrl = "https://relay.home.example/".parse().expect("relay url");
        let mut data = EndpointData::new(Vec::new());
        data.add_relay_url(relay_url.clone());
        data.add_ip_addrs(vec![address]);
        alice_lookup.publish(&data);

        // Bob finds her record on the relay, and iroh's resolve for her endpoint id answers.
        let record: Record = loop {
            if let Some(record) = bob_lookup.find(&alice.public()).await {
                break record;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };
        assert_eq!(record.endpoint, Some(alice_endpoint));
        assert_eq!((record.direct.as_slice(), record.relays.as_slice()), (&[address][..], &[relay_url][..]));
        let mut answers = bob_lookup.resolve(alice_endpoint).expect("Bob's lookup knows her endpoint");
        let item = answers.next().await.expect("an answer").expect("resolved");
        assert_eq!(item.endpoint_info().endpoint_id, alice_endpoint);
        assert!(item.endpoint_info().data.ip_addrs().any(|a| *a == address), "{item:?}");
        assert!(bob_lookup.resolve(SecretKey::generate().public()).is_none(), "strangers are never looked up");

        // What reached the relay: short-lived events of the expected kind, by authors that are
        // nobody's key, holding nothing readable, not even inside the base64 content.
        let state = state.lock().unwrap();
        assert_eq!(state.events.len(), 1, "one event per direction published, the newest kept");
        let event = &state.events[0];
        assert_eq!(event["kind"], NOSTR_KIND);
        let created = event["created_at"].as_u64().expect("time");
        assert_eq!(event["tags"], json!([["d", ""], ["expiration", (created + NOSTR_LIFETIME).to_string()]]));
        let mut readable = address_forms(address);
        for key in [alice.public(), bob.public(), alice_endpoint] {
            readable.extend(key_forms(&key));
        }
        readable.extend([b"relay.home".to_vec(), secret.to_vec(), HEXLOWER.encode(&secret).into_bytes()]);
        let content = BASE64.decode(event["content"].as_str().expect("content").as_bytes()).expect("base64");
        assert_eq!(content.len(), bloop_net::SEALED_LEN);
        for text in &state.received {
            for bytes in &readable {
                let found = |hay: &[u8]| hay.windows(bytes.len()).any(|w| w == bytes.as_slice());
                assert!(!found(text.as_bytes()) && !found(&content), "{bytes:?} reached the relay");
            }
        }
    })
    .await
    .expect("finishes in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_outsider_finds_nothing_on_the_relay() {
    tokio::time::timeout(LIMIT, async {
        let state = Arc::new(Mutex::new(RelayState::default()));
        let relay = start_relay(state.clone()).await;
        let (alice, bob, eve) = (identity(), identity(), identity());
        let secret = pair(&alice, &bob);
        let (alice_lookup, _a) = lookup(&[&relay], alice.public(), SecretKey::generate().public());
        alice_lookup.add_contact(bob.public(), secret, Trust::Trusted);
        let mut data = EndpointData::new(Vec::new());
        data.add_ip_addrs(vec!["203.0.113.7:41641".parse().expect("address")]);
        assert_eq!(alice_lookup.publish_now(&data).await.expect("stored on the relay"), 1);
        assert_eq!(state.lock().unwrap().events.len(), 1);

        // Eve knows both identity keys but not the pair secret: she looks in the wrong place.
        let (eve_as_bob, _e) = lookup(&[&relay], bob.public(), SecretKey::generate().public());
        eve_as_bob.add_contact(alice.public(), [7u8; 32], Trust::Trusted);
        assert!(eve_as_bob.find(&alice.public()).await.is_none());
        let (eve_lookup, _e2) = lookup(&[&relay], eve.public(), SecretKey::generate().public());
        eve_lookup.add_contact(alice.public(), secret, Trust::Trusted);
        assert!(eve_lookup.find(&alice.public()).await.is_none(), "the secret alone is not enough either");
        // Bob, with both, finds it.
        let (bob_lookup, _b) = lookup(&[&relay], bob.public(), SecretKey::generate().public());
        bob_lookup.add_contact(alice.public(), secret, Trust::Trusted);
        assert!(bob_lookup.find(&alice.public()).await.is_some());
    })
    .await
    .expect("finishes in time");
}
