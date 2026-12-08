//! Finding contacts on the BitTorrent Mainline DHT, as an iroh address lookup.
//!
//! This device publishes its current record (endpoint id, relays, addresses) for each contact in
//! that contact's [`Slot`] for today, as a signed BEP 44 item, and republishes it every
//! [`REPUBLISH`] (DHT nodes drop items after a few hours, and the slot moves at midnight UTC). To
//! reach a contact, [`DhtLookup::find`] reads the contact's slot for today, yesterday and
//! tomorrow; it then knows the contact's endpoint id, and iroh's `resolve` for that id is answered
//! from the record. Endpoints of strangers are never looked up.
//!
//! The DHT sees only slot keys that change daily and sealed records of one fixed size.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use iroh::address_lookup::{AddressLookup, EndpointData, EndpointInfo, Error, Item};
use iroh::{EndpointId, PublicKey};
use mainline::async_dht::AsyncDht;
use mainline::{Dht, MutableItem, SigningKey};
use n0_future::boxed::BoxStream;
use n0_future::{StreamExt, stream};
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

use crate::record::{Record, RecordError};
use crate::rendezvous::{Slot, day_of};

/// How often records are put on the DHT again.
pub const REPUBLISH: Duration = Duration::from_secs(30 * 60);
const PROVENANCE: &str = "bloop-dht";

/// Finds and publishes rendezvous records for this device's contacts.
#[derive(Debug, Clone)]
pub struct DhtLookup(Arc<Inner>);

struct Inner {
    dht: AsyncDht,
    /// This device's identity key.
    me: PublicKey,
    /// The endpoint id this device answers on (it goes in the records it publishes).
    endpoint: EndpointId,
    /// Contacts by identity key, with their pair secret.
    contacts: RwLock<HashMap<PublicKey, Zeroizing<[u8; 32]>>>,
    /// What iroh last asked to publish.
    latest: Mutex<Option<EndpointData>>,
    /// Endpoint ids learned from contacts' records, and the contact each belongs to.
    found: Mutex<HashMap<EndpointId, (PublicKey, Record)>>,
    republish: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print pair secrets.
        f.debug_struct("DhtLookup").field("endpoint", &self.endpoint.fmt_short().to_string()).finish()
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
pub enum DhtError {
    Record(RecordError),
    /// No DHT node stored the record.
    Put(String),
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl DhtLookup {
    /// `me` is this device's identity key, `endpoint` the id of the endpoint this lookup serves.
    pub fn new(dht: Dht, me: PublicKey, endpoint: EndpointId) -> Self {
        Self(Arc::new(Inner {
            dht: dht.as_async(),
            me,
            endpoint,
            contacts: RwLock::default(),
            latest: Mutex::default(),
            found: Mutex::default(),
            republish: Mutex::default(),
        }))
    }

    /// Adds a contact; once the endpoint has addresses, its record is published at once.
    pub fn add_contact(&self, identity: PublicKey, pair_secret: [u8; 32]) {
        let mut contacts = self.0.contacts.write().unwrap_or_else(|p| p.into_inner());
        contacts.insert(identity, Zeroizing::new(pair_secret));
        drop(contacts);
        self.restart_publishing();
    }

    /// Stops publishing for this contact (what is already on the DHT expires on its own).
    pub fn remove_contact(&self, identity: &PublicKey) {
        self.0.contacts.write().unwrap_or_else(|p| p.into_inner()).remove(identity);
        self.0.found.lock().unwrap_or_else(|p| p.into_inner()).retain(|_, (who, _)| who != identity);
    }

    fn secret(&self, contact: &PublicKey) -> Option<Zeroizing<[u8; 32]>> {
        self.0.contacts.read().unwrap_or_else(|p| p.into_inner()).get(contact).cloned()
    }

    /// Puts this device's record in every contact's slot for today. Returns how many were stored.
    pub async fn publish_now(&self, data: &EndpointData) -> Result<usize, DhtError> {
        let contacts: Vec<(PublicKey, Zeroizing<[u8; 32]>)> = {
            let contacts = self.0.contacts.read().unwrap_or_else(|p| p.into_inner());
            contacts.iter().map(|(k, s)| (*k, s.clone())).collect()
        };
        let published = now_secs();
        let day = day_of(SystemTime::now());
        let mut record = Record {
            published,
            endpoint: self.0.endpoint,
            relays: data.relay_urls().cloned().collect(),
            direct: data.ip_addrs().copied().collect(),
            onion: None,
        };
        let mut stored = 0;
        let mut last_error = None;
        for (contact, secret) in contacts {
            let slot = Slot::outgoing(&secret, &self.0.me, &contact, day);
            let sealed = loop {
                match slot.seal(&record) {
                    // More addresses than fit: the first ones are the best, keep those.
                    Err(RecordError::TooLarge) if !record.direct.is_empty() => {
                        record.direct.pop();
                    }
                    other => break other.map_err(DhtError::Record)?,
                }
            };
            let signer = SigningKey::from_bytes(&slot.signing_key().to_bytes());
            // The publish time is the sequence number, so a newer record always wins.
            let item = MutableItem::new(signer, &sealed, published as i64, None);
            match self.0.dht.put_mutable(item, None).await {
                Ok(_) => stored += 1,
                Err(e) => last_error = Some(DhtError::Put(e.to_string())),
            }
        }
        match last_error {
            Some(e) if stored == 0 => Err(e),
            _ => Ok(stored),
        }
    }

    /// Reads a contact's newest record (today's slot, or yesterday's or tomorrow's for clocks on
    /// either side of midnight). Only a record sealed for this device opens.
    pub async fn find(&self, contact: &PublicKey) -> Option<Record> {
        let secret = self.secret(contact)?;
        let today = day_of(SystemTime::now());
        let slots: Vec<Slot> = [today, today.saturating_sub(1), today.saturating_add(1)]
            .into_iter()
            .map(|day| Slot::incoming(&secret, &self.0.me, contact, day))
            .collect();
        let reads = slots.iter().map(|slot| async move {
            let item = self.0.dht.get_mutable_most_recent(slot.public().as_bytes(), None).await?;
            slot.open(item.value()).ok()
        });
        let best = n0_future::join_all(reads).await.into_iter().flatten().max_by_key(|r| r.published)?;
        let mut found = self.0.found.lock().unwrap_or_else(|p| p.into_inner());
        found.retain(|_, (who, _)| who != contact);
        found.insert(best.endpoint, (*contact, best.clone()));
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
                let lookup = DhtLookup(inner);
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

impl AddressLookup for DhtLookup {
    /// iroh calls this when this device's addresses change: publish at once, then keep it fresh.
    fn publish(&self, data: &EndpointData) {
        *self.0.latest.lock().unwrap_or_else(|p| p.into_inner()) = Some(data.clone());
        self.restart_publishing();
    }

    /// Answers only for endpoints learned from a contact's record: first what that record said,
    /// then whatever a fresh read of the contact's slot says.
    fn resolve(&self, endpoint: EndpointId) -> Option<BoxStream<Result<Item, Error>>> {
        let (contact, record) = self.0.found.lock().unwrap_or_else(|p| p.into_inner()).get(&endpoint).cloned()?;
        let lookup = self.clone();
        let cached = stream::once(Ok(Self::item(endpoint, &record)));
        let fresh = stream::once_future(async move {
            lookup.find(&contact).await.filter(|r| r.endpoint == endpoint && *r != record)
        })
        .filter_map(move |r| r.map(|r| Ok(Self::item(endpoint, &r))));
        Some(cached.chain(fresh).boxed())
    }
}
