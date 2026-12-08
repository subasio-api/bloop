//! Places a secret can be kept: the OS key store, a file fallback, and memory.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use keyring_core::{CredentialStore, Entry};
use zeroize::Zeroizing;

/// Secret bytes as read from a store; wiped from memory when dropped.
pub type Secret = Zeroizing<Vec<u8>>;

/// A store could not be reached or could not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError(pub String);

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StoreError {}

impl From<keyring_core::Error> for StoreError {
    fn from(err: keyring_core::Error) -> Self {
        Self(format!("OS key store: {err}"))
    }
}

impl From<io::Error> for StoreError {
    fn from(err: io::Error) -> Self {
        Self(format!("key file: {err}"))
    }
}

/// Named secrets. `get` answers `Ok(None)` only when the store works and holds no such secret;
/// an error means the store itself could not be read.
pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<Secret>, StoreError>;
    fn set(&self, name: &str, secret: &[u8]) -> Result<(), StoreError>;
    /// Removes the secret; succeeds if it was not there.
    fn delete(&self, name: &str) -> Result<(), StoreError>;
}

impl<S: SecretStore + ?Sized> SecretStore for Arc<S> {
    fn get(&self, name: &str) -> Result<Option<Secret>, StoreError> {
        (**self).get(name)
    }
    fn set(&self, name: &str, secret: &[u8]) -> Result<(), StoreError> {
        (**self).set(name, secret)
    }
    fn delete(&self, name: &str) -> Result<(), StoreError> {
        (**self).delete(name)
    }
}

/// The operating system's key store: Windows Credential Manager, the macOS Keychain, or the
/// Secret Service on Linux. Entries are filed under `service`, one per secret name.
pub struct OsKeyStore {
    store: Arc<CredentialStore>,
    service: String,
}

impl OsKeyStore {
    /// The service name the app's secrets are filed under.
    pub const SERVICE: &str = "bloop";

    pub fn open(service: &str) -> Result<Self, StoreError> {
        Ok(Self { store: platform_store()?, service: service.to_owned() })
    }

    fn entry(&self, name: &str) -> Result<Entry, StoreError> {
        Ok(Entry::new_in_store(&self.store, &self.service, name)?)
    }
}

#[cfg(windows)]
fn platform_store() -> Result<Arc<CredentialStore>, StoreError> {
    Ok(windows_native_keyring_store::Store::new()?)
}

#[cfg(target_os = "macos")]
fn platform_store() -> Result<Arc<CredentialStore>, StoreError> {
    Ok(apple_native_keyring_store::keychain::Store::new()?)
}

#[cfg(target_os = "linux")]
fn platform_store() -> Result<Arc<CredentialStore>, StoreError> {
    Ok(zbus_secret_service_keyring_store::Store::new()?)
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn platform_store() -> Result<Arc<CredentialStore>, StoreError> {
    Err(StoreError("no OS key store on this platform yet".into()))
}

impl SecretStore for OsKeyStore {
    fn get(&self, name: &str) -> Result<Option<Secret>, StoreError> {
        match self.entry(name)?.get_secret() {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    fn set(&self, name: &str, secret: &[u8]) -> Result<(), StoreError> {
        Ok(self.entry(name)?.set_secret(secret)?)
    }

    fn delete(&self, name: &str) -> Result<(), StoreError> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(err) => Err(err.into()),
        }
    }
}

/// One file per secret in a folder only this user can read: the fallback for when the OS key
/// store cannot be reached (a Linux desktop without a Secret Service, a locked keychain).
pub struct FileStore {
    dir: PathBuf,
}

impl FileStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn path(&self, name: &str) -> Result<PathBuf, StoreError> {
        let plain = !name.is_empty()
            && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !plain {
            return Err(StoreError(format!("bad secret name {name:?}")));
        }
        Ok(self.dir.join(format!("{name}.key")))
    }
}

impl SecretStore for FileStore {
    fn get(&self, name: &str) -> Result<Option<Secret>, StoreError> {
        match fs::read(self.path(name)?) {
            Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    /// Writes a side file and renames it over the old one, so a crash never leaves half a key.
    fn set(&self, name: &str, secret: &[u8]) -> Result<(), StoreError> {
        let path = self.path(name)?;
        fs::create_dir_all(&self.dir)?;
        let side = path.with_extension("key.new");
        let mut file = owner_only(&side)?;
        file.write_all(secret)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&side, &path)?;
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), StoreError> {
        match fs::remove_file(self.path(name)?) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }
}

/// Creates (or empties) a file that only its owner can read and write.
fn owner_only(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // On Windows a file in the user's app data folder inherits that folder's per-user access.
    options.open(path)
}

/// Secrets in memory only: for tests and for devices simulated in one process.
#[derive(Default)]
pub struct MemoryStore {
    secrets: Mutex<HashMap<String, Vec<u8>>>,
}

impl MemoryStore {
    fn secrets(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<u8>>> {
        self.secrets.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, name: &str) -> Result<Option<Secret>, StoreError> {
        Ok(self.secrets().get(name).cloned().map(Zeroizing::new))
    }
    fn set(&self, name: &str, secret: &[u8]) -> Result<(), StoreError> {
        self.secrets().insert(name.to_owned(), secret.to_vec());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), StoreError> {
        self.secrets().remove(name);
        Ok(())
    }
}
