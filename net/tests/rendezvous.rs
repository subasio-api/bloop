//! Rendezvous records: the same slot on both sides, unlinkable slots, sealed for the contact only,
//! and always the same size, under the Mainline DHT's 1,000 bytes.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::time::{Duration, UNIX_EPOCH};

use bloop_net::{
    CodePairing, IdentityKey, MemoryStore, PairCode, Record, RecordError, SEALED_LEN, Slot, Vault,
    day_of,
};
use iroh::SecretKey;

fn identity() -> IdentityKey {
    IdentityKey::load_or_create(&Vault::new(MemoryStore::default(), MemoryStore::default()))
        .expect("identity")
}

/// Pairs two devices by short code and returns the secret each one got.
fn pair(alice: &IdentityKey, bob: &IdentityKey) -> ([u8; 32], [u8; 32]) {
    let code = PairCode::generate().expect("code");
    let (a, b) = (CodePairing::start(&code), CodePairing::start(&code));
    let (a_message, b_message) = (a.message().to_vec(), b.message().to_vec());
    let a = a.receive(&b_message, alice).expect("alice");
    let b = b.receive(&a_message, bob).expect("bob");
    let (a_sealed, b_sealed) = (a.message().to_vec(), b.message().to_vec());
    let a = a.finish(&b_sealed).expect("alice paired");
    let b = b.finish(&a_sealed).expect("bob paired");
    (*a.pair_secret, *b.pair_secret)
}

const ONION: &str = "vww6ybal4bd7szmgncyruucpgfkqahzddi37ktceo3ah7ngmcopnpyyd.onion";

fn record(direct: usize) -> Record {
    let v4: SocketAddr = "203.0.113.7:41641".parse().expect("v4");
    let v6: SocketAddr = "[2001:db8:85a3::8a2e:370:7334]:41641".parse().expect("v6");
    Record {
        published: 1_765_000_000,
        endpoint: Some(SecretKey::generate().public()),
        relays: ["https://relay.home.example/", "https://use1-1.relay.n0.iroh-canary.iroh.link./"]
            .iter()
            .map(|r| r.parse().expect("relay url"))
            .collect(),
        direct: (0..direct).map(|i| if i % 2 == 0 { v6 } else { v4 }).collect(),
        onion: Some(ONION.to_owned()),
        knock: None,
    }
}

#[test]
fn both_sides_derive_the_same_slots() {
    let (alice, bob) = (identity(), identity());
    let (a_secret, b_secret) = pair(&alice, &bob);
    let (a, b) = (alice.public(), bob.public());
    let day = day_of(std::time::SystemTime::now());
    let alice_out = Slot::outgoing(&a_secret, &a, &b, day);
    let bob_in = Slot::incoming(&b_secret, &b, &a, day);
    assert_eq!(alice_out.public(), bob_in.public());
    let sent = record(4);
    assert_eq!(bob_in.open(&alice_out.seal(&sent).expect("seal")).expect("open"), sent);
    // And the other way round, in a slot of its own.
    let bob_out = Slot::outgoing(&b_secret, &b, &a, day);
    let alice_in = Slot::incoming(&a_secret, &a, &b, day);
    assert_eq!(bob_out.public(), alice_in.public());
    assert_ne!(alice_out.public(), bob_out.public());
    assert_eq!(alice_in.open(&bob_out.seal(&sent).expect("seal")).expect("open"), sent);
}

#[test]
fn slots_change_daily_and_cannot_be_linked() {
    let (alice, bob, carol) = (identity(), identity(), identity());
    let (ab, _) = pair(&alice, &bob);
    let (ab_again, _) = pair(&alice, &bob);
    let (ac, _) = pair(&alice, &carol);
    let (a, b, c) = (alice.public(), bob.public(), carol.public());
    let mut seen = HashSet::new();
    for day in 20_000..20_030 {
        for (secret, them) in [(&ab, &b), (&ab_again, &b), (&ac, &c)] {
            assert!(seen.insert(Slot::outgoing(secret, &a, them, day).public()));
            assert!(seen.insert(Slot::incoming(secret, &a, them, day).public()));
        }
    }
    assert_eq!(seen.len(), 30 * 3 * 2, "every day, pair and direction has its own slot");
    // No slot key is either device's identity key.
    assert!(!seen.contains(&a) && !seen.contains(&b) && !seen.contains(&c));

    // A sealed record shows nothing of who or where: no keys, addresses, relays or onion name.
    let slot = Slot::outgoing(&ab, &a, &b, 20_000);
    let sent = record(6);
    let sealed = slot.seal(&sent).expect("seal");
    let mut secrets: Vec<Vec<u8>> = vec![
        a.as_bytes().to_vec(),
        b.as_bytes().to_vec(),
        sent.endpoint.expect("a trusted record").as_bytes().to_vec(),
        ONION.as_bytes()[..16].to_vec(),
        b"relay".to_vec(),
        [203, 0, 113, 7].to_vec(),
    ];
    secrets.push(ab.to_vec());
    for secret in secrets {
        assert!(!sealed.windows(secret.len()).any(|w| w == secret.as_slice()));
    }
    // Two seals of the same record differ (random nonce), so republishing links nothing either.
    assert_ne!(slot.seal(&sent).expect("seal"), sealed);
}

