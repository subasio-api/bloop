//! The person's contacts as the app's Rust side needs them (item 10, C-wire): how far each is
//! trusted, which decides the endpoint that deals with them ([`Face`]); their pair secret, for
//! Capsules and for finding each other's shielded onion service; and the endpoint ids learned for
//! Trusted ones, which with the owner's own endpoints are all the home relay serves ([`Admitted`]).
//!
//! The webview keeps contacts (they are made in pairing there) and hands the whole list over on
//! start and after every change ([`Contacts::sync`]). It never sees anything back but errors.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use bloop_net::{Admitted, CapsuleKey, DiscoveryKey, DiscoverySecret, Face, Trust, face_for};
use iroh::{EndpointId, PublicKey};
use serde::Deserialize;
use zeroize::Zeroizing;

/// A contact as the webview hands it over.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ContactEntry {
    /// Their identity key, hex.
    pub key: String,
    /// The person said they may see this device's internet address.
    pub trusted: bool,
    /// The 32-byte pair secret, hex.
    pub pair_secret: String,
}

struct Known {
    trust: Trust,
    pair_secret: Zeroizing<[u8; 32]>,
    /// Their endpoints seen in offers they made while Trusted.
    endpoints: HashSet<EndpointId>,
}

#[derive(Default)]
struct Book {
    me: Option<PublicKey>,
    contacts: HashMap<PublicKey, Known>,
    /// This app's own endpoints (the open one; its key changes daily, so there may be several).
    own: HashSet<EndpointId>,
}

pub struct Contacts {
    book: Mutex<Book>,
    admitted: Admitted,
}

impl Contacts {
    /// No contacts yet; `admitted` is the home relay's list, kept up to date from here on.
    pub fn new(admitted: Admitted) -> Self {
        Self { book: Mutex::default(), admitted }
    }

    /// Who the home relay serves.
    pub fn admitted(&self) -> &Admitted {
        &self.admitted
    }

