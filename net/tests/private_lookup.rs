//! Private mode for discovery (item 50): records go to Nostr through Tor only, no DHT and no
//! local network, and hold no relay or IP address even for a Trusted contact.
//!
//! The stand-in for Tor's exits opens every stream to the live local relay, while the relay URL
//! the lookups are given names a dead port: a record can only be stored and found if every
//! connection went through the stand-in.

mod common;

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{NostrRelays, OnionLink, OutDialer, Record, RendezvousLookup, TOR_TRANSPORT_ID, Trust};
use common::nostr_relay::{RelayState, identity, pair, start_relay};
use futures_util::StreamExt;
use iroh::address_lookup::{AddressLookup, EndpointData};
use iroh::{RelayUrl, SecretKey, TransportAddr};
use tokio::net::{TcpListener, TcpStream};

const LIMIT: Duration = Duration::from_secs(60);

/// A real v3 onion address (any valid one will do).
const ONION: &str = "duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion";

/// Every stream goes to `relay`, whatever was asked for; what was asked for is written down.
struct FakeExit {
    relay: SocketAddr,
    asked: Mutex<Vec<(String, u16)>>,
}

impl OutDialer for FakeExit {
    fn connect_out(&self, host: String, port: u16) -> Pin<Box<dyn Future<Output = io::Result<Box<dyn OnionLink>>> + Send>> {
        self.asked.lock().unwrap().push((host, port));
        let relay = self.relay;
        Box::pin(async move { Ok(Box::new(TcpStream::connect(relay).await?) as Box<dyn OnionLink>) })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn private_mode_publishes_and_finds_through_tor_only() {
    tokio::time::timeout(LIMIT, async {
        let state = Arc::new(Mutex::new(RelayState::default()));
        let live: SocketAddr = start_relay(state.clone()).await.trim_start_matches("ws://").parse().unwrap();
        let dead = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap();
        let exit = Arc::new(FakeExit { relay: live, asked: Mutex::default() });
        let relays = NostrRelays::new([format!("ws://{dead}")]).unwrap();

        let (alice, bob) = (identity(), identity());
        let secret = pair(&alice, &bob);
        let alice_endpoint = SecretKey::generate().public();
        let alice_lookup = RendezvousLookup::private(relays.clone(), exit.clone(), alice.public(), alice_endpoint);
        let bob_lookup = RendezvousLookup::private(relays, exit.clone(), bob.public(), SecretKey::generate().public());
        assert!(alice_lookup.is_private());
        assert!(!format!("{alice_lookup:?}").contains("Dht"), "no DHT board: {alice_lookup:?}");
        // Even a Trusted contact is given nothing that leads to an IP address.
        alice_lookup.add_contact(bob.public(), secret, Trust::Trusted);
        bob_lookup.add_contact(alice.public(), secret, Trust::Trusted);
        alice_lookup.set_onion(Some(ONION.to_owned()));

        let address: SocketAddr = "203.0.113.7:41641".parse().unwrap();
        let mut data = EndpointData::new(Vec::new());
        data.add_relay_url("https://relay.home.example/".parse::<RelayUrl>().unwrap());
        data.add_ip_addrs(vec![address]);
        assert_eq!(alice_lookup.publish_now(&data).await.expect("stored through the exit"), 1);

        let record: Record = bob_lookup.find(&alice.public()).await.expect("found through the exit");
        assert_eq!(record.endpoint, Some(alice_endpoint));
        assert_eq!(record.onion.as_deref(), Some(ONION));
        assert!(record.direct.is_empty() && record.relays.is_empty(), "no IP address or relay: {record:?}");

        // iroh is answered with the onion service as a Tor transport address, and nothing else.
        let mut answers = bob_lookup.resolve(alice_endpoint).expect("Bob's lookup knows her endpoint");
        let item = answers.next().await.expect("an answer").expect("resolved");
        let addrs: Vec<TransportAddr> = item.endpoint_info().data.addrs().cloned().collect();
        assert_eq!(addrs.len(), 1, "{addrs:?}");
        assert!(matches!(&addrs[0], TransportAddr::Custom(c) if c.id() == TOR_TRANSPORT_ID && c.data().len() == 32), "{addrs:?}");

        let asked = exit.asked.lock().unwrap().clone();
        assert!(!asked.is_empty() && asked.iter().all(|(host, port)| *host == "127.0.0.1" && *port == dead.port()), "{asked:?}");
        assert!(state.lock().unwrap().received.iter().all(|text| !text.contains("203.0.113.7")));
    })
    .await
    .expect("in time");
}
