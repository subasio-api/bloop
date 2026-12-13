//! The shielded onion service follows the contacts list while it runs (item 26): a contact who is
//! not Trusted, added while the app runs, reaches it without a restart, and one made Trusted is
//! taken off it. Tor is an in-process stand-in that keeps restricted discovery as Tor does: a dial
//! only gets through with a secret whose public half the service lists.

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{
    DiscoveryKey, DiscoverySecret, OnionDialer, OnionLink, Outbox, TOR_TRANSPORT_ID, Ticket, TorPaths, onion_id, private_builder,
};
use iroh::TransportAddr;

use super::contacts::ContactEntry;
use super::event::State;
use super::face_tests::{hex, person, until_done};
use super::shield::{BindShielded, FindOnion, Relist, ShieldTor, Shielded};
use super::tests::{TempDir, app};

const LIMIT: Duration = Duration::from_secs(60);
const ALICE: &str = "duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion";
const BOB: &str = "2gzyxa5ihm7nsggfxnu52rck2vv4rvmdlkiu3zzui5du4xyclen53wid.onion";
const CAROL: &str = "facebookwkhpilnemxj7asaniu7vnjjbiltxjqhye3mhbshg7kx5tfyd.onion";

/// Onion services by id, each with the keys it lists; and dials the listing refused.
#[derive(Default)]
struct Net {
    services: Mutex<HashMap<[u8; 32], (TorPaths, Vec<DiscoveryKey>)>>,
    refused: Mutex<usize>,
}

/// One app's Tor client: the secret it holds for each onion service.
struct Dialer {
    net: Arc<Net>,
    secrets: Mutex<HashMap<[u8; 32], DiscoveryKey>>,
}

impl OnionDialer for Dialer {
    fn dial(&self, onion: [u8; 32]) -> Pin<Box<dyn Future<Output = io::Result<Box<dyn OnionLink>>> + Send>> {
        let (net, held) = (self.net.clone(), self.secrets.lock().unwrap().get(&onion).cloned());
        Box::pin(async move {
            let service = net.services.lock().unwrap().get(&onion).cloned();
            let (paths, listed) = service.ok_or_else(|| io::Error::other("no such onion service"))?;
            if !held.is_some_and(|key| listed.contains(&key)) {
                *net.refused.lock().unwrap() += 1;
                return Err(io::Error::other("no descriptor opens with this secret"));
            }
            let (near, far) = tokio::io::duplex(256 * 1024);
            paths.accept(Box::new(far));
            Ok(Box::new(near) as Box<dyn OnionLink>)
        })
    }
}

impl FindOnion for Dialer {
    fn add_contact(&self, address: &str, secret: DiscoverySecret) -> Result<[u8; 32], String> {
        let id = onion_id(address).ok_or("not an onion address")?;
        self.secrets.lock().unwrap().insert(id, secret.public());
        Ok(id)
    }
}

/// Starts the shielded endpoint on `net` with onion service `onion`, listing as `over_tor` does.
fn on(net: &Arc<Net>, onion: &str) -> BindShielded {
    let (net, own) = (net.clone(), onion_id(onion).unwrap());
    Box::new(move |contacts| {
        let net = net.clone();
        Box::pin(async move {
            let dialer = Arc::new(Dialer { net: net.clone(), secrets: Mutex::default() });
            let paths = TorPaths::new(dialer.clone(), Some(own));
            net.services.lock().unwrap().insert(own, (paths.clone(), contacts.shield_listing()));
            let endpoint = private_builder(paths.clone()).bind().await.map_err(|e| e.to_string())?;
            let relist: Relist = Box::new(move |keys| {
                let mut services = net.services.lock().unwrap();
                services.get_mut(&own).ok_or("the service stopped")?.1 = keys.to_vec();
                Ok(())
            });
            Ok(Shielded::with_tor(Arc::new(Outbox::new(endpoint)), ShieldTor { paths, finder: dialer, own, relist }))
        })
    })
}

