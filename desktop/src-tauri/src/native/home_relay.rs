//! The home relay switch (C9, items 47 and 48): off when the app starts, and on only while the
//! person wants it (Settings), serving only the endpoints in [`HomeRelaySwitch::admitted`]: the
//! owner's and Trusted contacts'. Starting reads the relay's certificate from the app's vault (made the first time),
//! so its pin stays the same for contacts across restarts; stopping releases the router's port.
//!
//! The webview gets whether it runs, its port, its pin and whether the router forwards it, never
//! the public address.

use std::net::{IpAddr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, PoisonError};

use bloop_net::{Admitted, HomeRelay, RelayCert, RelayPin, Vault};
use iroh::RelayUrl;
use serde::Serialize;
use tokio::sync::{Mutex, watch};

/// What the webview sees.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HomeRelayView {
    pub on: bool,
    pub port: Option<u16>,
    /// The certificate's SHA-256 in lowercase hex, for pairing.
    pub pin: Option<String>,
    /// The router forwards the port (so contacts away from home can reach it).
    pub forwarded: bool,
}

impl HomeRelayView {
    const OFF: Self = Self { on: false, port: None, pin: None, forwarded: false };

    fn of(relay: &HomeRelay) -> Self {
        Self {
            on: true,
            port: Some(relay.local_addr().port()),
            pin: Some(relay.pin().iter().map(|byte| format!("{byte:02x}")).collect()),
            forwarded: relay.mapped_addr().borrow().is_some(),
        }
    }
}

/// Where a running home relay can be reached, for the open endpoint's tickets (item 26).
#[derive(Default)]
pub struct HomeAt(std::sync::Mutex<Option<(SocketAddr, RelayPin, watch::Receiver<Option<SocketAddrV4>>)>>);

impl HomeAt {
    /// Its URL, the IP address its pin goes with, and its pin: at the router's public address
    /// once the port is forwarded, else where it listens if that is one address (not "every
    /// interface"); `None` while it is off or has no address to give.
    pub fn get(&self) -> Option<(RelayUrl, IpAddr, RelayPin)> {
        let at = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (local, pin, mapped) = at.as_ref()?;
        let addr = match *mapped.borrow() {
            Some(public) => SocketAddr::V4(public),
            None if !local.ip().is_unspecified() => *local,
            None => return None,
        };
        let url = format!("https://{addr}/").parse().ok()?;
        Some((url, addr.ip(), *pin))
    }

    fn set(&self, relay: Option<&HomeRelay>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = relay.map(|relay| (relay.local_addr(), relay.pin(), relay.mapped_addr()));
    }
}

/// Where the relay listens, whether it asks the router to forward its port, and whom it serves.
pub struct HomeRelaySwitch {
    vault: Vault,
    bind: SocketAddr,
    port_map: bool,
    admitted: Admitted,
    running: Mutex<Option<HomeRelay>>,
    at: Arc<HomeAt>,
}

impl HomeRelaySwitch {
    /// Off until [`HomeRelaySwitch::start`], and serving only who `admitted` lists: in the app,
    /// the owner's endpoints and Trusted contacts' (kept up to date by `contacts.rs`).
    pub fn new(vault: Vault, bind: SocketAddr, port_map: bool, admitted: Admitted) -> Self {
        Self { vault, bind, port_map, admitted, running: Mutex::new(None), at: Arc::default() }
    }

    /// Where it can be reached while it runs (shared with the open endpoint).
    pub fn at(&self) -> Arc<HomeAt> {
        self.at.clone()
    }

    /// Who the relay serves; changes apply to connections made after them, running or not.
    pub fn admitted(&self) -> &Admitted {
        &self.admitted
    }

    /// Starts the relay; if it already runs, leaves it as it is.
    pub async fn start(&self) -> Result<HomeRelayView, String> {
        let mut running = self.running.lock().await;
        if let Some(relay) = running.as_ref() {
            return Ok(HomeRelayView::of(relay));
        }
        let cert = RelayCert::load_or_create(&self.vault).map_err(|e| e.to_string())?;
        let relay = HomeRelay::start(&cert, self.bind, self.port_map, self.admitted.clone()).await.map_err(|e| format!("home relay: {e}"))?;
        let view = HomeRelayView::of(&relay);
        self.at.set(Some(&relay));
        *running = Some(relay);
        Ok(view)
    }

    /// Stops the relay if it runs.
    pub async fn stop(&self) -> Result<HomeRelayView, String> {
        let relay = self.running.lock().await.take();
        self.at.set(None);
        if let Some(relay) = relay {
            relay.stop().await.map_err(|e| format!("home relay: {e}"))?;
        }
        Ok(HomeRelayView::OFF)
    }

    pub async fn status(&self) -> HomeRelayView {
        self.running.lock().await.as_ref().map_or(HomeRelayView::OFF, HomeRelayView::of)
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use bloop_net::MemoryStore;

    use super::*;

    fn switch() -> HomeRelaySwitch {
        let vault = Vault::new(MemoryStore::default(), MemoryStore::default());
        HomeRelaySwitch::new(vault, "127.0.0.1:0".parse().unwrap(), false, Admitted::default())
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn off_until_started_then_starts_and_stops_cleanly() {
        let switch = switch();
        assert_eq!(switch.status().await, HomeRelayView::OFF, "off by default");
        let someone = iroh::SecretKey::generate().public();
        assert!(!switch.admitted().contains(&someone), "serves nobody until told");

        let on = switch.start().await.unwrap();
        assert!(on.on && !on.forwarded);
        let port = on.port.expect("a port");
        assert_eq!(on.pin.as_ref().map(String::len), Some(64));
        assert!(TcpListener::bind(("127.0.0.1", port)).is_err(), "serving");
        assert_eq!(switch.start().await.unwrap(), on, "starting twice keeps the one running");
        assert_eq!(switch.status().await, on);

        assert_eq!(switch.stop().await.unwrap(), HomeRelayView::OFF);
        assert_eq!(switch.status().await, HomeRelayView::OFF);
        drop(TcpListener::bind(("127.0.0.1", port)).expect("the port is free again"));
        assert_eq!(switch.stop().await.unwrap(), HomeRelayView::OFF, "stopping twice is fine");

        let again = switch.start().await.unwrap();
        assert_eq!(again.pin, on.pin, "the same certificate after a restart");
        switch.stop().await.unwrap();
    }
}
