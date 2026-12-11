//! Reaching Tor where it is blocked (item 51): each side's Tor tries plain Tor, then WebTunnel,
//! then Snowflake ([`start_first`] over [`ladder`], as [`bloop_net::Tor::reach`] does with Arti),
//! while its endpoint is already up and waiting ([`tor_starting`]). Nobody picks a bridge; a file
//! still arrives. The censored network and the Tor network are in-process stand-ins
//! (`common/fake_tor.rs`); that a running Arti client takes each way's settings is tested in
//! `src/tor.rs`, and the real network in `tests/tor.rs`.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{KnownPaths, Outbox, RacerConfig, Route, TorAccess, TorPaths, TorReady, connect_racing, tor_starting, watch_routes};
use common::censor::{Censor, reach_tor};
use common::fake_tor::{FakeTor, addr_of, cut_off, send_one, used};
use iroh::Endpoint;

use TorAccess::{Plain, Snowflake, WebTunnel};

const LIMIT: Duration = Duration::from_secs(60);

/// Brings one side's Tor up through `censor` (see [`reach_tor`]). Returns the way that worked.
async fn come_up(
    censor: Arc<Censor>,
    net: Arc<FakeTor>,
    hide_tor_use: bool,
    ready: TorReady,
    service: Option<([u8; 32], TorPaths)>,
) -> TorAccess {
    reach_tor(censor, net, hide_tor_use, ready, service).await.expect("Tor comes up some way")
}

/// The owner's endpoint (onion id `id`) and a contact's, both cut off from UDP and relays, each
/// with Tor still starting; and the handles that finish starting it.
async fn pair(id: [u8; 32]) -> ((Endpoint, TorPaths, TorReady), (Endpoint, TorPaths, TorReady)) {
    let (dialer, owner_ready) = tor_starting();
    let owner_tor = TorPaths::new(Arc::new(dialer), Some(id));
    let owner = cut_off(owner_tor.clone()).await;
    let (dialer, contact_ready) = tor_starting();
    let contact_tor = TorPaths::new(Arc::new(dialer), None);
    let contact = cut_off(contact_tor.clone()).await;
    ((owner, owner_tor, owner_ready), (contact, contact_tor, contact_ready))
}

/// Connects the contact to the owner with the racer (no route chosen), sends a file and checks
/// it, and that the racer carried it on Tor.
async fn send_over_tor(owner: &Endpoint, contact: &Endpoint, contact_tor: &TorPaths, id: [u8; 32]) {
    let outbox = Outbox::new(owner.clone());
    let addr = addr_of(owner, id);
    let config = RacerConfig { tor_after: Duration::from_millis(500), ..RacerConfig::trusted() };
    let probe = connect_racing(contact, addr.clone(), contact_tor, config.clone(), KnownPaths::default()).await.expect("connects over Tor");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let watch = tokio::spawn({
        let (probe, seen) = (probe.clone(), seen.clone());
        async move { watch_routes(&probe, config, &KnownPaths::default(), |action| seen.lock().unwrap().push(action)).await }
    });
    send_one(&outbox, contact, &addr, "through a bridge.bin", 1_000_000).await;
    while used(&seen).is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(used(&seen).last(), Some(&Route::Tor), "the racer carries it on Tor");
    probe.close(0u32.into(), b"done");
    watch.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn with_plain_tor_blocked_each_side_moves_to_a_bridge_by_itself_and_a_file_arrives() {
    tokio::time::timeout(LIMIT, async {
        let net = Arc::new(FakeTor::default());
        let ((owner, owner_tor, owner_ready), (contact, contact_tor, contact_ready)) = pair([7; 32]).await;
        // The owner's network blocks plain Tor; the contact's blocks WebTunnel too.
        let (owner_net, contact_net) = (Censor::blocking(&[Plain]), Censor::blocking(&[Plain, WebTunnel]));
        let owner_up = tokio::spawn(come_up(Arc::clone(&owner_net), Arc::clone(&net), false, owner_ready, Some(([7; 32], owner_tor))));
        let contact_up = tokio::spawn(come_up(Arc::clone(&contact_net), Arc::clone(&net), false, contact_ready, None));

        // The contact connects at once; the racer opens Tor, whose dial waits until a bridge is up.
        send_over_tor(&owner, &contact, &contact_tor, [7; 32]).await;

        assert_eq!(owner_up.await.unwrap(), WebTunnel);
        assert_eq!(contact_up.await.unwrap(), Snowflake);
        assert_eq!(owner_net.asked(), [Plain, WebTunnel], "plain first, then the first bridge");
        assert_eq!(contact_net.asked(), [Plain, WebTunnel, Snowflake]);
        tokio::join!(owner.close(), contact.close());
    })
    .await
    .expect("in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn always_hide_tor_use_never_tries_plain_tor() {
    tokio::time::timeout(LIMIT, async {
        let net = Arc::new(FakeTor::default());
        let ((owner, owner_tor, owner_ready), (contact, contact_tor, contact_ready)) = pair([8; 32]).await;
        // Nothing is blocked, and still plain Tor is never tried.
        let (owner_net, contact_net) = (Censor::blocking(&[]), Censor::blocking(&[]));
        let owner_up = tokio::spawn(come_up(Arc::clone(&owner_net), Arc::clone(&net), true, owner_ready, Some(([8; 32], owner_tor))));
        assert_eq!(owner_up.await.unwrap(), WebTunnel);
        let contact_up = tokio::spawn(come_up(Arc::clone(&contact_net), Arc::clone(&net), true, contact_ready, None));

        send_over_tor(&owner, &contact, &contact_tor, [8; 32]).await;

        assert_eq!(contact_up.await.unwrap(), WebTunnel);
        assert_eq!(owner_net.asked(), [WebTunnel]);
        assert_eq!(contact_net.asked(), [WebTunnel]);
        tokio::join!(owner.close(), contact.close());
    })
    .await
    .expect("in time");
}
