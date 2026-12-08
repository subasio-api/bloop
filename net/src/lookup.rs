//! Finding contacts through rendezvous records, as an iroh address lookup.
//!
//! This device publishes its current record for each contact in that contact's [`Slot`] for
//! today, on every [`Board`] (the Mainline DHT, and Nostr relays for networks without UDP), and
//! republishes it every [`REPUBLISH`] (DHT nodes drop items after a few hours, Nostr events
//! expire, and the slot moves at midnight UTC). To reach a contact, [`RendezvousLookup::find`]
//! reads the contact's slots for today, yesterday and tomorrow on every board at once and keeps
//! the newest record that opens; iroh's `resolve` for the endpoint id in it is then answered from
//! the record. Endpoints of strangers are never looked up.
//!
//! What each contact's record holds follows that contact's [`Trust`]: a Trusted contact gets the
//! endpoint id, relays and IP addresses, an Untrusted one only the onion address
//! ([`Record::for_contact`]). Changing a contact's trust republishes its record at once, with a
//! later publish time, so the new record replaces the old one.
//!
//! Boards see only keys that change daily and sealed records of one fixed size.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock, RwLockWriteGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use iroh::address_lookup::{AddressLookup, EndpointData, EndpointInfo, Error, Item};
use iroh::{EndpointId, PublicKey};
use n0_future::boxed::BoxStream;
use n0_future::{StreamExt, stream};
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

use crate::board::{Board, Put};
use crate::record::{Record, RecordError, Trust};
use crate::rendezvous::{Slot, day_of};

/// How often records are published again.
pub const REPUBLISH: Duration = Duration::from_secs(30 * 60);
const PROVENANCE: &str = "bloop-rendezvous";
/// The most one board may take to publish or read, so a blocked one (the DHT where UDP is
/// blocked, say) never holds up the others.
const BOARD_TIMEOUT: Duration = Duration::from_secs(20);

/// Finds and publishes rendezvous records for this device's contacts.
#[derive(Debug, Clone)]
pub struct RendezvousLookup(Arc<Inner>);

struct Inner {
    boards: Vec<Board>,
    /// This device's identity key.
    me: PublicKey,
    /// The endpoint id this device answers on (it goes in Trusted contacts' records).
    endpoint: EndpointId,
    /// Contacts by identity key, and the publish time of the last records made for them.
    contacts: RwLock<Contacts>,
    /// What iroh last asked to publish.
    latest: Mutex<Option<EndpointData>>,
    /// This device's onion service address, once Tor runs.
    onion: RwLock<Option<String>>,
    /// Endpoint ids learned from contacts' records, and the contact each belongs to.
    found: Mutex<HashMap<EndpointId, (PublicKey, Record)>>,
    republish: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print pair secrets.
        f.debug_struct("RendezvousLookup")
            .field("endpoint", &self.endpoint.fmt_short().to_string())
            .field("boards", &self.boards)
            .finish()
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(task) = self.republish.lock().unwrap_or_else(|p| p.into_inner()).take() {
            task.abort();
        }
    }
}

#[derive(Debug)]
pub enum LookupError {
    Record(RecordError),
    /// No board stored any of the records.
    NotStored,
}

#[derive(Default)]
struct Contacts {
    by_identity: HashMap<PublicKey, Contact>,
    /// The publish time of the last records made. Each new set gets a later one, even within the
    /// same second, so a record made after a trust change always wins.
    last_published: u64,
}

