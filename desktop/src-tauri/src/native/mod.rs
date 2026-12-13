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
//!
//! There are two endpoints (`docs/connectivity.md`, "Trust levels decide the mode"): the open
//! one, for Trusted contacts and for people in a room who are not contacts, and the shielded one
//! (`shield.rs`, Tor only) for every other contact. Which one deals with a contact is decided
//! here from the contacts list (`contacts.rs`), never by the webview.

pub mod capsule;
pub mod commands;
pub mod contacts;
pub mod event;
pub mod home_relay;
pub mod nearby;
pub mod picked;
pub mod read;
pub mod receiving;
pub mod save_commands;
pub mod save_folder;
pub mod shield;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use bloop_net::{Admitted, Face, Outbox, Ticket, Token, builder};
use iroh::RelayMode;
use iroh::endpoint::PortmapperConfig;
use serde::Serialize;
use tokio::sync::OnceCell;

use contacts::Contacts;
use event::{Emit, report_send};
use picked::Picked;
use receiving::Receiving;
use shield::{BindShielded, Shielded};

/// Connections one transfer uses (item 36a: four share QUIC's per-connection work).
const LANES: usize = 4;

/// How long the first offer or accept waits to reach a relay before going on without one.
const RELAY_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Where the endpoint listens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listen {
    /// Every interface, IPv4 and IPv6, with router port mapping and n0's public relays: the app.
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
    /// The open endpoint's.
    outbox: OnceCell<Arc<Outbox>>,
    /// The shielded endpoint, started by `bind_shielded` on first use.
    shielded: OnceCell<Shielded>,
    bind_shielded: BindShielded,
    contacts: Arc<Contacts>,
    picked: Picked,
    /// Each offer's outbox (this endpoint's, or a Nearby link's) and token.
    offers: Mutex<HashMap<String, (Arc<Outbox>, Token)>>,
    receiving: Mutex<HashMap<String, Arc<Receiving>>>,
    next_id: AtomicU64,
    emit: Emit,
}

impl Native {
    /// With no contacts yet. On loopback the shielded endpoint is a second loopback endpoint
    /// (tests); on the network there is none until [`Native::with_shield`].
    pub fn new(listen: Listen, emit: Emit) -> Self {
        let bind_shielded: BindShielded = match listen {
            Listen::Loopback => Box::new(|_| Box::pin(async { Ok(Shielded::bare(Arc::new(Outbox::new(loopback().await?)))) })),
            Listen::Network => Box::new(|_| Box::pin(async { Err("no shielded endpoint in this build".to_owned()) })),
        };
        Self {
            listen,
            outbox: OnceCell::new(),
            shielded: OnceCell::new(),
            bind_shielded,
            contacts: Arc::new(Contacts::new(Admitted::default())),
            picked: Picked::default(),
            offers: Mutex::default(),
            receiving: Mutex::default(),
            next_id: AtomicU64::new(1),
            emit,
        }
    }

    /// The contacts to decide faces from, and how the shielded endpoint starts.
    pub fn with_shield(self, contacts: Arc<Contacts>, bind_shielded: BindShielded) -> Self {
        Self { contacts, bind_shielded, ..self }
    }

    /// The person's contacts, as the webview last handed them over.
    pub fn contacts(&self) -> &Arc<Contacts> {
        &self.contacts
    }

    /// The paths the person picked or dropped.
    pub fn picked(&self) -> &Picked {
        &self.picked
    }

    /// Offers the picked `paths` (files or folders) to someone in a room who is not a contact.
    /// Fails, reading nothing, if any of them wasn't picked by the person or can't be listed.
    /// Nothing is sent until the other side comes for it with the ticket.
    pub async fn offer(&self, paths: Vec<String>) -> Result<OfferView, String> {
        self.offer_to(paths, None).await
    }

    /// The same, to `contact` (an identity key, hex) if they are one: from the endpoint their
    /// trust allows, so a contact who is not Trusted gets a ticket with no address but Tor.
    pub async fn offer_to(&self, paths: Vec<String>, contact: Option<&str>) -> Result<OfferView, String> {
        let face = self.contacts.face(contact)?;
        let paths = self.checked(paths)?;
        let outbox = match face {
            Face::Open => self.outbox().await?.clone(),
            Face::Shielded => self.shielded().await?.outbox.clone(),
        };
        Ok(self.offer_on(&outbox, &paths)?.0)
    }

    /// Offers the picked `paths` from `outbox` (a Nearby link's): the view, and the ticket to
    /// hand over the link. Withdraw, cancel and progress work as for [`Native::offer`].
    pub fn offer_from(&self, outbox: &Arc<Outbox>, paths: Vec<String>) -> Result<(OfferView, Ticket), String> {
        let paths = self.checked(paths)?;
        self.offer_on(outbox, &paths)
    }

    /// The paths, if there are some and the person picked every one.
    fn checked(&self, paths: Vec<String>) -> Result<Vec<PathBuf>, String> {
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        if paths.is_empty() {
            return Err("nothing to send".to_owned());
        }
        if let Some(path) = paths.iter().find(|path| !self.picked.contains(path)) {
            return Err(format!("not picked: {}", path.display()));
        }
        Ok(paths)
    }

