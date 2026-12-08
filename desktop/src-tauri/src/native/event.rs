//! What the webview hears about a transfer: counts and states only. No file bytes ever go into
//! an event; the files move between Rust and the disk.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use bloop_net::{Meter, SendStatus, Totals, TransferError};
use serde::Serialize;
use tokio::sync::watch;

/// The name of the event the webview listens for.
pub const EVENT: &str = "native-transfer";
/// How often progress is reported while bytes are moving (never while waiting).
const TICK: Duration = Duration::from_millis(250);

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Send,
    Receive,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Offered; the other side hasn't accepted.
    Waiting,
    /// Bytes are moving.
    Active,
    Done,
    Failed,
    /// Taken back before the other side came for it.
    Withdrawn,
}

/// One update about one transfer.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TransferEvent {
    pub id: String,
    pub direction: Direction,
    pub state: State,
    /// File bytes sent (or saved) so far.
    pub done: u64,
    /// File bytes in the whole transfer.
    pub total: u64,
    /// Files in the whole transfer.
    pub files: u64,
    /// Why it failed, in words.
    pub error: Option<String>,
    /// Where the files were saved, once received.
    pub saved: Vec<String>,
}

/// Where events go: the app's event bus, or a list in tests.
pub type Emit = Arc<dyn Fn(TransferEvent) + Send + Sync>;

impl TransferEvent {
    fn new(id: &str, direction: Direction, state: State, done: u64, totals: Totals) -> Self {
        Self { id: id.to_owned(), direction, state, done, total: totals.bytes, files: totals.files, error: None, saved: Vec::new() }
    }
}

/// Reports an offer from waiting to its end: on every change of state, and every [`TICK`]
/// while sending if the count moved.
pub async fn report_send(id: String, mut status: watch::Receiver<SendStatus>, meter: Meter, totals: Totals, emit: Emit) {
    let mut last: Option<TransferEvent> = None;
    loop {
        let now = status.borrow_and_update().clone();
        let mut event = TransferEvent::new(&id, Direction::Send, State::Waiting, meter.bytes(), totals);
        match &now {
            SendStatus::Waiting => {}
            SendStatus::Sending => event.state = State::Active,
            SendStatus::Sent { .. } => event.state = State::Done,
            SendStatus::Failed(why) => {
                event.state = State::Failed;
                event.error = Some(why.clone());
            }
            SendStatus::Withdrawn => event.state = State::Withdrawn,
        }
        if last.as_ref() != Some(&event) {
            emit(event.clone());
            last = Some(event);
        }
        if now.is_over() {
            return;
        }
        let changed = if now == SendStatus::Waiting {
            status.changed().await.is_ok()
        } else {
            tokio::select! {
                changed = status.changed() => changed.is_ok(),
                () = tokio::time::sleep(TICK) => true,
            }
        };
        if !changed {
            // The offer's owner went away (the app is closing) before it ended.
            let mut event = TransferEvent::new(&id, Direction::Send, State::Failed, meter.bytes(), totals);
            event.error = Some("stopped".to_owned());
            emit(event);
            return;
        }
    }
}

/// Runs `fetching` and reports it: active at once, every [`TICK`] while the count moves, then
/// done with where the files went, or failed.
pub async fn report_receive(
    id: String,
    fetching: impl Future<Output = Result<Vec<std::path::PathBuf>, TransferError>>,
    meter: Meter,
    totals: Totals,
    emit: Emit,
) {
    let active = |done| TransferEvent::new(&id, Direction::Receive, State::Active, done, totals);
    let mut reported = 0;
    emit(active(reported));
    tokio::pin!(fetching);
    let result = loop {
        tokio::select! {
            result = &mut fetching => break result,
            () = tokio::time::sleep(TICK) => {
                let done = meter.bytes();
                if done != reported {
                    reported = done;
                    emit(active(done));
                }
            }
        }
    };
    let mut event = TransferEvent::new(&id, Direction::Receive, State::Done, meter.bytes(), totals);
    match result {
        Ok(saved) => event.saved = saved.iter().map(|path| path.display().to_string()).collect(),
        Err(e) => {
            event.state = State::Failed;
            event.error = Some(e.to_string());
        }
    }
    emit(event);
}
