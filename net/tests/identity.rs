//! The identity key and the endpoint key: create, reload, fallback, migration and replacement.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bloop_net::{
    ENDPOINT_KEY_LIFETIME, EndpointKey, FileStore, IdentityKey, KeyError, MemoryStore, Origin,
    OsKeyStore, Place, Secret, SecretStore, StoreError, Vault, builder,
};
use iroh::RelayMode;
use iroh::endpoint::PortmapperConfig;

/// A temp folder named `bloop-…` (so `npm run clean:temp` finds leftovers), removed on drop,
/// including when a test fails.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
        let name = format!("bloop-net-{label}-{}-{nanos}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(&self.0)
            .expect("read dir")
            .map(|entry| entry.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An OS key store that cannot be reached at all.
struct Unreachable;

impl SecretStore for Unreachable {
    fn get(&self, _: &str) -> Result<Option<Secret>, StoreError> {
        Err(StoreError("locked".into()))
    }
    fn set(&self, _: &str, _: &[u8]) -> Result<(), StoreError> {
        Err(StoreError("locked".into()))
    }
    fn delete(&self, _: &str) -> Result<(), StoreError> {
        Err(StoreError("locked".into()))
    }
}

/// An OS key store that can be read but refuses every write.
struct ReadOnly;

impl SecretStore for ReadOnly {
    fn get(&self, _: &str) -> Result<Option<Secret>, StoreError> {
        Ok(None)
    }
    fn set(&self, _: &str, _: &[u8]) -> Result<(), StoreError> {
        Err(StoreError("read only".into()))
    }
    fn delete(&self, _: &str) -> Result<(), StoreError> {
        Ok(())
    }
}

/// An OS key store that accepts writes but hands back something else.
#[derive(Default)]
struct Garbling(MemoryStore);

impl SecretStore for Garbling {
    fn get(&self, name: &str) -> Result<Option<Secret>, StoreError> {
        Ok(self.0.get(name)?.map(|mut secret| {
            secret[0] ^= 0xff;
            secret
        }))
    }
    fn set(&self, name: &str, secret: &[u8]) -> Result<(), StoreError> {
        self.0.set(name, secret)
    }
    fn delete(&self, name: &str) -> Result<(), StoreError> {
        self.0.delete(name)
    }
}

fn t(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000 + seconds)
}

/// The identity from a vault of `os` with key files in `dir`.
fn load(os: impl SecretStore + 'static, dir: &TempDir) -> IdentityKey {
    IdentityKey::load_or_create(&Vault::new(os, FileStore::new(dir.path()))).expect("identity")
}

#[test]
fn created_once_then_reloaded_from_the_os_store() {
    let os = Arc::new(MemoryStore::default());
    let files = TempDir::new("reload");
    let first = load(os.clone(), &files);
    assert_eq!((first.origin, first.place), (Origin::Created, Place::OsStore));

    let again = load(os.clone(), &files);
    assert_eq!((again.origin, again.place), (Origin::Loaded, Place::OsStore));
    assert_eq!(again.public(), first.public());
    assert!(files.files().is_empty(), "nothing on disk: {:?}", files.files());

    let signature = again.sign(b"challenge");
    first.public().verify(b"challenge", &signature).expect("same key signs");
}

#[test]
fn falls_back_to_a_file_when_the_os_store_is_unreachable() {
    let files = TempDir::new("fallback");
    let first = load(Unreachable, &files);
    assert_eq!((first.origin, first.place), (Origin::Created, Place::Fallback));
    assert_eq!(files.files(), ["identity.key"]);

    let again = load(Unreachable, &files);
    assert_eq!((again.origin, again.place), (Origin::Loaded, Place::Fallback));
    assert_eq!(again.public(), first.public());
}

#[test]
fn falls_back_when_the_os_store_refuses_or_garbles_the_key() {
    let files = TempDir::new("refuse");
    assert_eq!(load(ReadOnly, &files).place, Place::Fallback);

    let other = TempDir::new("garble");
    let garbling = Arc::new(Garbling::default());
    let garbled = load(garbling.clone(), &other);
    assert_eq!(garbled.place, Place::Fallback);
    assert!(garbling.0.get("identity").expect("memory").is_none(), "bad copy removed");
    let again = load(garbling, &other);
    assert_eq!(again.public(), garbled.public());
}

#[test]
fn moves_from_the_fallback_into_the_os_store_once_it_works() {
    let files = TempDir::new("migrate");
    let made = load(Unreachable, &files);

    let os = Arc::new(MemoryStore::default());
    let moved = load(os.clone(), &files);
    assert_eq!((moved.origin, moved.place), (Origin::Migrated, Place::OsStore));
    assert_eq!(moved.public(), made.public());
    assert!(files.files().is_empty(), "key file removed: {:?}", files.files());

    let later = load(os, &files);
    assert_eq!((later.origin, later.place), (Origin::Loaded, Place::OsStore));
    assert_eq!(later.public(), made.public());
}

#[test]
fn a_move_cut_short_is_finished_and_a_different_key_is_never_deleted() {
    let files = TempDir::new("conflict");
    let os = Arc::new(MemoryStore::default());
    let made = load(Unreachable, &files);
    let copy = FileStore::new(files.path()).get("identity").expect("read").expect("file");

    // Same key in both places: the leftover file goes.
    os.set("identity", &copy).expect("set");
    assert_eq!(load(os.clone(), &files).public(), made.public());
    assert!(files.files().is_empty());

    // Different keys: the OS store's is used and the file stays.
    FileStore::new(files.path()).set("identity", &[1; 33]).expect("set");
    let used = load(os.clone(), &files);
    assert_eq!((used.place, used.public()), (Place::OsStore, made.public()));
    assert_eq!(files.files(), ["identity.key"]);
}

#[test]
fn an_unreadable_identity_is_reported_not_replaced() {
    let os = Arc::new(MemoryStore::default());
    os.set("identity", &[1, 2, 3]).expect("set");
    let result = IdentityKey::load_or_create(&Vault::new(os.clone(), MemoryStore::default()));
    assert!(matches!(result, Err(KeyError::Corrupt)));
    assert_eq!(os.get("identity").expect("read").expect("kept").as_slice(), [1, 2, 3]);
}

#[test]
fn the_file_store_refuses_names_that_could_leave_its_folder() {
    let files = TempDir::new("names");
    let store = FileStore::new(files.path());
    for name in ["../identity", "a/b", "C:x", "", "Identity"] {
        assert!(store.set(name, b"x").is_err(), "{name:?} accepted");
    }
    assert!(files.files().is_empty());
}

#[test]
fn the_endpoint_key_is_separate_kept_for_a_day_then_replaced() {
    let vault = Vault::new(MemoryStore::default(), MemoryStore::default());
    let identity = IdentityKey::load_or_create(&vault).expect("identity");

    let first = EndpointKey::current(&vault, &identity, t(0)).expect("created");
    assert_eq!(first.origin, Origin::Created);
    assert_ne!(first.public(), identity.public(), "the network never sees the identity key");
    assert_eq!(first.replaced_at(), t(0) + ENDPOINT_KEY_LIFETIME);

    let day = t(0) + ENDPOINT_KEY_LIFETIME;
    let just_before = day - Duration::from_secs(1);
    let later = EndpointKey::current(&vault, &identity, just_before).expect("kept");
    assert_eq!((later.origin, later.public()), (Origin::Loaded, first.public()));

    let next = EndpointKey::current(&vault, &identity, day).expect("replaced");
    assert_eq!(next.origin, Origin::Created);
    assert_ne!(next.public(), first.public());
    let a_minute_on = day + Duration::from_secs(60);
    let after = EndpointKey::current(&vault, &identity, a_minute_on).expect("kept");
    assert_eq!(after.public(), next.public(), "the new key replaced the old record");
    assert_eq!(IdentityKey::load_or_create(&vault).expect("identity").public(), identity.public());
}

#[test]
fn a_clock_set_back_or_a_bad_record_replaces_the_endpoint_key() {
    let vault = Vault::new(MemoryStore::default(), MemoryStore::default());
    let identity = IdentityKey::load_or_create(&vault).expect("identity");
    let key = EndpointKey::current(&vault, &identity, t(3600)).expect("created");

    let slightly_behind = EndpointKey::current(&vault, &identity, t(3600 - 60)).expect("kept");
    assert_eq!(slightly_behind.public(), key.public(), "a minute of clock drift is fine");
    let far_behind = EndpointKey::current(&vault, &identity, t(0)).expect("replaced");
    assert_ne!(far_behind.public(), key.public());

    let os = Arc::new(MemoryStore::default());
    let vault = Vault::new(os.clone(), MemoryStore::default());
    os.set("endpoint", &[1, 2, 3]).expect("set");
    let fresh = EndpointKey::current(&vault, &identity, t(0)).expect("replaced");
    assert_eq!(fresh.origin, Origin::Created);
}

#[test]
fn the_endpoint_key_falls_back_and_moves_like_the_identity() {
    let files = TempDir::new("endpoint");
    let fallback_vault = Vault::new(Unreachable, FileStore::new(files.path()));
    let identity = IdentityKey::load_or_create(&fallback_vault).expect("identity");
    let key = EndpointKey::current(&fallback_vault, &identity, t(0)).expect("created");
    assert_eq!(files.files(), ["endpoint.key", "identity.key"]);

    let vault = Vault::new(MemoryStore::default(), FileStore::new(files.path()));
    let moved = EndpointKey::current(&vault, &identity, t(60)).expect("moved");
    assert_eq!((moved.origin, moved.public()), (Origin::Migrated, key.public()));
    assert_eq!(files.files(), ["identity.key"]);
}

#[tokio::test]
async fn an_endpoint_runs_under_the_endpoint_key() {
    let vault = Vault::new(MemoryStore::default(), MemoryStore::default());
    let identity = IdentityKey::load_or_create(&vault).expect("identity");
    let key = EndpointKey::current(&vault, &identity, SystemTime::now()).expect("created");
    let endpoint = builder(RelayMode::Disabled)
        .secret_key(key.secret_key())
        .portmapper_config(PortmapperConfig::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .expect("loopback")
        .bind()
        .await
        .expect("binds");
    assert_eq!(endpoint.id(), key.public());
    endpoint.close().await;
}

/// The real OS key store. Strict on Windows and macOS; on Linux it is skipped (with a note)
/// when no Secret Service is running, as on a bare CI machine.
#[test]
fn the_os_key_store_keeps_the_identity_across_reloads() {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    let service = format!("bloop-test-{}-{nanos}", std::process::id());
    let open = || OsKeyStore::open(&service).and_then(|os| os.get("probe").map(|_| os));
    let os = match open() {
        Ok(os) => os,
        Err(err) if cfg!(target_os = "linux") => {
            println!("skipped: no Secret Service here ({err})");
            return;
        }
        Err(err) => panic!("OS key store unavailable: {err}"),
    };
    // Removes the test entry from the real key store even if an assertion fails.
    struct Cleanup(OsKeyStore);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = self.0.delete("identity");
        }
    }
    let os = Cleanup(os);
    let files = TempDir::new("os");

    let first = load(open().expect("reopened"), &files);
    assert_eq!((first.origin, first.place), (Origin::Created, Place::OsStore));
    assert!(os.0.get("identity").expect("read").is_some());

    let again = load(open().expect("reopened"), &files);
    assert_eq!((again.origin, again.public()), (Origin::Loaded, first.public()));
    assert!(files.files().is_empty());

    os.0.delete("identity").expect("deleted");
    assert!(os.0.get("identity").expect("read").is_none());
    os.0.delete("identity").expect("deleting twice is fine");
}
