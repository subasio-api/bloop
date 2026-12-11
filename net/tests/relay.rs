//! Relay first, then a direct path (item 42), against a local iroh relay: a connection given only
//! the relay starts there and moves to the direct path once hole punching works; with UDP off
//! (no IP transport) a whole offer still arrives over the relay, and the racer's hook is told
//! to start Tor because no direct path ever came.

mod common;

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{ALPN, Action, KnownPaths, Meter, Outbox, RacerConfig, Route, SendStatus, builder, fetch, watch_routes};
use common::TempDir;
use iroh::endpoint::PortmapperConfig;
use iroh::tls::CaTlsConfig;
use iroh::{Endpoint, EndpointAddr, RelayMap, RelayMode};

const LIMIT: Duration = Duration::from_secs(60);

/// An endpoint whose only relay is the local test relay (its certificate is self-signed). With
/// `udp`, it also listens on loopback; without, the relay is its only way out.
async fn bind(relays: &RelayMap, udp: bool) -> Endpoint {
    let builder = builder(RelayMode::Custom(relays.clone()))
        .ca_tls_config(CaTlsConfig::insecure_skip_verify())
        .portmapper_config(PortmapperConfig::Disabled)
        .clear_ip_transports();
    let builder = if udp { builder.bind_addr("127.0.0.1:0").expect("loopback address") } else { builder };
    let endpoint = builder.bind().await.expect("endpoint binds");
    tokio::time::timeout(LIMIT, endpoint.online()).await.expect("reaches the relay");
    endpoint
}

/// Records the racer's actions.
fn recorder() -> (Arc<Mutex<Vec<Action>>>, impl FnMut(Action)) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let into = seen.clone();
    (seen, move |action| into.lock().unwrap().push(action))
}

fn used(seen: &Mutex<Vec<Action>>) -> Vec<Route> {
    seen.lock().unwrap().iter().filter_map(|action| if let Action::Use(route) = action { Some(*route) } else { None }).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_relayed_connection_becomes_direct() {
    tokio::time::timeout(LIMIT, async {
        let (relays, relay_url, _server) = iroh::test_utils::run_relay_server().await.unwrap();
        let (a, b) = (bind(&relays, true).await, bind(&relays, true).await);
        let accept = {
            let b = b.clone();
            tokio::spawn(async move { b.accept().await.expect("incoming").await.expect("accepted") })
        };
        // Only b's relay: no IP address to start with.
        let conn = a.connect(EndpointAddr::new(b.id()).with_relay_url(relay_url), ALPN).await.expect("connects");
        let _held = accept.await.unwrap();

        let (seen, hook) = recorder();
        let watch = tokio::spawn({
            let conn = conn.clone();
            async move { watch_routes(&conn, RacerConfig::trusted(), &KnownPaths::default(), hook).await }
        });
        while !used(&seen).last().is_some_and(|route| route.is_direct()) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let used = used(&seen);
        assert_eq!(used[0], Route::PublicRelay, "started on the relay: {used:?}");
        assert_eq!(used.last(), Some(&Route::Local), "then direct over loopback: {used:?}");
        assert!(conn.paths().iter().any(|path| path.is_ip() && path.is_selected()), "iroh carries it directly too");

        conn.close(0u32.into(), b"done");
        tokio::time::timeout(Duration::from_secs(5), watch).await.expect("the watch ends with the connection").unwrap();
        tokio::join!(a.close(), b.close());
    })
    .await
    .expect("in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn with_udp_off_a_file_arrives_over_the_relay_and_tor_is_asked_for() {
    tokio::time::timeout(LIMIT, async {
        let (relays, _url, _server) = iroh::test_utils::run_relay_server().await.unwrap();
        let (src, dst) = (TempDir::new("relay-src"), TempDir::new("relay-dst"));
        let file = src.path().join("over the relay.bin");
        let data: Vec<u8> = (0..5_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        fs::write(&file, &data).unwrap();

        let (sender, receiver) = (bind(&relays, false).await, bind(&relays, false).await);
        let outbox = Outbox::new(sender.clone());
        let mut offered = outbox.offer(&[file], 2).unwrap();
        assert!(offered.ticket.addr.ip_addrs().next().is_none(), "the ticket has only the relay");

        // Watch the receiver's side of a connection while the file comes.
        let (seen, hook) = recorder();
        let config = RacerConfig { tor_after: Duration::from_millis(300), ..RacerConfig::trusted() };
        let probe = receiver.connect(offered.ticket.addr.clone(), ALPN).await.expect("connects over the relay");
        let watch = tokio::spawn({
            let probe = probe.clone();
            async move { watch_routes(&probe, config, &KnownPaths::default(), hook).await }
        });
        let saved = fetch(&receiver, &offered.ticket, dst.path(), &Meter::new()).await.expect("fetched");
        assert_eq!(saved.len(), 1);
        assert_eq!(fs::read(dst.path().join("over the relay.bin")).unwrap(), data);
        offered.status.wait_for(|now| *now == SendStatus::Sent { files: 1 }).await.unwrap();

        while !seen.lock().unwrap().contains(&Action::Start(Route::Tor)) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(used(&seen), [Route::PublicRelay], "only ever the relay");
        probe.close(0u32.into(), b"done");
        watch.await.unwrap();
        drop(outbox);
        tokio::join!(sender.close(), receiver.close());
    })
    .await
    .expect("in time");
}

