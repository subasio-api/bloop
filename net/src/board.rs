//! Where sealed rendezvous records are put and found: the BitTorrent Mainline DHT (UDP, the
//! primary), and Nostr relays (TCP, for networks that block UDP). The lookup publishes to every
//! board and reads from all of them at once, keeping the newest record that opens.

use std::time::{SystemTime, UNIX_EPOCH};

use mainline::async_dht::AsyncDht;
use mainline::{Dht, MutableItem, SigningKey};

use crate::nostr;
use crate::nostr_relays::NostrRelays;
use crate::rendezvous::Slot;

/// One place records are published to and looked up on.
pub enum Board {
    /// Signed BEP 44 items under the slot key, the publish time as sequence number.
    Dht(AsyncDht),
    /// Short-lived events signed by the slot's Nostr key (`nostr.rs`).
    Nostr(NostrRelays),
}

impl std::fmt::Debug for Board {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Dht(_) => f.write_str("Board::Dht"),
            Self::Nostr(relays) => f.debug_tuple("Board::Nostr").field(relays).finish(),
        }
    }
}

/// One sealed record to publish in its slot.
pub(crate) struct Put {
    pub slot: Slot,
    pub sealed: Vec<u8>,
    /// The record's publish time: the DHT sequence number and the Nostr `created_at`.
    pub published: u64,
}

impl Board {
    pub fn dht(dht: Dht) -> Self {
        Self::Dht(dht.as_async())
    }

    pub fn nostr(relays: NostrRelays) -> Self {
        Self::Nostr(relays)
    }

    /// Publishes one record sealed elsewhere ([`crate::seal_for`]) in its slot, as the app's
    /// webview does; whether this board stored it.
    pub async fn put_one(&self, slot: Slot, sealed: Vec<u8>, published: u64) -> bool {
        self.put(&[Put { slot, sealed, published }]).await.first().copied().unwrap_or(false)
    }

    /// Publishes each record; for each, whether this board stored it.
    pub(crate) async fn put(&self, puts: &[Put]) -> Vec<bool> {
        match self {
            Self::Dht(dht) => {
                let mut stored = Vec::with_capacity(puts.len());
                for put in puts {
                    let signer = SigningKey::from_bytes(&put.slot.signing_key().to_bytes());
                    // A newer record always has a later publish time, so it always wins.
                    let item = MutableItem::new(signer, &put.sealed, put.published as i64, None);
                    let result = dht.put_mutable(item, None).await;
                    if let Err(e) = &result {
                        tracing::debug!("dht publish failed: {e}");
                    }
                    stored.push(result.is_ok());
                }
                stored
            }
            Self::Nostr(relays) => {
                let events: Vec<_> = puts.iter().map(|p| nostr::event(&p.slot, &p.sealed, p.published)).collect();
                let signed: Vec<_> = events.iter().filter_map(|e| e.as_ref().ok().cloned()).collect();
                let mut accepted = relays.publish(&signed).await.into_iter();
                // An event that could not be signed was not sent, so it was not stored.
                events.iter().map(|e| e.is_ok() && accepted.next().unwrap_or(false)).collect()
            }
        }
    }

    /// Whatever this board holds in these slots, as (index into `slots`, sealed bytes). Nothing
    /// here is trusted: the caller opens each with its slot.
    pub(crate) async fn get(&self, slots: &[Slot]) -> Vec<(usize, Vec<u8>)> {
        match self {
            Self::Dht(dht) => {
                let reads = slots.iter().enumerate().map(|(i, slot)| async move {
                    let item = dht.get_mutable_most_recent(slot.public().as_bytes(), None).await?;
                    Some((i, item.value().to_vec()))
                });
                n0_future::join_all(reads).await.into_iter().flatten().collect()
            }
            Self::Nostr(relays) => {
                let authors: Vec<String> = slots.iter().map(nostr::author).collect();
                let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                relays
                    .fetch(&authors)
                    .await
                    .iter()
                    .filter_map(|event| nostr::read_event(event, now))
                    .filter_map(|(author, sealed)| Some((authors.iter().position(|a| *a == author)?, sealed)))
                    .collect()
            }
        }
    }
}