    fn book(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Replaces the list with `entries`, `me` being this device's identity key (hex). Endpoints
    /// learned for a contact still on the list are kept; a contact no longer Trusted, or gone, is
    /// no longer served by the home relay. Fails, changing nothing, if any key doesn't read.
    pub fn sync(&self, me: &str, entries: Vec<ContactEntry>) -> Result<(), String> {
        let me = identity(me)?;
        let mut read = HashMap::new();
        for entry in entries {
            let key = identity(&entry.key)?;
            let pair_secret = Zeroizing::new(secret(&entry.pair_secret)?);
            let trust = if entry.trusted { Trust::Trusted } else { Trust::Untrusted };
            read.insert(key, (trust, pair_secret));
        }
        let mut book = self.book();
        let mut old = std::mem::take(&mut book.contacts);
        book.contacts = read
            .into_iter()
            .map(|(key, (trust, pair_secret))| {
                let endpoints = old.remove(&key).map(|known| known.endpoints).unwrap_or_default();
                (key, Known { trust, pair_secret, endpoints })
            })
            .collect();
        book.me = Some(me);
        self.refresh(&book);
        Ok(())
    }

    /// The endpoint for dealing with `contact` (an identity key, hex). Someone in a room who is
    /// not a contact (`None`) gets the open one, as the room itself already shows them this
    /// device's address (owner decision, "Browsers and trust"). A contact that is not Trusted,
    /// and a key that is not (yet) on the list, get the shielded one: never the open endpoint.
    pub fn face(&self, contact: Option<&str>) -> Result<Face, String> {
        let Some(contact) = contact else { return Ok(Face::Open) };
        let key = identity(contact)?;
        let trust = self.book().contacts.get(&key).map(|known| known.trust).unwrap_or_default();
        Ok(face_for(trust, false))
    }

    /// `endpoint` made an offer as `contact`; if they are Trusted, the home relay serves it.
    pub fn learn(&self, contact: &str, endpoint: EndpointId) {
        if let Ok(key) = identity(contact) {
            self.learn_key(&key, endpoint);
        }
    }

    /// `endpoint` is `contact`'s (from an offer, or their record found by lookup); if they are
    /// Trusted, the home relay serves it.
    pub fn learn_key(&self, key: &PublicKey, endpoint: EndpointId) {
        let mut book = self.book();
        let Some(known) = book.contacts.get_mut(key) else { return };
        if known.trust == Trust::Trusted {
            known.endpoints.insert(endpoint);
            self.refresh(&book);
        }
    }

    /// One of this app's own open endpoints; the home relay serves it.
    pub fn own(&self, endpoint: EndpointId) {
        let mut book = self.book();
        book.own.insert(endpoint);
        self.refresh(&book);
    }

    fn refresh(&self, book: &Book) {
        let trusted = book.contacts.values().filter(|known| known.trust == Trust::Trusted);
        let theirs = trusted.flat_map(|known| known.endpoints.iter().copied());
        self.admitted.set(book.own.iter().copied().chain(theirs));
    }

    /// The key for a Capsule from this device to `contact`.
    pub fn capsule_to(&self, contact: &str) -> Result<CapsuleKey, String> {
        let key = identity(contact)?;
        let book = self.book();
        let me = book.me.ok_or("contacts not loaded yet")?;
        let known = book.contacts.get(&key).ok_or("not one of your people")?;
        Ok(CapsuleKey::new(&known.pair_secret, me, key))
    }

    /// The keys a Capsule made for this device by any contact opens with.
    pub fn capsules_from_anyone(&self) -> Vec<CapsuleKey> {
        let book = self.book();
        let Some(me) = book.me else { return Vec::new() };
        book.contacts.iter().map(|(key, known)| CapsuleKey::new(&known.pair_secret, *key, me)).collect()
    }

    /// What this device's shielded onion service lists: one key per contact that is not Trusted.
    pub fn shield_listing(&self) -> Vec<DiscoveryKey> {
        let book = self.book();
        let Some(me) = book.me else { return Vec::new() };
        let untrusted = book.contacts.values().filter(|known| known.trust != Trust::Trusted);
        untrusted.map(|known| DiscoverySecret::for_pair(&known.pair_secret, &me).public()).collect()
    }

    /// This device's identity key and each Trusted contact's key and pair secret, for finding
    /// their records; `None` before the first sync.
    pub fn trusted(&self) -> Option<(PublicKey, Vec<(PublicKey, Zeroizing<[u8; 32]>)>)> {
        let book = self.book();
        let trusted = book.contacts.iter().filter(|(_, known)| known.trust == Trust::Trusted);
        Some((book.me?, trusted.map(|(key, known)| (*key, known.pair_secret.clone())).collect()))
    }

    /// For sealing this device's record for `contact`: this device's key, theirs, the pair
    /// secret and their trust; `None` for someone who is not a contact (or before the first sync).
    pub fn sealing(&self, contact: &str) -> Result<Option<(PublicKey, PublicKey, Zeroizing<[u8; 32]>, Trust)>, String> {
        let key = identity(contact)?;
        let book = self.book();
        let (Some(me), Some(known)) = (book.me, book.contacts.get(&key)) else { return Ok(None) };
        Ok(Some((me, key, known.pair_secret.clone(), known.trust)))
    }

    /// The secret for finding `contact`'s shielded onion service.
    pub fn finding(&self, contact: &str) -> Result<DiscoverySecret, String> {
        let key = identity(contact)?;
        let book = self.book();
        let known = book.contacts.get(&key).ok_or("not one of your people")?;
        Ok(DiscoverySecret::for_pair(&known.pair_secret, &key))
    }
}

fn identity(hex: &str) -> Result<PublicKey, String> {
    let bytes: [u8; 32] = bytes32(hex).ok_or_else(|| format!("not an identity key: {hex}"))?;
    PublicKey::from_bytes(&bytes).map_err(|_| format!("not an identity key: {hex}"))
}

fn secret(hex: &str) -> Result<[u8; 32], String> {
    bytes32(hex).ok_or_else(|| "a pair secret that doesn't read".to_owned())
}

fn bytes32(hex: &str) -> Option<[u8; 32]> {
    let hex = hex.as_bytes();
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (byte, pair) in out.iter_mut().zip(hex.chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
#[path = "contacts_tests.rs"]
mod tests;
