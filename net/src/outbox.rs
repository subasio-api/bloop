//! The sending side of an offer: files wait here, unread, until the receiver comes for them.
//!
//! [`Outbox::offer`] lists the picked paths (names and sizes only) and returns a [`Ticket`] for
//! the receiver. Nothing is sent and no connection is made from this side: the receiver dials in
//! once its person has said yes ([`crate::fetch`]), presenting the offer's one-time token on
//! every connection. Only when every connection the ticket asks for has arrived with the right
//! token does the transfer start ([`crate::send_files_metered`]); the offer is then gone, so the
//! token can't fetch the files twice. A connection with no request, a bad one or an unknown token
//! is closed without a byte of any file.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::Endpoint;
use iroh::endpoint::{Connection, ConnectionError, Incoming, VarInt};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use crate::disk_error::DiskError;
use bloop_file_layer::{FileError, FileKey};
use crate::listing::list_paths;
use crate::meter::Meter;
use crate::nearby::NEARBY_ALPN;
use crate::outgoing::Outgoing;
use crate::resume::{Have, MAX_HAVE_LEN};
use crate::send::send_resumed;
use crate::ticket::{REQUEST_LEN, Request, TOKEN_LEN, Ticket, Token};
use crate::transfer::{CANCELLED, FAILED, MAX_LANES, PAUSED, lock};

/// Connection close code: no offer has this token (withdrawn, already fetched, or never made).
pub(crate) const NO_OFFER: u32 = 2;
/// Connection close code: no request, or one that doesn't read.
const BAD_REQUEST: u32 = 3;
/// How long a new connection has to send its request.
const REQUEST_WAIT: Duration = Duration::from_secs(10);
/// How long the sender waits, after the receiver's answer, for it to close the connections.
const CLOSE_WAIT: Duration = Duration::from_secs(5);
/// How long a failed send waits for the receiver's reason for closing.
const REASON_WAIT: Duration = Duration::from_secs(2);

/// Where an offer is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendStatus {
    /// Waiting for the receiver; nothing has been read or sent.
    Waiting,
    /// The receiver came for it; the files are going.
    Sending,
    /// Every file arrived and checked out.
    Sent {
        /// Files the receiver saved.
        files: u64,
    },
    /// The transfer failed, for this reason.
    Failed(String),
    /// Taken back before the receiver came.
    Withdrawn,
    /// The receiver paused; the offer waits for it to resume (or for [`Outbox::cancel`]).
    Paused,
    /// Cancelled by either side; the receiver deletes its partial files.
    Cancelled,
}

impl SendStatus {
    /// True once nothing more will happen to the offer.
    pub fn is_over(&self) -> bool {
        matches!(self, Self::Sent { .. } | Self::Failed(_) | Self::Withdrawn | Self::Cancelled)
    }
}

/// A new offer: the ticket to give the receiver, and how it goes.
pub struct Offered {
    /// For the receiver, through the encrypted channel the two already share.
    pub ticket: Ticket,
    /// Follows the offer from [`SendStatus::Waiting`] to its end.
    pub status: watch::Receiver<SendStatus>,
    /// File bytes sent so far.
    pub meter: Meter,
}

/// An offer the receiver hasn't come for yet (or is coming back to after a pause).
struct Waiting {
    items: Vec<Outgoing>,
    /// One per connection the ticket asks for, filled as they arrive.
    lanes: Vec<Option<Connection>>,
    status: watch::Sender<SendStatus>,
    meter: Meter,
    /// What a resuming receiver says it has (from its first connection's request).
    have: Option<Have>,
}

/// Every offer on the endpoint: waiting, or being sent (its connections, so it can be cancelled).
#[derive(Default)]
struct Book {
    waiting: HashMap<Token, Waiting>,
    sending: HashMap<Token, Vec<Connection>>,
}

type Offers = Arc<Mutex<Book>>;

/// Offers waiting on one endpoint, which this serves.
pub struct Outbox {
    endpoint: Endpoint,
    offers: Offers,
    accepting: JoinHandle<()>,
}

impl Outbox {
    /// Serves offers on `endpoint`: every connection it accepts from now on is taken as a
    /// request for one. Must be called inside a tokio runtime.
    pub fn new(endpoint: Endpoint) -> Self {
        Self::serving(endpoint, None)
    }

    /// The same on a Nearby endpoint ([`crate::nearby_builder`]): connections that come to pair
    /// over the link ([`NEARBY_ALPN`]) go to `nearby` instead, for [`crate::NearbyHost::accept`].
    pub fn with_nearby(endpoint: Endpoint, nearby: mpsc::UnboundedSender<Connection>) -> Self {
        Self::serving(endpoint, Some(nearby))
    }

