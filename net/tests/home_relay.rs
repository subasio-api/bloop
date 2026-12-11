//! The home relay serves only its owner's contacts and is preferred to n0's relays (item 48).
//!
//! Two relays run on loopback: the home relay on 127.0.0.1, and a stand-in for n0's public relays
//! on 127.0.0.2 (another address, since pins are by address). Every endpoint has UDP off, so
//! relays are its only way out. The owner sits on its own home relay; the contact's endpoint sits
//! on the public one, so its connection to the owner goes through whichever relay the owner's
//! address names, and the path racer, told only which relay URLs are home relays, says which
//! route carries it.

mod common;

use std::collections::HashMap;
use std::fs;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{
    ALPN, Action, Admitted, KnownPaths, HomeRelay, Meter, Outbox, RacerConfig, RelayCert, Route, SendStatus, builder, fetch, relay_trust,
    watch_routes,
};
use common::TempDir;
use iroh::endpoint::PortmapperConfig;
use iroh::{Endpoint, RelayMode, RelayUrl, SecretKey};

const LIMIT: Duration = Duration::from_secs(60);

/// Long enough for a relay on loopback to carry a handshake many times over.
const CONNECT: Duration = Duration::from_secs(5);

struct Relays {
    home: HomeRelay,
    home_url: RelayUrl,
    /// Who the home relay serves: set by each test.
    admitted: Admitted,
    public: HomeRelay,
    public_url: RelayUrl,
    /// The public stand-in serves everyone the tests make.
    everyone: Admitted,
}

impl Relays {
    async fn start() -> Self {
        let (admitted, everyone) = (Admitted::default(), Admitted::default());
        let home = HomeRelay::start(&RelayCert::generate().unwrap(), addr("127.0.0.1"), false, admitted.clone()).await.unwrap();
        let public = HomeRelay::start(&RelayCert::generate().unwrap(), addr("127.0.0.2"), false, everyone.clone()).await.unwrap();
        let (home_url, public_url) = (url_of(&home), url_of(&public));
        Self { home, home_url, admitted, public, public_url, everyone }
    }

    /// An endpoint with `key` whose only relay is `relay`, trusting both relays by their pins.
    async fn endpoint(&self, key: SecretKey, relay: &RelayUrl) -> Endpoint {
        self.everyone.insert(key.public());
        let pins = HashMap::from([
            ("127.0.0.1".parse().unwrap(), self.home.pin()),
            ("127.0.0.2".parse().unwrap(), self.public.pin()),
        ]);
        let endpoint = builder(RelayMode::custom([relay.clone()]))
            .secret_key(key)
            .ca_tls_config(relay_trust(pins))
            .portmapper_config(PortmapperConfig::Disabled)
            .clear_ip_transports()
            .bind()
            .await
            .expect("endpoint binds");
        tokio::time::timeout(LIMIT, endpoint.online()).await.expect("reaches its relay");
        endpoint
    }

    async fn stop(self) {
        self.home.stop().await.unwrap();
        self.public.stop().await.unwrap();
    }
}

fn addr(ip: &str) -> SocketAddr {
    SocketAddr::new(ip.parse().unwrap(), 0)
}

fn url_of(relay: &HomeRelay) -> RelayUrl {
    format!("https://{}/", relay.local_addr()).parse().unwrap()
}

