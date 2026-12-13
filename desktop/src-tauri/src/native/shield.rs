//! The app's shielded endpoint (C10, item 52; wired in item 10): the one every contact that is
//! not Trusted deals with. It is built like Private mode's (`bloop_net::private_builder`): no UDP
//! socket, no relay, no port mapping, only Tor, so neither its tickets nor its connections can
//! carry this device's IP address. It starts on the first offer to or from such a contact, never
//! before; if Tor can't be reached the offer fails rather than fall back to the open endpoint.
//!
//! Its onion service lists only those contacts' discovery keys (derived from each pair secret,
//! `DiscoverySecret::for_pair`), so nobody else can even find it.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bloop_net::{
    BridgeLines, Bridges, DiscoveryKey, DiscoverySecret, Helpers, Outbox, Shield, Ticket, Tor, TorDialer, TorPaths, onion_address,
    private_builder, serve_paths, tor_addr,
};
use futures::future::BoxFuture;
use iroh::TransportAddr;

use super::contacts::Contacts;

/// How long each way to Tor (plain, then each bridge) gets to come up.
const TOR_LIMIT: Duration = Duration::from_secs(60);
/// The shielded onion service's name in Tor's key store (its address survives restarts).
const SERVICE: &str = "bloop-shield";

/// Learns a contact's onion address and the secret that finds it (Tor's dialer; a stand-in in
/// tests). Returns the onion id.
pub trait FindOnion: Send + Sync {
    fn add_contact(&self, address: &str, secret: DiscoverySecret) -> Result<[u8; 32], String>;
}

impl FindOnion for TorDialer {
    fn add_contact(&self, address: &str, secret: DiscoverySecret) -> Result<[u8; 32], String> {
        TorDialer::add_contact(self, address, secret).map_err(|e| e.to_string())
    }
}

/// Changes whom the running onion service lists (item 26).
pub type Relist = Box<dyn Fn(&[DiscoveryKey]) -> Result<(), String> + Send + Sync>;

/// The shielded endpoint's Tor: its paths, its dialer, its own onion service and that
/// service's list.
pub struct ShieldTor {
    pub paths: TorPaths,
    pub finder: Arc<dyn FindOnion>,
    /// The onion service's id.
    pub own: [u8; 32],
    pub relist: Relist,
}

/// The shielded endpoint's outbox and, on the network, its Tor.
pub struct Shielded {
    pub outbox: Arc<Outbox>,
    tor: Option<ShieldTor>,
}

impl Shielded {
    /// For tests: an endpoint already bound, with no Tor.
    pub fn bare(outbox: Arc<Outbox>) -> Self {
        Self { outbox, tor: None }
    }

    /// An endpoint bound on `tor`'s paths (`bloop_net::private_builder`).
    pub fn with_tor(outbox: Arc<Outbox>, tor: ShieldTor) -> Self {
        Self { outbox, tor: Some(tor) }
    }

    /// Before fetching `ticket` from `contact`: lets Tor dial their onion service (found with the
    /// secret from your pair). A ticket with no onion address leaves Tor shut; then nothing can
    /// connect, since this endpoint has no other way out.
    pub fn open_for(&self, ticket: &Ticket, contact: &str, contacts: &Contacts) -> Result<(), String> {
        let Some(tor) = &self.tor else { return Ok(()) };
        let onion = ticket.addr.addrs.iter().find_map(|addr| match addr {
            TransportAddr::Custom(custom) if custom.id() == bloop_net::TOR_TRANSPORT_ID => <[u8; 32]>::try_from(custom.data()).ok(),
            _ => None,
        });
        let onion = onion.ok_or("their offer has no Tor address")?;
        tor.finder.add_contact(&onion_address(onion), contacts.finding(contact)?)?;
        tor.paths.open(onion);
        Ok(())
    }

    /// The onion service's address for tickets: iroh's `Endpoint::addr` leaves custom transports
    /// out, so without this a shielded ticket would name no way in at all.
    pub fn ticket_addr(&self) -> Option<TransportAddr> {
        self.tor.as_ref().map(|tor| TransportAddr::Custom(tor_addr(tor.own)))
    }

    /// What Untrusted contacts' records name.
    pub fn shield(&self) -> Shield {
        Shield { endpoint: self.outbox.endpoint().id(), onion: self.tor.as_ref().map(|tor| onion_address(tor.own)) }
    }

    /// Lists exactly `listing` from now on, while the service runs: a contact added, or no
    /// longer Trusted, can find it without a restart; one removed or now Trusted can't.
    pub fn relist(&self, listing: &[DiscoveryKey]) -> Result<(), String> {
        let Some(tor) = &self.tor else { return Ok(()) };
        (tor.relist)(listing)
    }
}

/// Starts the shielded endpoint for `contacts`.
pub type BindShielded = Box<dyn Fn(Arc<Contacts>) -> BoxFuture<'static, Result<Shielded, String>> + Send + Sync>;

/// "Always hide Tor use" (off by default): when on, Tor is reached only through a bridge that
/// hides it, never plainly.
#[derive(Default)]
pub struct HideTor(AtomicBool);

impl HideTor {
    pub fn set(&self, on: bool) {
        self.0.store(on, Ordering::Relaxed);
    }

    pub fn get(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The app's binder: Tor under `dir` (the app's data folder), with the bridge helpers found
/// beside the program, and `hide` read when Tor starts.
pub fn over_tor(dir: PathBuf, hide: Arc<HideTor>) -> BindShielded {
    Box::new(move |contacts| {
        let (dir, hide) = (dir.join("tor"), hide.get());
        Box::pin(async move {
            let listing = contacts.shield_listing();
            if listing.is_empty() {
                return Err("no contact to shield from".into());
            }
            let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(PathBuf::from)).unwrap_or_default();
            let bridges = Bridges { helpers: Helpers::in_dirs(&[&beside, &dir.join("helpers")]), lines: BridgeLines::builtin() };
            let (tor, _) = Tor::reach(&dir, &bridges, hide, TOR_LIMIT).await.map_err(|e| format!("Tor: {e}"))?;
            let service = tor.serve(SERVICE, &listing).map_err(|e| format!("Tor: {e}"))?;
            let (own, listing) = (service.id(), service.listing());
            let relist: Relist = Box::new(move |keys| listing.set(keys).map_err(|e| format!("Tor: {e}")));
            let dialer = Arc::new(TorDialer::new(tor));
            let paths = TorPaths::new(dialer.clone(), Some(own));
            serve_paths(service, paths.clone());
            let endpoint = private_builder(paths.clone()).bind().await.map_err(|e| e.to_string())?;
            Ok(Shielded::with_tor(Arc::new(Outbox::new(endpoint)), ShieldTor { paths, finder: dialer, own, relist }))
        })
    })
}