    fn serving(endpoint: Endpoint, nearby: Option<mpsc::UnboundedSender<Connection>>) -> Self {
        let offers = Offers::default();
        let accepting = tokio::spawn(accept_loop(endpoint.clone(), offers.clone(), nearby));
        Self { endpoint, offers, accepting }
    }

    /// The endpoint offers are served on.
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// Offers the files and folders at `paths` over `lanes` connections (1 to
    /// [`MAX_LANES`]; more are capped). Lists them now (names and sizes only, nothing read):
    /// a missing path fails here.
    pub fn offer(&self, paths: &[PathBuf], lanes: usize) -> Result<Offered, DiskError> {
        let (items, totals) = list_paths(paths)?;
        let mut token = [0u8; TOKEN_LEN];
        getrandom::fill(&mut token).map_err(|_| FileError::Random)?;
        let lanes = lanes.clamp(1, MAX_LANES);
        let (status, watching) = watch::channel(SendStatus::Waiting);
        let meter = Meter::new();
        let waiting = Waiting { items, lanes: vec![None; lanes], status, meter: meter.clone(), have: None };
        lock(&self.offers).waiting.insert(token, waiting);
        let ticket = Ticket { addr: self.endpoint.addr(), token, lanes: lanes as u8, totals };
        Ok(Offered { ticket, status: watching, meter })
    }

    /// Takes back an offer the receiver hasn't come for. False if it already has (or the token
    /// names nothing).
    pub fn withdraw(&self, token: &Token) -> bool {
        let Some(waiting) = lock(&self.offers).waiting.remove(token) else { return false };
        for conn in waiting.lanes.iter().flatten() {
            conn.close(VarInt::from_u32(NO_OFFER), b"withdrawn");
        }
        waiting.status.send_replace(SendStatus::Withdrawn);
        true
    }

    /// Stops an offer whatever it is doing: waiting (or paused) it is withdrawn, as
    /// [`SendStatus::Cancelled`]; being sent, its connections close and the receiver deletes its
    /// partial files. False if it is over already.
    pub fn cancel(&self, token: &Token) -> bool {
        let mut book = lock(&self.offers);
        if let Some(waiting) = book.waiting.remove(token) {
            for conn in waiting.lanes.iter().flatten() {
                conn.close(VarInt::from_u32(CANCELLED), b"cancelled");
            }
            waiting.status.send_replace(SendStatus::Cancelled);
            return true;
        }
        // Taken out of `sending`, so the send knows the cancel came from this side.
        let Some(conns) = book.sending.remove(token) else { return false };
        for conn in &conns {
            conn.close(VarInt::from_u32(CANCELLED), b"cancelled");
        }
        true
    }
}