/// `me`'s contacts: each seed and whether Trusted. Every pair has its own secret.
fn knows(native: &super::Native, me: u8, them: &[(u8, bool)]) {
    let entry = |&(seed, trusted): &(u8, bool)| ContactEntry { key: person(seed), trusted, pair_secret: hex(&[me.min(seed) * 16 + me.max(seed); 32]) };
    native.sync_contacts(&person(me), them.iter().map(entry).collect()).unwrap();
}

fn listed(net: &Net, onion: &str) -> Vec<DiscoveryKey> {
    net.services.lock().unwrap()[&onion_id(onion).unwrap()].1.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_untrusted_contact_added_while_the_app_runs_reaches_it_without_a_restart() {
    tokio::time::timeout(LIMIT, async {
        let net = Arc::new(Net::default());
        let (src, dst) = (TempDir::new("relist-src"), TempDir::new("relist-dst"));
        let file = src.0.join("for carol.txt");
        std::fs::write(&file, vec![7u8; 50_000]).unwrap();
        let ((alice, _), (bob, bob_got), (carol, carol_got)) = (app(), app(), app());
        let alice = alice.with_shield(Arc::new(super::Contacts::new(Default::default())), on(&net, ALICE));
        let bob = bob.with_shield(Arc::new(super::Contacts::new(Default::default())), on(&net, BOB));
        let carol = carol.with_shield(Arc::new(super::Contacts::new(Default::default())), on(&net, CAROL));
        knows(&alice, 1, &[(2, false)]);
        knows(&bob, 2, &[(1, false)]);
        knows(&carol, 3, &[(1, false)]);
        alice.picked().allow([file.clone()]);

        // Alice's onion service starts listing Bob only; her ticket names it (and nothing else).
        let offer = alice.offer_to(vec![file.display().to_string()], Some(&person(2))).await.unwrap();
        let ticket = Ticket::decode(&offer.ticket).unwrap();
        let tor: Vec<_> = ticket.addr.addrs.iter().filter(|a| matches!(a, TransportAddr::Custom(c) if c.id() == TOR_TRANSPORT_ID)).collect();
        assert_eq!(tor.len(), 1, "the shielded ticket names its onion service: {:?}", ticket.addr);
        let id = bob.accept_from(&offer.ticket, dst.0.join("bob"), Some(&person(1))).await.unwrap();
        assert_eq!(until_done(&bob_got, &id).await, State::Done, "Bob, listed from the start, gets through");
        let shielded = alice.shielded.get().unwrap().outbox.endpoint().id();

        // Carol is not on Alice's list yet: her dial finds no descriptor it can open.
        let offer = alice.offer_to(vec![file.display().to_string()], Some(&person(3))).await.unwrap();
        let early = carol.accept_from(&offer.ticket, dst.0.join("early"), Some(&person(1))).await.unwrap();
        while *net.refused.lock().unwrap() == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(carol.cancel(&early));

        // Alice adds Carol while her app runs: the running service lists her, nothing restarts.
        knows(&alice, 1, &[(2, false), (3, false)]);
        assert_eq!(listed(&net, ALICE), alice.contacts().shield_listing());
        assert_eq!(listed(&net, ALICE).len(), 2);
        let offer = alice.offer_to(vec![file.display().to_string()], Some(&person(3))).await.unwrap();
        let id = carol.accept_from(&offer.ticket, dst.0.join("carol"), Some(&person(1))).await.unwrap();
        assert_eq!(until_done(&carol_got, &id).await, State::Done, "Carol gets through without a restart");
        assert_eq!(std::fs::read(dst.0.join("carol").join("for carol.txt")).unwrap(), vec![7u8; 50_000]);
        assert_eq!(alice.shielded.get().unwrap().outbox.endpoint().id(), shielded, "the same shielded endpoint");

        // Bob made Trusted: off the shielded list at once (he gets the open endpoint now).
        knows(&alice, 1, &[(2, true), (3, false)]);
        assert_eq!(listed(&net, ALICE), alice.contacts().shield_listing());
        assert_eq!(listed(&net, ALICE).len(), 1);
    })
    .await
    .expect("finishes in time");
}
