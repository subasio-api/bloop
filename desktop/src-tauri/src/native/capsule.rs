//! Capsules in the app (C13, items 59 and 10): when nothing gets through, the person makes one
//! `.beam` file for a contact and carries it over by hand (USB stick, mail, anything); only that
//! contact's app opens it, and saves its files into the download folder.
//!
//! The webview names the contact and gets back counts and paths; the files never pass through it.

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use bloop_net::{export_capsule, import_capsule, list_paths};
use serde::Serialize;

use super::contacts::Contacts;
use super::picked::Picked;

/// The file name ending Capsules get.
pub const EXTENSION: &str = "beam";

/// A Capsule made.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MadeView {
    pub path: String,
    pub files: u64,
    pub bytes: u64,
}

/// A Capsule opened.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenedView {
    /// Who made it: their identity key, hex.
    pub from: String,
    /// Where its files were saved.
    pub saved: Vec<String>,
}

/// `paths`, if there are some and the person picked every one.
pub fn checked(picked: &Picked, paths: Vec<String>) -> Result<Vec<PathBuf>, String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    if paths.is_empty() {
        return Err("nothing to put in it".into());
    }
    if let Some(path) = paths.iter().find(|path| !picked.contains(path)) {
        return Err(format!("not picked: {}", path.display()));
    }
    Ok(paths)
}

/// Writes `paths` (see [`checked`]) as one Capsule for `contact` to `out`. Fails, writing
/// nothing, if `contact` is not one of the person's contacts; a Capsule that fails half way is
/// deleted.
pub fn make(contacts: &Contacts, paths: &[PathBuf], contact: &str, out: &Path) -> Result<MadeView, String> {
    let key = contacts.capsule_to(contact)?;
    let (items, totals) = list_paths(paths).map_err(|e| e.to_string())?;
    let written = File::create(out).map_err(|e| format!("can't write the Capsule: {e}")).and_then(|file| {
        let writer = export_capsule(BufWriter::new(file), &key, items).map_err(|e| e.to_string())?;
        let file = writer.into_inner().map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())
    });
    if let Err(e) = written {
        let _ = std::fs::remove_file(out);
        return Err(e);
    }
    Ok(MadeView { path: out.display().to_string(), files: totals.files, bytes: totals.bytes })
}

/// Opens the Capsule at `capsule` with whichever contact's key fits and saves its files into
/// `folder` (made if missing).
pub fn open(contacts: &Contacts, capsule: &Path, folder: &Path) -> Result<OpenedView, String> {
    let keys = contacts.capsules_from_anyone();
    if keys.is_empty() {
        return Err("a Capsule opens only from one of your people, and you have none yet".into());
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("download folder: {e}"))?;
    let input = BufReader::new(File::open(capsule).map_err(|e| format!("can't read the Capsule: {e}"))?);
    let imported = import_capsule(input, &keys, folder).map_err(|e| e.to_string())?;
    let from = imported.from.as_bytes().iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(OpenedView { from, saved: imported.files.iter().map(|path| path.display().to_string()).collect() })
}

#[cfg(test)]
mod tests {
    use bloop_net::Admitted;

    use super::super::contacts::ContactEntry;
    use super::super::tests::TempDir;
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn person(seed: u8) -> String {
        hex(iroh::SecretKey::from_bytes(&[seed; 32]).public().as_bytes())
    }

    /// `me`'s contacts: `them`, paired with `secret`.
    fn book(me: u8, them: u8, secret: u8) -> Contacts {
        let contacts = Contacts::new(Admitted::default());
        let entry = ContactEntry { key: person(them), trusted: false, pair_secret: hex(&[secret; 32]) };
        contacts.sync(&person(me), vec![entry]).unwrap();
        contacts
    }

    #[test]
    fn a_capsule_made_for_a_contact_opens_only_in_their_app() {
        let (src, out, dst) = (TempDir::new("capsule-src"), TempDir::new("capsule-out"), TempDir::new("capsule-dst"));
        let folder = src.0.join("Trip");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.txt"), b"first").unwrap();
        std::fs::write(src.0.join("b.bin"), vec![7u8; 300_000]).unwrap();
        let picked = Picked::default();
        let chosen = vec![folder.clone(), src.0.join("b.bin")];
        picked.allow(chosen.clone());
        let strings: Vec<String> = chosen.iter().map(|p| p.display().to_string()).collect();
        let (alice, bob, eve) = (book(1, 2, 9), book(2, 1, 9), book(3, 1, 8));
        let capsule = out.0.join(format!("for-bob.{EXTENSION}"));

        assert!(checked(&Picked::default(), strings.clone()).is_err(), "only picked paths");
        assert!(checked(&picked, Vec::new()).is_err(), "nothing to put in it");
        let paths = checked(&picked, strings).unwrap();
        assert!(make(&alice, &paths, &person(3), &capsule).is_err(), "only for one of your people");
        assert!(!capsule.exists());
        let made = make(&alice, &paths, &person(2), &capsule).unwrap();
        assert_eq!((made.files, made.bytes), (2, 300_005));

        assert!(open(&eve, &capsule, &dst.0).is_err(), "someone else's app can't open it");
        let opened = open(&bob, &capsule, &dst.0).unwrap();
        assert_eq!(opened.from, person(1));
        assert_eq!(opened.saved.len(), 2);
        assert_eq!(std::fs::read(dst.0.join("Trip").join("a.txt")).unwrap(), b"first");
        assert_eq!(std::fs::read(dst.0.join("b.bin")).unwrap(), vec![7u8; 300_000]);
    }
}
