//! A minimal NIP-01 relay on 127.0.0.1 for the rendezvous tests: it checks each event's id and
//! signature as public relays do, keeps the newest event per author, and writes down every
//! message it receives, so a test can check that none of it is readable. Also two paired
//! identities to publish with.

use std::sync::{Arc, Mutex};

use bloop_net::{CodePairing, IdentityKey, MemoryStore, PairCode, Vault};
use data_encoding::HEXLOWER;
use futures_util::{SinkExt, StreamExt};
use k256::FieldBytes;
use k256::schnorr::{Signature, VerifyingKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::net::{TcpListener, TcpStream};
use tokio_websockets::{Message, ServerBuilder};

pub fn identity() -> IdentityKey {
    IdentityKey::load_or_create(&Vault::new(MemoryStore::default(), MemoryStore::default())).expect("identity")
}

/// Pairs two identities by code; returns their shared pair secret.
pub fn pair(alice: &IdentityKey, bob: &IdentityKey) -> [u8; 32] {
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
pub struct RelayState {
    pub received: Vec<String>,
    pub events: Vec<Value>,
}

/// A local Nostr relay. Returns its `ws://` address.
pub async fn start_relay(state: Arc<Mutex<RelayState>>) -> String {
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
    let pubkey = hex("pubkey");
    let Ok(pubkey) = <&FieldBytes>::try_from(pubkey.as_slice()) else {
        return false;
    };
    let (Ok(key), Ok(sig)) = (VerifyingKey::from_bytes(pubkey), Signature::try_from(hex("sig").as_slice())) else {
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
