//! Rendezvous records as Nostr events (C5): the fallback for networks that block UDP, and with
//! it the Mainline DHT. Nostr relays are reached over WebSockets on TCP (`nostr_relays.rs`).
//!
//! Each slot's sealed record goes out as one event (NIP-01):
//! - kind [`KIND`] (Bloop's own addressable kind, unassigned in the NIP registry: a relay keeps
//!   only the newest event per author and `d` tag, so republishing replaces the old record);
//! - a `d` tag made from the author with BLAKE3 under its own context ([`d_tag`]);
//! - author: the slot's own secp256k1 key, derived from the pair secret like the slot key, so it
//!   is new every day and direction and links to nobody;
//! - content: the fixed-size sealed record in base64;
//! - an `expiration` tag (NIP-40) [`LIFETIME`] after publishing, so it is short-lived: relays
//!   drop it on their own, and readers ignore it after that.
//!
//! Nothing in an event names Bloop, a person, a device or an address.

use data_encoding::{BASE64, HEXLOWER};
use k256::FieldBytes;
use k256::schnorr::{Signature, SigningKey, VerifyingKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::record::RecordError;
use crate::rendezvous::Slot;

/// Bloop's addressable kind, shared with the browser's room signaling (`web/src/transport/nostr/event.ts`).
/// Not NIP-78's application-data kind: relays following its September 2026 AUTH rule let only the author read those.
pub const KIND: u64 = 37571;
/// The BLAKE3 context of a presence event's `d` tag (the browser uses the same).
const D_CONTEXT: &str = "bloop 2026-12 nostr presence d v1";

/// The `d` tag of the events by `author` (its x-only key): 16 bytes made from the key, in hex.
fn d_tag(author: &[u8]) -> String {
    HEXLOWER.encode(&blake3::derive_key(D_CONTEXT, author)[..16])
}
/// How long an event lives: records are republished every 30 minutes.
pub const LIFETIME: u64 = 2 * 60 * 60;

/// The secp256k1 key that signs this slot's events.
fn signing_key(slot: &Slot) -> SigningKey {
    let mut seed = Zeroizing::new(*slot.nostr_seed());
    loop {
        // Borrowed in place, so no copy of the seed outlives the zeroizing buffer.
        let bytes = <&FieldBytes>::try_from(seed.as_slice()).expect("the seed is 32 bytes");
        if let Ok(key) = SigningKey::from_bytes(bytes) {
            return key;
        }
        // Not a valid secp256k1 secret (about 1 in 2^128): hash and try again, the same on
        // both sides.
        let next = Sha256::digest(seed.as_slice());
        seed.copy_from_slice(&next);
    }
}

/// The slot's Nostr public key (x-only, hex), the author its events are published and fetched
/// under.
pub(crate) fn author(slot: &Slot) -> String {
    HEXLOWER.encode(&signing_key(slot).verifying_key().to_bytes())
}

/// NIP-01: the id is SHA-256 of `[0, pubkey, created_at, kind, tags, content]` as compact JSON.
fn event_id(pubkey: &str, created_at: u64, kind: u64, tags: &Value, content: &str) -> [u8; 32] {
    let canonical = json!([0, pubkey, created_at, kind, tags, content]).to_string();
    Sha256::digest(canonical.as_bytes()).into()
}

/// The signed event carrying one sealed record, published at `created_at` (the record's own
/// publish time, which only goes up, so a newer record always replaces an older one).
pub(crate) fn event(slot: &Slot, sealed: &[u8], created_at: u64) -> Result<Value, RecordError> {
    let key = signing_key(slot);
    let author = key.verifying_key().to_bytes();
    let pubkey = HEXLOWER.encode(&author);
    let tags = json!([["d", d_tag(&author)], ["expiration", created_at.saturating_add(LIFETIME).to_string()]]);
    let content = BASE64.encode(sealed);
    let id = event_id(&pubkey, created_at, KIND, &tags, &content);
    let mut aux = [0u8; 32];
    getrandom::fill(&mut aux).map_err(|_| RecordError::Random)?;
    let sig = key.sign_raw(&id, &aux).map_err(|_| RecordError::Random)?;
    Ok(json!({
        "id": HEXLOWER.encode(&id),
        "pubkey": pubkey,
        "created_at": created_at,
        "kind": KIND,
        "tags": tags,
        "content": content,
        "sig": HEXLOWER.encode(&sig.to_bytes()),
    }))
}

/// The id of an event made by [`event`].
pub(crate) fn id_of(event: &Value) -> Option<&str> {
    event["id"].as_str()
}

/// Checks an event a relay sent: the id matches its contents, its author signed it, it is of
/// [`KIND`] and has not expired at `now`. Returns the author and the sealed record; anything
/// else (forged, altered, expired, malformed) is `None`. Opening the record is the caller's job.
pub(crate) fn read_event(event: &Value, now: u64) -> Option<(String, Vec<u8>)> {
    let pubkey = event["pubkey"].as_str()?;
    let created_at = event["created_at"].as_u64()?;
    let kind = event["kind"].as_u64()?;
    let tags = &event["tags"];
    let content = event["content"].as_str()?;
    if kind != KIND || !tags.is_array() {
        return None;
    }
    let id = event_id(pubkey, created_at, kind, tags, content);
    if event["id"].as_str()? != HEXLOWER.encode(&id) {
        return None;
    }
    let author_key = HEXLOWER.decode(pubkey.as_bytes()).ok()?;
    let author = VerifyingKey::from_bytes(<&FieldBytes>::try_from(author_key.as_slice()).ok()?).ok()?;
    let sig = Signature::try_from(HEXLOWER.decode(event["sig"].as_str()?.as_bytes()).ok()?.as_slice()).ok()?;
    author.verify_raw(&id, &sig).ok()?;
    let tag = |want: &str| {
        tags.as_array()?.iter().find_map(|tag| match tag.as_array()?.as_slice() {
            [name, value, ..] if name == want => value.as_str(),
            _ => None,
        })
    };
    let expires = tag("expiration")?.parse::<u64>().ok()?;
    if expires <= now || tag("d")? != d_tag(&author_key) {
        return None;
    }
    Some((pubkey.to_owned(), BASE64.decode(content.as_bytes()).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot() -> Slot {
        let (me, them) = (iroh::SecretKey::from_bytes(&[1; 32]).public(), iroh::SecretKey::from_bytes(&[2; 32]).public());
        Slot::outgoing(&[9; 32], &me, &them, 20_795)
    }

    const NOW: u64 = 1_796_700_000;

    #[test]
    fn an_event_reads_back_as_its_author_and_record() {
        let slot = slot();
        let event = event(&slot, b"sealed record", NOW).expect("event");
        assert_eq!(read_event(&event, NOW + 1), Some((author(&slot), b"sealed record".to_vec())));
        assert_eq!(event["kind"], 37571);
        let d = d_tag(&HEXLOWER.decode(author(&slot).as_bytes()).expect("hex"));
        assert_eq!(event["tags"], json!([["d", d], ["expiration", (NOW + LIFETIME).to_string()]]));
        // The id is the NIP-01 hash, written out by hand here.
        let canonical = format!(
            r#"[0,"{}",{NOW},37571,[["d","{d}"],["expiration","{}"]],"{}"]"#,
            author(&slot),
            NOW + LIFETIME,
            BASE64.encode(b"sealed record")
        );
        assert_eq!(id_of(&event), Some(HEXLOWER.encode(&Sha256::digest(canonical.as_bytes())).as_str()));
    }

    #[test]
    fn the_author_belongs_to_the_slot() {
        let (me, them) = (iroh::SecretKey::from_bytes(&[1; 32]).public(), iroh::SecretKey::from_bytes(&[2; 32]).public());
        let reader = Slot::incoming(&[9; 32], &them, &me, 20_795);
        assert_eq!(author(&slot()), author(&reader), "both sides know where to look");
        assert_ne!(author(&slot()), author(&Slot::outgoing(&[9; 32], &me, &them, 20_796)), "new every day");
        assert_ne!(author(&slot()), author(&Slot::incoming(&[9; 32], &me, &them, 20_795)), "per direction");
        assert_ne!(author(&slot()), HEXLOWER.encode(slot().public().as_bytes()), "not the DHT key");
    }

    #[test]
    fn the_browser_derives_the_same_author() {
        // `tests/fixtures/rendezvous_web.txt` is written by `web/src/lib/rendezvous.test.ts`.
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/rendezvous_web.txt"))
            .expect("fixture file");
        let get = |name: &str| {
            text.lines().find_map(|l| l.strip_prefix(&format!("{name}="))).expect("field").to_owned()
        };
        let key = |hex: String| {
            iroh::PublicKey::from_bytes(&HEXLOWER.decode(hex.as_bytes()).expect("hex").try_into().expect("32")).expect("key")
        };
        let secret: [u8; 32] = HEXLOWER.decode(get("pair_secret").as_bytes()).expect("hex").try_into().expect("32");
        let slot = Slot::outgoing(&secret, &key(get("sender")), &key(get("reader")), get("day").parse().expect("day"));
        assert_eq!(author(&slot), get("author"));
    }

    #[test]
    fn the_d_tag_matches_the_browser() {
        // The same vector is in `web/src/transport/nostr/rendezvousEvent.test.ts`.
        assert_eq!(d_tag(&[0x11; 32]), "b7dd99c15f29681c8537f1a445e738c4");
    }

    /// `event` with its tags replaced, signed again by the slot's key: only the tags are wrong.
    fn resigned(slot: &Slot, tags: Value) -> Value {
        let key = signing_key(slot);
        let pubkey = HEXLOWER.encode(&key.verifying_key().to_bytes());
        let content = BASE64.encode(b"sealed record");
        let id = event_id(&pubkey, NOW, KIND, &tags, &content);
        let sig = key.sign_raw(&id, &[0; 32]).expect("sign");
        json!({ "id": HEXLOWER.encode(&id), "pubkey": pubkey, "created_at": NOW, "kind": KIND,
                "tags": tags, "content": content, "sig": HEXLOWER.encode(&sig.to_bytes()) })
    }

    #[test]
    fn a_signed_event_with_another_d_or_no_expiry_is_refused() {
        let slot = slot();
        let d = d_tag(&HEXLOWER.decode(author(&slot).as_bytes()).expect("hex"));
        let later = (NOW + LIFETIME).to_string();
        assert!(read_event(&resigned(&slot, json!([["d", d], ["expiration", later]])), NOW).is_some());
        assert_eq!(read_event(&resigned(&slot, json!([["d", ""], ["expiration", later]])), NOW), None);
        assert_eq!(read_event(&resigned(&slot, json!([["d", d]])), NOW), None);
    }

    #[test]
    fn forged_altered_and_expired_events_are_refused() {
        let slot = slot();
        let good = event(&slot, b"sealed record", NOW).expect("event");
        let other = event(&Slot::outgoing(&[8; 32], &slot.public(), &slot.public(), 1), b"x", NOW).expect("event");
        let edits: [(&str, Value); 7] = [
            ("content", json!(BASE64.encode(b"another record"))),
            ("created_at", json!(NOW + 1)),
            ("kind", json!(1)),
            ("tags", json!([["d", good["tags"][0][1].clone()], ["expiration", (NOW + 10 * LIFETIME).to_string()]])),
            ("pubkey", other["pubkey"].clone()),
            ("sig", other["sig"].clone()),
            ("id", other["id"].clone()),
        ];
        for (field, value) in edits {
            let mut bad = good.clone();
            bad[field] = value;
            assert_eq!(read_event(&bad, NOW), None, "{field}");
        }
        assert_eq!(read_event(&good, NOW + LIFETIME), None, "expired");
        let mut no_expiry = good.clone();
        no_expiry["tags"] = json!([["d", good["tags"][0][1].clone()]]);
        assert_eq!(read_event(&no_expiry, NOW), None, "never short-lived");
        assert_eq!(read_event(&json!(["not", "an", "event"]), NOW), None);
    }

    #[test]
    fn two_events_of_one_record_differ_only_by_signature() {
        let slot = slot();
        let (a, b) = (event(&slot, b"r", NOW).expect("a"), event(&slot, b"r", NOW).expect("b"));
        assert_eq!(a["id"], b["id"]);
        assert_ne!(a["sig"], b["sig"], "fresh randomness per signature");
    }
}
