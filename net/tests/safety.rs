//! The safety number: the same on both screens after pairing, different with anyone in between.

use bloop_net::{CodePairing, IdentityKey, MemoryStore, PairCode, SafetyNumber, Vault};
use iroh::{PublicKey, SecretKey};

fn identity() -> IdentityKey {
    IdentityKey::load_or_create(&Vault::new(MemoryStore::default(), MemoryStore::default()))
        .expect("identity")
}

fn fixed(byte: u8) -> PublicKey {
    SecretKey::from_bytes(&[byte; 32]).public()
}

/// Alice and Bob pair by code, each computes the number from what pairing gave it.
fn pair(alice: &IdentityKey, bob: &IdentityKey) -> (SafetyNumber, SafetyNumber) {
    let code = PairCode::generate().expect("code");
    let (a, b) = (CodePairing::start(&code), CodePairing::start(&code));
    let (a_message, b_message) = (a.message().to_vec(), b.message().to_vec());
    let a = a.receive(&b_message, alice).expect("alice");
    let b = b.receive(&a_message, bob).expect("bob");
    let (a_sealed, b_sealed) = (a.message().to_vec(), b.message().to_vec());
    let a = a.finish(&b_sealed).expect("alice paired");
    let b = b.finish(&a_sealed).expect("bob paired");
    (SafetyNumber::new(&alice.public(), &a.peer), SafetyNumber::new(&bob.public(), &b.peer))
}

#[test]
fn both_screens_show_the_same_number() {
    let (alice, bob) = (identity(), identity());
    let (a, b) = pair(&alice, &bob);
    assert_eq!(a, b);
    assert_eq!(a.digits().len(), 6);
    assert!(a.digits().bytes().all(|d| d.is_ascii_digit()));
    // A later pairing of the same two devices shows the same number again.
    assert_eq!(pair(&bob, &alice), (a, a));
}

#[test]
fn a_man_in_the_middle_shows_different_numbers() {
    // Mallory paired with each of them under a key of her own (as if she had guessed the code).
    let (alice, bob, mallory_to_alice, mallory_to_bob) = (fixed(1), fixed(2), fixed(3), fixed(4));
    let alice_sees = SafetyNumber::new(&alice, &mallory_to_alice);
    let bob_sees = SafetyNumber::new(&bob, &mallory_to_bob);
    assert_ne!(alice_sees, bob_sees);
    assert_ne!(alice_sees, SafetyNumber::new(&alice, &bob));
    // Even one shared key is not enough: a different partner gives a different number.
    assert_ne!(SafetyNumber::new(&alice, &bob), SafetyNumber::new(&alice, &mallory_to_bob));
}

/// Pins the algorithm, so the app's screens (and any later port) show the same digits.
#[test]
fn known_answer() {
    let number = SafetyNumber::new(&fixed(1), &fixed(2));
    assert_eq!(number, SafetyNumber::new(&fixed(2), &fixed(1)));
    assert_eq!(number.digits(), KNOWN_DIGITS);
    assert_eq!(number.to_string(), format!("{} {}", &KNOWN_DIGITS[..3], &KNOWN_DIGITS[3..]));
}

/// Checked against a separate implementation with Node's `crypto` (SHA-512, Ed25519 keys from
/// seeds of all 1s and all 2s).
const KNOWN_DIGITS: &str = "298517";
