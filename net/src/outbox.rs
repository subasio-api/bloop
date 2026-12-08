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
use iroh::endpoint::{Connection, Incoming, VarInt};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::disk_error::DiskError;
use crate::file_key::FileKey;
use crate::listing::list_paths;
use crate::meter::Meter;
use crate::outgoing::Outgoing;
use crate::send::send_files_metered;
use crate::ticket::{REQUEST_LEN, Request, TOKEN_LEN, Ticket, Token};
use crate::transfer::{FAILED, MAX_LANES, lock};

/// Connection close code: no offer has this token (withdrawn, already fetched, or never made).
pub(crate) const NO_OFFER: u32 = 2;
/// Connection close code: no request, or one that doesn't read.
const BAD_REQUEST: u32 = 3;
/// How long a new connection has to send its request.
const REQUEST_WAIT: Duration = Duration::from_secs(10);
/// How long the sender waits, after the receiver's answer, for it to close the connections.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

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
}

impl SendStatus {
    /// True once nothing more will happen to the offer.
    pub fn is_over(&self) -> bool {
        matches!(self, Self::Sent { .. } | Self::Failed(_) | Self::Withdrawn)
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

/// An offer the receiver hasn't come for yet.
struct Waiting {
    items: Vec<Outgoing>,
    /// One per connection the ticket asks for, filled as they arrive.
    lanes: Vec<Option<Connection>>,
    status: watch::Sender<SendStatus>,
    meter: Meter,
}

type Offers = Arc<Mutex<HashMap<Token, Waiting>>>;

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
        let offers = Offers::default();
        let accepting = tokio::spawn(accept_loop(endpoint.clone(), offers.clone()));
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
        getrandom::fill(&mut token).map_err(|_| crate::file_error::FileError::Random)?;
        let lanes = lanes.clamp(1, MAX_LANES);
        let (status, watching) = watch::channel(SendStatus::Waiting);
        let meter = Meter::new();
        let waiting = Waiting { items, lanes: vec![None; lanes], status, meter: meter.clone() };
        lock(&self.offers).insert(token, waiting);
        let ticket = Ticket { addr: self.endpoint.addr(), token, lanes: lanes as u8, totals };
        Ok(Offered { ticket, status: watching, meter })
    }

    /// Takes back an offer the receiver hasn't come for. False if it already has (or the token
    /// names nothing).
    pub fn withdraw(&self, token: &Token) -> bool {
        let Some(waiting) = lock(&self.offers).remove(token) else { return false };
        for conn in waiting.lanes.iter().flatten() {
            conn.close(VarInt::from_u32(NO_OFFER), b"withdrawn");
        }
        waiting.status.send_replace(SendStatus::Withdrawn);
        true
    }
}

impl Drop for Outbox {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

async fn accept_loop(endpoint: Endpoint, offers: Offers) {
    while let Some(incoming) = endpoint.accept().await {
        tokio::spawn(serve(incoming, offers.clone()));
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

async fn serve(incoming: Incoming, offers: Offers) {
    let Ok(conn) = incoming.await else { return };
    let request = match tokio::time::timeout(REQUEST_WAIT, read_request(&conn)).await {
        Ok(Some(request)) => request,
        _ => return conn.close(VarInt::from_u32(BAD_REQUEST), b"bad request"),
    };
    match take(&offers, request, &conn) {
        Taken::Unknown => conn.close(VarInt::from_u32(NO_OFFER), b"no such offer"),
        Taken::Bad => conn.close(VarInt::from_u32(BAD_REQUEST), b"bad request"),
        Taken::Waiting => {
            // If it goes away before the others arrive, its place frees up for a new try.
            conn.closed().await;
            release(&offers, request, &conn);
        }
        Taken::Ready(waiting) => send(waiting).await,
    }
}

async fn read_request(conn: &Connection) -> Option<Request> {
    let mut recv = conn.accept_uni().await.ok()?;
    let bytes = recv.read_to_end(REQUEST_LEN).await.ok()?;
    Request::from_bytes(&bytes)
}

fn take(offers: &Offers, request: Request, conn: &Connection) -> Taken {
    let mut offers = lock(offers);
    let Some(waiting) = offers.get_mut(&request.token) else { return Taken::Unknown };
    if waiting.lanes.len() != request.lanes || waiting.lanes[request.lane].is_some() {
        return Taken::Bad;
    }
    waiting.lanes[request.lane] = Some(conn.clone());
    if waiting.lanes.iter().any(Option::is_none) {
        return Taken::Waiting;
    }
    Taken::Ready(offers.remove(&request.token).expect("found above"))
}

/// Empties a gathered lane whose connection closed, if the offer is still waiting on it.
fn release(offers: &Offers, request: Request, conn: &Connection) {
    let mut offers = lock(offers);
    let Some(waiting) = offers.get_mut(&request.token) else { return };
    let slot = &mut waiting.lanes[request.lane];
    if slot.as_ref().is_some_and(|held| held.stable_id() == conn.stable_id()) {
        *slot = None;
    }
}

async fn send(waiting: Waiting) {
    let Waiting { items, lanes, status, meter } = waiting;
    let conns: Vec<Connection> = lanes.into_iter().flatten().collect();
    status.send_replace(SendStatus::Sending);
    let result = match FileKey::random() {
        Some(key) => send_files_metered(&conns, &key, items, &meter).await,
        None => Err(DiskError::from(crate::file_error::FileError::Random).into()),
    };
    match result {
        Ok(files) => {
            // The receiver closes once it has everything; closing first could cut off its end.
            let _ = tokio::time::timeout(CLOSE_WAIT, conns[0].closed()).await;
            status.send_replace(SendStatus::Sent { files });
        }
        Err(e) => {
            for conn in &conns {
                conn.close(VarInt::from_u32(FAILED), b"failed");
            }
            status.send_replace(SendStatus::Failed(e.to_string()));
        }
    }
}
