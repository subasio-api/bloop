//! Trust enforced in the app (item 10, Item 79(1)): an offer to, or a fetch from, a contact who is
//! not Trusted goes only through the shielded endpoint, and the open endpoint is never even
//! started for it. On loopback the shielded endpoint is a second loopback endpoint standing in for
//! the Tor-only one; what is checked is which endpoint each side uses.

use std::fs;
use std::time::Duration;

use bloop_net::Ticket;

use super::contacts::ContactEntry;
use super::event::State;
use super::tests::{TempDir, app};

const LIMIT: Duration = Duration::from_secs(60);

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn person(seed: u8) -> String {
    hex(iroh::SecretKey::from_bytes(&[seed; 32]).public().as_bytes())
}

fn knows(native: &super::Native, me: u8, them: u8, trusted: bool) {
    let entry = ContactEntry { key: person(them), trusted, pair_secret: hex(&[42; 32]) };
    native.contacts().sync(&person(me), vec![entry]).unwrap();
}

pub(super) async fn until_done(seen: &std::sync::Mutex<Vec<super::event::TransferEvent>>, id: &str) -> State {
    loop {
        let last = seen.lock().unwrap().iter().filter(|e| e.id == id).last().map(|e| e.state);
        if let Some(state @ (State::Done | State::Failed | State::Withdrawn)) = last {
            return state;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_untrusted_contact_never_touches_the_open_endpoint() {
    tokio::time::timeout(LIMIT, async {
        let (src, dst) = (TempDir::new("face-src"), TempDir::new("face-dst"));
        let file = src.0.join("a.txt");
        fs::write(&file, vec![3u8; 100_000]).unwrap();
        let ((alice, sent), (bob, received)) = (app(), app());
        knows(&alice, 1, 2, false);
        knows(&bob, 2, 1, false);
        alice.picked().allow([file.clone()]);

        let offer = alice.offer_to(vec![file.display().to_string()], Some(&person(2))).await.unwrap();
        let shielded = alice.shielded.get().expect("the shielded endpoint started").outbox.endpoint().id();
        assert_eq!(Ticket::decode(&offer.ticket).unwrap().addr.id, shielded, "the ticket names the shielded endpoint");
        assert!(alice.outbox.get().is_none(), "the open endpoint was never started");

        let id = bob.accept_from(&offer.ticket, dst.0.clone(), Some(&person(1))).await.unwrap();
        assert_eq!(until_done(&received, &id).await, State::Done);
        assert_eq!(until_done(&sent, &offer.id).await, State::Done);
        assert_eq!(fs::read(dst.0.join("a.txt")).unwrap(), vec![3u8; 100_000]);
        assert!(bob.shielded.get().is_some(), "fetched through the shielded endpoint");
        assert!(bob.outbox.get().is_none(), "the open endpoint was never started");
        assert!(alice.outbox.get().is_none());

        // Not on the list (yet): shielded too, never open.
        alice.offer_to(vec![file.display().to_string()], Some(&person(9))).await.unwrap();
        assert!(alice.outbox.get().is_none());
        // A key that doesn't read is refused before anything starts.
        assert!(alice.offer_to(vec![file.display().to_string()], Some("nonsense")).await.is_err());
        assert!(bob.accept_from(&offer.ticket, dst.0.clone(), Some("nonsense")).await.is_err());
        assert!(bob.outbox.get().is_none());
    })
    .await
    .expect("finishes in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trusted_contact_gets_the_open_endpoint_and_the_home_relay_serves_it() {
    tokio::time::timeout(LIMIT, async {
        let (src, dst) = (TempDir::new("face-open-src"), TempDir::new("face-open-dst"));
        let file = src.0.join("b.txt");
        fs::write(&file, b"hello").unwrap();
        let ((alice, _), (bob, received)) = (app(), app());
        knows(&alice, 1, 2, true);
        knows(&bob, 2, 1, true);
        alice.picked().allow([file.clone()]);

        let offer = alice.offer_to(vec![file.display().to_string()], Some(&person(2))).await.unwrap();
        let open = alice.outbox.get().expect("the open endpoint").endpoint().id();
        assert_eq!(Ticket::decode(&offer.ticket).unwrap().addr.id, open);
        assert!(alice.shielded.get().is_none(), "no Tor for a Trusted contact");
        assert!(alice.contacts().admitted().contains(&open), "the owner's own endpoint is served");

        let id = bob.accept_from(&offer.ticket, dst.0.clone(), Some(&person(1))).await.unwrap();
        assert_eq!(until_done(&received, &id).await, State::Done);
        assert!(bob.contacts().admitted().contains(&open), "Alice's endpoint, learned from her offer, is served");
        assert!(bob.shielded.get().is_none());

        // Trust removed: out of the home relay at once.
        knows(&bob, 2, 1, false);
        assert!(!bob.contacts().admitted().contains(&open));
    })
    .await
    .expect("finishes in time");
}
