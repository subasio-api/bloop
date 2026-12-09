use std::sync::{Arc, Mutex};

use super::*;

/// A stand-in for the system: records what it was asked and can refuse.
#[derive(Default)]
struct Log {
    started: Vec<Credentials>,
    stops: usize,
    refuse_start: bool,
    refuse_stop: bool,
}

struct Fake(Arc<Mutex<Log>>);

impl AccessPoint for Fake {
    fn start(&mut self, credentials: &Credentials) -> Result<(), String> {
        let mut log = self.0.lock().unwrap();
        if log.refuse_start {
            return Err("Mobile Hotspot is on".into());
        }
        log.started.push(credentials.clone());
        Ok(())
    }
    fn stop(&mut self) -> Result<(), String> {
        let mut log = self.0.lock().unwrap();
        if log.refuse_stop {
            return Err("busy".into());
        }
        log.stops += 1;
        Ok(())
    }
}

fn switch() -> (NearbySwitch, Arc<Mutex<Log>>) {
    let log = Arc::new(Mutex::new(Log::default()));
    (NearbySwitch::new(Box::new(Fake(log.clone()))), log)
}

#[test]
fn off_until_started_then_starts_and_stops_cleanly() {
    let (switch, log) = switch();
    assert_eq!(switch.status(), NearbyView::OFF, "off by default");
    assert_eq!(switch.stop().unwrap(), NearbyView::OFF, "stopping when off does nothing");
    assert_eq!(log.lock().unwrap().stops, 0);

    let on = switch.start().unwrap();
    assert!(on.on);
    assert_eq!(switch.status(), on);
    assert_eq!(switch.start().unwrap(), on, "starting twice keeps the one up");
    assert_eq!(log.lock().unwrap().started.len(), 1);
    let given = log.lock().unwrap().started[0].clone();
    assert_eq!(on.ssid.as_deref(), Some(given.ssid()), "the system got what the webview shows");
    assert_eq!(on.password.as_deref(), Some(given.password()));

    assert_eq!(switch.stop().unwrap(), NearbyView::OFF);
    assert_eq!(switch.status(), NearbyView::OFF);
    assert_eq!(log.lock().unwrap().stops, 1);
}

#[test]
fn every_start_has_a_new_name_and_password() {
    let (switch, _) = switch();
    let first = switch.start().unwrap();
    switch.stop().unwrap();
    let second = switch.start().unwrap();
    assert_ne!(first.password, second.password);
}

#[test]
fn a_refused_start_leaves_it_off_and_says_why() {
    let (switch, log) = switch();
    log.lock().unwrap().refuse_start = true;
    assert_eq!(switch.start().unwrap_err(), "Mobile Hotspot is on");
    assert_eq!(switch.status(), NearbyView::OFF);
    log.lock().unwrap().refuse_start = false;
    assert!(switch.start().unwrap().on, "it can be tried again");
}

#[test]
fn a_refused_stop_keeps_it_counted_as_up() {
    let (switch, log) = switch();
    let on = switch.start().unwrap();
    log.lock().unwrap().refuse_stop = true;
    assert!(switch.stop().is_err());
    assert_eq!(switch.status(), on);
    log.lock().unwrap().refuse_stop = false;
    assert_eq!(switch.stop().unwrap(), NearbyView::OFF);
}

#[test]
fn credentials_fit_wifi_and_are_not_guessable() {
    let mut passwords = std::collections::HashSet::new();
    for _ in 0..200 {
        let c = Credentials::generate().unwrap();
        assert!(c.ssid().starts_with("Bloop-") && c.ssid().len() == 10);
        assert_eq!(c.password().len(), 16, "WPA2 takes 8 to 63");
        assert!(c.password().chars().all(|ch| "ABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains(ch)));
        passwords.insert(c.password().to_owned());
    }
    assert_eq!(passwords.len(), 200);
}

/// The real Windows access point, started and stopped. Needs a Wi-Fi adapter that supports
/// Wi-Fi Direct and Mobile Hotspot off, so it runs by hand: `cargo test --lib -- --ignored wifi_direct`.
#[cfg(windows)]
#[test]
#[ignore = "needs a Wi-Fi Direct adapter"]
fn wifi_direct_starts_and_stops_on_this_pc() {
    let switch = NearbySwitch::new(system_access_point());
    let on = switch.start().expect("starts");
    assert!(on.ssid.is_some());
    assert_eq!(switch.stop().unwrap(), NearbyView::OFF);
}