impl Drop for Outbox {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

async fn accept_loop(endpoint: Endpoint, offers: Offers, nearby: Option<mpsc::UnboundedSender<Connection>>) {
    while let Some(incoming) = endpoint.accept().await {
        tokio::spawn(serve(incoming, offers.clone(), nearby.clone()));
    }
}

/// What a connection's request led to.
enum Taken {
    /// No offer has the token.
    Unknown,
    /// The offer has a different number of lanes, or this lane already arrived.
    Bad,
    /// Recorded; more lanes are still to come.
    Waiting,
    /// That was the last lane: the offer, ready to send.
    Ready(Waiting),
}

async fn serve(incoming: Incoming, offers: Offers, nearby: Option<mpsc::UnboundedSender<Connection>>) {
    let Ok(conn) = incoming.await else { return };
    if conn.alpn() == NEARBY_ALPN {
        // Only a Nearby endpoint offers this protocol, and only that one passes `nearby`.
        if let Some(Err(refused)) = nearby.map(|nearby| nearby.send(conn.clone())) {
            refused.0.close(VarInt::from_u32(BAD_REQUEST), b"not pairing now");
        }
        return;
    }
    let (request, have) = match tokio::time::timeout(REQUEST_WAIT, read_request(&conn, &offers)).await {
        Ok(Some(request)) => request,
        _ => return conn.close(VarInt::from_u32(BAD_REQUEST), b"bad request"),
    };
    match take(&offers, request, have, &conn) {
        Taken::Unknown => conn.close(VarInt::from_u32(NO_OFFER), b"no such offer"),
        Taken::Bad => conn.close(VarInt::from_u32(BAD_REQUEST), b"bad request"),
        Taken::Waiting => {
            // If it goes away before the others arrive, its place frees up for a new try.
            conn.closed().await;
            release(&offers, request, &conn);
        }
        Taken::Ready(waiting) => send(request.token, waiting, offers).await,
    }
}

/// A connection's request, and on the first connection of a resuming receiver what it has. The
/// list is only read for an offer that exists, so a stranger can't make this hold megabytes.
async fn read_request(conn: &Connection, offers: &Offers) -> Option<(Request, Option<Have>)> {
    let mut recv = conn.accept_uni().await.ok()?;
    let mut head = [0u8; REQUEST_LEN];
    recv.read_exact(&mut head).await.ok()?;
    let request = Request::from_bytes(&head)?;
    if request.lane != 0 || !lock(offers).waiting.contains_key(&request.token) {
        return recv.read_to_end(0).await.ok().map(|_| (request, None));
    }
    let rest = recv.read_to_end(MAX_HAVE_LEN).await.ok()?;
    if rest.is_empty() {
        return Some((request, None));
    }
    Some((request, Some(Have::from_bytes(&rest)?)))
}

fn take(offers: &Offers, request: Request, have: Option<Have>, conn: &Connection) -> Taken {
    let mut book = lock(offers);
    let Some(waiting) = book.waiting.get_mut(&request.token) else { return Taken::Unknown };
    if waiting.lanes.len() != request.lanes || waiting.lanes[request.lane].is_some() {
        return Taken::Bad;
    }
    waiting.lanes[request.lane] = Some(conn.clone());
    if request.lane == 0 {
        waiting.have = have;
    }
    if waiting.lanes.iter().any(Option::is_none) {
        return Taken::Waiting;
    }
    let waiting = book.waiting.remove(&request.token).expect("found above");
    book.sending.insert(request.token, waiting.lanes.iter().flatten().cloned().collect());
    Taken::Ready(waiting)
}

/// Empties a gathered lane whose connection closed, if the offer is still waiting on it.
fn release(offers: &Offers, request: Request, conn: &Connection) {
    let mut book = lock(offers);
    let Some(waiting) = book.waiting.get_mut(&request.token) else { return };
    let slot = &mut waiting.lanes[request.lane];
    if slot.as_ref().is_some_and(|held| held.stable_id() == conn.stable_id()) {
        *slot = None;
    }
}

async fn send(token: Token, waiting: Waiting, offers: Offers) {
    let Waiting { items, lanes, status, meter, have } = waiting;
    let conns: Vec<Connection> = lanes.into_iter().flatten().collect();
    status.send_replace(SendStatus::Sending);
    let result = match FileKey::random() {
        Some(key) => send_resumed(&conns, &key, items.clone(), have, &meter).await,
        None => Err(DiskError::from(FileError::Random).into()),
    };
    let cancelled_here = lock(&offers).sending.remove(&token).is_none();
    if result.is_err() && !cancelled_here {
        // The receiver stopping a stream can reach us before its close frame says why (paused,
        // cancelled): give the reason a moment to arrive, or a pause would read as a failure.
        let _ = tokio::time::timeout(REASON_WAIT, futures_util::future::join_all(conns.iter().map(Connection::closed))).await;
    }
    match result {
        Ok(files) => {
            // The receiver closes once it has everything; closing first could cut off its end.
            let _ = tokio::time::timeout(CLOSE_WAIT, conns[0].closed()).await;
            status.send_replace(SendStatus::Sent { files });
        }
        Err(_) if !cancelled_here && closed_with(&conns, PAUSED) => {
            // The receiver paused: the offer waits for it to come back for the rest.
            let lanes = vec![None; conns.len()];
            status.send_replace(SendStatus::Paused);
            lock(&offers).waiting.insert(token, Waiting { items, lanes, status, meter, have: None });
        }
        Err(_) if cancelled_here || closed_with(&conns, CANCELLED) => {
            status.send_replace(SendStatus::Cancelled);
        }
        Err(e) => {
            for conn in &conns {
                conn.close(VarInt::from_u32(FAILED), b"failed");
            }
            status.send_replace(SendStatus::Failed(e.to_string()));
        }
    }
}

/// True if the receiver closed one of the connections with this code.
fn closed_with(conns: &[Connection], code: u32) -> bool {
    let code = VarInt::from_u32(code);
    conns.iter().any(|conn| matches!(conn.close_reason(), Some(ConnectionError::ApplicationClosed(close)) if close.error_code == code))
}
