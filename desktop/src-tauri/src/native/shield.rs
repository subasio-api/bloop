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
    BridgeLines, Bridges, Helpers, Outbox, Ticket, Tor, TorDialer, TorPaths, onion_address, private_builder, serve_paths,
};
use futures::future::BoxFuture;
use iroh::TransportAddr;

use super::contacts::Contacts;

/// How long each way to Tor (plain, then each bridge) gets to come up.
const TOR_LIMIT: Duration = Duration::from_secs(60);
/// The shielded onion service's name in Tor's key store (its address survives restarts).
const SERVICE: &str = "bloop-shield";

/// The shielded endpoint's outbox and, on the network, its Tor.
pub struct Shielded {
    pub outbox: Arc<Outbox>,
    tor: Option<(TorPaths, Arc<TorDialer>)>,
}

impl Shielded {
    /// For tests: an endpoint already bound, with no Tor.
    pub fn bare(outbox: Arc<Outbox>) -> Self {
        Self { outbox, tor: None }
    }

    /// Before fetching `ticket` from `contact`: lets Tor dial their onion service (found with the
    /// secret from your pair). A ticket with no onion address leaves Tor shut; then nothing can
    /// connect, since this endpoint has no other way out.
    pub fn open_for(&self, ticket: &Ticket, contact: &str, contacts: &Contacts) -> Result<(), String> {
        let Some((paths, dialer)) = &self.tor else { return Ok(()) };
        let onion = ticket.addr.addrs.iter().find_map(|addr| match addr {
            TransportAddr::Custom(custom) if custom.id() == bloop_net::TOR_TRANSPORT_ID => <[u8; 32]>::try_from(custom.data()).ok(),
            _ => None,
        });
        let onion = onion.ok_or("their offer has no Tor address")?;
        dialer.add_contact(&onion_address(onion), contacts.finding(contact)?).map_err(|e| e.to_string())?;
        paths.open(onion);
        Ok(())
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
            let dialer = Arc::new(TorDialer::new(tor));
            let paths = TorPaths::new(dialer.clone(), Some(service.id()));
            serve_paths(service, paths.clone());
            let endpoint = private_builder(paths.clone()).bind().await.map_err(|e| e.to_string())?;
            Ok(Shielded { outbox: Arc::new(Outbox::new(endpoint)), tor: Some((paths, dialer)) })
        })
    })
}
