//! Two devices in one process pair through a mock relay, by short code and by QR code.
//! The relay keeps everything it carried, to show it never sees a secret in readable form.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{
    CodePairing, IdentityKey, MemoryStore, PairCode, PairError, Paired, ScannedQr, ShowQr, Vault,
};
use data_encoding::BASE32_NOPAD;
use tokio::sync::Notify;

const LIMIT: Duration = Duration::from_secs(10);

/// A relay that keeps every message per topic and hands each device the others' messages.
#[derive(Clone, Default)]
struct MockRelay {
    topics: Arc<Mutex<HashMap<[u8; 32], Vec<(u8, Vec<u8>)>>>>,
    posted: Arc<Notify>,
}

impl MockRelay {
    fn post(&self, topic: [u8; 32], from: u8, message: &[u8]) {
        self.topics.lock().expect("lock").entry(topic).or_default().push((from, message.to_vec()));
        self.posted.notify_waiters();
    }

    fn inbox(&self, topic: [u8; 32], me: u8) -> Inbox {
        Inbox { relay: self.clone(), topic, me, read: 0 }
    }

    /// Everything the relay carried, in one buffer.
    fn carried(&self) -> Vec<u8> {
        let topics = self.topics.lock().expect("lock");
        topics.iter().flat_map(|(topic, messages)| {
            topic.iter().copied().chain(messages.iter().flat_map(|(_, m)| m.iter().copied()))
        }).collect()
    }
}

struct Inbox {
    relay: MockRelay,
    topic: [u8; 32],
    me: u8,
    read: usize,
}

impl Inbox {
    /// The next message on this topic from someone else.
    async fn next(&mut self) -> Vec<u8> {
        loop {
            let posted = self.relay.posted.notified();
            {
                let topics = self.relay.topics.lock().expect("lock");
                let messages = topics.get(&self.topic).map(Vec::as_slice).unwrap_or_default();
                while let Some((from, message)) = messages.get(self.read) {
                    self.read += 1;
                    if *from != self.me {
                        return message.clone();
                    }
                }
            }
            posted.await;
        }
    }
}

fn identity() -> IdentityKey {
    IdentityKey::load_or_create(&Vault::new(MemoryStore::default(), MemoryStore::default()))
        .expect("identity")
}

type Outcome = Result<Paired, PairError>;

/// One device's side of short-code pairing, as the app will run it over a real relay.
async fn pair_by_code(relay: &MockRelay, me: u8, code: &PairCode, id: &IdentityKey) -> Outcome {
    let mut inbox = relay.inbox(code.topic(), me);
    let pairing = CodePairing::start(code);
    relay.post(code.topic(), me, pairing.message());
    let exchange = pairing.receive(&inbox.next().await, id)?;
    relay.post(code.topic(), me, exchange.message());
    exchange.finish(&inbox.next().await)
}