struct Contact {
    pair_secret: Zeroizing<[u8; 32]>,
    trust: Trust,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl RendezvousLookup {
    /// `me` is this device's identity key, `endpoint` the id of the endpoint this lookup serves;
    /// records go to and come from every one of `boards`.
    pub fn new(boards: Vec<Board>, me: PublicKey, endpoint: EndpointId) -> Self {
        Self(Arc::new(Inner {
            boards,
            me,
            endpoint,
            contacts: RwLock::default(),
            latest: Mutex::default(),
            onion: RwLock::default(),
            found: Mutex::default(),
            republish: Mutex::default(),
        }))
    }

    /// Adds a contact (or replaces its secret and trust). Its record is published at once once the
    /// endpoint has addresses. New contacts are [`Trust::Untrusted`]; pass the saved trust when
    /// restoring a contact, so a Trusted one is never published as Untrusted first or the other way.
    pub fn add_contact(&self, identity: PublicKey, pair_secret: [u8; 32], trust: Trust) {
        let contact = Contact { pair_secret: Zeroizing::new(pair_secret), trust };
        self.contacts_mut().by_identity.insert(identity, contact);
        self.restart_publishing();
    }

    /// Changes how far a contact is trusted and republishes its record at once, so removing trust
    /// takes the IP addresses out of the published record straight away. Returns false for an
    /// unknown contact.
    pub fn set_trust(&self, identity: &PublicKey, trust: Trust) -> bool {
        match self.contacts_mut().by_identity.get_mut(identity) {
            Some(contact) => contact.trust = trust,
            None => return false,
        }
        self.restart_publishing();
        true
    }

    /// How far a contact is trusted, or `None` for someone who isn't a contact.
    pub fn trust(&self, identity: &PublicKey) -> Option<Trust> {
        self.0.contacts.read().unwrap_or_else(|p| p.into_inner()).by_identity.get(identity).map(|c| c.trust)
    }

    /// Sets the onion service address put in every record (for Trusted and Untrusted contacts
    /// alike), and republishes.
    pub fn set_onion(&self, onion: Option<String>) {
        *self.0.onion.write().unwrap_or_else(|p| p.into_inner()) = onion;
        self.restart_publishing();
    }

    /// Stops publishing for this contact (what is already published expires on its own).
    pub fn remove_contact(&self, identity: &PublicKey) {
        self.contacts_mut().by_identity.remove(identity);
        self.0.found.lock().unwrap_or_else(|p| p.into_inner()).retain(|_, (who, _)| who != identity);
    }

    fn contacts_mut(&self) -> RwLockWriteGuard<'_, Contacts> {
        self.0.contacts.write().unwrap_or_else(|p| p.into_inner())
    }

    fn secret(&self, contact: &PublicKey) -> Option<Zeroizing<[u8; 32]>> {
        let contacts = self.0.contacts.read().unwrap_or_else(|p| p.into_inner());
        contacts.by_identity.get(contact).map(|c| c.pair_secret.clone())
    }

    /// Puts this device's record, holding what each contact's trust allows, in every contact's
    /// slot for today on every board. Returns how many contacts' records at least one board stored.
    pub async fn publish_now(&self, data: &EndpointData) -> Result<usize, LookupError> {
        // The snapshot and its publish time are taken together, so records made from a later
        // snapshot (after a trust change) always carry a later time and replace these.
        let (contacts, published) = {
            let mut contacts = self.contacts_mut();
            let published = now_secs().max(contacts.last_published + 1);
            contacts.last_published = published;
            let list: Vec<(PublicKey, Zeroizing<[u8; 32]>, Trust)> =
                contacts.by_identity.iter().map(|(k, c)| (*k, c.pair_secret.clone(), c.trust)).collect();
            (list, published)
        };
        if contacts.is_empty() {
            return Ok(0);
        }
        let onion = self.0.onion.read().unwrap_or_else(|p| p.into_inner()).clone();
        let day = day_of(SystemTime::now());
        let mut puts = Vec::with_capacity(contacts.len());
        for (contact, secret, trust) in contacts {
            let mut record = Record::for_contact(trust, published, self.0.endpoint, data, onion.as_deref());
            let slot = Slot::outgoing(&secret, &self.0.me, &contact, day);
            let sealed = loop {
                match slot.seal(&record) {
                    // More addresses than fit: the first ones are the best, keep those.
                    Err(RecordError::TooLarge) if !record.direct.is_empty() => {
                        record.direct.pop();
                    }
                    other => break other.map_err(LookupError::Record)?,
                }
            };
            puts.push(Put { slot, sealed, published });
        }
        let per_board = n0_future::join_all(self.0.boards.iter().map(|board| async {
            let stored = tokio::time::timeout(BOARD_TIMEOUT, board.put(&puts)).await;
            stored.unwrap_or_else(|_| vec![false; puts.len()])
        }))
        .await;
        let stored = (0..puts.len()).filter(|&i| per_board.iter().any(|stored| stored[i])).count();
        if stored == 0 { Err(LookupError::NotStored) } else { Ok(stored) }
    }

