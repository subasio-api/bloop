//! The receiving side of an offer: once its person has said yes, the receiver dials the sender's
//! endpoint from the [`Ticket`], asks for the offer on every connection, and saves the files
//! ([`crate::receive_files_metered`]). Until then nothing connects, so nothing can arrive.
//!
//! A [`Fetch`] can also be paused, resumed and cancelled (item 40). Pausing closes the
//! connections and keeps the partial files with every full chunk written and checked; the
//! sender keeps the offer. Resuming fetches the same offer again, telling the sender what is
//! here ([`crate::Have`]), so only the rest comes. Cancelling, from either side, deletes every
//! partial file.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use iroh::Endpoint;
use iroh::endpoint::{Connection, ConnectionError, VarInt};

use crate::endpoint::ALPN;
use crate::incoming::IncomingFiles;
use crate::meter::Meter;
use crate::outbox::NO_OFFER;
use crate::receive::{Received, receive_resumable};
use crate::resume::Have;
use crate::ticket::{Request, Ticket};
use crate::transfer::{Abort, CANCELLED, PAUSED};
use crate::transfer_error::TransferError;

/// Fetches the offer in `ticket` from its sender into `root` (the download folder, which must
/// exist), counting saved file bytes on `meter`. Returns where each file was saved. On failure
/// the files already saved stay and every unfinished one is deleted;
/// [`TransferError::NoOffer`] means the sender has no such offer any more.
pub async fn fetch(endpoint: &Endpoint, ticket: &Ticket, root: impl Into<PathBuf>, meter: &Meter) -> Result<Vec<PathBuf>, TransferError> {
    let mut fetch = Fetch::new(ticket.clone(), root);
    match fetch.run(endpoint, meter, &FetchControl::new()).await? {
        Fetched::Saved(saved) => Ok(saved),
        Fetched::Paused => unreachable!("nothing pauses it"),
    }
}

/// Pauses or cancels a running [`Fetch::run`] from elsewhere. Cloning shares it.
#[derive(Clone)]
pub struct FetchControl {
    stop: Abort,
    cancelled: Arc<AtomicBool>,
}

impl FetchControl {
    pub fn new() -> Self {
        Self { stop: Abort::new(), cancelled: Arc::default() }
    }

    /// Stops the run, keeping what has arrived; it can be run again to resume.
    pub fn pause(&self) {
        self.stop.fire();
    }

    /// Stops the run and deletes every partial file; the sender is told.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.stop.fire();
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

impl Default for FetchControl {
    fn default() -> Self {
        Self::new()
    }
}

/// How a run ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Fetched {
    /// Every file arrived; where each was saved.
    Saved(Vec<PathBuf>),
    /// Paused: run again to resume.
    Paused,
}

/// One offer being fetched, across pauses.
pub struct Fetch {
    ticket: Ticket,
    root: PathBuf,
    /// What arrived before the last pause (partial files and all).
    paused: Option<IncomingFiles>,
}

impl Fetch {
    /// Fetches `ticket` into `root` (the download folder, which must exist).
    pub fn new(ticket: Ticket, root: impl Into<PathBuf>) -> Self {
        Self { ticket, root: root.into(), paused: None }
    }

    /// True if an earlier run paused, so this one resumes.
    pub fn is_paused(&self) -> bool {
        self.paused.is_some()
    }

    /// File bytes kept from before the last pause (whole parts and full chunks, all checked).
    pub fn kept_bytes(&mut self) -> u64 {
        self.paused.as_mut().map_or(0, IncomingFiles::have_bytes)
    }

    /// Gives up a paused fetch: every partial file is deleted (finished files stay).
    pub fn discard(&mut self) {
        self.paused = None;
    }

    /// Fetches (or resumes) until every file is saved, `control` pauses it, or it fails. A failure
    /// or a cancel deletes every partial file, so a later run starts from nothing.
    pub async fn run(&mut self, endpoint: &Endpoint, meter: &Meter, control: &FetchControl) -> Result<Fetched, TransferError> {
        let mut prior = self.paused.take();
        let have = match prior.as_mut() {
            Some(files) => {
                meter.set(files.have_bytes());
                Some(files.have())
            }
            None => None,
        };
        let mut conns = Vec::with_capacity(usize::from(self.ticket.lanes));
        if let Err(e) = dial(endpoint, &self.ticket, have.as_ref(), &mut conns).await {
            let e = why(&conns, e);
            close(&conns, 0);
            // The sender may just be unreachable for now: what arrived stays for the next try,
            // unless the offer is gone (withdrawn or cancelled), which drops (deletes) it.
            if !matches!(e, TransferError::NoOffer | TransferError::Cancelled) {
                self.paused = prior;
            }
            return Err(e);
        }
        // Paused or cancelled while dialling: nothing more arrives.
        if control.stop.is_fired() {
            if control.is_cancelled() {
                close(&conns, CANCELLED);
                return Err(TransferError::Cancelled);
            }
            close(&conns, PAUSED);
            self.paused = prior;
            return Ok(Fetched::Paused);
        }
        // Held to what the person accepted: the ticket's totals.
        let offered = Some(self.ticket.totals);
        let result = receive_resumable(&conns, self.root.clone(), offered, prior, meter, &control.stop).await;
        let code = match &result {
            Ok(Received::Paused(_)) if control.is_cancelled() => CANCELLED,
            Ok(Received::Paused(_)) => PAUSED,
            _ => 0,
        };
        let result = result.map_err(|e| why(&conns, e));
        // Closing tells the sender this side is done, paused or cancelled.
        close(&conns, code);
        match result? {
            Received::Saved(saved) => Ok(Fetched::Saved(saved)),
            // Dropping what arrived deletes every partial file.
            Received::Paused(_) if control.is_cancelled() => Err(TransferError::Cancelled),
            Received::Paused(files) => {
                self.paused = Some(files);
                Ok(Fetched::Paused)
            }
        }
    }
}

/// Makes every connection the ticket asks for, each asking for the offer; the first also says
/// what this side already has.
async fn dial(endpoint: &Endpoint, ticket: &Ticket, have: Option<&Have>, conns: &mut Vec<Connection>) -> Result<(), TransferError> {
    let lanes = usize::from(ticket.lanes);
    for lane in 0..lanes {
        let conn = endpoint.connect(ticket.addr.clone(), ALPN).await.map_err(TransferError::network)?;
        conns.push(conn.clone());
        let mut send = conn.open_uni().await.map_err(TransferError::network)?;
        let request = Request { token: ticket.token, lane, lanes };
        send.write_all(&request.to_bytes()).await.map_err(TransferError::network)?;
        if let (0, Some(have)) = (lane, have) {
            send.write_all(&have.to_bytes()).await.map_err(TransferError::network)?;
        }
        send.finish().map_err(TransferError::network)?;
    }
    Ok(())
}

fn close(conns: &[Connection], code: u32) {
    for conn in conns {
        conn.close(VarInt::from_u32(code), b"done");
    }
}

/// The sender's reason, if it closed a connection with one: no such offer, or cancelled.
fn why(conns: &[Connection], e: TransferError) -> TransferError {
    let closed_with = |code: u32| {
        conns.iter().any(|conn| {
            matches!(conn.close_reason(), Some(ConnectionError::ApplicationClosed(close)) if close.error_code == VarInt::from_u32(code))
        })
    };
    if closed_with(NO_OFFER) {
        TransferError::NoOffer
    } else if closed_with(CANCELLED) {
        TransferError::Cancelled
    } else {
        e
    }
}
