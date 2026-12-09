//! The reading side of [`RendezvousLookup`]: a contact's newest record, and iroh's address lookup
//! answered from it.

use std::time::SystemTime;

use iroh::address_lookup::{AddressLookup, EndpointData, EndpointInfo, Error, Item};
use iroh::{EndpointId, PublicKey, TransportAddr};
use n0_future::boxed::BoxStream;
use n0_future::{StreamExt, stream};

use super::{BOARD_TIMEOUT, PROVENANCE, RendezvousLookup, now_secs};
use crate::local;
use crate::onion::onion_id;
use crate::record::Record;
use crate::rendezvous::{Slot, day_of};
use crate::tor_transport::tor_addr;

impl RendezvousLookup {
    /// Reads a contact's newest record from every board (today's slot, or yesterday's or
    /// tomorrow's for clocks on either side of midnight). Only a record sealed for this device
    /// opens. iroh can dial the contact only if the record holds an endpoint id (the contact
    /// trusts this device, or gives it its shielded endpoint).
    pub async fn find(&self, contact: &PublicKey) -> Option<Record> {
        let secret = self.0.contacts.secret(contact)?;
        let today = day_of(SystemTime::now());
        let slots: Vec<Slot> = [today, today.saturating_sub(1), today.saturating_add(1)]
            .into_iter()
            .map(|day| Slot::incoming(&secret, &self.0.me, contact, day))
            .collect();
        let per_board = n0_future::join_all(self.0.boards.iter().map(|board| async {
            tokio::time::timeout(BOARD_TIMEOUT, board.get(&slots)).await.unwrap_or_default()
        }))
        .await;
        let remote = per_board
            .into_iter()
            .flatten()
            .filter_map(|(i, sealed)| slots.get(i)?.open(&sealed).ok())
            .max_by_key(|r| r.published);
        let heard = self.0.local.as_ref().and_then(|local| local.find(&slots));
        let best = local::merge(remote, heard, now_secs())?;
        let mut found = self.0.found.lock().unwrap_or_else(|p| p.into_inner());
        found.retain(|_, (who, _)| who != contact);
        if let Some(endpoint) = best.endpoint {
            found.insert(endpoint, (*contact, best.clone()));
        }
        Some(best)
    }

    fn item(endpoint: EndpointId, record: &Record) -> Item {
        let tor = record.onion.as_deref().and_then(onion_id).map(|id| TransportAddr::Custom(tor_addr(id)));
        let mut data = EndpointData::new(tor.into_iter().collect());
        for relay in &record.relays {
            data.add_relay_url(relay.clone());
        }
        data.add_ip_addrs(record.direct.clone());
        let info = EndpointInfo::from_parts(endpoint, data);
        Item::new(info, PROVENANCE, Some(record.published.saturating_mul(1_000_000)))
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
