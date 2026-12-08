//! The contacts the rendezvous lookup publishes for and looks up: each one's pair secret and how
//! far it is trusted. Pair secrets never leave this module except to derive slots.

use std::collections::HashMap;
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

use iroh::{EndpointId, PublicKey};
use zeroize::Zeroizing;

use crate::record::Trust;
use crate::rendezvous::{Slot, TAG_LEN};

#[derive(Default)]
pub(crate) struct ContactBook(RwLock<Book>);

#[derive(Default)]
struct Book {
    by_identity: HashMap<PublicKey, Contact>,
    /// The publish time of the last records made. Each new set gets a later one, even within the
    /// same second, so a record made after a trust change always wins.
    last_published: u64,
}

struct Contact {
    pair_secret: Zeroizing<[u8; 32]>,
    trust: Trust,
}

/// A contact as handed out for publishing.
pub(crate) type Entry = (PublicKey, Zeroizing<[u8; 32]>, Trust);

impl ContactBook {
    fn read(&self) -> RwLockReadGuard<'_, Book> {
        self.0.read().unwrap_or_else(|p| p.into_inner())
    }

    fn write(&self) -> RwLockWriteGuard<'_, Book> {
        self.0.write().unwrap_or_else(|p| p.into_inner())
    }

    pub(crate) fn insert(&self, identity: PublicKey, pair_secret: [u8; 32], trust: Trust) {
        self.write().by_identity.insert(identity, Contact { pair_secret: Zeroizing::new(pair_secret), trust });
    }

    /// False for someone who isn't a contact.
    pub(crate) fn set_trust(&self, identity: &PublicKey, trust: Trust) -> bool {
        self.write().by_identity.get_mut(identity).map(|c| c.trust = trust).is_some()
    }

    pub(crate) fn trust(&self, identity: &PublicKey) -> Option<Trust> {
        self.read().by_identity.get(identity).map(|c| c.trust)
    }

    pub(crate) fn remove(&self, identity: &PublicKey) {
        self.write().by_identity.remove(identity);
    }

    pub(crate) fn secret(&self, identity: &PublicKey) -> Option<Zeroizing<[u8; 32]>> {
        self.read().by_identity.get(identity).map(|c| c.pair_secret.clone())
    }

    /// Every contact, and a publish time for their records later than any given before (and not
    /// before `now`). Taken together under one lock, so records made from a later call (after a
    /// trust change) always carry a later time and replace these.
    pub(crate) fn for_publishing(&self, now: u64) -> (Vec<Entry>, u64) {
        let mut book = self.write();
        let published = now.max(book.last_published + 1);
        book.last_published = published;
        (book.by_identity.iter().map(|(k, c)| (*k, c.pair_secret.clone(), c.trust)).collect(), published)
    }

    /// The local network tag for each Trusted contact, for this device (`me`) answering on
    /// `endpoint` on `day`.
    pub(crate) fn local_tags(&self, me: &PublicKey, endpoint: &EndpointId, day: u32) -> Vec<[u8; TAG_LEN]> {
        let book = self.read();
        let trusted = book.by_identity.iter().filter(|(_, c)| c.trust == Trust::Trusted);
        trusted.map(|(them, c)| Slot::outgoing(&c.pair_secret, me, them, day).local_tag(endpoint)).collect()
    }
}
