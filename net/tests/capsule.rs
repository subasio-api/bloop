//! Capsules (item 59): a transfer as one encrypted file for a paired contact, and the racer
//! offering one by itself when every live path is blocked.

mod common;

use std::fs::{self, File};
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bloop_net::{
    KnownPaths, CapsuleError, CapsuleKey, CodePairing, IdentityKey, MemoryStore, Outbox, Outgoing, PairCode, RacerConfig, Reached,
    Vault, connect_or_capsule, export_capsule, import_capsule,
};
use common::fake_tor::{FakeTor, addr_of, cut_off};
use common::{TempDir, tree};

const MIB: usize = 1 << 20;

fn identity() -> IdentityKey {
    IdentityKey::load_or_create(&Vault::new(MemoryStore::default(), MemoryStore::default())).expect("identity")
}

/// Pairs two identities by code, as two devices do, and returns their (equal) pair secret.
fn pair(a: &IdentityKey, b: &IdentityKey) -> [u8; 32] {
    let code = PairCode::generate().expect("code");
    let (one, two) = (CodePairing::start(&code), CodePairing::start(&code));
    let (one_says, two_says) = (one.message().to_vec(), two.message().to_vec());
    let (one, two) = (one.receive(&two_says, a).expect("a"), two.receive(&one_says, b).expect("b"));
    let (one_says, two_says) = (one.message().to_vec(), two.message().to_vec());
    let (one, two) = (one.finish(&two_says).expect("a paired"), two.finish(&one_says).expect("b paired"));
    assert_eq!((one.peer, two.peer), (b.public(), a.public()));
    assert_eq!(*one.pair_secret, *two.pair_secret);
    *one.pair_secret
}

fn data(len: usize, seed: u32) -> Vec<u8> {
    (0..len as u32).map(|i| (i.wrapping_add(seed).wrapping_mul(2_654_435_761) >> 24) as u8).collect()
}

