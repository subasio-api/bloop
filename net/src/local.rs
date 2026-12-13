//! Finding Trusted contacts on the local network (C5), with n0's mDNS address lookup
//! (`iroh-mdns-address-lookup`). It replaces the old LAN mode and works with no internet.
//!
//! An mDNS announcement is heard by everyone on the network, in the clear, so what goes out is
//! kept to what Trusted contacts need:
//! - **No Trusted contact: nothing is announced.** The device only listens, under a throwaway id
//!   that is not its endpoint id, so not even its endpoint id leaves it.
//! - **Otherwise**, the endpoint id (random, replaced daily, given only to Trusted contacts in
//!   their records), its addresses on this network only (private, link-local or loopback: no
//!   public address, no relay), and one short tag per Trusted contact ([`Slot::local_tag`]).
//!   A tag is derived from the pair secret and bound to the day and the endpoint id, so only that
//!   contact recognises the announcement as this device's; to everyone else, Untrusted contacts
//!   included, it is an unknown endpoint with random-looking tags.
//!
//! A device reading announcements looks for one carrying the tag its contact would make for it,
//! which happens only if that contact trusts it.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};

use data_encoding::BASE32_NOPAD;
use iroh::address_lookup::{AddressLookup, AddressLookupBuilderError, EndpointData, UserData};
use iroh::{EndpointId, SecretKey};
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
use n0_future::StreamExt;
use tokio::task::JoinHandle;

use crate::record::Record;
use crate::rendezvous::{Slot, TAG_LEN};

/// The most tags one announcement carries (what fits iroh's user data). With more Trusted
/// contacts, the tags are sorted and the first ones kept: tags change daily, so who is left out
/// changes too, and those contacts still find this device through the DHT and Nostr.
pub const MAX_TAGS: usize = 16;

/// Listens for, and when there are Trusted contacts announces, this device on the local network.
#[derive(Debug, Clone)]
pub struct LocalNetwork(Arc<Inner>);

struct Inner {
    endpoint: EndpointId,
    /// The runtime it was started on, so it can restart mDNS from any thread.
    runtime: tokio::runtime::Handle,
    state: Mutex<State>,
    /// What other devices announce, by endpoint id.
    heard: Arc<Mutex<HashMap<EndpointId, Heard>>>,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalNetwork").field("endpoint", &self.endpoint.fmt_short().to_string()).finish()
    }
}

struct State {
    mdns: MdnsAddressLookup,
    listener: JoinHandle<()>,
    /// What is announced now, or `None` while only listening.
    announced: Option<EndpointData>,
}

impl Drop for State {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

struct Heard {
    tags: Vec<[u8; TAG_LEN]>,
    addrs: Vec<SocketAddr>,
}

/// An address only devices on this network can use.
pub(crate) fn on_this_network(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unicast_link_local() || ip.is_unique_local(),
    }
}

/// What goes out for these tags: this network's addresses and the tags, nothing else.
fn announcement(data: &EndpointData, mut tags: Vec<[u8; TAG_LEN]>) -> EndpointData {
    tags.sort_unstable();
    tags.dedup();
    tags.truncate(MAX_TAGS);
    let text: Vec<String> = tags.iter().map(|t| BASE32_NOPAD.encode(t).to_ascii_lowercase()).collect();
    let mut out = EndpointData::new(Vec::new());
    out.add_ip_addrs(data.ip_addrs().copied().filter(|a| on_this_network(a.ip())).collect::<Vec<_>>());
    out.set_user_data(Some(text.join(" ").parse::<UserData>().expect("MAX_TAGS tags fit")));
    out
}

/// The tags in someone's announcement; anything that isn't one is skipped.
fn read_tags(data: &EndpointData) -> Vec<[u8; TAG_LEN]> {
    let Some(text) = data.user_data() else { return Vec::new() };
    let text: &str = text.as_ref();
    text.split_whitespace()
        .take(MAX_TAGS)
        .filter_map(|word| BASE32_NOPAD.decode(word.to_ascii_uppercase().as_bytes()).ok()?.try_into().ok())
        .collect()
}

impl LocalNetwork {
    /// Starts listening, announcing nothing. Must run inside a tokio runtime.
    pub fn start(endpoint: EndpointId) -> Result<Self, AddressLookupBuilderError> {
        let runtime = tokio::runtime::Handle::current();
        let heard = Arc::default();
        let state = Mutex::new(Self::spawn(&runtime, None, &heard)?);
        Ok(Self(Arc::new(Inner { endpoint, runtime, state, heard })))
    }

