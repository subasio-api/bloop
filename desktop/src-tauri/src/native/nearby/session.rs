//! The Nearby link in the app (item 54). One device hosts: it starts its access point, binds a
//! one-time Nearby endpoint and shows the join code. The other joins: it reads the code, joins
//! that network (remembering its own), dials the host and pairs. Offers then go over the link
//! and files are fetched from the sender's Nearby endpoint (see `bloop_net::NearbyLink`).
//!
//! The session ends when either person ends it, when the link drops, or when the app quits; on
//! the joining side the Nearby network is forgotten and the old one rejoined.

use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use bloop_net::{BadNearbyCode, IdentityKey, KnownPaths, NearbyError, NearbyHost, NearbyJoin, NearbyLink, Outbox, nearby_builder};
use iroh::{Endpoint, TransportAddr};
use serde::Serialize;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::station::{Joined, Station};
use super::NearbySwitch;
use crate::native::Listen;

/// How long the host's addresses get to settle after binding (the access point's included).
const ADDRESS_WAIT: Duration = Duration::from_secs(5);
/// How long the joiner keeps dialing: the network may still be handing out its address.
const DIAL_WAIT: Duration = Duration::from_secs(30);
const ATTEMPT: Duration = Duration::from_secs(8);

/// What the webview hears about the link (event [`EVENT`]).
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum NearbyEvent {
    /// Paired over the link: both screens show this number.
    Linked { safety: String },
    /// The other device offers files; accept with `nearby_accept`.
    #[serde(rename_all = "camelCase")]
    Offer { ticket: String, files: u64, folders: u64, bytes: u64 },
    /// The session is over; on the joining side the old network is back, unless `error` says why not.
    Ended { error: Option<String> },
}

pub const EVENT: &str = "bloop-nearby";
pub type NearbyEmit = Arc<dyn Fn(NearbyEvent) + Send + Sync>;
type MakeStation = Box<dyn Fn() -> Box<dyn Station> + Send + Sync>;
type LoadIdentity = Box<dyn Fn() -> Result<IdentityKey, String> + Send + Sync>;

/// The session, as the webview shows it.
#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkView {
    /// "off", "hosting" or "joined".
    pub role: &'static str,
    pub ssid: Option<String>,
    pub password: Option<String>,
    /// The host's join code, for its QR code.
    pub code: Option<String>,
    /// Once paired: the 6-digit safety number.
    pub safety: Option<String>,
    /// Joining side: the network it goes back to.
    pub previous: Option<String>,
}

struct Session {
    view: LinkView,
    endpoint: Endpoint,
    outbox: Arc<Outbox>,
    link: Arc<Mutex<Option<Arc<NearbyLink>>>>,
    joined: Option<Joined>,
    task: Option<JoinHandle<()>>,
}

pub struct Nearby {
    switch: Arc<NearbySwitch>,
    station: MakeStation,
    identity: LoadIdentity,
    listen: Listen,
    emit: NearbyEmit,
    session: Mutex<Option<Session>>,
    /// One start, join or end at a time.
    busy: tokio::sync::Mutex<()>,
    me: Weak<Nearby>,
}

impl Nearby {
    pub fn new(switch: Arc<NearbySwitch>, station: MakeStation, identity: LoadIdentity, listen: Listen, emit: NearbyEmit) -> Arc<Self> {
        Arc::new_cyclic(|me| Self { switch, station, identity, listen, emit, session: Mutex::new(None), busy: Default::default(), me: me.clone() })
    }

    pub fn view(&self) -> LinkView {
        let session = lock(&self.session);
        let Some(session) = session.as_ref() else { return LinkView { role: "off", ..LinkView::default() } };
        let safety = lock(&session.link).as_ref().map(|link| link.safety_number().digits());
        LinkView { safety, ..session.view.clone() }
    }

    /// The outbox and link to offer files on, once linked.
    pub fn offer_parts(&self) -> Option<(Arc<Outbox>, Arc<NearbyLink>)> {
        let session = lock(&self.session);
        let session = session.as_ref()?;
        let link = lock(&session.link).clone()?;
        Some((session.outbox.clone(), link))
    }

    /// The linked device's addresses on the Nearby network, for watching a connection's routes
    /// (`bloop_net::watch_routes`): a path to one is Nearby, not just Local (item 61a). None
    /// while not linked.
    pub fn known_paths(&self) -> KnownPaths {
        let link = lock(&self.session).as_ref().and_then(|session| lock(&session.link).clone());
        let nearby = link.map(|link| addresses_of(link.connection())).unwrap_or_default();
        KnownPaths { homes: Vec::new(), nearby }
    }

