//! Trust decides the face, and the home relay serves only the owner and Trusted contacts.

use bloop_net::{Admitted, Face};
use iroh::SecretKey;

use super::{ContactEntry, Contacts};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn person(seed: u8) -> String {
    hex(SecretKey::from_bytes(&[seed; 32]).public().as_bytes())
}

fn entry(seed: u8, trusted: bool) -> ContactEntry {
    ContactEntry { key: person(seed), trusted, pair_secret: hex(&[seed; 32]) }
}

fn endpoint(seed: u8) -> iroh::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn only_trusted_contacts_get_the_open_face() {
    let contacts = Contacts::new(Admitted::default());
    contacts.sync(&person(1), vec![entry(2, true), entry(3, false)]).unwrap();
    assert_eq!(contacts.face(Some(&person(2))).unwrap(), Face::Open);
    assert_eq!(contacts.face(Some(&person(3))).unwrap(), Face::Shielded);
    assert_eq!(contacts.face(Some(&person(4))).unwrap(), Face::Shielded, "a key not on the list is shielded");
    assert_eq!(contacts.face(None).unwrap(), Face::Open, "someone in a room who is not a contact");
    assert!(contacts.face(Some("not hex")).is_err(), "a key that doesn't read is refused, not opened");

    contacts.sync(&person(1), vec![entry(2, false), entry(3, false)]).unwrap();
    assert_eq!(contacts.face(Some(&person(2))).unwrap(), Face::Shielded, "trust removed: shielded at once");
}

#[test]
fn the_home_relay_admits_the_owner_and_trusted_contacts_only() {
    let admitted = Admitted::default();
    let contacts = Contacts::new(admitted.clone());
    contacts.sync(&person(1), vec![entry(2, true), entry(3, false)]).unwrap();
    contacts.own(endpoint(10));
    contacts.learn(&person(2), endpoint(20));
    contacts.learn(&person(3), endpoint(30));
    contacts.learn(&person(4), endpoint(40));
    assert!(admitted.contains(&endpoint(10)), "the owner's own endpoint");
    assert!(admitted.contains(&endpoint(20)), "a Trusted contact's endpoint");
    assert!(!admitted.contains(&endpoint(30)), "never an Untrusted contact's");
    assert!(!admitted.contains(&endpoint(40)), "nor a stranger's");

    // Trust removed: out at once, and not back when trusted again until seen again.
    contacts.sync(&person(1), vec![entry(2, false), entry(3, false)]).unwrap();
    assert!(!admitted.contains(&endpoint(20)));
    assert!(admitted.contains(&endpoint(10)));
    contacts.sync(&person(1), vec![entry(2, true)]).unwrap();
    assert!(admitted.contains(&endpoint(20)), "what was learned stays with the contact");

    // Removed from the list: gone.
    contacts.sync(&person(1), Vec::new()).unwrap();
    assert!(!admitted.contains(&endpoint(20)));
    assert!(admitted.contains(&endpoint(10)));
}

#[test]
fn a_list_that_does_not_read_changes_nothing() {
    let contacts = Contacts::new(Admitted::default());
    contacts.sync(&person(1), vec![entry(2, true)]).unwrap();
    let bad = ContactEntry { pair_secret: "zz".into(), ..entry(3, true) };
    assert!(contacts.sync(&person(1), vec![entry(2, false), bad]).is_err());
    assert_eq!(contacts.face(Some(&person(2))).unwrap(), Face::Open, "the old list stands");
}

#[test]
fn capsule_and_discovery_keys_come_from_the_pair_secret() {
    let (alice, bob) = (Contacts::new(Admitted::default()), Contacts::new(Admitted::default()));
    let secret = hex(&[7; 32]);
    alice.sync(&person(1), vec![ContactEntry { key: person(2), trusted: false, pair_secret: secret.clone() }]).unwrap();
    bob.sync(&person(2), vec![ContactEntry { key: person(1), trusted: false, pair_secret: secret }]).unwrap();
    // Bob finds Alice's shielded service with the key Alice's service lists.
    assert_eq!(alice.shield_listing(), [bob.finding(&person(1)).unwrap().public()]);
    assert!(alice.capsule_to(&person(3)).is_err(), "only to one of your people");
    assert_eq!(bob.capsules_from_anyone().len(), 1);
    assert_eq!(alice.capsule_to(&person(2)).unwrap().from(), SecretKey::from_bytes(&[1; 32]).public(), "made by Alice");
}
