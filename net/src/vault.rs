//! The OS key store first, a file fallback when it cannot be reached, and a move from the
//! fallback into the OS key store as soon as it can.

use std::path::Path;

use crate::keystore::{FileStore, OsKeyStore, Secret, SecretStore, StoreError};

/// Where a secret is kept now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    OsStore,
    Fallback,
}

/// A secret found in the vault.
pub struct Found {
    pub secret: Secret,
    pub place: Place,
    /// It was in the fallback and has just been moved into the OS key store.
    pub migrated: bool,
}

pub struct Vault {
    os: Box<dyn SecretStore>,
    fallback: Box<dyn SecretStore>,
}

impl Vault {
    pub fn new(os: impl SecretStore + 'static, fallback: impl SecretStore + 'static) -> Self {
        Self { os: Box::new(os), fallback: Box::new(fallback) }
    }

    /// The app's vault: the OS key store, with key files in `dir` as the fallback.
    pub fn open(dir: &Path) -> Self {
        let fallback = FileStore::new(dir);
        match OsKeyStore::open(OsKeyStore::SERVICE) {
            Ok(os) => Self::new(os, fallback),
            Err(err) => Self::new(Unreachable(err), fallback),
        }
    }

    /// Reads a secret, preferring the OS key store.
    ///
    /// A secret found only in the fallback while the OS key store works is moved there. If both
    /// hold the same secret (a move cut short), the fallback copy is removed. If they differ, the
    /// OS key store's wins and the fallback copy is left alone: a key is never thrown away.
    ///
    /// Removing a fallback copy is best effort, so it never stops a key from loading: a copy
    /// left behind matches the OS key store's and is removed on a later read.
    pub fn read(&self, name: &str) -> Result<Option<Found>, StoreError> {
        match self.os.get(name) {
            Ok(Some(secret)) => {
                if matches!(self.fallback.get(name), Ok(Some(copy)) if copy == secret) {
                    let _ = self.fallback.delete(name);
                }
                Ok(Some(Found { secret, place: Place::OsStore, migrated: false }))
            }
            Ok(None) => {
                let Some(secret) = self.fallback.get(name)? else { return Ok(None) };
                if self.keep_in_os(name, &secret)? {
                    let _ = self.fallback.delete(name);
                    return Ok(Some(Found { secret, place: Place::OsStore, migrated: true }));
                }
                Ok(Some(Found { secret, place: Place::Fallback, migrated: false }))
            }
            Err(_) => Ok(self
                .fallback
                .get(name)?
                .map(|secret| Found { secret, place: Place::Fallback, migrated: false })),
        }
    }

    /// Writes a secret to the OS key store, or to the fallback if that fails. An older fallback
    /// copy is removed (best effort, as in [`Vault::read`]); the OS key store's is read first.
    pub fn write(&self, name: &str, secret: &[u8]) -> Result<Place, StoreError> {
        if self.keep_in_os(name, secret)? {
            let _ = self.fallback.delete(name);
            return Ok(Place::OsStore);
        }
        self.fallback.set(name, secret)?;
        Ok(Place::Fallback)
    }

    /// Stores the secret in the OS key store and reads it back. `false` if the store refused
    /// it; an error if it kept something else and that could not be removed again.
    fn keep_in_os(&self, name: &str, secret: &[u8]) -> Result<bool, StoreError> {
        if self.os.set(name, secret).is_err() {
            return Ok(false);
        }
        match self.os.get(name) {
            Ok(Some(back)) if back.as_slice() == secret => Ok(true),
            _ => {
                self.os.delete(name).map_err(|err| {
                    StoreError(format!("OS key store kept a different {name}: {err}"))
                })?;
                Ok(false)
            }
        }
    }
}

/// Stands in for an OS key store that could not be opened.
struct Unreachable(StoreError);

impl SecretStore for Unreachable {
    fn get(&self, _: &str) -> Result<Option<Secret>, StoreError> {
        Err(self.0.clone())
    }
    fn set(&self, _: &str, _: &[u8]) -> Result<(), StoreError> {
        Err(self.0.clone())
    }
    fn delete(&self, _: &str) -> Result<(), StoreError> {
        Err(self.0.clone())
    }
}
