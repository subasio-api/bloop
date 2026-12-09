use super::*;
use crate::identity::IdentityKey;
use crate::keystore::MemoryStore;
use crate::vault::Vault;
use iroh::SecretKey;

fn identity() -> IdentityKey {
    IdentityKey::load_or_create(&Vault::new(MemoryStore::default(), MemoryStore::default())).expect("identity")
}

fn host_addr(addrs: &[&str]) -> EndpointAddr {
    let addrs = addrs.iter().map(|a| TransportAddr::Ip(a.parse().expect("address")));
    EndpointAddr::from_parts(SecretKey::from_bytes(&[7; 32]).public(), addrs)
}

#[test]
fn a_code_round_trips_with_only_this_networks_ipv4_addresses() {
    let me = identity();
    let qr = ShowQr::new(&me).expect("qr");
    let mut addr = host_addr(&["192.168.137.1:51000", "203.0.113.9:51000", "[fe80::1]:51000", "10.0.0.4:51001"]);
    addr.addrs.insert(TransportAddr::Relay("https://relay.example/".parse().expect("url")));
    let code = encode("Bloop-AB3D", "PQRS2345KLMN6789", &addr, &qr).expect("code");
    assert!(code.starts_with("BLOOPN1"));
    // QR alphanumeric mode: upper-case letters and digits only.
    assert!(code.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()), "{code}");
    assert!(code.len() < 300, "small enough for a QR code read off a screen: {}", code.len());

    let read = decode(&code).expect("reads");
    assert_eq!((read.ssid.as_str(), read.password.as_str()), ("Bloop-AB3D", "PQRS2345KLMN6789"));
    assert_eq!(read.addr.id, addr.id);
    let mut got: Vec<String> = read.addr.addrs.iter().map(|a| format!("{a:?}")).collect();
    got.sort();
    let want = ["192.168.137.1:51000", "10.0.0.4:51001"];
    assert_eq!(got.len(), 2, "no public, IPv6 or relay address: {got:?}");
    assert!(want.iter().all(|w| got.iter().any(|g| g.contains(w))), "{got:?}");
    // The pairing half is the shower's: the scanner expects that identity.
    assert_eq!(read.qr.topic(), qr.topic());
}

#[test]
fn each_code_has_a_new_secret() {
    let me = identity();
    let addr = host_addr(&["192.168.137.1:51000"]);
    let one = encode("Bloop-AB3D", "PQRS2345KLMN6789", &addr, &ShowQr::new(&me).unwrap()).unwrap();
    let two = encode("Bloop-AB3D", "PQRS2345KLMN6789", &addr, &ShowQr::new(&me).unwrap()).unwrap();
    assert_ne!(one, two);
}

#[test]
fn no_code_without_an_address_on_this_network_or_with_a_bad_network() {
    let qr = ShowQr::new(&identity()).unwrap();
    let public_only = host_addr(&["203.0.113.9:51000", "[2001:db8::1]:51000"]);
    assert_eq!(encode("Bloop-AB3D", "PQRS2345KLMN6789", &public_only, &qr), Err(BadNearbyCode::NoAddress));
    let addr = host_addr(&["192.168.137.1:51000"]);
    for (ssid, password) in [("", "PQRS2345KLMN6789"), ("Bloop-AB3D", "short"), (&"x".repeat(33)[..], "PQRS2345KLMN6789"), ("Bloop-AB3D", "tab\there!")] {
        assert_eq!(encode(ssid, password, &addr, &qr), Err(BadNearbyCode::Network), "{ssid:?} {password:?}");
    }
}

#[test]
fn damaged_or_foreign_codes_are_refused() {
    let qr = ShowQr::new(&identity()).unwrap();
    let code = encode("Bloop-AB3D", "PQRS2345KLMN6789", &host_addr(&["192.168.137.1:51000"]), &qr).unwrap();
    assert!(decode(&format!("  {code}\n")).is_ok(), "spaces around it are fine");
    for bad in [
        String::new(),
        qr.payload().to_owned(), // a pairing code is not a Nearby code
        code.replace("BLOOPN1", "BLOOPN2"),
        code[..code.len() - 4].to_owned(),
        format!("{code}AAAA"),
        format!("{code}!"),
    ] {
        assert!(decode(&bad).is_err(), "{bad}");
    }
    // A code naming a public address is not ours, even if well formed.
    let mut bytes = BASE32_NOPAD.decode(code.strip_prefix(PREFIX).unwrap().as_bytes()).unwrap();
    let at = 1 + 10 + 1 + 16 + 32 + 1;
    bytes[at..at + 4].copy_from_slice(&[203, 0, 113, 9]);
    assert_eq!(decode(&format!("{PREFIX}{}", BASE32_NOPAD.encode(&bytes))).err(), Some(BadNearbyCode::Unreadable));
}
