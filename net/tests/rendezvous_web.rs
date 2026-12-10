//! The browser's rendezvous code (`web/src/lib/rendezvous.ts`) against this crate: a record sealed there
//! opens here, in the slot this crate derives for the same pair, day and direction.
//!
//! `tests/fixtures/rendezvous_web.txt` is written by `web/src/lib/rendezvous.test.ts` (delete it and run
//! `npx vitest run rendezvous` for a new one). The Nostr author in it is checked in `src/nostr.rs`.

use std::collections::HashMap;
use std::path::PathBuf;

use bloop_net::Slot;
use data_encoding::HEXLOWER;
use iroh::PublicKey;

fn fixture() -> HashMap<String, String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rendezvous_web.txt");
    std::fs::read_to_string(path)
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
}