    /// Starts mDNS: announcing as `endpoint`, or only listening (under a throwaway id) for `None`.
    fn spawn(
        runtime: &tokio::runtime::Handle,
        endpoint: Option<EndpointId>,
        heard: &Arc<Mutex<HashMap<EndpointId, Heard>>>,
    ) -> Result<State, AddressLookupBuilderError> {
        let _inside = runtime.enter();
        let id = endpoint.unwrap_or_else(|| SecretKey::generate().public());
        let mdns = MdnsAddressLookup::builder().advertise(endpoint.is_some()).build(id)?;
        let (events_from, heard) = (mdns.clone(), heard.clone());
        let listener = runtime.spawn(async move {
            let mut events = events_from.subscribe().await;
            // Only the state keeps mDNS running: dropping it ends these events.
            drop(events_from);
            while let Some(event) = events.next().await {
                let mut heard = heard.lock().unwrap_or_else(|p| p.into_inner());
                match event {
                    DiscoveryEvent::Discovered { endpoint_info, .. } => {
                        let addrs = endpoint_info.data.ip_addrs().copied().collect();
                        let tags = read_tags(&endpoint_info.data);
                        heard.insert(endpoint_info.endpoint_id, Heard { tags, addrs });
                    }
                    DiscoveryEvent::Expired { endpoint_id } => {
                        heard.remove(&endpoint_id);
                    }
                    _ => {}
                }
            }
        });
        Ok(State { mdns, listener, announced: None })
    }

    /// Announces `data` (this network's addresses only) with these tags, or announces nothing
    /// when there are no tags (no Trusted contact) or no addresses yet.
    pub(crate) fn announce(&self, data: Option<&EndpointData>, tags: Vec<[u8; TAG_LEN]>) {
        let mut state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        let wanted = data.filter(|_| !tags.is_empty()).map(|data| announcement(data, tags));
        if wanted == state.announced {
            return;
        }
        // Start and stop by replacing mDNS: it never takes back an announced attribute, and
        // a listener must not carry the endpoint id at all.
        let start = |endpoint| Self::spawn(&self.0.runtime, endpoint, &self.0.heard);
        match (&wanted, state.announced.is_some()) {
            (None, _) => match start(None) {
                Ok(listening) => *state = listening,
                Err(e) => {
                    // Stopping matters more than listening: announce nothing at all.
                    tracing::warn!("local network: could not restart listening: {e:?}");
                    state.mdns.publish(&EndpointData::new(Vec::new()));
                    state.listener.abort();
                }
            },
            (Some(_), false) => match start(Some(self.0.endpoint)) {
                Ok(announcing) => *state = announcing,
                Err(e) => return tracing::warn!("local network: could not start announcing: {e:?}"),
            },
            (Some(_), true) => {}
        }
        if let Some(announced) = &wanted {
            state.mdns.publish(announced);
        }
        state.announced = wanted;
    }

    /// Whether this device is announcing itself now (it has a Trusted contact).
    pub fn is_announcing(&self) -> bool {
        self.0.state.lock().unwrap_or_else(|p| p.into_inner()).announced.is_some()
    }

    /// A device heard on this network that carries the tag one of `slots` (a contact's incoming
    /// slots) would make for it: its endpoint id and the addresses it announced.
    pub(crate) fn find(&self, slots: &[Slot]) -> Option<(EndpointId, Vec<SocketAddr>)> {
        let heard = self.0.heard.lock().unwrap_or_else(|p| p.into_inner());
        heard.iter().find_map(|(endpoint, h)| {
            let ours = slots.iter().any(|slot| h.tags.contains(&slot.local_tag(endpoint)));
            ours.then(|| (*endpoint, h.addrs.clone()))
        })
    }
}

