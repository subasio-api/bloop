//! Joining the other device's Nearby network, and getting back on the old one afterwards
//! (item 54). Joining usually takes the device off its own network (eduroam, home Wi-Fi), so
//! [`Joined`] remembers which one it was on and, when the link is done (or the app quits),
//! forgets the Nearby network and rejoins that one.

/// What joins and leaves Wi-Fi networks on this system.
pub trait Station: Send {
    /// The saved network (profile) this device is connected to now, if any.
    fn current(&mut self) -> Result<Option<String>, String>;
    /// Saves a temporary profile for this network and joins it; `Ok` once connected.
    fn join(&mut self, ssid: &str, password: &str) -> Result<(), String>;
    /// Connects to a saved network again.
    fn rejoin(&mut self, profile: &str) -> Result<(), String>;
    /// Deletes the temporary profile (leaving its network if connected). Fine if there is none.
    fn forget(&mut self, ssid: &str) -> Result<(), String>;
}

/// This system's Wi-Fi.
pub fn system_station() -> Box<dyn Station> {
    #[cfg(windows)]
    return Box::new(super::wlan::Wlan);
    #[cfg(not(windows))]
    return Box::new(Unsupported);
}

#[cfg(not(windows))]
struct Unsupported;

#[cfg(not(windows))]
impl Station for Unsupported {
    fn current(&mut self) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn join(&mut self, _: &str, _: &str) -> Result<(), String> {
        Err("joining a Nearby network from here works on Windows only for now".into())
    }
    fn rejoin(&mut self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn forget(&mut self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

/// On the other device's Nearby network until [`Joined::leave`] (or drop).
pub struct Joined {
    station: Box<dyn Station>,
    ssid: String,
    /// Where to go back to; `None` if the device was on no Wi-Fi network.
    previous: Option<String>,
    left: bool,
}

impl Joined {
    /// Notes the network this device is on, then joins `ssid`. If joining fails, the temporary
    /// profile is removed and the old network rejoined before the error comes back.
    pub fn join(mut station: Box<dyn Station>, ssid: &str, password: &str) -> Result<Self, String> {
        let previous = station.current()?.filter(|now| now != ssid);
        let mut joined = Self { station, ssid: ssid.to_owned(), previous, left: false };
        if let Err(e) = joined.station.join(ssid, password) {
            let _ = joined.leave();
            return Err(e);
        }
        Ok(joined)
    }

    /// The network that will be rejoined.
    pub fn previous(&self) -> Option<&str> {
        self.previous.as_deref()
    }

    /// Forgets the Nearby network and rejoins the old one. Both are tried even if the first
    /// fails; the first error comes back. Only does anything once.
    pub fn leave(&mut self) -> Result<(), String> {
        if std::mem::replace(&mut self.left, true) {
            return Ok(());
        }
        let forgot = self.station.forget(&self.ssid);
        let back = match &self.previous {
            Some(previous) => self.station.rejoin(previous),
            None => Ok(()),
        };
        forgot.and(back)
    }
}

impl Drop for Joined {
    /// Quitting the app never leaves the device stranded on the Nearby network.
    fn drop(&mut self) {
        let _ = self.leave();
    }
}

#[cfg(test)]
#[path = "station_tests.rs"]
mod tests;
