//! A censored network for Tor: the ways to reach Tor it blocks (silently, as most censors do),
//! and one side's Tor coming up through it as the app's does ([`start_first`] over [`ladder`]).
//! The Tor network itself is the stand-in in `fake_tor.rs`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloop_net::{TorAccess, TorPaths, TorReady, Tried, ladder, start_first};

use super::fake_tor::{Dialer, FakeTor};

/// How long one way may take to come up before the next is tried.
pub const PER_WAY: Duration = Duration::from_secs(1);
/// What this install can run: both helpers shipped, a line for each bridge.
pub const USABLE: [TorAccess; 2] = [TorAccess::WebTunnel, TorAccess::Snowflake];

/// One side's network: the ways to Tor it blocks, and the ways Tor tried on it.
pub struct Censor {
    blocked: Vec<TorAccess>,
    asked: Mutex<Vec<TorAccess>>,
}

impl Censor {
    pub fn blocking(blocked: &[TorAccess]) -> Arc<Self> {
        Arc::new(Self { blocked: blocked.to_vec(), asked: Mutex::default() })
    }

    async fn reach(self: Arc<Self>, access: TorAccess) -> Result<(), String> {
        self.asked.lock().unwrap().push(access);
        if self.blocked.contains(&access) {
            std::future::pending::<()>().await;
        }
        Ok(())
    }

    pub fn asked(&self) -> Vec<TorAccess> {
        self.asked.lock().unwrap().clone()
    }
}

/// Brings one side's Tor up through `censor`, then publishes its onion service (if it has one)
/// and hands its waiting dialer the real one. Returns the way that worked, or every way tried if
/// none did; then `ready` is dropped, so dials to onion services fail as they do in the app.
pub async fn reach_tor(
    censor: Arc<Censor>,
    net: Arc<FakeTor>,
    hide_tor_use: bool,
    ready: TorReady,
    service: Option<([u8; 32], TorPaths)>,
) -> Result<TorAccess, Tried> {
    let rungs = ladder(hide_tor_use, &USABLE);
    let ((), access) = start_first(&rungs, PER_WAY, |access| Arc::clone(&censor).reach(access)).await?;
    if let Some((id, paths)) = service {
        net.publish(id, paths);
    }
    ready.up(Arc::new(Dialer(net)));
    Ok(access)
}
