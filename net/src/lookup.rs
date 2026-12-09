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
//! endpoint id, relays and IP addresses, an Untrusted one only the shielded endpoint's id and
//! onion address (`shield.rs`). Changing a contact's trust republishes its record at once, with a
//! later publish time, so the new record replaces the old one.
//!
//! With a [`LocalNetwork`], Trusted contacts are also announced to and found on the local
//! network, with no internet needed (`local.rs`).
//!
//! Boards see only keys that change daily and sealed records of one fixed size.
//!
//! Private mode ([`RendezvousLookup::private`]): Nostr through Tor only (no DHT, no local
//! network), and records hold just the endpoint id and onion address ([`Record::private`]).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use iroh::address_lookup::EndpointData;
use iroh::{EndpointId, PublicKey};
use tokio::task::JoinHandle;

use crate::board::{Board, Put};
use crate::contact_book::ContactBook;
use crate::local::LocalNetwork;
use crate::nostr_relays::{NostrRelays, OutDialer};
use crate::record::{Record, RecordError, Trust};
use crate::rendezvous::{Slot, day_of};
use crate::shield::{Shield, record_for};

mod find;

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
    local: Option<LocalNetwork>,
    /// Private mode: records hold no relay or IP address for anyone.
    private: bool,
    /// This device's identity key.
    me: PublicKey,
    /// The endpoint id this device answers on (it goes in Trusted contacts' records).
    endpoint: EndpointId,
    /// Contacts by identity key, with their pair secret and trust.
    contacts: ContactBook,
    /// What iroh last asked to publish.
    latest: Mutex<Option<EndpointData>>,
    /// This device's onion service address, once Tor runs.
    onion: RwLock<Option<String>>,
    /// The endpoint Untrusted contacts are given, once it runs.
    shield: RwLock<Option<Shield>>,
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

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl RendezvousLookup {
    /// `me` is this device's identity key, `endpoint` the id of the endpoint this lookup serves;
    /// records go to and come from every one of `boards`.
    pub fn new(boards: Vec<Board>, me: PublicKey, endpoint: EndpointId) -> Self {
        Self::build(boards, None, false, me, endpoint)
    }

    /// The same, also announcing to and finding Trusted contacts on the local network.
    pub fn with_local_network(boards: Vec<Board>, local: LocalNetwork, me: PublicKey, endpoint: EndpointId) -> Self {
        Self::build(boards, Some(local), false, me, endpoint)
    }

    /// Private mode, for a `crate::private_builder` endpoint: `relays` reached through `tor` only.
    pub fn private(relays: NostrRelays, tor: Arc<dyn OutDialer>, me: PublicKey, endpoint: EndpointId) -> Self {
        Self::build(vec![Board::nostr(relays.through(tor))], None, true, me, endpoint)
    }

    /// Whether this lookup is in Private mode.
    pub fn is_private(&self) -> bool {
        self.0.private
    }

    fn build(boards: Vec<Board>, local: Option<LocalNetwork>, private: bool, me: PublicKey, endpoint: EndpointId) -> Self {
        Self(Arc::new(Inner {
            boards,
            local,
            private,
            me,
            endpoint,
            contacts: ContactBook::default(),
            latest: Mutex::default(),
            onion: RwLock::default(),
            shield: RwLock::default(),
            found: Mutex::default(),
            republish: Mutex::default(),
        }))
    }

    /// Adds a contact (or replaces its secret and trust). Its record is published at once once the
    /// endpoint has addresses. New contacts are [`Trust::Untrusted`]; pass the saved trust when
    /// restoring a contact, so a Trusted one is never published as Untrusted first or the other way.
    pub fn add_contact(&self, identity: PublicKey, pair_secret: [u8; 32], trust: Trust) {
        self.0.contacts.insert(identity, pair_secret, trust);
        self.restart_publishing();
    }

    /// Changes how far a contact is trusted and republishes its record at once, so removing trust
    /// takes the IP addresses out of the published record straight away. Returns false for an
    /// unknown contact.
    pub fn set_trust(&self, identity: &PublicKey, trust: Trust) -> bool {
        if !self.0.contacts.set_trust(identity, trust) {
            return false;
        }
        self.restart_publishing();
        true
    }

    /// How far a contact is trusted, or `None` for someone who isn't a contact.
    pub fn trust(&self, identity: &PublicKey) -> Option<Trust> {
        self.0.contacts.trust(identity)
    }

    /// Sets this endpoint's onion service address (in Trusted contacts' records, and in Untrusted
    /// ones' while no shield runs), and republishes.
    pub fn set_onion(&self, onion: Option<String>) {
        *self.0.onion.write().unwrap_or_else(|p| p.into_inner()) = onion;
        self.restart_publishing();
    }

    /// Sets the shielded endpoint Untrusted contacts' records name (`shield.rs`), and republishes.
    pub fn set_shield(&self, shield: Option<Shield>) {
        *self.0.shield.write().unwrap_or_else(|p| p.into_inner()) = shield;
        self.restart_publishing();
    }

    /// Stops publishing for this contact (what is already published expires on its own).
    pub fn remove_contact(&self, identity: &PublicKey) {
        self.0.contacts.remove(identity);
        self.0.found.lock().unwrap_or_else(|p| p.into_inner()).retain(|_, (who, _)| who != identity);
        self.announce_locally();
    }

    /// Announces this device on the local network with a tag for each Trusted contact, or
    /// nothing at all when there is none.
    fn announce_locally(&self) {
        let Some(local) = &self.0.local else { return };
        let data = self.0.latest.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let tags = self.0.contacts.local_tags(&self.0.me, &self.0.endpoint, day_of(SystemTime::now()));
        local.announce(data.as_ref(), tags);
    }

    /// Puts this device's record, holding what each contact's trust allows, in every contact's
    /// slot for today on every board. Returns how many contacts' records at least one board stored.
    pub async fn publish_now(&self, data: &EndpointData) -> Result<usize, LookupError> {
        let (contacts, published) = self.0.contacts.for_publishing(now_secs());
        if contacts.is_empty() {
            return Ok(0);
        }
        let onion = self.0.onion.read().unwrap_or_else(|p| p.into_inner()).clone();
        let shield = self.0.shield.read().unwrap_or_else(|p| p.into_inner()).clone();
        let day = day_of(SystemTime::now());
        let mut puts = Vec::with_capacity(contacts.len());
        for (contact, secret, trust) in contacts {
            let (private, endpoint) = (self.0.private, self.0.endpoint);
            let mut record = record_for(trust, private, published, endpoint, data, onion.as_deref(), shield.as_ref());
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

    /// Publishes the latest addresses now, then again every [`REPUBLISH`], for every contact.
    /// Does nothing until iroh has given addresses, or outside a tokio runtime (the endpoint's
    /// next publish starts it then).
    fn restart_publishing(&self) {
        self.announce_locally();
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
                // The local tags follow the day too.
                lookup.announce_locally();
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