#[test]
fn only_the_contact_can_read_it() {
    let (alice, bob, eve) = (identity(), identity(), identity());
    let (ab, _) = pair(&alice, &bob);
    let (ae, _) = pair(&alice, &eve);
    let (a, b) = (alice.public(), bob.public());
    let day = 20_400;
    let sealed = Slot::outgoing(&ab, &a, &b, day).seal(&record(2)).expect("seal");
    let refused = |slot: Slot| assert_eq!(slot.open(&sealed), Err(RecordError::BadRecord));
    // Eve, paired with Alice too, has a different secret.
    refused(Slot::incoming(&ae, &b, &a, day));
    // A guessed or all-zero secret.
    refused(Slot::incoming(&[0u8; 32], &b, &a, day));
    // The right secret, but another day or the other direction.
    refused(Slot::incoming(&ab, &b, &a, day + 1));
    refused(Slot::outgoing(&ab, &b, &a, day));
    // Any flipped bit, or a cut-short record.
    let reader = Slot::incoming(&ab, &b, &a, day);
    for at in [0, 11, 12, 500, SEALED_LEN - 1] {
        let mut bad = sealed.clone();
        bad[at] ^= 1;
        assert_eq!(reader.open(&bad), Err(RecordError::BadRecord), "byte {at}");
    }
    assert_eq!(reader.open(&sealed[..SEALED_LEN - 1]), Err(RecordError::BadRecord));
    assert!(reader.open(&sealed).is_ok());
}

#[test]
fn every_record_has_the_same_size_under_the_dht_limit() {
    let (alice, bob) = (identity(), identity());
    let (ab, _) = pair(&alice, &bob);
    let slot = Slot::outgoing(&ab, &alice.public(), &bob.public(), 20_000);
    // Room for the DNS packet or Nostr event around it within the DHT's 1,000-byte values.
    assert!(SEALED_LEN <= 900, "{SEALED_LEN}");
    let onion_only = Record { endpoint: None, relays: vec![], direct: vec![], ..record(0) };
    let full = record(16);
    for r in [&onion_only, &record(2), &full] {
        let sealed = slot.seal(r).expect("seal");
        assert_eq!(sealed.len(), SEALED_LEN);
        assert_eq!(&slot.open(&sealed).expect("open"), r);
    }
    let no_onion = Record { onion: None, ..record(1) };
    assert_eq!(slot.open(&slot.seal(&no_onion).expect("seal")).expect("open"), no_onion);
    // Too much to fit is refused, never cut short.
    assert_eq!(slot.seal(&record(60)), Err(RecordError::TooLarge));
    let many_relays = Record { relays: vec!["https://r.example/".parse().expect("url"); 256], ..record(0) };
    assert_eq!(slot.seal(&many_relays), Err(RecordError::TooLarge));
}

#[test]
fn days_are_utc_days_since_1970() {
    assert_eq!(day_of(UNIX_EPOCH), 0);
    assert_eq!(day_of(UNIX_EPOCH + Duration::from_secs(86_399)), 0);
    assert_eq!(day_of(UNIX_EPOCH + Duration::from_secs(86_400)), 1);
    // 2026-12-08 is day 20,795.
    assert_eq!(day_of(UNIX_EPOCH + Duration::from_secs(1_796_688_000)), 20_795);
}

/// H2: a knock leaks nothing. Every sealed record is exactly 888 bytes whether it knocks or not, for
/// a browser's presence record and for a full record with addresses alike, and it still opens.
#[test]
fn a_knock_never_changes_the_sealed_length() {
    assert_eq!(SEALED_LEN, 888);
    let (alice, bob) = (identity(), identity());
    let (a_secret, b_secret) = pair(&alice, &bob);
    let (a, b) = (alice.public(), bob.public());
    let day = day_of(std::time::SystemTime::now());
    let (out, inn) = (Slot::outgoing(&a_secret, &a, &b, day), Slot::incoming(&b_secret, &b, &a, day));
    for base in [Record::presence(1_765_000_000), record(0), record(4)] {
        for knock in [None, Some(0), Some(1_765_000_123), Some(u64::MAX)] {
            let sent = base.clone().knocking(knock);
            let sealed = out.seal(&sent).expect("seal");
            assert_eq!(sealed.len(), 888, "knock {knock:?}");
            assert_eq!(inn.open(&sealed).expect("open"), sent);
        }
    }
}
