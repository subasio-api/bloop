//! Sending files between two desktop apps over iroh (`docs/connectivity.md`), driven from the
//! webview by the commands in `commands.rs`.
//!
//! The webview only ever handles paths, tickets and counts: files are read from disk and saved
//! to disk here, in Rust. The sender offers the paths the person picked ([`Native::offer`]) and
//! the webview passes the ticket to the other side inside the room's encrypted channel, where
//! that person is asked. Only if they accept does their app come for the files
//! ([`Native::accept`]); until then nothing connects and nothing is read.
//!
//! The endpoint starts on first use, so an app that never sends this way does no network work.

pub mod commands;
pub mod event;
pub mod picked;
pub mod read;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use bloop_net::{Meter, Outbox, Ticket, Token, builder, fetch};
use iroh::RelayMode;
use iroh::endpoint::PortmapperConfig;
use serde::Serialize;
use tokio::sync::OnceCell;

use event::{Emit, report_receive, report_send};
use picked::Picked;

/// Connections one transfer uses (item 36a: four share QUIC's per-connection work).
const LANES: usize = 4;

/// Where the endpoint listens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listen {
    /// Every interface, IPv4 and IPv6, with router port mapping: the app.
    Network,
    /// 127.0.0.1 only, nothing else: two apps on one computer.
    Loopback,
}

/// An offer, as the webview gets it.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OfferView {
    /// Names this transfer in events and in [`Native::withdraw`].
    pub id: String,
    /// For the other side, through the room's encrypted channel only.
    pub ticket: String,
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
}

pub struct Native {
    listen: Listen,
    outbox: OnceCell<Outbox>,
    picked: Picked,
    offers: Mutex<HashMap<String, Token>>,
    next_id: AtomicU64,
    emit: Emit,
}

impl Native {
    pub fn new(listen: Listen, emit: Emit) -> Self {
        Self { listen, outbox: OnceCell::new(), picked: Picked::default(), offers: Mutex::default(), next_id: AtomicU64::new(1), emit }
    }

    /// The paths the person picked or dropped.
    pub fn picked(&self) -> &Picked {
        &self.picked
    }

    /// Offers the picked `paths` (files or folders). Fails, reading nothing, if any of them
    /// wasn't picked by the person or can't be listed. Nothing is sent until the other side
    /// comes for it with the ticket.
    pub async fn offer(&self, paths: Vec<String>) -> Result<OfferView, String> {
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        if paths.is_empty() {
            return Err("nothing to send".to_owned());
        }
        if let Some(path) = paths.iter().find(|path| !self.picked.contains(path)) {
            return Err(format!("not picked: {}", path.display()));
        }
        let outbox = self.outbox().await?;
        let offered = outbox.offer(&paths, LANES).map_err(|e| e.to_string())?;
        let id = self.new_id("send");
        let totals = offered.ticket.totals;
        lock(&self.offers).insert(id.clone(), offered.ticket.token);
        tokio::spawn(report_send(id.clone(), offered.status, offered.meter, totals, self.emit.clone()));
        Ok(OfferView { id, ticket: offered.ticket.encode(), files: totals.files, folders: totals.folders, bytes: totals.bytes })
    }

    /// Takes back offer `id` if the other side hasn't come for it. False otherwise.
    pub async fn withdraw(&self, id: &str) -> bool {
        let Some(token) = lock(&self.offers).remove(id) else { return false };
        match self.outbox.get() {
            Some(outbox) => outbox.withdraw(&token),
            None => false,
        }
    }

    /// Fetches the offer in `ticket` into `folder` (made if missing); call only once the person
    /// has accepted it. Returns the id its events carry; the files arrive in the background.
    pub async fn accept(&self, ticket: &str, folder: PathBuf) -> Result<String, String> {
        let ticket = Ticket::decode(ticket).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&folder).map_err(|e| format!("download folder: {e}"))?;
        let endpoint = self.outbox().await?.endpoint().clone();
        let id = self.new_id("receive");
        let (meter, totals, emit) = (Meter::new(), ticket.totals, self.emit.clone());
        let report_id = id.clone();
        tokio::spawn(async move {
            let fetching = fetch(&endpoint, &ticket, folder, &meter);
            report_receive(report_id, fetching, meter.clone(), totals, emit).await;
        });
        Ok(id)
    }

    /// The endpoint's outbox, binding the endpoint the first time.
    async fn outbox(&self) -> Result<&Outbox, String> {
        let listen = self.listen;
        self.outbox
            .get_or_try_init(|| async move {
                let mut builder = builder(RelayMode::Disabled);
                if listen == Listen::Loopback {
                    builder = builder
                        .portmapper_config(PortmapperConfig::Disabled)
                        .clear_ip_transports()
                        .bind_addr("127.0.0.1:0")
                        .map_err(|e| e.to_string())?;
                }
                let endpoint = builder.bind().await.map_err(|e| e.to_string())?;
                Ok(Outbox::new(endpoint))
            })
            .await
    }

    fn new_id(&self, kind: &str) -> String {
        format!("{kind}-{}", self.next_id.fetch_add(1, Ordering::Relaxed))
    }
}

fn lock<T>(shared: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
