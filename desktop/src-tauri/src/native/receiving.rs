//! One accepted offer arriving, which the person can pause, resume and cancel (item 40).
//!
//! What the person wants is kept in a `watch` channel, so a resume pressed before the pause
//! has taken effect isn't lost, and each go of the fetch gets a fresh [`FetchControl`].

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use bloop_net::{Fetch, FetchControl, Meter, Ticket};
use iroh::Endpoint;
use tokio::sync::watch;

use super::event::{Emit, report_cancelled, report_receive};
use super::lock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Want {
    Run,
    Pause,
    Cancel,
}

/// Steers one receive.
pub struct Receiving {
    want: watch::Sender<Want>,
    /// The go running now.
    control: Mutex<FetchControl>,
}

impl Receiving {
    /// Stops it, keeping what arrived (whole chunks, checked).
    pub fn pause(&self) {
        self.want.send_replace(Want::Pause);
        lock(&self.control).pause();
    }

    /// Carries on from what was kept.
    pub fn resume(&self) {
        self.want.send_if_modified(|want| {
            let paused = *want == Want::Pause;
            if paused {
                *want = Want::Run;
            }
            paused
        });
    }

    /// Stops it and deletes every partial file (files already saved stay); the sender is told.
    pub fn cancel(&self) {
        self.want.send_replace(Want::Cancel);
        lock(&self.control).cancel();
    }

    /// True once it has ended (saved, failed or cancelled).
    pub fn is_over(&self) -> bool {
        self.want.is_closed()
    }
}

/// Starts fetching `ticket` into `folder` in the background, reporting on `emit` under `id`.
pub fn start(id: String, endpoint: Endpoint, ticket: Ticket, folder: PathBuf, emit: Emit) -> Arc<Receiving> {
    let (want, wanting) = watch::channel(Want::Run);
    let receiving = Arc::new(Receiving { want, control: Mutex::new(FetchControl::new()) });
    tokio::spawn(run(id, endpoint, ticket, folder, emit, receiving.clone(), wanting));
    receiving
}

async fn run(id: String, endpoint: Endpoint, ticket: Ticket, folder: PathBuf, emit: Emit, steer: Arc<Receiving>, mut wanting: watch::Receiver<Want>) {
    let totals = ticket.totals;
    let mut fetch = Fetch::new(ticket, folder);
    let meter = Meter::new();
    loop {
        let control = FetchControl::new();
        *lock(&steer.control) = control.clone();
        // Asked for while the last go was ending, before this control existed.
        match *wanting.borrow_and_update() {
            Want::Run => {}
            Want::Pause => control.pause(),
            Want::Cancel => control.cancel(),
        }
        if !report_receive(&id, fetch.run(&endpoint, &meter, &control), &meter, totals, &emit).await {
            break;
        }
        // Paused: wait to be resumed or cancelled.
        let Ok(next) = wanting.wait_for(|want| *want != Want::Pause).await.map(|want| *want) else { break };
        if next == Want::Cancel {
            fetch.discard();
            report_cancelled(&id, &meter, totals, &emit);
            break;
        }
    }
    // Ends `is_over`.
    drop(wanting);
}
