//! The home relay in the app (item 26): a Trusted contact's endpoint, found through their record
//! (sealed by their app, published as their webview does, on a local Nostr relay), is served by
//! it; and while it runs, the open endpoint's tickets name it and carry its pin, which the
//! contact's app then trusts.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bloop_net::{Board, MemoryStore, NostrRelays, Slot, Ticket, Vault, day_of};
use iroh::SecretKey;

use super::contacts::ContactEntry;
use super::event::State;
use super::face_tests::{hex, person, until_done};
use super::home::Boards;
use super::home_relay::HomeRelaySwitch;
use super::nostr_relay::{RelayState, start_relay};
use super::tests::{TempDir, app};

const LIMIT: Duration = Duration::from_secs(60);
const PAIR: [u8; 32] = [12; 32];

fn trusts(native: &super::Native, me: u8, them: u8) {
    let entry = ContactEntry { key: person(them), trusted: true, pair_secret: hex(&PAIR) };
    native.sync_contacts(&person(me), vec![entry]).unwrap();
}

fn key(seed: u8) -> iroh::PublicKey {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_contact_found_by_lookup_is_admitted_and_tickets_name_the_home_relay() {
    tokio::time::timeout(LIMIT, async {
        let nostr = start_relay(Arc::new(Mutex::new(RelayState::default()))).await;
        let board = { let nostr = nostr.clone(); move || Board::nostr(NostrRelays::new([nostr.clone()]).unwrap()) };
        let boards: Boards = { let board = board.clone(); Arc::new(move || vec![board()]) };
        let ((alice, _), (bob, bob_got)) = (app(), app());
        let vault = Vault::new(MemoryStore::default(), MemoryStore::default());
        let relay = HomeRelaySwitch::new(vault, "127.0.0.1:0".parse().unwrap(), false, alice.contacts().admitted().clone());
        let alice = alice.with_home(relay.at(), boards.clone());
        let bob = bob.with_home(Arc::default(), boards);
        trusts(&alice, 1, 2);
        trusts(&bob, 2, 1);
        let (src, dst) = (TempDir::new("home-src"), TempDir::new("home-dst"));
        let file = src.0.join("via home.txt");
        std::fs::write(&file, b"at home").unwrap();
        alice.picked().allow([file.clone()]);
        bob.picked().allow([file.clone()]);

        // Bob's open endpoint runs (he offered something); his webview publishes the record his
        // app seals: for Alice, whom he trusts, it names that endpoint and its addresses.
        bob.offer_to(vec![file.display().to_string()], Some(&person(1))).await.unwrap();
        let bob_open = bob.outbox.get().unwrap().endpoint().id();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let day = day_of(SystemTime::now());
        let knocked = bob.seal_record(&person(1), day, now, Some(now - 5)).unwrap().expect("Alice is Bob's contact");
        let knocked = Slot::incoming(&PAIR, &key(1), &key(2), day).open(&knocked).expect("Alice opens it");
        assert_eq!(knocked.knock, Some(now - 5), "a 1-on-1 knock goes in the app's record too");
        let sealed = bob.seal_record(&person(1), day, now, None).unwrap().expect("Alice is Bob's contact");
        let record = Slot::incoming(&PAIR, &key(1), &key(2), day).open(&sealed).expect("Alice opens it");
        assert_eq!((record.endpoint, record.published, record.knock), (Some(bob_open), now, None));
        assert!(!record.direct.is_empty(), "a Trusted contact's record has the addresses");
        assert_eq!(bob.seal_record(&person(9), day, now, None).unwrap(), None, "not a contact: the webview seals its own");
        assert!(board().put_one(Slot::outgoing(&PAIR, &key(2), &key(1), day), sealed, now).await);

        // Alice's home relay is off: nothing is looked up. On: Bob's endpoint is found and served.
        assert_eq!(alice.admit_found().await, 0);
        assert!(!alice.contacts().admitted().contains(&bob_open));
        let on = relay.start().await.unwrap();
        assert_eq!(alice.admit_found().await, 1);
        assert!(alice.contacts().admitted().contains(&bob_open), "found by lookup, admitted");

        // Alice's tickets now name her home relay and carry its pin.
        let offer = alice.offer_to(vec![file.display().to_string()], Some(&person(2))).await.unwrap();
        let ticket = Ticket::decode(&offer.ticket).unwrap();
        let url: iroh::RelayUrl = format!("https://127.0.0.1:{}/", on.port.unwrap()).parse().unwrap();
        assert_eq!(ticket.addr.relay_urls().collect::<Vec<_>>(), [&url], "the ticket names the home relay");
        let pin = ticket.pins.first().expect("a pin").1;
        assert_eq!(Some(hex(&pin)), on.pin);
        assert_eq!(ticket.pins, [("127.0.0.1".parse().unwrap(), pin)]);

        // Bob takes it, and his open endpoint trusts Alice's home relay by that pin from now on.
        let id = bob.accept_from(&offer.ticket, dst.0.clone(), Some(&person(1))).await.unwrap();
        assert_eq!(until_done(&bob_got, &id).await, State::Done);
        assert_eq!(bob.pins.get("127.0.0.1".parse().unwrap()), Some(pin));
        // Someone in the room who is not a contact can't plant a pin.
        let stranger = alice.offer(vec![file.display().to_string()]).await.unwrap();
        let (carol, _) = app();
        carol.accept(&stranger.ticket, dst.0.join("carol")).await.unwrap();
        assert_eq!(carol.pins.get("127.0.0.1".parse().unwrap()), None);

        // Off again: tickets stop naming it.
        relay.stop().await.unwrap();
        let offer = alice.offer_to(vec![file.display().to_string()], Some(&person(2))).await.unwrap();
        let ticket = Ticket::decode(&offer.ticket).unwrap();
        assert!(ticket.addr.relay_urls().next().is_none() && ticket.pins.is_empty());
    })
    .await
    .expect("finishes in time");
}