fn used(seen: &Mutex<Vec<Action>>) -> Vec<Route> {
    seen.lock().unwrap().iter().filter_map(|action| if let Action::Use(route) = action { Some(*route) } else { None }).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_goes_through_the_home_relay_and_the_racer_picks_it() {
    tokio::time::timeout(LIMIT, async {
        let relays = Relays::start().await;
        let (owner_key, contact_key) = (SecretKey::generate(), SecretKey::generate());
        relays.admitted.set([owner_key.public(), contact_key.public()]);
        let owner = relays.endpoint(owner_key, &relays.home_url).await;
        let contact = relays.endpoint(contact_key, &relays.public_url).await;

        let (src, dst) = (TempDir::new("home-relay-src"), TempDir::new("home-relay-dst"));
        let file = src.path().join("through the home relay.bin");
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        fs::write(&file, &data).unwrap();
        let outbox = Outbox::new(owner.clone());
        let mut offered = outbox.offer(&[file], 2).unwrap();
        assert_eq!(offered.ticket.addr.relay_urls().collect::<Vec<_>>(), [&relays.home_url], "the owner is reached at home");
        assert!(offered.ticket.addr.ip_addrs().next().is_none(), "no IP path to take instead");

        // The racer is told only which relay is a home relay; no route is chosen for it.
        let seen = Arc::new(Mutex::new(Vec::new()));
        let probe = contact.connect(offered.ticket.addr.clone(), ALPN).await.expect("connects through the home relay");
        let watch = tokio::spawn({
            let (probe, seen, homes) = (probe.clone(), seen.clone(), KnownPaths::homes(vec![relays.home_url.clone()]));
            async move { watch_routes(&probe, RacerConfig::trusted(), &homes, |action| seen.lock().unwrap().push(action)).await }
        });
        let saved = fetch(&contact, &offered.ticket, dst.path(), &Meter::new()).await.expect("fetched");
        assert_eq!(saved.len(), 1);
        assert_eq!(fs::read(dst.path().join("through the home relay.bin")).unwrap(), data);
        offered.status.wait_for(|now| *now == SendStatus::Sent { files: 1 }).await.unwrap();

        while used(&seen).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let used = used(&seen);
        assert_eq!(used.last(), Some(&Route::HomeRelay), "the racer carries it on the home relay: {used:?}");

        probe.close(0u32.into(), b"done");
        watch.await.unwrap();
        drop(outbox);
        tokio::join!(owner.close(), contact.close());
        relays.stop().await;
    })
    .await
    .expect("in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stranger_is_refused_while_a_contact_gets_through() {
    tokio::time::timeout(LIMIT, async {
        let relays = Relays::start().await;
        let (owner_key, contact_key) = (SecretKey::generate(), SecretKey::generate());
        relays.admitted.set([owner_key.public(), contact_key.public()]);
        let owner = relays.endpoint(owner_key, &relays.home_url).await;
        let accept = {
            let owner = owner.clone();
            tokio::spawn(async move {
                while let Some(incoming) = owner.accept().await {
                    if let Ok(connection) = incoming.await {
                        connection.closed().await;
                    }
                }
            })
        };
        let at_home = owner.addr();
        assert_eq!(at_home.relay_urls().collect::<Vec<_>>(), [&relays.home_url]);

        // On n0's stand-in, with the owner's address and the home relay's pin, like the contact.
        let stranger = relays.endpoint(SecretKey::generate(), &relays.public_url).await;
        let tried = tokio::time::timeout(CONNECT, stranger.connect(at_home.clone(), ALPN)).await;
        assert!(!matches!(tried, Ok(Ok(_))), "the home relay carries nothing for a stranger");

        let contact = relays.endpoint(contact_key, &relays.public_url).await;
        let reached = tokio::time::timeout(CONNECT, contact.connect(at_home, ALPN)).await;
        let reached = reached.expect("in time").expect("the contact gets through");
        reached.close(0u32.into(), b"done");

        tokio::join!(owner.close(), stranger.close(), contact.close());
        accept.abort();
        relays.stop().await;
    })
    .await
    .expect("in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn admitting_follows_the_set() {
    let admitted = Admitted::default();
    let (a, b) = (SecretKey::generate().public(), SecretKey::generate().public());
    assert!(!admitted.contains(&a), "nobody until told");
    admitted.insert(a);
    assert!(admitted.contains(&a) && !admitted.contains(&b));
    admitted.set([b]);
    assert!(!admitted.contains(&a) && admitted.contains(&b), "a new day's ids replace the old ones");
}
