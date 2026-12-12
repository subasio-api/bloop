//! How a send ends: the receiver's close reason is read from the connections.

use std::time::Duration;

use iroh::endpoint::{Connection, ConnectionError, VarInt};

/// How long a failed send waits for the receiver's reason (paused, cancelled) to arrive.
const REASON_WAIT: Duration = Duration::from_secs(2);

/// The receiver stopping a stream can reach us before its close frame says why: give the reason
/// a moment to arrive, or a pause would read as a failure.
pub(crate) async fn wait_for_reason(conns: &[Connection]) {
    let closed = futures_util::future::join_all(conns.iter().map(Connection::closed));
    let _ = tokio::time::timeout(REASON_WAIT, closed).await;
}

/// True if the receiver closed one of the connections with this code.
pub(crate) fn closed_with(conns: &[Connection], code: u32) -> bool {
    let code = VarInt::from_u32(code);
    conns.iter().any(|conn| matches!(conn.close_reason(), Some(ConnectionError::ApplicationClosed(close)) if close.error_code == code))
}
