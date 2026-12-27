//! The key to the stored messages.
//!
//! On Windows it is in the system's credential store. Elsewhere it is a file
//! only this user can read, beside Bloop's identity: a Mac ties a keychain
//! item to one build of an app without an Apple team, and would ask for a
//! password after every update. The tests of this crate use the file everywhere,
//! so they never prompt and leave nothing in anyone's credential store. The file protects a copy of the database that
//! left without it, not against someone who can read this user's files.
use anyhow::{Context, Result, bail};
use std::path::Path;

pub type Key = [u8; 32];
const LOST: &str = "The key to your messages is missing";

/// The saved key. A new one is made only when `fresh`, that is, when there
/// are no messages yet it could fail to open.
#[cfg(any(not(windows), test))]
pub fn key(store: &Path, fresh: bool) -> Result<Key> {
    use std::io::Write;
    let path = store.join("message.key");
    match std::fs::read(&path) {
        Ok(saved) => return saved.try_into().ok().context(LOST),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        Err(_) if !fresh => bail!(LOST),
        Err(_) => {}
    }
    // Made readable by this user only, and whole before it has its name.
    let mut file = tempfile::NamedTempFile::new_in(store)?;
    let key: Key = rand::random();
    file.write_all(&key)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(&path)?;
    #[cfg(unix)]
    std::fs::File::open(store)?.sync_all()?;
    Ok(key)
}

#[cfg(all(windows, not(test)))]
pub use system::key;

#[cfg(windows)]
mod system {
    use super::*;
    use keyring_core::{Entry, Error, api::CredentialStore};

    fn entry(store: &Path) -> Result<Entry> {
        // Named after this copy's identity, so test builds and other data folders
        // never share one.
        let identity = std::fs::read(store.join("identity"))?;
        let name = blake3::derive_key("bloop message key name 1", &identity);
        let name = blake3::Hash::from(name).to_hex();
        let kept: std::sync::Arc<CredentialStore> = windows_native_keyring_store::Store::new()?;
        Ok(Entry::new_in_store(&kept, "Bloop messages", &name)?)
    }
    pub fn key(store: &Path, fresh: bool) -> Result<Key> {
        let entry = entry(store)?;
        match entry.get_secret() {
            Ok(saved) => saved.try_into().ok().context(LOST),
            Err(Error::NoEntry) if fresh => {
                let key: Key = rand::random();
                entry.set_secret(&key)?;
                Ok(key)
            }
            Err(Error::NoEntry) => bail!(LOST),
            Err(e) => Err(e.into()),
        }
    }

    #[cfg(test)]
    #[test]
    fn the_credential_store_keeps_one_key_and_never_replaces_a_lost_one() {
        let dir = tempfile::tempdir().unwrap();
        let identity: Key = rand::random();
        std::fs::write(dir.path().join("identity"), identity).unwrap();
        assert!(key(dir.path(), false).is_err());
        let made = key(dir.path(), true).unwrap();
        let again = key(dir.path(), false).unwrap();
        entry(dir.path()).unwrap().delete_credential().unwrap();
        assert_eq!(made, again);
        assert!(key(dir.path(), false).is_err());
    }
}
