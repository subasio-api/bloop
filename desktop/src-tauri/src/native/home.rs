//! The open endpoint and the home relay, and contacts' records (item 26).
//!
//! **Records.** In the app the webview already publishes a presence record in each contact's slot
//! every few seconds (`web/src/transport/presence.ts`); a second publisher in that slot would only
//! overwrite it. So Rust seals the record ([`Native::seal_record`]: the open endpoint and its
//! addresses as the contact's trust allows, `bloop_net::seal_for`) and the webview sends it.
//!
//! **Lookup.** While the home relay runs, Trusted contacts' records are read
//! ([`Native::admit_found`]) and the endpoints in them are served by it, as endpoints from their
//! offers already are.
//!
//! **Tickets.** While the home relay runs, the open endpoint's tickets name it (its URL) and carry
//! its certificate pin; the open endpoint adds it to its relays. A Trusted contact's ticket pins
//! their home relay for this app's open endpoint.

use std::net::IpAddr;
use std::sync::Arc;

use bloop_net::{Board, NostrRelays, RelayPin, RendezvousLookup, Slot, Ticket, seal_for};
use iroh::address_lookup::EndpointData;
use iroh::{RelayConfig, TransportAddr};

use super::{Native, lock};

/// Where contacts' records are read.
pub type Boards = Arc<dyn Fn() -> Vec<Board> + Send + Sync>;

/// The public Nostr relays (the app's).
pub fn public_boards() -> Boards {
    Arc::new(|| vec![Board::nostr(NostrRelays::public())])
}

impl Native {
    /// Takes the person's contacts (see `Contacts::sync`), and has the shielded onion service, if
    /// it runs, list exactly the contacts who are not Trusted: a new one can find it at once.
    pub fn sync_contacts(&self, me: &str, entries: Vec<super::contacts::ContactEntry>) -> Result<(), String> {
        self.contacts.sync(me, entries)?;
        match self.shielded.get() {
            Some(shielded) => shielded.relist(&self.contacts.shield_listing()),
            None => Ok(()),
        }
    }

    /// This device's record for `contact` in their slot for `day`, sealed (see the module notes),
    /// with `knock` if this device waits for them in your 1-on-1; `None` for someone who is not a
    /// contact, so the webview seals its own.
    pub fn seal_record(&self, contact: &str, day: u32, published: u64, knock: Option<u64>) -> Result<Option<Vec<u8>>, String> {
        let Some((me, them, secret, trust)) = self.contacts.sealing(contact)? else { return Ok(None) };
        let slot = Slot::outgoing(&secret, &me, &them, day);
        let open = self.outbox.get().map(|outbox| {
            let addr = outbox.endpoint().addr();
            let mut data = EndpointData::new(Vec::new());
            data.add_ip_addrs(addr.ip_addrs().copied().collect());
            for relay in addr.relay_urls() {
                data.add_relay_url(relay.clone());
            }
            (addr.id, data)
        });
        let shield = self.shielded.get().map(|shielded| shielded.shield());
        let open = open.as_ref().map(|(id, data)| (*id, data));
        seal_for(&slot, trust, published, open, shield.as_ref(), knock).map(Some).map_err(|e| format!("record: {e:?}"))
    }

    /// While the home relay runs: reads every Trusted contact's record and has the home relay
    /// serve the endpoint in it. Returns how many were found.
    pub async fn admit_found(&self) -> usize {
        if self.home.get().is_none() {
            return 0;
        }
        let Some((me, trusted)) = self.contacts.trusted() else { return 0 };
        // Only read with: never attached to an endpoint, so it publishes nothing (the endpoint id
        // it is given is not used).
        let lookup = RendezvousLookup::new((self.boards)(), me, me);
        for (key, secret) in &trusted {
            lookup.add_contact(*key, **secret, bloop_net::Trust::Trusted);
        }
        let mut found = 0;
        for (key, _) in &trusted {
            if let Some(endpoint) = lookup.find(key).await.and_then(|record| record.endpoint) {
                self.contacts.learn_key(key, endpoint);
                found += 1;
            }
        }
        found
    }

    /// While the home relay runs, an offer from the open endpoint names it and carries its pin;
    /// the open endpoint trusts the pin and takes the relay into its relay map (once).
    pub(super) async fn name_home_relay(&self, endpoint: &iroh::Endpoint, ticket: &mut Ticket) {
        let Some((url, ip, pin)) = self.home.get() else { return };
        self.pins.insert(ip, pin);
        let fresh = lock(&self.homed).replace(url.clone()) != Some(url.clone());
        if fresh {
            endpoint.insert_relay(url.clone(), Arc::new(RelayConfig::from(url.clone()))).await;
        }
        ticket.addr.addrs.insert(TransportAddr::Relay(url));
        ticket.pins = vec![(ip, pin)];
    }

    /// The home relay pins in a Trusted contact's ticket, for this app's open endpoint.
    pub(super) fn trust_pins(&self, pins: &[(IpAddr, RelayPin)]) {
        for (ip, pin) in pins {
            self.pins.insert(*ip, *pin);
        }
    }
}
