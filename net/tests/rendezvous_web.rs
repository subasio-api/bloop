//! The browser's rendezvous code (`web/src/lib/rendezvous.ts`) against this crate: a record sealed there
//! opens here, in the slot this crate derives for the same pair, day and direction.
//!
//! `tests/fixtures/rendezvous_web.txt` is written by `web/src/lib/rendezvous.test.ts` (delete it and run
//! `npx vitest run rendezvous` for a new one). The Nostr author in it is checked in `src/nostr.rs`.

use std::collections::HashMap;
use std::path::PathBuf;

use bloop_net::{Record, Slot};
use data_encoding::HEXLOWER;
use iroh::{PublicKey, SecretKey};

fn fixture() -> HashMap<String, String> {
    read("rendezvous_web.txt")
}

fn path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn read(name: &str) -> HashMap<String, String> {
    std::fs::read_to_string(path(name))
        .expect("fixture file")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let (key, value) = line.split_once('=').expect("key=value");
            (key.to_owned(), value.to_owned())
        })
        .collect()
}

fn key(hex: &str) -> PublicKey {
    PublicKey::from_bytes(&HEXLOWER.decode(hex.as_bytes()).expect("hex").try_into().expect("32 bytes")).expect("key")
}

#[test]
fn a_record_sealed_in_the_browser_opens_here() {
    let f = fixture();
    let secret: [u8; 32] = HEXLOWER.decode(f["pair_secret"].as_bytes()).expect("hex").try_into().expect("32 bytes");
    let (sender, reader) = (key(&f["sender"]), key(&f["reader"]));
    let day: u32 = f["day"].parse().expect("day");
    let slot = Slot::incoming(&secret, &reader, &sender, day);
    assert_eq!(HEXLOWER.encode(slot.public().as_bytes()), f["slot"], "the same slot key");
    let record = slot.open(&HEXLOWER.decode(f["sealed"].as_bytes()).expect("hex")).expect("opens");
    assert_eq!(record.published, f["published"].parse::<u64>().expect("time"));
    assert_eq!((record.endpoint, record.relays.len(), record.direct.len(), record.onion), (None, 0, 0, None));
    assert_eq!(record.knock, None);
}

fn secret(hex: &str) -> [u8; 32] {
    HEXLOWER.decode(hex.as_bytes()).expect("hex").try_into().expect("32 bytes")
}

/// Item 27: a 1-on-1 knock the browser put in its presence record (`knock_web.txt`, written by
/// `web/src/lib/rendezvous.test.ts`).
#[test]
fn a_knock_sealed_in_the_browser_opens_here() {
    let f = read("knock_web.txt");
    let slot = Slot::incoming(&secret(&f["pair_secret"]), &key(&f["reader"]), &key(&f["sender"]), f["day"].parse().expect("day"));
    let record = slot.open(&HEXLOWER.decode(f["sealed"].as_bytes()).expect("hex")).expect("opens");
    let knock: u64 = f["knock"].parse().expect("time");
    assert_eq!(record, Record::presence(f["published"].parse().expect("time")).knocking(Some(knock)));
}

/// The other way: a full record with a knock, sealed here (`knock_rust.txt`, written by this test
/// when missing), for `web/src/lib/rendezvous.test.ts` to read past the addresses to the knock.
#[test]
fn a_knock_sealed_here_is_kept_for_the_browser() {
    let (pair, sender, reader, day) = ([33u8; 32], SecretKey::from_bytes(&[21; 32]).public(), SecretKey::from_bytes(&[22; 32]).public(), 20_795);
    let record = Record {
        published: 1_796_700_000,
        endpoint: Some(SecretKey::from_bytes(&[23; 32]).public()),
        relays: vec!["https://relay.example/".parse().expect("url")],
        direct: vec!["203.0.113.7:41641".parse().expect("v4"), "[2001:db8::1]:7".parse().expect("v6")],
        onion: Some("duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion".to_owned()),
        knock: Some(1_796_699_940),
    };
    let file = path("knock_rust.txt");
    if !file.exists() {
        let sealed = Slot::outgoing(&pair, &sender, &reader, day).seal(&record).expect("seals");
        let lines = [
            "# Written by net/tests/rendezvous_web.rs; read by web/src/lib/rendezvous.test.ts".to_owned(),
            format!("pair_secret={}", HEXLOWER.encode(&pair)),
            format!("sender={}", HEXLOWER.encode(sender.as_bytes())),
            format!("reader={}", HEXLOWER.encode(reader.as_bytes())),
            format!("day={day}"),
            format!("published={}", record.published),
            format!("knock={}", record.knock.expect("a knock")),
            format!("sealed={}", HEXLOWER.encode(&sealed)),
        ];
        std::fs::write(&file, lines.join("\n") + "\n").expect("written");
    }
    let f = read("knock_rust.txt");
    let slot = Slot::incoming(&secret(&f["pair_secret"]), &reader, &sender, day);
    assert_eq!(slot.open(&HEXLOWER.decode(f["sealed"].as_bytes()).expect("hex")), Ok(record), "the kept file still opens here");
}
