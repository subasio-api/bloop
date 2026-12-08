//! Pairing between this crate and the app's TypeScript port (`web/src/lib/pairing/`).
//!
//! Each side writes a fixture of a finished QR pairing between the identities with seeds of all
//! 1s (shows the code) and all 2s (scans it), and checks the other side's file:
//! - `pair_rust.txt` is written here and read by `web/src/lib/pairing/interop.test.ts`;
//! - `pair_web.txt` is written by that test and read here.
//!
//! To write a fresh one, delete the file and run the test that writes it (here: `cargo test --test
//! interop`; there: `npx vitest run interop`). SPAKE2 is the same `spake2` crate on both sides (the app runs `pake/`
//! as WebAssembly), so for short codes the fixtures pin the topic, password and context instead.

use std::collections::HashMap;
use std::path::PathBuf;

use bloop_net::{IdentityKey, MemoryStore, PairCode, SafetyNumber, ScannedQr, SecretStore, ShowQr, Vault};
use data_encoding::HEXLOWER;
use iroh::{PublicKey, SecretKey};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

/// The identity a device with this seed has, loaded the way the app stores it.
fn identity(seed: u8) -> IdentityKey {
    let store = MemoryStore::default();
    let mut record = vec![1u8];
    record.extend_from_slice(&[seed; 32]);
    store.set("identity", &record).expect("set");
    IdentityKey::load_or_create(&Vault::new(store, MemoryStore::default())).expect("identity")
}

fn read(name: &str) -> HashMap<String, String> {
    let text = std::fs::read_to_string(fixture(name)).expect("fixture file");
    text.lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let (key, value) = line.split_once('=').expect("key=value");
            (key.to_owned(), value.to_owned())
        })
        .collect()
}

fn hex(map: &HashMap<String, String>, key: &str) -> Vec<u8> {
    HEXLOWER.decode(map[key].as_bytes()).expect("hex")
}

const CODES: [&str; 3] = ["1-acorn-amber", "7-lantern-violet", "999-zebra-yeti"];

#[test]
fn writes_or_checks_its_own_fixture() {
    let (shower, scanner) = (identity(1), identity(2));
    assert_eq!(shower.public(), SecretKey::from_bytes(&[1; 32]).public());
    if !fixture("pair_rust.txt").exists() {
        let shown = ShowQr::new(&shower).expect("show");
        let scanned = ScannedQr::parse(shown.payload()).expect("parse");
        let (show, scan) = (shown.exchange(&shower).expect("a"), scanned.exchange(&scanner).expect("b"));
        let (show_msg, scan_msg) = (show.message().to_vec(), scan.message().to_vec());
        let secret = show.finish(&scan_msg).expect("shower").pair_secret;
        assert_eq!(scan.finish(&show_msg).expect("scanner").pair_secret, secret);
        let mut out = String::from("# Written by net/tests/interop.rs; read by web/src/lib/pairing/interop.test.ts\n");
        out += &format!("payload={}\ntopic={}\n", shown.payload(), HEXLOWER.encode(&shown.topic()));
        out += &format!("show={}\nscan={}\n", HEXLOWER.encode(&show_msg), HEXLOWER.encode(&scan_msg));
        out += &format!("secret={}\n", HEXLOWER.encode(secret.as_slice()));
        out += &format!("safety={}\n", SafetyNumber::new(&shower.public(), &scanner.public()).digits());
        for code in CODES {
            let topic = PairCode::parse(code).expect("code").topic();
            out += &format!("code.{code}={}\n", HEXLOWER.encode(&topic));
        }
        std::fs::write(fixture("pair_rust.txt"), out).expect("write fixture");
    }
    // The file (fresh or committed) still pairs here, as the scanner.
    let ours = read("pair_rust.txt");
    let scanned = ScannedQr::parse(&ours["payload"]).expect("parse");
    assert_eq!(scanned.topic().to_vec(), hex(&ours, "topic"));
    let paired = scanned.exchange(&scanner).expect("scan").finish(&hex(&ours, "show")).expect("paired");
    assert_eq!(paired.peer, shower.public());
    assert_eq!(paired.pair_secret.to_vec(), hex(&ours, "secret"));
}

/// The app showed the QR code and sealed its identity; this crate scans it and pairs.
#[test]
fn pairs_with_what_the_app_wrote() {
    let web = read("pair_web.txt");
    let (shower, scanner) = (identity(1), identity(2));
    let scanned = ScannedQr::parse(&web["payload"]).expect("the app's QR code parses");
    assert_eq!(scanned.topic().to_vec(), hex(&web, "topic"));
    let exchange = scanned.exchange(&scanner).expect("scan");
    let paired = exchange.finish(&hex(&web, "show")).expect("the app's sealed identity opens");
    assert_eq!(paired.peer, shower.public());
    assert_eq!(paired.pair_secret.to_vec(), hex(&web, "secret"));
    assert_eq!(SafetyNumber::new(&shower.public(), &scanner.public()).digits(), web["safety"]);
    for code in CODES {
        let topic = PairCode::parse(code).expect("code").topic();
        assert_eq!(topic.to_vec(), hex(&web, &format!("code.{code}")), "{code}");
    }
}

/// The port orders keys by their bytes, for the pair secret and the safety number.
#[test]
fn public_keys_sort_by_their_bytes() {
    let keys: Vec<PublicKey> = (0..64).map(|_| SecretKey::generate().public()).collect();
    for a in &keys {
        for b in &keys {
            assert_eq!(a.cmp(b), a.as_bytes().cmp(b.as_bytes()));
        }
    }
}
