//! How a browser joins Bloop.
//!
//! Relay names are listed with the final dot of a full DNS name
//! (`relay.example.org.`). Safari does not match that dot with the relay's
//! certificate and refuses the connection, so a browser opens every relay by
//! the same name without it. Everyone else keeps the listed form: to a computer
//! the other one would look like a second relay, and a relay sets a device's
//! first connection aside when the same device connects again.
use crate::routes::{Home, bloop_relays, listed_relay, public_relays};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayUrl, TransportAddr,
    address_lookup::{
        AddrFilter, AddressLookup, AddressLookupBuilder, AddressLookupBuilderError, EndpointData,
        EndpointInfo, Error, Item, PkarrPublisher, PkarrResolver,
    },
    endpoint::{Builder, RelayMode, presets},
};
use n0_future::{StreamExt as _, boxed::BoxStream};
use std::borrow::Cow;
use url::{Host, Url};

/// The same address with one final dot taken off its name. Everything else,
/// and every name without the dot, stays as it is.
pub fn browser_url(mut url: Url) -> Url {
    let plain = match url.host() {
        Some(Host::Domain(name)) => name.strip_suffix('.').map(str::to_owned),
        _ => None,
    };
    if let Some(plain) = plain.filter(|p| !p.is_empty() && !p.ends_with('.')) {
        let _ = url.set_host(Some(&plain));
    }
    url
}
/// A relay the way a browser opens it.
pub fn browser_relay(relay: &RelayUrl) -> RelayUrl {
    browser_url(relay.clone().into()).into()
}
fn browser_addr(addr: TransportAddr) -> TransportAddr {
    match addr {
        TransportAddr::Relay(r) => TransportAddr::Relay(browser_relay(&r)),
        other => other,
    }
}
/// A device's address the way a browser dials it.
pub fn browser_address(mut addr: EndpointAddr) -> EndpointAddr {
    addr.addrs = addr.addrs.into_iter().map(browser_addr).collect();
    addr
}
/// An endpoint for a browser, waiting on the relays of `home`. The address
/// lookup service hears the listed names from it, like from any other device,
/// and what it answers is dialed by browser names.
pub fn browser_endpoint(home: Home) -> Builder {
    let relays: Vec<RelayUrl> = match home {
        Home::None => vec![],
        Home::Own => bloop_relays().to_vec(),
        Home::Public | Home::Fallback => iroh::endpoint::default_relay_mode().relay_map().urls(),
    };
    Endpoint::builder(presets::N0)
        .relay_mode(RelayMode::custom(relays.iter().map(browser_relay)))
        .clear_address_lookup()
        .address_lookup(PkarrPublisher::n0_dns())
        .address_lookup(BrowserLookupBuilder)
        .addr_filter(listed_names())
}
/// Every relay a Bloop device can be waiting on, the way a browser dials them.
pub fn browser_relays() -> Vec<TransportAddr> {
    public_relays().into_iter().map(browser_addr).collect()
}
fn listed_names() -> AddrFilter {
    AddrFilter::new(|addrs| {
        let listed = addrs.iter().map(|a| match a {
            TransportAddr::Relay(r) => {
                TransportAddr::Relay(listed_relay(r).unwrap_or_else(|| r.clone()))
            }
            other => other.clone(),
        });
        Cow::Owned(listed.collect())
    })
}
/// An address lookup whose answers name relays the way browsers open them.
#[derive(Debug)]
struct BrowserLookup<T>(T);
/// Makes one when the endpoint starts.
#[derive(Debug)]
struct BrowserLookupBuilder;
impl AddressLookupBuilder for BrowserLookupBuilder {
    fn into_address_lookup(
        self,
        endpoint: &Endpoint,
    ) -> Result<impl AddressLookup, AddressLookupBuilderError> {
        Ok(BrowserLookup(
            PkarrResolver::n0_dns().into_address_lookup(endpoint)?,
        ))
    }
}
impl<T: AddressLookup> AddressLookup for BrowserLookup<T> {
    fn publish(&self, data: &EndpointData) {
        self.0.publish(data);
    }
    fn resolve(&self, id: EndpointId) -> Option<BoxStream<Result<Item, Error>>> {
        let found = self.0.resolve(id)?;
        Some(Box::pin(found.map(|item| item.map(browser_item))))
    }
}
fn browser_item(item: Item) -> Item {
    let info = item.endpoint_info();
    let mut data = EndpointData::new(info.addrs().cloned().map(browser_addr).collect());
    data.set_user_data(item.user_data());
    Item::new(
        EndpointInfo::from_parts(item.endpoint_id(), data),
        item.provenance(),
        item.last_updated(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::{device_code, parse_device};

    #[test]
    fn browser_names_lose_the_final_dot_and_nothing_else() {
        for (given, opened) in [
            (
                "wss://use1-1.relay.n0.iroh.link./relay",
                "wss://use1-1.relay.n0.iroh.link/relay",
            ),
            ("https://relay.example.org./", "https://relay.example.org/"),
            (
                "https://relay.example.org.:8443/base/relay?a=b.",
                "https://relay.example.org:8443/base/relay?a=b.",
            ),
            (
                "wss://relay.example.org/relay",
                "wss://relay.example.org/relay",
            ),
            (
                "https://192.0.2.7:3340/relay",
                "https://192.0.2.7:3340/relay",
            ),
            (
                "wss://[2001:db8::1]:3340/relay",
                "wss://[2001:db8::1]:3340/relay",
            ),
            ("http://localhost:3340/", "http://localhost:3340/"),
        ] {
            assert_eq!(browser_url(given.parse().unwrap()).as_str(), opened);
            assert_eq!(browser_url(opened.parse().unwrap()).as_str(), opened);
        }
    }

    #[test]
    fn a_phone_dials_the_computers_dotted_code_and_answers_in_kind() {
        let id = iroh::SecretKey::from_bytes(&[7; 32]).public();
        let mut computer = EndpointAddr::new(id).with_ip_addr("198.51.100.7:4567".parse().unwrap());
        computer.addrs.extend(public_relays());
        let code = device_code(&computer);
        assert!(code.contains("iroh.link./"), "{code}");
        let mut dialed = parse_device(&code).unwrap();
        dialed.addrs.extend(public_relays());
        let dialed = browser_address(dialed);
        // Each relay once, by its browser name, and the direct address as it was.
        let relays: Vec<_> = dialed
            .relay_urls()
            .cloned()
            .map(TransportAddr::Relay)
            .collect();
        assert_eq!(relays.len(), public_relays().len());
        assert!(relays.iter().all(|r| browser_relays().contains(r)));
        assert!(!format!("{relays:?}").contains("link./"), "{relays:?}");
        assert_eq!(dialed.ip_addrs().count(), 1);
        // The phone's own code comes out exactly as the computer writes it.
        assert_eq!(device_code(&dialed), code);
    }

    #[derive(Debug)]
    struct Told(EndpointData);
    impl AddressLookup for Told {
        fn resolve(&self, id: EndpointId) -> Option<BoxStream<Result<Item, Error>>> {
            let info = EndpointInfo::from_parts(id, self.0.clone());
            let item = Item::new(info, "test", Some(5));
            Some(Box::pin(n0_future::stream::once(Ok(item))))
        }
    }
    #[tokio::test]
    async fn the_lookup_service_hears_listed_names_and_answers_in_browser_names() {
        let listed = EndpointData::new(public_relays()).with_user_data("mine".parse().unwrap());
        let id = iroh::SecretKey::from_bytes(&[7; 32]).public();
        let mut found = BrowserLookup(Told(listed)).resolve(id).unwrap();
        let item = found.next().await.unwrap().unwrap();
        let mut answered: Vec<_> = item.endpoint_info().addrs().cloned().collect();
        let mut wanted = browser_relays();
        answered.sort();
        wanted.sort();
        assert_eq!(answered, wanted);
        assert_eq!(item.user_data().unwrap().to_string(), "mine");
        assert_eq!((item.provenance(), item.last_updated()), ("test", Some(5)));
        // The other way: what a browser publishes is what computers know.
        assert_eq!(*listed_names().apply(&browser_relays()), public_relays());
    }
}