/// Puts a device heard on this network together with the newest record from the boards. The
/// device heard now wins: its local addresses go first, and a record for another (older)
/// endpoint id is set aside.
pub(crate) fn merge(remote: Option<Record>, local: Option<(EndpointId, Vec<SocketAddr>)>, now: u64) -> Option<Record> {
    let Some((endpoint, addrs)) = local else { return remote };
    match remote {
        Some(mut record) if record.endpoint == Some(endpoint) => {
            record.direct.retain(|a| !addrs.contains(a));
            record.direct.splice(0..0, addrs);
            Some(record)
        }
        _ => Some(Record { published: now, endpoint: Some(endpoint), relays: Vec::new(), direct: addrs, onion: None, knock: None }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(addrs: &[&str]) -> EndpointData {
        let mut data = EndpointData::new(Vec::new());
        data.add_relay_url("https://relay.example/".parse().expect("url"));
        data.add_ip_addrs(addrs.iter().map(|a| a.parse().expect("address")).collect::<Vec<SocketAddr>>());
        data
    }

    #[test]
    fn only_this_networks_addresses_and_the_tags_go_out() {
        let all = ["192.168.1.20:1", "10.0.0.5:2", "172.16.3.4:3", "169.254.1.1:4", "127.0.0.1:5", "[fe80::1]:6", "[fd00::7]:7", "[::1]:8"];
        let public = ["203.0.113.7:9", "[2001:db8::1]:10", "100.64.0.1:11", "8.8.8.8:12"];
        let out = announcement(&data(&[&all[..], &public[..]].concat()), vec![[1; TAG_LEN]]);
        let kept: Vec<String> = out.ip_addrs().map(ToString::to_string).collect();
        assert_eq!(kept.len(), all.len(), "{kept:?}");
        assert!(public.iter().all(|p| !kept.contains(&p.to_string())), "{kept:?}");
        assert_eq!(out.relay_urls().count(), 0, "no relay");
        assert_eq!(read_tags(&out), vec![[1; TAG_LEN]]);
    }

    #[test]
    fn as_many_tags_as_fit_round_trip() {
        let tags: Vec<[u8; TAG_LEN]> = (0..40u8).map(|i| [i.wrapping_mul(37); TAG_LEN]).collect();
        let out = announcement(&data(&["192.168.1.20:1"]), tags.clone());
        let mut expected = tags;
        expected.sort_unstable();
        expected.truncate(MAX_TAGS);
        assert_eq!(read_tags(&out), expected);
        // Junk in someone else's announcement is skipped, not misread.
        let mut junk = EndpointData::new(Vec::new());
        junk.set_user_data(Some("hello aaaaaaaaaaaaa! mfrggzdfmztwq".parse().expect("user data")));
        assert_eq!(read_tags(&junk), vec![*b"abcdefgh"]);
    }

    #[test]
    fn tags_are_per_pair_direction_day_and_endpoint() {
        let (a, b) = (SecretKey::from_bytes(&[1; 32]).public(), SecretKey::from_bytes(&[2; 32]).public());
        let endpoint = SecretKey::from_bytes(&[3; 32]).public();
        let tag = Slot::outgoing(&[9; 32], &a, &b, 100).local_tag(&endpoint);
        assert_eq!(tag, Slot::incoming(&[9; 32], &b, &a, 100).local_tag(&endpoint), "the contact makes the same");
        for other in [
            Slot::outgoing(&[9; 32], &b, &a, 100).local_tag(&endpoint),
            Slot::outgoing(&[9; 32], &a, &b, 101).local_tag(&endpoint),
            Slot::outgoing(&[8; 32], &a, &b, 100).local_tag(&endpoint),
            Slot::outgoing(&[9; 32], &a, &b, 100).local_tag(&a),
        ] {
            assert_ne!(tag, other);
        }
    }

    #[test]
    fn a_device_heard_now_comes_first() {
        let endpoint = SecretKey::from_bytes(&[3; 32]).public();
        let lan: SocketAddr = "192.168.1.20:1".parse().expect("address");
        let public: SocketAddr = "203.0.113.7:9".parse().expect("address");
        let record = Record { published: 5, endpoint: Some(endpoint), relays: vec![], direct: vec![public, lan], onion: None, knock: None };
        let merged = merge(Some(record.clone()), Some((endpoint, vec![lan])), 9).expect("merged");
        assert_eq!(merged.direct, vec![lan, public]);
        // A record for yesterday's endpoint id gives way to the device heard now.
        let other = SecretKey::from_bytes(&[4; 32]).public();
        let merged = merge(Some(record.clone()), Some((other, vec![lan])), 9).expect("merged");
        assert_eq!((merged.endpoint, merged.direct, merged.published), (Some(other), vec![lan], 9));
        assert_eq!(merge(Some(record.clone()), None, 9), Some(record));
        assert_eq!(merge(None, None, 9), None);
    }
}
