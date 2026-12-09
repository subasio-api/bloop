//! The Nearby link's access point (C11, item 53): a Wi-Fi network this device creates, with a
//! one-time name and password, so a device with no shared network (or no network at all) can
//! join it and reach this one directly (`docs/connectivity.md`, "Nearby link").
//!
//! Off when the app starts. [`NearbySwitch::start`] makes a fresh name and password and asks the
//! system's driver for the network; [`NearbySwitch::stop`] takes it down, and the credentials
//! are forgotten, so a later start never reuses them. The link itself, its QR join code and
//! joining from the other device are in [`session`] (item 54).

mod credentials;
pub mod session;
pub mod station;
#[cfg(windows)]
mod wifi_direct;
#[cfg(windows)]
mod wlan;

use std::sync::{Mutex, PoisonError};

use serde::Serialize;

pub use credentials::Credentials;

/// Whatever makes the network for this system: Wi-Fi Direct's legacy access point on Windows.
pub trait AccessPoint: Send {
    /// Brings the network up; `Ok` only once it is really broadcasting.
    fn start(&mut self, credentials: &Credentials) -> Result<(), String>;
    /// Takes it down. Stopping one that is not up is fine.
    fn stop(&mut self) -> Result<(), String>;
}

/// This system's access point.
pub fn system_access_point() -> Box<dyn AccessPoint> {
    #[cfg(windows)]
    return Box::new(wifi_direct::WifiDirect::default());
    #[cfg(not(windows))]
    return Box::new(Unsupported);
}

/// Systems with no access point to start from here yet (macOS, Linux; phones have their own plugins).
#[cfg(not(windows))]
struct Unsupported;

#[cfg(not(windows))]
impl AccessPoint for Unsupported {
    fn start(&mut self, _: &Credentials) -> Result<(), String> {
        Err("a Nearby network can only be started from Windows here".into())
    }
    fn stop(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// What the webview sees: whether the network is up and how to join it.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NearbyView {
    pub on: bool,
    pub ssid: Option<String>,
    pub password: Option<String>,
}

impl NearbyView {
    const OFF: Self = Self { on: false, ssid: None, password: None };

    fn of(credentials: &Credentials) -> Self {
        Self { on: true, ssid: Some(credentials.ssid().to_owned()), password: Some(credentials.password().to_owned()) }
    }
}

struct State {
    point: Box<dyn AccessPoint>,
    up: Option<Credentials>,
}

/// The one Nearby network this app may have up.
pub struct NearbySwitch {
    state: Mutex<State>,
}

impl NearbySwitch {
    pub fn new(point: Box<dyn AccessPoint>) -> Self {
        Self { state: Mutex::new(State { point, up: None }) }
    }

    /// Starts the network with new credentials; if it is up already, leaves it as it is. Blocks
    /// while the system brings it up, so call it off the window's thread.
    pub fn start(&self) -> Result<NearbyView, String> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(up) = &state.up {
            return Ok(NearbyView::of(up));
        }
        let credentials = Credentials::generate()?;
        state.point.start(&credentials)?;
        let view = NearbyView::of(&credentials);
        state.up = Some(credentials);
        Ok(view)
    }

    /// Stops the network if it is up, and forgets its credentials. If the system refuses, the
    /// network is still counted as up, so the person can try again.
    pub fn stop(&self) -> Result<NearbyView, String> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.up.is_some() {
            state.point.stop()?;
            state.up = None;
        }
        Ok(NearbyView::OFF)
    }

    pub fn status(&self) -> NearbyView {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).up.as_ref().map_or(NearbyView::OFF, NearbyView::of)
    }
}

#[cfg(test)]
mod tests;
