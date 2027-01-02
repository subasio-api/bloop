//! Where the key to the fast lane is kept: on Windows in the system's credential
//! store, elsewhere in a file that only this user can read. Nothing is there before the
//! person gives one, and nothing after they take it away.
use super::Key;
use anyhow::Result;
use std::path::Path;

fn text(key: &Key) -> String {
    format!("{}:{}", key.id, key.secret)
}
#[cfg(any(not(windows), test))]
pub fn load(store: &Path) -> Result<Option<Key>> {
    match std::fs::read_to_string(store.join("lane.key")) {
        Ok(kept) => Ok(Some(Key::read(&kept)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
#[cfg(any(not(windows), test))]
pub fn keep(store: &Path, key: Option<&Key>) -> Result<()> {
    use std::io::Write;
    let path = store.join("lane.key");
    let Some(key) = key else {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    };
    // Readable by this user only, and whole before it has its name.
    let mut file = tempfile::NamedTempFile::new_in(store)?;
    file.write_all(text(key).as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

#[cfg(all(windows, not(test)))]
pub use system::{keep, load};
#[cfg(all(windows, not(test)))]
mod system {
    use super::*;
    use keyring_core::{Entry, Error, api::CredentialStore};

    fn entry(store: &Path) -> Result<Entry> {
        // Named after this copy's identity, so no two data folders share one.
        let identity = std::fs::read(store.join("identity"))?;
        let name = blake3::derive_key("bloop fast lane key name 1", &identity);
        let name = blake3::Hash::from(name).to_hex();
        let kept: std::sync::Arc<CredentialStore> = windows_native_keyring_store::Store::new()?;
        Ok(Entry::new_in_store(&kept, "Bloop fast lane", &name)?)
    }
    pub fn load(store: &Path) -> Result<Option<Key>> {
        match entry(store)?.get_secret() {
            Ok(kept) => Ok(Some(Key::read(&String::from_utf8(kept)?)?)),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn keep(store: &Path, key: Option<&Key>) -> Result<()> {
        let entry = entry(store)?;
        match key {
            Some(key) => Ok(entry.set_secret(text(key).as_bytes())?),
            None => match entry.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(e) => Err(e.into()),
            },
        }
    }
}