    /// The endpoint to fetch offers from the linked device with.
    pub fn endpoint(&self) -> Option<Endpoint> {
        lock(&self.session).as_ref().map(|s| s.endpoint.clone())
    }

    /// Starts the access point and shows a join code; the first device to pair with it is linked.
    pub async fn host(&self) -> Result<LinkView, String> {
        let _busy = self.busy.lock().await;
        if lock(&self.session).is_some() {
            return Ok(self.view());
        }
        let switch = self.switch.clone();
        let network = tokio::task::spawn_blocking(move || switch.start()).await.map_err(|e| e.to_string())??;
        let started = self.start_hosting(network.ssid.unwrap_or_default(), network.password.unwrap_or_default()).await;
        if started.is_err() {
            let switch = self.switch.clone();
            let _ = tokio::task::spawn_blocking(move || switch.stop()).await;
        }
        started
    }

    async fn start_hosting(&self, ssid: String, password: String) -> Result<LinkView, String> {
        let identity = (self.identity)()?;
        let (endpoint, outbox, mut pairing) = self.bind().await?;
        let host = settled_code(&endpoint, &identity, &ssid, &password).await?;
        let view = LinkView { role: "hosting", ssid: Some(ssid), password: Some(password), code: Some(host.code().to_owned()), ..LinkView::default() };
        let link = Arc::new(Mutex::new(None));
        let (me, slot) = (self.me.clone(), link.clone());
        let task = tokio::spawn(async move {
            // The first device that pairs is linked; others on the network are turned away.
            while let Some(conn) = pairing.recv().await {
                if let Ok(linked) = host.accept(conn, &identity).await {
                    return serve(me, slot, Arc::new(linked)).await;
                }
            }
        });
        *lock(&self.session) = Some(Session { view: view.clone(), endpoint, outbox, link, joined: None, task: Some(task) });
        Ok(view)
    }

    /// Joins the network in `code`, dials its host and pairs. On failure the old network is back.
    pub async fn join(&self, code: &str) -> Result<LinkView, String> {
        let _busy = self.busy.lock().await;
        if lock(&self.session).is_some() {
            return Err("a Nearby link is already open: end it first".into());
        }
        let join = NearbyJoin::parse(code).map_err(|e| e.to_string())?;
        let identity = (self.identity)()?;
        let station = (self.station)();
        let (ssid, password) = (join.ssid().to_owned(), join.password().to_owned());
        let joined = tokio::task::spawn_blocking(move || Joined::join(station, &ssid, &password)).await.map_err(|e| e.to_string())??;
        let previous = joined.previous().map(str::to_owned);
        let (endpoint, outbox, _) = match self.bind().await {
            Ok(bound) => bound,
            Err(e) => return Err(restore(joined, e).await),
        };
        let linked = match dial(&join, &endpoint, &identity).await {
            Ok(linked) => Arc::new(linked),
            Err(e) => {
                endpoint.close().await;
                return Err(restore(joined, e).await);
            }
        };
        let view = LinkView { role: "joined", ssid: Some(join.ssid().to_owned()), previous, ..LinkView::default() };
        let link = Arc::new(Mutex::new(Some(linked.clone())));
        (self.emit)(NearbyEvent::Linked { safety: linked.safety_number().digits() });
        let task = tokio::spawn(serve_offers(self.me.clone(), linked));
        *lock(&self.session) = Some(Session { view, endpoint, outbox, link, joined: Some(joined), task: Some(task) });
        Ok(self.view())
    }

    /// Ends the session: closes the link and the endpoint, takes the access point down (host)
    /// or rejoins the old network (joiner).
    pub async fn end(&self) -> Result<LinkView, String> {
        let _busy = self.busy.lock().await;
        let Some(mut session) = lock(&self.session).take() else { return Ok(self.view()) };
        if let Some(task) = session.task.take() {
            task.abort();
        }
        if let Some(link) = lock(&session.link).take() {
            link.close();
        }
        session.endpoint.close().await;
        let outcome = match session.joined.take() {
            Some(mut joined) => tokio::task::spawn_blocking(move || joined.leave()).await.map_err(|e| e.to_string())?,
            None => {
                let switch = self.switch.clone();
                tokio::task::spawn_blocking(move || switch.stop().map(|_| ())).await.map_err(|e| e.to_string())?
            }
        };
        (self.emit)(NearbyEvent::Ended { error: outcome.clone().err() });
        outcome.map(|()| self.view())
    }

