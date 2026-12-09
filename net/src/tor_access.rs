//! How Tor reaches its network (C10, item 51): plain first, then a bridge when plain Tor is
//! blocked, WebTunnel before Snowflake; "Always hide Tor use" skips plain Tor, so the network
//! never sees a connection to a Tor relay (`docs/connectivity.md`, Tor).
//!
//! [`start_first`] walks that order, giving each way a time limit, and keeps the first that comes
//! up; nobody picks a bridge. Until Tor is up, [`TorStarting`] stands in for its dialer, so the
//! endpoint binds at once and a dial to a contact's onion service waits for Tor instead of failing.

use std::fmt;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;

use crate::tor_transport::{OnionDialer, OnionLink};

/// A way for Tor to reach its network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TorAccess {
    /// Straight to Tor's relays: the fastest, but the network sees Tor in use and may block it.
    Plain,
    /// A WebTunnel bridge: to the network it looks like an ordinary HTTPS website.
    WebTunnel,
    /// Snowflake: WebRTC through volunteer proxies. The slowest and the hardest to block.
    Snowflake,
}

impl TorAccess {
    /// Every bridge, in the order they are tried.
    pub const BRIDGES: [Self; 2] = [Self::WebTunnel, Self::Snowflake];

    /// The pluggable transport's protocol name in bridge lines (`None` for plain Tor).
    pub fn transport(self) -> Option<&'static str> {
        match self {
            Self::Plain => None,
            Self::WebTunnel => Some("webtunnel"),
            Self::Snowflake => Some("snowflake"),
        }
    }

    /// Whether the network can tell Tor is in use.
    pub fn shows_tor(self) -> bool {
        self == Self::Plain
    }
}

impl fmt::Display for TorAccess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.transport().unwrap_or("plain"))
    }
}

/// The order to try: plain Tor (unless `hide_tor_use`), then each usable bridge in
/// [`TorAccess::BRIDGES`] order. `usable` lists the bridges this install can run.
pub fn ladder(hide_tor_use: bool, usable: &[TorAccess]) -> Vec<TorAccess> {
    let plain = (!hide_tor_use).then_some(TorAccess::Plain);
    plain.into_iter().chain(TorAccess::BRIDGES.into_iter().filter(|access| usable.contains(access))).collect()
}

/// Each way tried, and why it did not come up.
pub type Tried = Vec<(TorAccess, String)>;

/// Tries `start` with each way in `rungs`, in order, allowing each at most `limit`, and returns
/// the first that comes up and which way it was. A way that fails or takes too long (a blocked
/// network often just never answers) gives its turn to the next.
pub async fn start_first<T, E, F, Fut>(rungs: &[TorAccess], limit: Duration, mut start: F) -> Result<(T, TorAccess), Tried>
where
    E: fmt::Display,
    F: FnMut(TorAccess) -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    let mut tried = Tried::new();
    for &access in rungs {
        match tokio::time::timeout(limit, start(access)).await {
            Ok(Ok(up)) => return Ok((up, access)),
            Ok(Err(error)) => tried.push((access, error.to_string())),
            Err(_) => tried.push((access, format!("not up within {} s", limit.as_secs_f32()))),
        }
        tracing::info!(%access, why = %tried[tried.len() - 1].1, "Tor did not come up this way");
    }
    Err(tried)
}

/// Tor's dialer before Tor is up: a dial waits until [`TorReady::up`] hands over the real one,
/// and fails if Tor gave up ([`TorReady`] dropped).
#[derive(Clone)]
pub struct TorStarting(watch::Receiver<Option<Arc<dyn OnionDialer>>>);

/// Where the dialer goes once Tor is up.
pub struct TorReady(watch::Sender<Option<Arc<dyn OnionDialer>>>);

/// A dialer that waits for Tor, and the handle that completes it.
pub fn tor_starting() -> (TorStarting, TorReady) {
    let (ready, waiting) = watch::channel(None);
    (TorStarting(waiting), TorReady(ready))
}