    fn offer_on(&self, outbox: &Arc<Outbox>, paths: &[PathBuf]) -> Result<(OfferView, Ticket), String> {
        let offered = outbox.offer(paths, LANES).map_err(|e| e.to_string())?;
        let id = self.new_id("send");
        let totals = offered.ticket.totals;
        lock(&self.offers).insert(id.clone(), (outbox.clone(), offered.ticket.token));
        tokio::spawn(report_send(id.clone(), offered.status, offered.meter, totals, self.emit.clone()));
        let view = OfferView { id, ticket: offered.ticket.encode(), files: totals.files, folders: totals.folders, bytes: totals.bytes };
        Ok((view, offered.ticket))
    }

    /// Takes back offer `id` if the other side hasn't come for it. False otherwise.
    pub async fn withdraw(&self, id: &str) -> bool {
        let Some((outbox, token)) = lock(&self.offers).remove(id) else { return false };
        outbox.withdraw(&token)
    }

    /// Fetches the offer in `ticket` into `folder` (made if missing); call only once the person
    /// has accepted it. Returns the id its events carry; the files arrive in the background.
    pub async fn accept(&self, ticket: &str, folder: PathBuf) -> Result<String, String> {
        self.accept_from(ticket, folder, None).await
    }

    /// The same, from `contact` if they are one: fetched by the endpoint their trust allows, so
    /// a contact who is not Trusted is reached over Tor only, and never sees this device's
    /// address. A Trusted contact's endpoint is remembered for the home relay.
    pub async fn accept_from(&self, ticket: &str, folder: PathBuf, contact: Option<&str>) -> Result<String, String> {
        let face = self.contacts.face(contact)?;
        let decoded = Ticket::decode(ticket).map_err(|e| e.to_string())?;
        let endpoint = match face {
            Face::Shielded => {
                let contact = contact.ok_or("only a contact is shielded")?;
                let shielded = self.shielded().await?;
                shielded.open_for(&decoded, contact, &self.contacts)?;
                shielded.outbox.endpoint().clone()
            }
            Face::Open => {
                if let Some(contact) = contact {
                    self.contacts.learn(contact, decoded.addr.id);
                }
                self.outbox().await?.endpoint().clone()
            }
        };
        self.accept_on(endpoint, ticket, folder)
    }

    /// The same, fetched from `endpoint` (a Nearby link's).
    pub fn accept_on(&self, endpoint: iroh::Endpoint, ticket: &str, folder: PathBuf) -> Result<String, String> {
        let ticket = Ticket::decode(ticket).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&folder).map_err(|e| format!("download folder: {e}"))?;
        let id = self.new_id("receive");
        let receiving = receiving::start(id.clone(), endpoint, ticket, folder, self.emit.clone());
        let mut all = lock(&self.receiving);
        all.retain(|_, earlier| !earlier.is_over());
        all.insert(id.clone(), receiving);
        Ok(id)
    }

    /// Pauses receive `id`, keeping what arrived. False if there is no such receive.
    pub fn pause(&self, id: &str) -> bool {
        self.steer(id, Receiving::pause)
    }

    /// Resumes paused receive `id` from what it kept. False if there is no such receive.
    pub fn resume(&self, id: &str) -> bool {
        self.steer(id, Receiving::resume)
    }

    /// Cancels transfer `id`, either way: a receive deletes its partial files, a send stops
    /// (waiting, paused or going) and the receiver deletes its own. False if nothing had that id.
    pub fn cancel(&self, id: &str) -> bool {
        if self.steer(id, Receiving::cancel) {
            return true;
        }
        let Some((outbox, token)) = lock(&self.offers).remove(id) else { return false };
        outbox.cancel(&token)
    }

    fn steer(&self, id: &str, how: impl FnOnce(&Receiving)) -> bool {
        let Some(receiving) = lock(&self.receiving).get(id).cloned() else { return false };
        how(&receiving);
        true
    }

    /// The endpoint's outbox, binding the endpoint the first time. On the network it uses n0's
    /// public relays first (item 42): it waits up to [`RELAY_WAIT`] to reach its home relay so
    /// the first ticket carries it, and if none answers, tickets carry only its IP addresses.
    /// The home relay serves this endpoint (the owner's own).
    async fn outbox(&self) -> Result<&Arc<Outbox>, String> {
        let (listen, contacts) = (self.listen, self.contacts.clone());
        self.outbox
            .get_or_try_init(|| async move {
                let endpoint = match listen {
                    Listen::Network => {
                        let endpoint = builder(RelayMode::Default).bind().await.map_err(|e| e.to_string())?;
                        let _ = tokio::time::timeout(RELAY_WAIT, endpoint.online()).await;
                        endpoint
                    }
                    Listen::Loopback => loopback().await?,
                };
                contacts.own(endpoint.id());
                Ok(Arc::new(Outbox::new(endpoint)))
            })
            .await
    }

    /// The shielded endpoint, started the first time (see `shield.rs`).
    async fn shielded(&self) -> Result<&Shielded, String> {
        self.shielded.get_or_try_init(|| (self.bind_shielded)(self.contacts.clone())).await
    }

    fn new_id(&self, kind: &str) -> String {
        format!("{kind}-{}", self.next_id.fetch_add(1, Ordering::Relaxed))
    }
}

/// An endpoint on 127.0.0.1 only, with nothing else: two apps on one computer.
async fn loopback() -> Result<iroh::Endpoint, String> {
    let builder = builder(RelayMode::Disabled).portmapper_config(PortmapperConfig::Disabled).clear_ip_transports();
    builder.bind_addr("127.0.0.1:0").map_err(|e| e.to_string())?.bind().await.map_err(|e| e.to_string())
}

fn lock<T>(shared: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod face_tests;
#[cfg(test)]
mod pause_tests;
#[cfg(test)]
mod tests;