/// A folder with a small file, one of several parts, an empty file and an empty folder.
fn some_files(dir: &Path) -> (Vec<Outgoing>, Vec<(&'static str, Vec<u8>)>) {
    let files = vec![("notes.txt", data(1_234, 1)), ("photo.bin", data(17 * MIB + 3, 2)), ("empty.txt", Vec::new())];
    let mut items = vec![Outgoing::folder(&["trip"]), Outgoing::folder(&["trip", "later"])];
    for (name, bytes) in &files {
        let source = dir.join(name);
        fs::write(&source, bytes).unwrap();
        items.push(Outgoing::file(source, &["trip", name]));
    }
    (items, files)
}

fn export(path: &Path, key: &CapsuleKey, items: Vec<Outgoing>) {
    let out = export_capsule(BufWriter::new(File::create(path).unwrap()), key, items).expect("exported");
    out.into_inner().unwrap().sync_all().unwrap();
}

fn import(path: &Path, keys: &[CapsuleKey], root: &Path) -> Result<bloop_net::Imported, CapsuleError> {
    import_capsule(BufReader::new(File::open(path).unwrap()), keys, root)
}

/// Files (not folders) under `dir`, partial ones included.
fn files_in(dir: &Path) -> Vec<String> {
    tree(dir).into_iter().filter(|name| dir.join(name).is_file()).collect()
}

fn check_saved(saved: &[PathBuf], files: &[(&str, Vec<u8>)], root: &Path) {
    assert_eq!(saved.len(), files.len());
    for (path, (name, bytes)) in saved.iter().zip(files) {
        assert_eq!(path, &root.join("trip").join(name));
        assert!(fs::read(path).unwrap() == *bytes, "{name} arrives whole");
    }
    assert_eq!(tree(root), ["trip", "trip/empty.txt", "trip/later", "trip/notes.txt", "trip/photo.bin"]);
}

#[test]
fn a_capsule_opens_for_its_contact_only() {
    let (alice, bob, carol) = (identity(), identity(), identity());
    let (alice_bob, alice_carol, bob_carol) = (pair(&alice, &bob), pair(&alice, &carol), pair(&bob, &carol));
    let src = TempDir::new("capsule-src");
    let (items, files) = some_files(src.path());
    let capsule = src.path().join("for bob.beam");
    export(&capsule, &CapsuleKey::new(&alice_bob, alice.public(), bob.public()), items);

    // Bob tries the key of every contact he has; Alice's opens it.
    let bob_keys = [CapsuleKey::new(&bob_carol, carol.public(), bob.public()), CapsuleKey::new(&alice_bob, alice.public(), bob.public())];
    let at_bob = TempDir::new("capsule-bob");
    let imported = import(&capsule, &bob_keys, at_bob.path()).expect("Bob opens it");
    assert_eq!(imported.from, alice.public());
    check_saved(&imported.files, &files, at_bob.path());

    // Any other key fails, and nothing is saved.
    let others = [
        ("Carol, Alice's other contact", CapsuleKey::new(&alice_carol, alice.public(), carol.public())),
        ("Bob, with only Carol's key", CapsuleKey::new(&bob_carol, carol.public(), bob.public())),
        ("Alice, opening it as if it came from Bob", CapsuleKey::new(&alice_bob, bob.public(), alice.public())),
        ("someone with the right identities and another secret", CapsuleKey::new(&[7; 32], alice.public(), bob.public())),
    ];
    for (who, key) in others {
        let root = TempDir::new("capsule-other");
        assert!(matches!(import(&capsule, &[key], root.path()), Err(CapsuleError::NotForYou)), "{who}");
        assert!(tree(root.path()).is_empty(), "{who}: nothing saved");
    }
}

#[test]
fn a_changed_or_cut_capsule_leaves_no_unchecked_file() {
    let (alice, bob) = (identity(), identity());
    let secret = pair(&alice, &bob);
    let src = TempDir::new("capsule-bad-src");
    let (items, files) = some_files(src.path());
    let capsule = src.path().join("x.beam");
    export(&capsule, &CapsuleKey::new(&secret, alice.public(), bob.public()), items);
    let bytes = fs::read(&capsule).unwrap();
    let keys = [CapsuleKey::new(&secret, alice.public(), bob.public())];

    let mut changed = bytes.clone();
    changed[bytes.len() / 2] ^= 0x20;
    let cut = bytes[..bytes.len() - 1000].to_vec();
    for (what, bad, expected) in [("changed", changed, "Damaged"), ("cut", cut, "Truncated")] {
        let bad_file = src.path().join(format!("{what}.beam"));
        fs::write(&bad_file, bad).unwrap();
        let root = TempDir::new("capsule-bad");
        let err = import(&bad_file, &keys, root.path()).expect_err(what);
        assert_eq!(format!("{err:?}"), expected, "{what}");
        // As in a live transfer, a file that checked out before the damage stays; nothing else
        // does, not even a hidden partial file.
        let left = files_in(root.path());
        assert!(!left.contains(&"trip/photo.bin".to_owned()), "{what}: the damaged file is not saved: {left:?}");
        for name in &left {
            let source = files.iter().find(|(n, _)| format!("trip/{n}") == *name);
            let (_, bytes) = source.unwrap_or_else(|| panic!("{what}: {name} left behind"));
            assert!(fs::read(root.path().join(name)).unwrap() == *bytes, "{what}: {name} is whole");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn with_every_live_path_blocked_a_capsule_is_offered_and_its_files_arrive() {
    tokio::time::timeout(Duration::from_secs(60), async {
        let (owner_id, contact_id) = (identity(), identity());
        let secret = pair(&owner_id, &contact_id);
        // UDP off, the only relay unreachable, and Tor blocked too: the owner's onion service is
        // in its record but nobody can reach it.
        let net = Arc::new(FakeTor::default());
        let owner = cut_off(net.paths(None)).await;
        let contact_tor = net.paths(None);
        let contact = cut_off(contact_tor.clone()).await;
        let addr = addr_of(&owner, [6; 32]);
        let config = RacerConfig {
            tor_after: Duration::from_millis(300),
            capsule_after: Duration::from_secs(2),
            ..RacerConfig::trusted()
        };

        // No route is chosen here: the racer tries every one, Tor's turn comes, then the Capsule.
        let started = tokio::time::Instant::now();
        let reached = connect_or_capsule(&contact, addr, &contact_tor, config.clone(), KnownPaths::default()).await;
        let error = match reached {
            Reached::Capsule { error } => error,
            Reached::Connected(_) => panic!("nothing should get through"),
        };
        assert!(error.is_none(), "the racer offered it, the attempt didn't just fail: {error:?}");
        assert!(started.elapsed() >= config.capsule_after, "offered only after its wait");
        assert!(*net.dials.lock().unwrap() > 0, "Tor had its turn first");
        assert!(!contact_tor.is_linked([6; 32]), "Tor is closed again");

        // The contact makes the Capsule; the owner imports it and the files check out.
        let src = TempDir::new("capsule-offline-src");
        let (items, files) = some_files(src.path());
        let capsule = src.path().join("for owner.beam");
        export(&capsule, &CapsuleKey::new(&secret, contact_id.public(), owner_id.public()), items);
        let root = TempDir::new("capsule-offline-dst");
        let imported = import(&capsule, &[CapsuleKey::new(&secret, contact_id.public(), owner_id.public())], root.path())
            .expect("the owner opens it");
        assert_eq!(imported.from, contact_id.public());
        check_saved(&imported.files, &files, root.path());
        tokio::join!(owner.close(), contact.close());
    })
    .await
    .expect("in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn with_tor_reachable_no_capsule_is_offered() {
    tokio::time::timeout(Duration::from_secs(60), async {
        let net = Arc::new(FakeTor::default());
        let owner = cut_off(net.paths(Some([5; 32]))).await;
        let _outbox = Outbox::new(owner.clone());
        let contact_tor = net.paths(None);
        let contact = cut_off(contact_tor.clone()).await;
        let config = RacerConfig {
            tor_after: Duration::from_millis(300),
            capsule_after: Duration::from_secs(20),
            ..RacerConfig::trusted()
        };
        match connect_or_capsule(&contact, addr_of(&owner, [5; 32]), &contact_tor, config, KnownPaths::default()).await {
            Reached::Connected(connection) => connection.close(0u32.into(), b"done"),
            Reached::Capsule { error } => panic!("Tor works, so no Capsule: {error:?}"),
        }
        tokio::join!(owner.close(), contact.close());
    })
    .await
    .expect("in time");
}