    /// Reads a contact's newest record from every board (today's slot, or yesterday's or
    /// tomorrow's for clocks on either side of midnight). Only a record sealed for this device
    /// opens. iroh can dial the contact only if the record holds an endpoint id (the contact
    /// trusts this device).
    pub async fn find(&self, contact: &PublicKey) -> Option<Record> {
        let secret = self.secret(contact)?;
        let today = day_of(SystemTime::now());
        let slots: Vec<Slot> = [today, today.saturating_sub(1), today.saturating_add(1)]
            .into_iter()
            .map(|day| Slot::incoming(&secret, &self.0.me, contact, day))
            .collect();
        let per_board = n0_future::join_all(self.0.boards.iter().map(|board| async {
            tokio::time::timeout(BOARD_TIMEOUT, board.get(&slots)).await.unwrap_or_default()
        }))
        .await;
        let best = per_board
            .into_iter()
            .flatten()
            .filter_map(|(i, sealed)| slots.get(i)?.open(&sealed).ok())
            .max_by_key(|r| r.published)?;
        let mut found = self.0.found.lock().unwrap_or_else(|p| p.into_inner());
        found.retain(|_, (who, _)| who != contact);
        if let Some(endpoint) = best.endpoint {
            found.insert(endpoint, (*contact, best.clone()));
        }
        Some(best)
    }

    fn item(endpoint: EndpointId, record: &Record) -> Item {
        let mut data = EndpointData::new(Vec::new());
        for relay in &record.relays {
            data.add_relay_url(relay.clone());
        }
        data.add_ip_addrs(record.direct.clone());
        let info = EndpointInfo::from_parts(endpoint, data);
        Item::new(info, PROVENANCE, Some(record.published.saturating_mul(1_000_000)))
    }

    /// Publishes the latest addresses now, then again every [`REPUBLISH`], for every contact.
    /// Does nothing until iroh has given addresses, or outside a tokio runtime (the endpoint's
    /// next publish starts it then).
    fn restart_publishing(&self) {
        if self.0.latest.lock().unwrap_or_else(|p| p.into_inner()).is_none() {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        let mut task = self.0.republish.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(old) = task.take() {
            old.abort();
        }
        // A weak handle, so the task never keeps the lookup alive; dropping it aborts the task.
        let weak = Arc::downgrade(&self.0);
        *task = Some(runtime.spawn(async move {
            loop {
                let Some(inner) = weak.upgrade() else { return };
                let lookup = RendezvousLookup(inner);
                let data = lookup.0.latest.lock().unwrap_or_else(|p| p.into_inner()).clone();
                if let Some(data) = data {
                    if let Err(e) = lookup.publish_now(&data).await {
                        tracing::debug!("rendezvous publish failed: {e:?}");
                    }
                }
                drop(lookup);
                tokio::time::sleep(REPUBLISH).await;
            }
        }));
    }
}

impl AddressLookup for RendezvousLookup {
    /// iroh calls this when this device's addresses change: publish at once, then keep it fresh.
    fn publish(&self, data: &EndpointData) {
        *self.0.latest.lock().unwrap_or_else(|p| p.into_inner()) = Some(data.clone());
        self.restart_publishing();
    }

    /// Answers only for endpoints learned from a contact's record: first what that record said,
    /// then whatever a fresh read of the contact's slots says.
    fn resolve(&self, endpoint: EndpointId) -> Option<BoxStream<Result<Item, Error>>> {
        let (contact, record) = self.0.found.lock().unwrap_or_else(|p| p.into_inner()).get(&endpoint).cloned()?;
        let lookup = self.clone();
        let cached = stream::once(Ok(Self::item(endpoint, &record)));
        let fresh = stream::once_future(async move {
            lookup.find(&contact).await.filter(|r| r.endpoint == Some(endpoint) && *r != record)
        })
        .filter_map(move |r| r.map(|r| Ok(Self::item(endpoint, &r))));
        Some(cached.chain(fresh).boxed())
    }
}