/// Alice (with `a`) and Bob (with `b`) pair at the same time through `relay`.
async fn both(
    relay: &MockRelay,
    (a, alice): (&PairCode, &IdentityKey),
    (b, bob): (&PairCode, &IdentityKey),
) -> (Outcome, Outcome) {
    let work = async { tokio::join!(pair_by_code(relay, 1, a, alice), pair_by_code(relay, 2, b, bob)) };
    tokio::time::timeout(LIMIT, work).await.expect("finishes in time")
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

#[tokio::test]
async fn two_devices_pair_with_a_short_code() {
    let relay = MockRelay::default();
    let (alice, bob) = (identity(), identity());
    let code = PairCode::generate().expect("code");
    let typed = PairCode::parse(&code.to_string().to_uppercase()).expect("typed back");

    let (a, b) = both(&relay, (&code, &alice), (&typed, &bob)).await;
    let (a, b) = (a.expect("alice paired"), b.expect("bob paired"));
    assert_eq!(*a.pair_secret, *b.pair_secret);
    assert_eq!((a.peer, b.peer), (bob.public(), alice.public()));

    let carried = relay.carried();
    let written = code.to_string();
    let words = written.split('-').skip(1).map(str::as_bytes);
    // Both identity keys are the peers just checked.
    let keys = [a.pair_secret.as_slice(), a.peer.as_bytes(), b.peer.as_bytes()];
    for secret in words.chain(keys) {
        assert!(!contains(&carried, secret), "the relay saw {secret:?}");
    }
}

#[tokio::test]
async fn a_wrong_code_fails_on_both_sides() {
    let relay = MockRelay::default();
    let (alice, bob) = (identity(), identity());
    let right = PairCode::parse("7-acorn-amber").expect("code");
    let wrong = PairCode::parse("7-acorn-anchor").expect("same number, one word off");
    assert_eq!(right.topic(), wrong.topic());

    let (a, b) = both(&relay, (&right, &alice), (&wrong, &bob)).await;
    assert_eq!(a.err(), Some(PairError::WrongCode));
    assert_eq!(b.err(), Some(PairError::WrongCode));
}

#[tokio::test]
async fn a_new_pairing_gives_a_new_secret() {
    let (alice, bob) = (identity(), identity());
    let mut secrets = Vec::new();
    for _ in 0..2 {
        let code = PairCode::generate().expect("code");
        let (a, _) = both(&MockRelay::default(), (&code, &alice), (&code, &bob)).await;
        secrets.push(*a.expect("paired").pair_secret);
    }
    assert_ne!(secrets[0], secrets[1]);
}

#[test]
fn a_reflected_or_tampered_message_is_refused() {
    let alice = identity();
    let code = PairCode::parse("7-acorn-amber").expect("code");
    let pairing = CodePairing::start(&code);
    let own = pairing.message().to_vec();
    assert_eq!(pairing.receive(&own, &alice).err(), Some(PairError::Reflected));

    // Two halves of one exchange, with Bob's sealed identity changed by one bit.
    let bob = identity();
    let (a, b) = (CodePairing::start(&code), CodePairing::start(&code));
    let (a_message, b_message) = (a.message().to_vec(), b.message().to_vec());
    let a = a.receive(&b_message, &alice).expect("a");
    let b = b.receive(&a_message, &bob).expect("b");
    let mut sealed = b.message().to_vec();
    *sealed.last_mut().expect("bytes") ^= 1;
    assert_eq!(a.finish(&sealed).err(), Some(PairError::WrongCode));
    assert_eq!(b.finish(&[0; 20]).err(), Some(PairError::WrongCode));
}

#[tokio::test]
async fn two_devices_pair_with_a_qr_code() {
    let relay = MockRelay::default();
    let (shower, scanner) = (identity(), identity());
    let show = ShowQr::new(&shower).expect("qr");
    let scan = ScannedQr::parse(show.payload()).expect("scanned");
    assert_eq!(scan.topic(), show.topic());

    let shower_side = async {
        let mut inbox = relay.inbox(show.topic(), 1);
        let exchange = show.exchange(&shower)?;
        relay.post(show.topic(), 1, exchange.message());
        exchange.finish(&inbox.next().await)
    };
    let scanner_side = async {
        let mut inbox = relay.inbox(scan.topic(), 2);
        let exchange = scan.exchange(&scanner)?;
        relay.post(scan.topic(), 2, exchange.message());
        exchange.finish(&inbox.next().await)
    };
    let work = async { tokio::join!(shower_side, scanner_side) };
    let (a, b) = tokio::time::timeout(LIMIT, work).await.expect("finishes in time");
    let (a, b) = (a.expect("shower paired"), b.expect("scanner paired"));
    assert_eq!(*a.pair_secret, *b.pair_secret);
    assert_eq!((a.peer, b.peer), (scanner.public(), shower.public()));

    let carried = relay.carried();
    let keys = [a.pair_secret.as_slice(), a.peer.as_bytes(), b.peer.as_bytes()];
    for secret in keys {
        assert!(!contains(&carried, secret), "the relay saw {secret:?}");
    }
    assert!(!contains(&carried, show.payload().as_bytes()));
}

#[test]
fn a_qr_code_only_pairs_with_the_device_that_showed_it() {
    let (shower, scanner, stranger) = (identity(), identity(), identity());
    let show = ShowQr::new(&shower).expect("qr");

    // A forged code: the real secret, but someone else's identity key.
    let forged_show = ShowQr::new(&stranger).expect("qr");
    let bytes = |payload: &str| BASE32_NOPAD.decode(&payload.as_bytes()[6..]).expect("base32");
    let forged = [&bytes(forged_show.payload())[..32], &bytes(show.payload())[32..]].concat();
    let forged = format!("BLOOP1{}", BASE32_NOPAD.encode(&forged));
    let scan = ScannedQr::parse(&forged).expect("parses");
    let answer = show.exchange(&shower).expect("shower");
    let scanner_exchange = scan.exchange(&scanner).expect("scanner");
    assert_eq!(scanner_exchange.finish(answer.message()).err(), Some(PairError::WrongDevice));

    // Someone who never saw the code cannot answer it.
    let guess = ScannedQr::parse(forged_show.payload()).expect("other code");
    let outsider = guess.exchange(&stranger).expect("outsider");
    assert_eq!(answer.finish(outsider.message()).err(), Some(PairError::WrongCode));
}

#[test]
fn qr_payloads_are_compact_and_checked() {
    let show = ShowQr::new(&identity()).expect("qr");
    let payload = show.payload();
    assert_eq!(payload.len(), "BLOOP1".len() + 103);
    let alphanumeric = payload.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    assert!(alphanumeric, "fits the QR alphanumeric mode: {payload}");
    for bad in ["", "BLOOP1", "BLOOP2AAAA", "BLOOP1!!!!", &payload[..payload.len() - 8]] {
        assert_eq!(ScannedQr::parse(bad).err(), Some(PairError::BadMessage), "{bad:?}");
    }
}