impl TorReady {
    /// Tor is up: every waiting and later dial goes through `dialer`.
    pub fn up(self, dialer: Arc<dyn OnionDialer>) {
        // No receiver left means nothing will dial; then there is nobody to tell.
        // The value stays readable after this handle goes (a dial checks it before the channel).
        let _ = self.0.send(Some(dialer));
    }
}

impl OnionDialer for TorStarting {
    fn dial(&self, onion: [u8; 32]) -> Pin<Box<dyn Future<Output = io::Result<Box<dyn OnionLink>>> + Send>> {
        let mut waiting = self.0.clone();
        Box::pin(async move {
            let dialer = waiting
                .wait_for(Option::is_some)
                .await
                .map_err(|_| io::Error::other("Tor could not reach its network"))?
                .clone()
                .expect("waited for a dialer");
            dialer.dial(onion).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TorAccess::{Plain, Snowflake, WebTunnel};

    #[test]
    fn plain_first_then_bridges_and_hiding_skips_plain() {
        assert_eq!(ladder(false, &[Snowflake, WebTunnel]), [Plain, WebTunnel, Snowflake]);
        assert_eq!(ladder(true, &[Snowflake, WebTunnel]), [WebTunnel, Snowflake]);
        assert_eq!(ladder(false, &[Snowflake]), [Plain, Snowflake], "a bridge it cannot run is left out");
        assert_eq!(ladder(true, &[]), [], "hiding with no bridge leaves nothing to try");
        assert!(Plain.shows_tor() && !WebTunnel.shows_tor() && !Snowflake.shows_tor());
    }

    #[tokio::test(start_paused = true)]
    async fn a_blocked_way_gives_its_turn_to_the_next() {
        let mut asked = Vec::new();
        let up = start_first(&[Plain, WebTunnel, Snowflake], Duration::from_secs(60), |access| {
            asked.push(access);
            async move {
                match access {
                    // Blocked networks often drop the packets: no answer, ever.
                    Plain => std::future::pending().await,
                    WebTunnel => Err("bridge refused"),
                    Snowflake => Ok("up"),
                }
            }
        })
        .await;
        assert_eq!(up, Ok(("up", Snowflake)));
        assert_eq!(asked, [Plain, WebTunnel, Snowflake]);
    }

    #[tokio::test(start_paused = true)]
    async fn when_nothing_comes_up_every_reason_is_kept() {
        let none: Result<((), TorAccess), Tried> =
            start_first(&[Plain, Snowflake], Duration::from_secs(5), |_| async { Err::<(), _>("blocked") }).await;
        assert_eq!(none.unwrap_err(), [(Plain, "blocked".to_owned()), (Snowflake, "blocked".to_owned())]);
        let stuck = start_first(&[Plain], Duration::from_secs(5), |_| std::future::pending::<Result<(), &str>>()).await;
        assert_eq!(stuck.unwrap_err(), [(Plain, "not up within 5 s".to_owned())]);
    }

    #[tokio::test]
    async fn a_dial_waits_for_tor_and_fails_if_tor_gives_up() {
        struct Echo;
        impl OnionDialer for Echo {
            fn dial(&self, _: [u8; 32]) -> Pin<Box<dyn Future<Output = io::Result<Box<dyn OnionLink>>> + Send>> {
                Box::pin(async { Ok(Box::new(tokio::io::duplex(64).0) as Box<dyn OnionLink>) })
            }
        }
        let (starting, ready) = tor_starting();
        let dial = tokio::spawn(starting.dial([1; 32]));
        tokio::task::yield_now().await;
        assert!(!dial.is_finished(), "waits while Tor starts");
        ready.up(Arc::new(Echo));
        assert!(dial.await.unwrap().is_ok());
        assert!(starting.dial([2; 32]).await.is_ok(), "later dials go straight through");

        let (starting, ready) = tor_starting();
        drop(ready);
        let error = starting.dial([1; 32]).await.err().expect("Tor gave up");
        assert_eq!(error.to_string(), "Tor could not reach its network");
    }
}
