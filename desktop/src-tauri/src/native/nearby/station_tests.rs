use std::sync::{Arc, Mutex};

use super::*;

/// A stand-in Wi-Fi: which network it is on, every call in order, and what it refuses.
#[derive(Default)]
struct Air {
    on: Option<String>,
    profiles: Vec<String>,
    calls: Vec<String>,
    refuse_join: bool,
    refuse_forget: bool,
    refuse_current: bool,
}

struct Fake(Arc<Mutex<Air>>);

impl Station for Fake {
    fn current(&mut self) -> Result<Option<String>, String> {
        let air = self.0.lock().unwrap();
        if air.refuse_current {
            return Err("no Wi-Fi adapter".into());
        }
        Ok(air.on.clone())
    }
    fn join(&mut self, ssid: &str, password: &str) -> Result<(), String> {
        let mut air = self.0.lock().unwrap();
        air.calls.push(format!("join {ssid} {password}"));
        air.profiles.push(ssid.to_owned());
        if air.refuse_join {
            air.on = None; // a failed attempt still drops the old network
            return Err("the network did not answer".into());
        }
        air.on = Some(ssid.to_owned());
        Ok(())
    }
    fn rejoin(&mut self, profile: &str) -> Result<(), String> {
        let mut air = self.0.lock().unwrap();
        air.calls.push(format!("rejoin {profile}"));
        air.on = Some(profile.to_owned());
        Ok(())
    }
    fn forget(&mut self, ssid: &str) -> Result<(), String> {
        let mut air = self.0.lock().unwrap();
        air.calls.push(format!("forget {ssid}"));
        if air.refuse_forget {
            return Err("busy".into());
        }
        air.profiles.retain(|p| p != ssid);
        if air.on.as_deref() == Some(ssid) {
            air.on = None;
        }
        Ok(())
    }
}

fn on(network: Option<&str>) -> (Box<dyn Station>, Arc<Mutex<Air>>) {
    let air = Arc::new(Mutex::new(Air { on: network.map(str::to_owned), ..Air::default() }));
    (Box::new(Fake(air.clone())), air)
}

#[test]
fn leaving_forgets_the_nearby_network_and_rejoins_the_old_one() {
    let (station, air) = on(Some("eduroam"));
    let mut joined = Joined::join(station, "Bloop-AB3D", "PQRS2345KLMN6789").unwrap();
    assert_eq!(air.lock().unwrap().on.as_deref(), Some("Bloop-AB3D"));
    assert_eq!(joined.previous(), Some("eduroam"));
    joined.leave().unwrap();
    joined.leave().unwrap();
    let air = air.lock().unwrap();
    assert_eq!(air.on.as_deref(), Some("eduroam"), "back on the old network");
    assert!(air.profiles.is_empty(), "no Nearby profile left behind");
    assert_eq!(air.calls, ["join Bloop-AB3D PQRS2345KLMN6789", "forget Bloop-AB3D", "rejoin eduroam"], "once, in order");
}

#[test]
fn quitting_while_joined_still_restores() {
    let (station, air) = on(Some("Home"));
    drop(Joined::join(station, "Bloop-AB3D", "PQRS2345KLMN6789").unwrap());
    assert_eq!(air.lock().unwrap().on.as_deref(), Some("Home"));
    assert!(air.lock().unwrap().profiles.is_empty());
}

#[test]
fn a_failed_join_restores_before_saying_why() {
    let (station, air) = on(Some("eduroam"));
    air.lock().unwrap().refuse_join = true;
    let error = Joined::join(station, "Bloop-AB3D", "PQRS2345KLMN6789").err().unwrap();
    assert_eq!(error, "the network did not answer");
    let air = air.lock().unwrap();
    assert_eq!(air.on.as_deref(), Some("eduroam"));
    assert!(air.profiles.is_empty());
}

#[test]
fn with_no_old_network_leaving_only_forgets() {
    let (station, air) = on(None);
    let mut joined = Joined::join(station, "Bloop-AB3D", "PQRS2345KLMN6789").unwrap();
    assert_eq!(joined.previous(), None);
    joined.leave().unwrap();
    assert_eq!(air.lock().unwrap().calls, ["join Bloop-AB3D PQRS2345KLMN6789", "forget Bloop-AB3D"]);
    assert_eq!(air.lock().unwrap().on, None);
}

#[test]
fn rejoins_even_if_forgetting_fails() {
    let (station, air) = on(Some("eduroam"));
    let mut joined = Joined::join(station, "Bloop-AB3D", "PQRS2345KLMN6789").unwrap();
    air.lock().unwrap().refuse_forget = true;
    assert_eq!(joined.leave().unwrap_err(), "busy");
    assert_eq!(air.lock().unwrap().on.as_deref(), Some("eduroam"), "still back on the old network");
}

#[test]
fn nothing_is_joined_if_the_current_network_cannot_be_read() {
    let (station, air) = on(Some("eduroam"));
    air.lock().unwrap().refuse_current = true;
    assert!(Joined::join(station, "Bloop-AB3D", "PQRS2345KLMN6789").is_err());
    assert!(air.lock().unwrap().calls.is_empty(), "no way back, so it does not leave");
}

#[cfg(windows)]
#[test]
fn the_windows_profile_holds_the_network_escaped() {
    let xml = super::super::wlan::profile_xml("Bloop-AB3D", "a<b&c\"d'e>f");
    assert!(xml.contains("<name>Bloop-AB3D</name>") && xml.contains("<hex>426C6F6F702D41423344</hex>"));
    assert!(xml.contains("<keyMaterial>a&lt;b&amp;c&quot;d&apos;e&gt;f</keyMaterial>"), "{xml}");
    assert!(xml.contains("<connectionMode>manual</connectionMode>"), "never joined by itself later");
}

/// Reads this PC's Wi-Fi through the real API (read only). Needs a Wi-Fi adapter, so it runs by
/// hand: `cargo test --lib -- --ignored wlan_reads`.
#[cfg(windows)]
#[test]
#[ignore = "needs a Wi-Fi adapter"]
fn wlan_reads_the_current_network() {
    let now = system_station().current().expect("reads");
    println!("connected profile: {}", if now.is_some() { "some" } else { "none" });
}

#[test]
fn already_on_the_nearby_network_means_nothing_to_go_back_to() {
    let (station, _) = on(Some("Bloop-AB3D"));
    let joined = Joined::join(station, "Bloop-AB3D", "PQRS2345KLMN6789").unwrap();
    assert_eq!(joined.previous(), None);
}
