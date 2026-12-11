//! A Nearby link between two apps on loopback (standing for the Nearby network), with stand-ins
//! for the access point and the joiner's Wi-Fi: the host's code, joining and pairing, a file
//! over the link, and the joiner back on its old network once the link ends.

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{MemoryStore, Route, Vault, route_of};

use super::super::{AccessPoint, Credentials, NearbySwitch};
use super::*;
use crate::native::tests::{TempDir, app, names};

const LIMIT: Duration = Duration::from_secs(60);

struct Point;

impl AccessPoint for Point {
    fn start(&mut self, _: &Credentials) -> Result<(), String> {
        Ok(())
    }
    fn stop(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// The joiner's Wi-Fi: which network it is on.
struct Air(Arc<Mutex<Option<String>>>);

impl Station for Air {
    fn current(&mut self) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn join(&mut self, ssid: &str, _: &str) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(ssid.to_owned());
        Ok(())
    }
    fn rejoin(&mut self, profile: &str) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(profile.to_owned());
        Ok(())
    }
    fn forget(&mut self, ssid: &str) -> Result<(), String> {
        let mut on = self.0.lock().unwrap();
        if on.as_deref() == Some(ssid) {
            *on = None;
        }
        Ok(())
    }
}

/// A Nearby side with its own identity, on `air`, and the events it sent.
fn side(air: Arc<Mutex<Option<String>>>) -> (Arc<Nearby>, Arc<Mutex<Vec<NearbyEvent>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let vault = Arc::new(Vault::new(MemoryStore::default(), MemoryStore::default()));
    let identity: LoadIdentity = Box::new(move || IdentityKey::load_or_create(&vault).map_err(|e| e.to_string()));
    let station: MakeStation = Box::new(move || Box::new(Air(air.clone())));
    let emit: NearbyEmit = Arc::new(move |event| sink.lock().unwrap().push(event));
    let switch = Arc::new(NearbySwitch::new(Box::new(Point)));
    (Nearby::new(switch, station, identity, Listen::Loopback, emit), seen)
}

async fn until<T>(seen: &Mutex<Vec<NearbyEvent>>, pick: impl Fn(&NearbyEvent) -> Option<T>) -> T {
    loop {
        if let Some(found) = seen.lock().unwrap().iter().find_map(&pick) {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_over_the_nearby_link_then_back_on_the_old_network() {
    tokio::time::timeout(LIMIT, async {
        let joiner_air = Arc::new(Mutex::new(Some("eduroam".to_owned())));
        let (host, host_events) = side(Arc::new(Mutex::new(None)));
        let (joiner, joiner_events) = side(joiner_air.clone());

        let hosting = host.host().await.expect("hosting");
        assert_eq!(hosting.role, "hosting");
        let code = hosting.code.clone().expect("a join code");
        assert_eq!(host.host().await.unwrap().code, Some(code.clone()), "starting twice keeps the same code");
        assert!(joiner.join("BLOOPN1AAAA").await.is_err(), "a damaged code joins nothing");
        assert_eq!(joiner_air.lock().unwrap().as_deref(), Some("eduroam"), "and leaves the network alone");

        let joined = joiner.join(&code).await.expect("joined");
        assert_eq!((joined.role, joined.ssid.clone(), joined.previous.as_deref()), ("joined", hosting.ssid.clone(), Some("eduroam")));
        assert_eq!(joiner_air.lock().unwrap().clone(), hosting.ssid, "on the host's network now");
        let host_safety = until(&host_events, |e| match e {
            NearbyEvent::Linked { safety } => Some(safety.clone()),
            _ => None,
        })
        .await;
        assert_eq!(Some(host_safety), joined.safety, "both screens show the same number");

        // The host sends a file the person picked; the joiner is asked, accepts, and it arrives.
        let ((native_host, _), (native_joiner, received)) = (app(), app());
        let (src, dst) = (TempDir::new("nearby-src"), TempDir::new("nearby-dst"));
        let file = src.0.join("photo.jpg");
        fs::write(&file, vec![7u8; 2_000_000]).unwrap();
        let (outbox, link) = host.offer_parts().expect("linked");
        // Item 61a: the link's paths are Nearby to a route watcher, not just Local.
        let known = host.known_paths();
        assert!(!known.nearby.is_empty(), "the joiner's address on the link");
        let paths = link.connection().paths();
        for path in paths.iter() {
            assert_eq!(route_of(path.remote_addr(), &known), Some(Route::Nearby));
            assert_eq!(route_of(path.remote_addr(), &KnownPaths::default()), Some(Route::Local), "unknown, only Local");
        }
        assert!(native_host.offer_from(&outbox, vec![file.display().to_string()]).is_err(), "only picked files go");
        native_host.picked().allow([file.clone()]);
        let (offer, ticket) = native_host.offer_from(&outbox, vec![file.display().to_string()]).unwrap();
        link.send_offer(&ticket).await.unwrap();
        let asked = until(&joiner_events, |e| match e {
            NearbyEvent::Offer { ticket, files, bytes, .. } => Some((ticket.clone(), *files, *bytes)),
            _ => None,
        })
        .await;
        assert_eq!((asked.1, asked.2), (1, 2_000_000));
        assert_eq!(asked.0, offer.ticket);
        let id = native_joiner.accept_on(joiner.endpoint().unwrap(), &asked.0, dst.0.clone()).unwrap();
        loop {
            let done = received.lock().unwrap().iter().any(|e| e.id == id && matches!(e.state, crate::native::event::State::Done));
            if done {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(names(&dst.0), ["photo.jpg"]);
        assert_eq!(fs::read(dst.0.join("photo.jpg")).unwrap(), vec![7u8; 2_000_000]);

        // The host ends it: the joiner notices the link drop and goes back to eduroam by itself.
        assert_eq!(host.end().await.unwrap().role, "off");
        until(&joiner_events, |e| matches!(e, NearbyEvent::Ended { error: None }).then_some(())).await;
        assert_eq!(joiner_air.lock().unwrap().as_deref(), Some("eduroam"));
        assert_eq!(joiner.view().role, "off");
        assert!(joiner.offer_parts().is_none() && joiner.endpoint().is_none());
    })
    .await
    .expect("within the time limit");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_joiner_that_cannot_pair_goes_back_to_its_network() {
    tokio::time::timeout(LIMIT, async {
        let air = Arc::new(Mutex::new(Some("Home".to_owned())));
        let (host, _) = side(Arc::new(Mutex::new(None)));
        let code = host.host().await.unwrap().code.unwrap();
        host.end().await.unwrap(); // the host is gone before anyone dials
        let (joiner, _) = side(air.clone());
        let started = std::time::Instant::now();
        assert!(joiner.join(&code).await.is_err());
        assert!(started.elapsed() < LIMIT);
        assert_eq!(air.lock().unwrap().as_deref(), Some("Home"));
        assert_eq!(joiner.view().role, "off");
    })
    .await
    .expect("within the time limit");
}