    async fn bind(&self) -> Result<(Endpoint, Arc<Outbox>, mpsc::UnboundedReceiver<iroh::endpoint::Connection>), String> {
        let builder = match self.listen {
            Listen::Network => nearby_builder(),
            Listen::Loopback => nearby_builder().clear_ip_transports().bind_addr("127.0.0.1:0").map_err(|e| e.to_string())?,
        };
        let endpoint = builder.bind().await.map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::unbounded_channel();
        Ok((endpoint.clone(), Arc::new(Outbox::with_nearby(endpoint, tx)), rx))
    }
}

/// Host side, once paired: tell the webview, then pass on offers until the link drops.
async fn serve(me: Weak<Nearby>, slot: Arc<Mutex<Option<Arc<NearbyLink>>>>, link: Arc<NearbyLink>) {
    *lock(&slot) = Some(link.clone());
    if let Some(nearby) = me.upgrade() {
        (nearby.emit)(NearbyEvent::Linked { safety: link.safety_number().digits() });
    }
    serve_offers(me, link).await;
}

/// Passes each offer from the link to the webview; when the link drops, ends the session (in a
/// task of its own, since ending aborts this one).
async fn serve_offers(me: Weak<Nearby>, link: Arc<NearbyLink>) {
    loop {
        match link.next_offer().await {
            Ok(ticket) => {
                let Some(nearby) = me.upgrade() else { return };
                let t = ticket.totals;
                (nearby.emit)(NearbyEvent::Offer { ticket: ticket.encode(), files: t.files, folders: t.folders, bytes: t.bytes });
            }
            Err(NearbyError::BadOffer) => continue,
            Err(_) => break,
        }
    }
    if let Some(nearby) = me.upgrade() {
        tokio::spawn(async move {
            let _ = nearby.end().await;
        });
    }
}

/// The host's code, once its addresses have stopped changing (the access point's adapter may
/// still be getting its address), or whatever it has after [`ADDRESS_WAIT`].
async fn settled_code(endpoint: &Endpoint, identity: &IdentityKey, ssid: &str, password: &str) -> Result<NearbyHost, String> {
    let deadline = Instant::now() + ADDRESS_WAIT;
    let (mut last, mut since) = (endpoint.addr(), Instant::now());
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let now = endpoint.addr();
        if now != last {
            (last, since) = (now, Instant::now());
        }
        let steady = since.elapsed() >= Duration::from_secs(1);
        match NearbyHost::new(identity, ssid, password, &last) {
            Ok(host) if steady || Instant::now() >= deadline => return Ok(host),
            Err(NearbyError::Code(BadNearbyCode::NoAddress)) if Instant::now() < deadline => {}
            Err(e) => return Err(e.to_string()),
            Ok(_) => {}
        }
    }
}

/// Dials until the host answers (the joiner may still be getting its address) or pairing fails.
async fn dial(join: &NearbyJoin, endpoint: &Endpoint, identity: &IdentityKey) -> Result<NearbyLink, String> {
    let deadline = Instant::now() + DIAL_WAIT;
    loop {
        match tokio::time::timeout(ATTEMPT, join.connect(endpoint, identity)).await {
            Ok(Ok(link)) => return Ok(link),
            Ok(Err(NearbyError::Connection)) | Err(_) if Instant::now() < deadline => tokio::time::sleep(Duration::from_millis(500)).await,
            Ok(Err(e)) => return Err(e.to_string()),
            Err(_) => return Err("the Nearby device did not answer".into()),
        }
    }
}

/// The other side's IP addresses among `connection`'s paths (on the Nearby endpoint: its
/// addresses on the Nearby network).
fn addresses_of(connection: &iroh::endpoint::Connection) -> Vec<IpAddr> {
    let paths = connection.paths();
    let mut found: Vec<IpAddr> = paths
        .iter()
        .filter_map(|path| match path.remote_addr() {
            TransportAddr::Ip(socket) => Some(socket.ip()),
            _ => None,
        })
        .collect();
    found.dedup();
    found
}

/// Goes back to the old network after a failed join; the error to show.
async fn restore(mut joined: Joined, error: String) -> String {
    match tokio::task::spawn_blocking(move || joined.leave()).await {
        Ok(Ok(())) => error,
        Ok(Err(back)) => format!("{error} (and the old network did not come back: {back})"),
        Err(e) => format!("{error} ({e})"),
    }
}

fn lock<T>(shared: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
