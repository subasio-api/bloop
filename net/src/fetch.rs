//! The receiving side of an offer: once its person has said yes, the receiver dials the sender's
//! endpoint from the [`Ticket`], asks for the offer on every connection, and saves the files
//! ([`crate::receive_files_metered`]). Until then nothing connects, so nothing can arrive.

use std::path::PathBuf;

use iroh::Endpoint;
use iroh::endpoint::{Connection, ConnectionError, VarInt};

use crate::endpoint::ALPN;
use crate::meter::Meter;
use crate::outbox::NO_OFFER;
use crate::receive::receive_files_metered;
use crate::ticket::{Request, Ticket};
use crate::transfer_error::TransferError;

/// Fetches the offer in `ticket` from its sender into `root` (the download folder, which must
/// exist), counting saved file bytes on `meter`. Returns where each file was saved. On failure
/// the files already saved stay and every unfinished one is deleted;
/// [`TransferError::NoOffer`] means the sender has no such offer any more.
pub async fn fetch(endpoint: &Endpoint, ticket: &Ticket, root: impl Into<PathBuf>, meter: &Meter) -> Result<Vec<PathBuf>, TransferError> {
    let mut conns = Vec::with_capacity(usize::from(ticket.lanes));
    let result = match dial(endpoint, ticket, &mut conns).await {
        Ok(()) => receive_files_metered(&conns, root, meter).await,
        Err(e) => Err(e),
    };
    let result = result.map_err(|e| if refused(&conns) { TransferError::NoOffer } else { e });
    // Closing tells the sender this side is done, either way; a failed dial frees its lanes.
    for conn in &conns {
        conn.close(VarInt::from_u32(0), b"done");
    }
    result
}

/// Makes every connection the ticket asks for, each asking for the offer.
async fn dial(endpoint: &Endpoint, ticket: &Ticket, conns: &mut Vec<Connection>) -> Result<(), TransferError> {
    let lanes = usize::from(ticket.lanes);
    for lane in 0..lanes {
        let conn = endpoint.connect(ticket.addr.clone(), ALPN).await.map_err(TransferError::network)?;
        conns.push(conn.clone());
        let mut send = conn.open_uni().await.map_err(TransferError::network)?;
        let request = Request { token: ticket.token, lane, lanes };
        send.write_all(&request.to_bytes()).await.map_err(TransferError::network)?;
        send.finish().map_err(TransferError::network)?;
    }
    Ok(())
}

/// True if the sender closed any connection because it has no such offer.
fn refused(conns: &[Connection]) -> bool {
    conns.iter().any(|conn| {
        matches!(conn.close_reason(), Some(ConnectionError::ApplicationClosed(close)) if close.error_code == VarInt::from_u32(NO_OFFER))
    })
}
