//! The holding area: transfers that arrive while nobody answers wait here
//! until the person returns, picks files and unpacks them.
//!
//! Headless and local only. Nothing here changes the wire: the sender still
//! streams the files it was asked for, and this side writes them here instead
//! of into the save folder.
//!
//! The area is one folder, `Held.noindex`, that
//! - only this user can open (`0700` folders, `0600` files, never executable);
//! - Spotlight skips (the `.noindex` name and a `.metadata_never_index`
//!   marker), and whose files Windows Search skips (created "not content
//!   indexed");
//! - stores every file encrypted under a random key per transfer, so held
//!   bytes are never readable, searchable or openable as they are;
//! - never holds more than each person's and everyone's quota, counting the
//!   whole offer up front, so an unattended computer cannot fill its disk.
//!
//! Removing a transfer overwrites its key first and then deletes its files,
//! so even copies a disk keeps behind cannot be read again.
//!
//! The key sits beside the files, so this protects against indexing, previews,
//! accidental opening and recovery after deletion, not against someone who
//! can already read this user's files. Full-disk encryption covers that.
use crate::files::{atomic, destination, dress, gigabytes, link, mark_received, publish};
use crate::people::{Arrival, People, Refusal};
use anyhow::{Context, Result, bail, ensure};
use protocol::{Digest, Extra, Manifest, More, Thumb};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

/// How long a request waits for an answer before it is held. **[Default]** 60 s.
pub const HOLD_AFTER: Duration = Duration::from_secs(60);
/// The waits Settings offers, in seconds. Anything else falls back to
/// [`HOLD_AFTER`], so a hand-edited settings file cannot hold at once or never.
pub const HOLD_AFTER_CHOICES: [u64; 5] = [30, 60, 120, 300, 600];
/// The wait stored in settings, as the engine uses it. `0` means the default.
pub fn hold_after_secs(secs: u64) -> Duration {
    if HOLD_AFTER_CHOICES.contains(&secs) {
        Duration::from_secs(secs)
    } else {
        HOLD_AFTER
    }
}
/// Free disk space always left over after holding.
const ROOM: u64 = 64 << 20;
const INDEX: &str = "index.json";
const FOLDER: &str = "Held.noindex";

/// Whether a computer nobody has touched for `idle` counts as away. It does
/// once it has been idle as long as a request would wait (`hold_after`): a
/// request then would be held by the timer anyway, so it is held at once.
pub fn away(idle: Duration, hold_after: Duration) -> bool {
    idle >= hold_after
}

/// What happens to a request nobody has answered yet, `waited` after it
/// arrived. `locked` means the screen is locked or the computer is idle.
///
/// Holding needs the person's permission (see [`People::incoming`]). A 0.5
/// sender may also say no with `held_ok`; v0.4.2 senders say nothing, and
/// then the person's own choice decides.
pub fn waiting(people: &People, key: &str, waited: Duration, locked: bool, more: &More) -> Arrival {
    let away = locked || waited >= HOLD_AFTER;
    match people.incoming(key, away) {
        Arrival::Hold if more.v >= 1 && !more.held_ok => Arrival::Ask,
        a => a,
    }
}

/// Why a transfer was not held. The request then stays a normal request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused(pub Refusal);
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            Refusal::NotAllowed => "Holding is off for this person",
            Refusal::PersonFull => "No held space left for this person",
            Refusal::AllFull => "No held space left",
        })
    }
}
impl std::error::Error for Refused {}

/// One held transfer, as the Ready to Accept list shows it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Held {
    pub id: String,
    /// The sending device's key.
    pub peer: String,
    /// Milliseconds since 1970.
    pub held_at: u64,
    /// The sender's wish for how long to keep it, in milliseconds; 0 for
    /// none. The person's own expiry always applies as well.
    pub expiry_ms: u64,
    pub manifest: Manifest,
    pub message: String,
    /// Checked previews from the sender; each `entry` is a manifest position.
    /// Older records have none.
    #[serde(default)]
    pub thumbs: Vec<Thumb>,
    /// When each entry was last changed, as the sender said. Older records
    /// have none, and those files get the date they are saved.
    #[serde(default)]
    pub modified: Vec<u64>,
    /// Which entries your own device marked as programs. Empty for anyone
    /// else, and in older records.
    #[serde(default)]
    pub executable: Vec<bool>,
    /// Every file arrived and matched what was offered.
    pub sealed: bool,
    /// The id of the offer as it was made, when that list carried no hashes
    /// and `manifest` has since been given them. See [`Held::transfer`].
    #[serde(default)]
    pub offered: String,
}
/// Manifests have no `PartialEq`; they compare by their id.
impl PartialEq for Held {
    fn eq(&self, o: &Self) -> bool {
        (
            &self.id,
            &self.peer,
            self.held_at,
            self.expiry_ms,
            &self.message,
            self.sealed,
        ) == (&o.id, &o.peer, o.held_at, o.expiry_ms, &o.message, o.sealed)
            && self.manifest.id() == o.manifest.id()
    }
}

impl Held {
    /// What both sides call this transfer, for replies about it.
    pub fn transfer(&self) -> String {
        if self.offered.is_empty() {
            self.manifest.id()
        } else {
            self.offered.clone()
        }
    }

    /// The bytes this transfer may take, reserved from the start.
    pub fn size(&self) -> u64 {
        files_size(&self.manifest)
    }
}

fn files_size(m: &Manifest) -> u64 {
    m.0.iter()
        .filter(|e| !e.dir)
        .fold(0u64, |a, e| a.saturating_add(e.size))
}

/// What tells one version of an index file from the next without reading it.
#[derive(Clone, Copy, PartialEq)]
struct Stamp(u64, std::time::SystemTime, u64);
fn stamp(m: &fs::Metadata) -> Stamp {
    #[cfg(unix)]
    let file = std::os::unix::fs::MetadataExt::ino(m);
    #[cfg(not(unix))]
    let file = 0;
    Stamp(m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH), file)
}

#[derive(Clone, Serialize, Deserialize)]
struct Index {
    held: Held,
    key: Digest,
}

/// What unpacking did.
#[derive(Debug, Default)]
pub struct Unpacked {
    /// Where each ticked file landed.
    pub saved: Vec<PathBuf>,
    /// Ticked files that did not match what was offered, so were not saved.
    pub refused: Vec<String>,
}

pub struct Vault {
    root: PathBuf,
    /// Checking the quota and reserving space happen as one step.
    lock: Mutex<()>,
    /// Held transfers a [`Bundle`] is writing right now, so no two write
    /// the same one.
    busy: Arc<Mutex<HashSet<String>>>,
    /// Held transfers being unpacked right now. They are not removed or
    /// unpacked again meanwhile.
    opening: Mutex<HashSet<String>>,
    /// Indexes already read and checked. The window asks for the list several
    /// times a second, and one index can name tens of thousands of files.
    read: Mutex<HashMap<String, (Stamp, Arc<Index>)>>,
    /// Lets a test act while a save or a removal is half done.
    #[cfg(test)]
    midway: Mutex<Option<Midway>>,
}
#[cfg(test)]
type Midway = Box<dyn FnOnce(&Vault) + Send>;

/// Marks a held transfer as being unpacked until dropped.
struct Opening<'a>(&'a Vault, &'a str);
impl Drop for Opening<'_> {
    fn drop(&mut self) {
        let mut all = self.0.opening.lock().unwrap_or_else(|e| e.into_inner());
        all.remove(self.1);
    }
}

/// The held transfer is still being written by an earlier connection.
#[derive(Debug)]
pub struct InUse;
impl std::fmt::Display for InUse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Still arriving")
    }
}
impl std::error::Error for InUse {}

impl Vault {
    /// Open or create the holding area inside `parent`, for example the app's
    /// data folder. Never inside the save folder.
    pub fn open(parent: &Path) -> Result<Self> {
        let root = parent.join(FOLDER);
        if let Ok(m) = root.symlink_metadata() {
            ensure!(!link(&m) && m.is_dir(), "Unsafe holding area");
        }
        fs::create_dir_all(&root)?;
        private_dir(&root)?;
        let marker = root.join(".metadata_never_index");
        if marker.symlink_metadata().is_err() {
            new_file(&marker)?;
        }
        Ok(Self {
            root,
            lock: Mutex::new(()),
            busy: Default::default(),
            opening: Default::default(),
            read: Default::default(),
            #[cfg(test)]
            midway: Default::default(),
        })
    }

    /// Carry on a held transfer from `key` for this same offer that stopped
    /// part way, for example because the connection dropped. Its space is
    /// still reserved and what arrived is kept. `None` when there is none;
    /// [`InUse`] while an earlier connection is still writing it.
    pub fn resume(&self, key: &str, manifest: &Manifest) -> Result<Option<Bundle>> {
        let _one = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let want = manifest.id();
        let Some(h) = (self.list().into_iter())
            .find(|h| !h.sealed && h.peer == key && h.manifest.id() == want)
        else {
            return Ok(None);
        };
        let dir = self.dir(&h.id)?;
        let m = dir.symlink_metadata()?;
        ensure!(!link(&m) && m.is_dir(), "Unsafe held transfer");
        let ix = (*self.index(&h.id)?).clone();
        if !self.busy.lock().unwrap().insert(h.id.clone()) {
            return Err(InUse.into());
        }
        Ok(Some(Bundle {
            dir,
            ix,
            busy: self.busy.clone(),
            hashes: Default::default(),
        }))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Held transfers, oldest first, including ones still arriving.
    pub fn list(&self) -> Vec<Held> {
        let mut out = vec![];
        let Ok(dir) = fs::read_dir(&self.root) else {
            return out;
        };
        for e in dir.flatten() {
            if let Ok(ix) = self.index(&e.file_name().to_string_lossy()) {
                out.push(ix.held.clone());
            }
        }
        out.sort_by(|a, b| a.held_at.cmp(&b.held_at).then(a.id.cmp(&b.id)));
        out
    }

    /// Bytes held for the person behind `key`, and for everyone.
    pub fn usage(&self, people: &People, key: &str) -> (u64, u64) {
        let person = people.device(key).map(|(p, _)| p.id.clone());
        let (mut mine, mut all) = (0u64, self.unreadable_bytes());
        for h in self.list() {
            let size = h.size();
            all = all.saturating_add(size);
            let same = h.peer == key
                || person.is_some() && people.device(&h.peer).map(|(p, _)| p.id.clone()) == person;
            if same {
                mine = mine.saturating_add(size);
            }
        }
        (mine, all)
    }

    /// Start holding an offer from `key`. Refused with [`Refused`] when the
    /// person may not hold or the space is taken; then nothing is created.
    /// Pass the checked `extra` and `more`.
    pub fn begin(
        &self,
        people: &People,
        key: &str,
        manifest: &Manifest,
        extra: &Extra,
        more: &More,
        now_ms: u64,
    ) -> Result<Bundle> {
        manifest.validate()?;
        let _one = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let size = files_size(manifest);
        let (mine, all) = self.usage(people, key);
        people.may_hold(key, size, mine, all).map_err(Refused)?;
        if fs2::available_space(&self.root).is_ok_and(|free| size.saturating_add(ROOM) > free) {
            return Err(Refused(Refusal::AllFull).into());
        }
        let id = hex(&rand::random::<[u8; 16]>());
        let dir = self.root.join(&id);
        fs::create_dir(&dir)?;
        private_dir(&dir)?;
        let ix = Index {
            held: Held {
                id,
                peer: key.into(),
                held_at: now_ms,
                expiry_ms: more.expiry_hint.saturating_mul(1000),
                manifest: manifest.clone(),
                message: extra.message.clone(),
                thumbs: more.thumbs.clone(),
                modified: extra.modified.clone(),
                executable: if people.own(key) {
                    extra.executable.clone()
                } else {
                    vec![]
                },
                sealed: false,
                offered: String::new(),
            },
            key: rand::random(),
        };
        if let Err(e) = atomic(&dir.join(INDEX), &serde_json::to_vec(&ix)?) {
            let _ = fs::remove_dir_all(&dir);
            return Err(e);
        }
        self.busy.lock().unwrap().insert(ix.held.id.clone());
        Ok(Bundle {
            dir,
            ix,
            busy: self.busy.clone(),
            hashes: Default::default(),
        })
    }

    /// Unpack only the ticked manifest entries into `root`, then remove the
    /// whole held transfer. Unticked files never reach `root`. A ticked file
    /// that no longer matches what was offered is listed in
    /// [`Unpacked::refused`] and not saved.
    ///
    /// The sender was told these files are safe, so nothing held is deleted
    /// until every ticked file is on disk. If anything goes wrong first, such
    /// as a full disk, `root` is left as it was and the transfer stays held.
    ///
    /// Programs stay programs only if the sender is one of your own devices
    /// in `people`, and was when the files arrived.
    pub fn unpack_for(
        &self,
        id: &str,
        chosen: &BTreeSet<usize>,
        root: &Path,
        people: &People,
    ) -> Result<Unpacked> {
        let dir = self.dir(id)?;
        let _opening = self
            .claim(id)
            .context("These files are already being saved")?;
        let ix = self.index(id)?;
        ensure!(ix.held.sealed, "Still arriving");
        let m = &ix.held.manifest;
        ensure!(chosen.iter().all(|&i| i < m.0.len()), "No such file");
        let need = (chosen.iter().map(|&i| &m.0[i]))
            .filter(|e| !e.dir)
            .fold(0u64, |a, e| a.saturating_add(e.size));
        if let Ok(free) = fs2::available_space(root)
            && need > free
        {
            bail!(
                "Not enough disk space: {} needed, {} free. The files are still held.",
                gigabytes(need),
                gigabytes(free)
            );
        }
        let mut made = Made::default();
        let own = people.own(&ix.held.peer);
        let out = self.save(&ix, &dir, chosen, root, own, &mut made)?;
        made.keep();
        self.forget(id);
        wipe(&dir)?;
        Ok(out)
    }

    /// Decrypt and check every ticked file beside its destination, then give
    /// all of them their names.
    fn save(
        &self,
        ix: &Index,
        dir: &Path,
        chosen: &BTreeSet<usize>,
        root: &Path,
        own: bool,
        made: &mut Made,
    ) -> Result<Unpacked> {
        let m = &ix.held.manifest;
        let mut out = Unpacked::default();
        let mut ready = vec![];
        for &i in chosen {
            let e = &m.0[i];
            let target = made.folders(root, e)?;
            if e.dir {
                continue;
            }
            let mut tmp = tempfile::NamedTempFile::new_in(target.parent().context("No folder")?)?;
            let got = decrypt(ix, dir, i, tmp.as_file_mut())
                .with_context(|| format!("{} could not be saved. It is still held", e.name))?;
            if got != Some(e.hash) {
                out.refused.push(e.name.clone());
                continue;
            }
            mark_received(tmp.path());
            let modified = ix.held.modified.get(i).copied().unwrap_or_default();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                tmp.as_file()
                    .set_permissions(fs::Permissions::from_mode(0o644))?;
            }
            let program = own && ix.held.executable.get(i).copied().unwrap_or_default();
            dress(tmp.as_file(), (modified, program));
            crate::wire::settle(tmp.as_file(), true)?;
            // Closed here, so thousands of files never stay open together.
            ready.push((tmp.into_temp_path(), target));
        }
        #[cfg(test)]
        self.pause();
        for (tmp, target) in ready {
            let path = publish(tmp, &target)?;
            made.files.push(path.clone());
            out.saved.push(path);
        }
        // The held copies are deleted next, so what was saved has to be on the
        // drive first. One full flush covers every file synced above.
        if let Some(path) = out.saved.last() {
            OpenOptions::new().write(true).open(path)?.sync_all()?;
        }
        Ok(out)
    }

    /// Remove a held transfer without unpacking anything.
    pub fn discard(&self, id: &str) -> Result<()> {
        let dir = self.dir(id)?;
        ensure!(dir.symlink_metadata().is_ok(), "No such held transfer");
        // Held until the files are gone, so no save can start half way.
        let _claim = self.claim(id).context("These files are being saved")?;
        #[cfg(test)]
        self.pause();
        self.forget(id);
        wipe(&dir)
    }

    #[cfg(test)]
    fn pause(&self) {
        let act = self.midway.lock().unwrap().take();
        if let Some(act) = act {
            act(self);
        }
    }

    fn forget(&self, id: &str) {
        self.read.lock().unwrap().remove(id);
    }

    /// Take a held transfer for saving or removing, one at a time.
    fn claim<'a>(&'a self, id: &'a str) -> Option<Opening<'a>> {
        let mut taken = self.opening.lock().unwrap_or_else(|e| e.into_inner());
        // Built only on success: dropping one gives the claim up.
        taken.insert(id.to_owned()).then(|| Opening(self, id))
    }

    /// Remove held transfers that never finished arriving, for example
    /// because Bloop quit while they came in. Only call this while nothing
    /// is arriving. Returns the ids removed.
    ///
    /// Only what can never be opened again is removed: transfers this build
    /// can read that were never sealed, folders whose index was never written
    /// (no key, so nothing in them can be read), and removals that were cut
    /// off after their key was overwritten. A transfer whose index this build
    /// cannot read, because a newer Bloop wrote it (an update that was then
    /// undone) or the disk damaged it, is left exactly as it is; see
    /// [`Vault::unreadable`].
    pub fn sweep(&self) -> Vec<String> {
        let mut gone = vec![];
        let Ok(entries) = fs::read_dir(&self.root) else {
            return gone;
        };
        for e in entries.flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            let Ok(dir) = self.dir(&id) else { continue };
            if !dir
                .symlink_metadata()
                .is_ok_and(|m| !link(&m) && m.is_dir())
            {
                continue;
            }
            let leftover = match self.index(&id) {
                Ok(ix) => !ix.held.sealed,
                Err(_) => keyless(&dir),
            };
            if leftover && wipe(&dir).is_ok() {
                gone.push(id);
            }
        }
        gone
    }

    /// Held transfers kept in the area whose index this build cannot read:
    /// written by a newer Bloop, or damaged. They are never listed, unpacked,
    /// expired or swept here, so a newer Bloop still finds them intact.
    pub fn unreadable(&self) -> Vec<String> {
        let mut out = vec![];
        let Ok(entries) = fs::read_dir(&self.root) else {
            return out;
        };
        for e in entries.flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            let Ok(dir) = self.dir(&id) else { continue };
            if dir
                .symlink_metadata()
                .is_ok_and(|m| !link(&m) && m.is_dir())
                && self.index(&id).is_err()
                && !keyless(&dir)
            {
                out.push(id);
            }
        }
        out.sort();
        out
    }

    /// Bytes on disk taken by [`Vault::unreadable`] transfers. They still
    /// count against the overall cap, so keeping them can never let the area
    /// grow past it.
    fn unreadable_bytes(&self) -> u64 {
        let mut total = 0u64;
        for id in self.unreadable() {
            let Ok(entries) = fs::read_dir(self.root.join(id)) else {
                continue;
            };
            for e in entries.flatten() {
                if let Ok(m) = e.path().symlink_metadata()
                    && !link(&m)
                    && m.is_file()
                {
                    total = total.saturating_add(m.len());
                }
            }
        }
        total
    }

    /// Remove held transfers older than their person allows, or than the
    /// sender asked for. Returns the ids removed.
    pub fn expire(&self, people: &People, now_ms: u64) -> Vec<String> {
        let mut gone = vec![];
        for h in self.list() {
            let hinted = h.expiry_ms > 0 && now_ms.saturating_sub(h.held_at) >= h.expiry_ms;
            if (hinted || people.expired(&h.peer, h.held_at, now_ms)) && self.discard(&h.id).is_ok()
            {
                gone.push(h.id);
            }
        }
        gone
    }

    fn dir(&self, id: &str) -> Result<PathBuf> {
        ensure!(
            id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "No such held transfer"
        );
        Ok(self.root.join(id))
    }

    fn index(&self, id: &str) -> Result<Arc<Index>> {
        let p = self.dir(id)?.join(INDEX);
        let m = p.symlink_metadata()?;
        ensure!(!link(&m) && m.is_file(), "Unsafe held transfer");
        let now = stamp(&m);
        if let Some((then, ix)) = self.read.lock().unwrap().get(id)
            && *then == now
        {
            return Ok(ix.clone());
        }
        let ix: Index = serde_json::from_slice(&fs::read(&p)?)?;
        ensure!(ix.held.id == id, "Mixed-up held transfer");
        ix.held.manifest.validate()?;
        let ix = Arc::new(ix);
        let mut read = self.read.lock().unwrap();
        read.insert(id.to_owned(), (now, ix.clone()));
        Ok(ix)
    }
}

/// A held transfer while its files arrive.
pub struct Bundle {
    dir: PathBuf,
    ix: Index,
    busy: Arc<Mutex<HashSet<String>>>,
    /// Each file's hash as the sender gave it after the data, when the list
    /// came without them.
    hashes: Mutex<Option<HashMap<usize, Digest>>>,
}

impl Drop for Bundle {
    fn drop(&mut self) {
        let mut busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        busy.remove(&self.ix.held.id);
    }
}

// By hand, so the transfer's key never reaches a log.
impl std::fmt::Debug for Bundle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bundle")
            .field("id", &self.ix.held.id)
            .finish_non_exhaustive()
    }
}

impl Bundle {
    pub fn id(&self) -> &str {
        &self.ix.held.id
    }

    /// Bytes of manifest entry `entry` stored so far. Transfers store each
    /// file's pieces in order, so this is how far it got; the whole file is
    /// still checked when sealing.
    pub fn stored(&self, entry: usize) -> u64 {
        let size = self.ix.held.manifest.0.get(entry).map_or(0, |e| e.size);
        (data(&self.dir, entry).symlink_metadata().ok())
            .filter(|m| !link(m) && m.is_file())
            .map_or(0, |m| m.len().min(size))
    }

    /// Store `bytes` of manifest entry `entry` at `offset`, encrypted. Never
    /// more than the offer said, so a sender cannot exceed what was reserved.
    pub fn write(&self, entry: usize, offset: u64, bytes: &[u8]) -> Result<()> {
        let e = self.ix.held.manifest.0.get(entry).context("No such file")?;
        ensure!(!e.dir, "Not a file");
        ensure!(
            offset
                .checked_add(bytes.len() as u64)
                .is_some_and(|end| end <= e.size),
            "More than was offered"
        );
        let mut buf = bytes.to_vec();
        let mut ks = stream(&self.ix.key, entry);
        ks.set_position(offset);
        xor(&mut ks, &mut buf);
        let mut f = new_file(&data(&self.dir, entry))?;
        f.seek(SeekFrom::Start(offset))?;
        f.write_all(&buf)?;
        Ok(())
    }

    /// The offer's list carries no hashes; they follow each file.
    pub(crate) fn expect_hashes(&self) {
        *self.hashes.lock().unwrap() = Some(HashMap::new());
    }
    pub(crate) fn hashed(&self, entry: usize, hash: Digest) {
        if let Some(all) = self.hashes.lock().unwrap().as_mut() {
            all.insert(entry, hash);
        }
    }
    /// The digests of the pieces stored in the first `upto` bytes of a file.
    pub(crate) fn pieces(&self, entry: usize, upto: u64) -> Result<Vec<Digest>> {
        let size = self
            .ix
            .held
            .manifest
            .0
            .get(entry)
            .context("No such file")?
            .size;
        let mut digests = vec![];
        if upto == 0 {
            return Ok(digests);
        }
        let mut f = File::open(data(&self.dir, entry))?;
        let mut ks = stream(&self.ix.key, entry);
        let mut buf = vec![0; protocol::CHUNK];
        let mut at = 0;
        while at < upto {
            let n = (upto - at).min(buf.len() as u64) as usize;
            f.read_exact(&mut buf[..n])?;
            xor(&mut ks, &mut buf[..n]);
            digests.push(crate::tree::piece_digest(at, &buf[..n], size));
            at += n as u64;
        }
        Ok(digests)
    }

    /// Every file has arrived: check each against the offer and mark the
    /// transfer ready to accept. Anything missing or different is an error,
    /// and the transfer stays unsealed.
    pub fn seal(mut self) -> Result<Held> {
        if let Some(hashes) = self.hashes.get_mut().unwrap().take() {
            let offered = self.ix.held.manifest.id();
            for (i, e) in self.ix.held.manifest.0.iter_mut().enumerate() {
                if e.dir {
                    continue;
                }
                e.hash = match hashes.get(&i) {
                    Some(hash) => *hash,
                    None if e.size == 0 => *blake3::hash(&[]).as_bytes(),
                    None => bail!("{} did not arrive", e.name),
                };
            }
            self.ix.held.offered = offered;
        }
        for (i, e) in self.ix.held.manifest.0.iter().enumerate() {
            if e.dir {
                continue;
            }
            let h = decrypt(&self.ix, &self.dir, i, &mut std::io::sink())?
                .with_context(|| format!("{} did not arrive", e.name))?;
            ensure!(h == e.hash, "{} did not arrive intact", e.name);
        }
        // On a Mac one full flush, by the index below, covers them all.
        for i in 0..self.ix.held.manifest.0.len() {
            if let Ok(f) = OpenOptions::new().write(true).open(data(&self.dir, i)) {
                // Windows requires a writable handle for FlushFileBuffers.
                crate::wire::settle(&f, true)?;
            }
        }
        self.ix.held.sealed = true;
        atomic(&self.dir.join(INDEX), &serde_json::to_vec(&self.ix)?)?;
        Ok(self.ix.held.clone())
    }
}

/// What unpacking put into the save folder. Taken away again unless kept, so
/// a failed save leaves nothing behind. Folders go only while empty.
#[derive(Default)]
struct Made {
    files: Vec<PathBuf>,
    /// Folders that were not there before.
    folders: Vec<PathBuf>,
    /// Folders the person asked for, which stay even when empty.
    wanted: HashSet<PathBuf>,
}
impl Made {
    /// Make the folders an entry needs, and say where it goes.
    fn folders(&mut self, root: &Path, e: &protocol::Entry) -> Result<PathBuf> {
        let mut at = root.to_owned();
        let mut new = vec![];
        for part in protocol::clean(&e.name)?.split('/') {
            at.push(part);
            if at.symlink_metadata().is_err() {
                new.push(at.clone());
            }
        }
        if e.dir {
            self.wanted.insert(at);
        } else {
            // The last one is the file itself.
            new.retain(|p| *p != at);
        }
        self.folders.extend(new);
        destination(root, &e.name, e.dir)
    }
    /// Everything was saved. Only folders left empty by a refused file go.
    fn keep(&mut self) {
        self.files.clear();
        let wanted = std::mem::take(&mut self.wanted);
        self.folders.retain(|f| !wanted.contains(f));
    }
}
impl Drop for Made {
    fn drop(&mut self) {
        for f in self.files.drain(..) {
            let _ = fs::remove_file(f);
        }
        for d in self.folders.drain(..).rev() {
            let _ = fs::remove_dir(d);
        }
    }
}

fn data(dir: &Path, entry: usize) -> PathBuf {
    dir.join(format!("{entry}.bin"))
}

fn stream(key: &Digest, entry: usize) -> blake3::OutputReader {
    let mut h = blake3::Hasher::new_keyed(key);
    h.update(b"bloop hold v1 file");
    h.update(&(entry as u64).to_le_bytes());
    h.finalize_xof()
}

fn xor(ks: &mut blake3::OutputReader, buf: &mut [u8]) {
    let mut pad = vec![0; buf.len()];
    ks.fill(&mut pad);
    for (b, k) in buf.iter_mut().zip(pad) {
        *b ^= k;
    }
}

/// Decrypt one held file into `out`, returning the hash of what came out, or
/// `None` if the held copy is missing or cut short. An error means the disk
/// failed, on either side: it says nothing about whether the file is good.
fn decrypt(ix: &Index, dir: &Path, entry: usize, out: &mut impl Write) -> Result<Option<Digest>> {
    let e = &ix.held.manifest.0[entry];
    let path = data(dir, entry);
    let m = match path.symlink_metadata() {
        Ok(m) => m,
        Err(x) if x.kind() == std::io::ErrorKind::NotFound => {
            return Ok((e.size == 0).then(|| *blake3::hash(&[]).as_bytes()));
        }
        Err(x) => return Err(x.into()),
    };
    if link(&m) || !m.is_file() || m.len() != e.size {
        return Ok(None);
    }
    let mut f = File::open(&path)?;
    let mut ks = stream(&ix.key, entry);
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0; 1 << 20];
    let mut left = e.size;
    while left > 0 {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(None);
        }
        let b = &mut buf[..n.min(left as usize)];
        xor(&mut ks, b);
        h.update(b);
        out.write_all(b)?;
        left -= b.len() as u64;
    }
    Ok(Some(*h.finalize().as_bytes()))
}

/// Whether a held transfer folder has no usable key at all: its index was
/// never written, is empty, or is all zeros because [`wipe`] overwrote it and
/// was cut off before deleting. Without the key nothing in it can be read, by
/// this build or any other, so it is safe to remove.
fn keyless(dir: &Path) -> bool {
    let index = dir.join(INDEX);
    match index.symlink_metadata() {
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        Ok(m) if link(&m) || !m.is_file() => false,
        Ok(_) => fs::read(&index).is_ok_and(|b| b.iter().all(|&x| x == 0)),
    }
}

/// Overwrite the key, then delete everything.
fn wipe(dir: &Path) -> Result<()> {
    let index = dir.join(INDEX);
    if let Ok(m) = index.symlink_metadata()
        && !link(&m)
        && m.is_file()
        && let Ok(mut f) = OpenOptions::new().write(true).open(&index)
    {
        let _ = f.write_all(&vec![0; m.len() as usize]);
        let _ = f.sync_all();
    }
    fs::remove_dir_all(dir)?;
    Ok(())
}

fn private_dir(p: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(p, fs::Permissions::from_mode(0o700))?;
    }
    #[cfg(not(unix))]
    let _ = p;
    Ok(())
}

/// Open for writing, creating it private, non-executable and unindexed.
/// Never follows a link.
fn new_file(p: &Path) -> Result<File> {
    if let Ok(m) = p.symlink_metadata() {
        ensure!(!link(&m) && m.is_file(), "Unsafe held file");
    }
    let mut o = OpenOptions::new();
    o.write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_ATTRIBUTE_NOT_CONTENT_INDEXED
        o.attributes(0x2000);
    }
    Ok(o.open(p)?)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::{Perm, Tier};
    use protocol::Entry;

    const HOURS_2: u64 = 2 * 60 * 60 * 1000;

    fn k(c: char) -> String {
        c.to_string().repeat(64)
    }

    /// Sam (`b`) and Maya (`c`) are trusted friends who may hold; Kim (`e`)
    /// is a known contact; anyone else is a stranger.
    fn people() -> People {
        let (b, c, e) = (k('b'), k('c'), k('e'));
        let mut p = People::load(&serde_json::json!({
            "saved": {(b): "Studio", (c.clone()): "Maya's iPhone", (e): "Kim"},
            "phones": [c],
        }));
        for key in [&k('b'), &k('c')] {
            let id = p.device(key).unwrap().0.id.clone();
            p.set_tier(&id, Tier::Trusted).unwrap();
            p.set_permission(&id, Perm::AwayHold, true).unwrap();
        }
        p
    }

    /// A folder `Trip` with these files, as (name, contents).
    fn manifest(files: &[(&str, &str)]) -> Manifest {
        let mut v = vec![Entry {
            name: "Trip".into(),
            size: 0,
            hash: [0; 32],
            dir: true,
        }];
        for (name, text) in files {
            v.push(Entry {
                name: format!("Trip/{name}"),
                size: text.len() as u64,
                hash: *blake3::hash(text.as_bytes()).as_bytes(),
                dir: false,
            });
        }
        Manifest(v)
    }

    /// Hold `files` from `key` as one transfer, in two pieces per file.
    fn hold(v: &Vault, p: &People, key: &str, files: &[(&str, &str)]) -> Result<Held> {
        let m = manifest(files);
        let b = v.begin(p, key, &m, &Extra::default(), &More::default(), 1000)?;
        for (i, (_, text)) in files.iter().enumerate() {
            let bytes = text.as_bytes();
            let half = bytes.len() / 2;
            b.write(i + 1, half as u64, &bytes[half..])?;
            b.write(i + 1, 0, &bytes[..half])?;
        }
        b.seal()
    }

    impl Vault {
        fn unpack(&self, id: &str, chosen: &BTreeSet<usize>, root: &Path) -> Result<Unpacked> {
            self.unpack_for(id, chosen, root, &people())
        }
    }

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn names(dir: &Path) -> BTreeSet<String> {
        walkdir::WalkDir::new(dir)
            .min_depth(1)
            .into_iter()
            .map(|e| {
                let e = e.unwrap();
                e.path()
                    .strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    }

    /// Gate (c): a trusted friend's request becomes held after 60 seconds
    /// without an answer, or at once when the computer is locked.
    #[test]
    fn sixty_seconds_without_an_answer_holds() {
        let p = people();
        let none = More::default();
        let b = k('b');
        assert_eq!(waiting(&p, &b, Duration::ZERO, false, &none), Arrival::Ask);
        assert_eq!(
            waiting(&p, &b, Duration::from_secs(59), false, &none),
            Arrival::Ask
        );
        assert_eq!(waiting(&p, &b, HOLD_AFTER, false, &none), Arrival::Hold);
        assert_eq!(waiting(&p, &b, Duration::ZERO, true, &none), Arrival::Hold);
        // A 0.5 sender that agrees, and one that says no.
        let yes = More {
            held_ok: true,
            ..More::new()
        };
        assert_eq!(waiting(&p, &b, HOLD_AFTER, false, &yes), Arrival::Hold);
        assert_eq!(
            waiting(&p, &b, HOLD_AFTER, false, &More::new()),
            Arrival::Ask
        );
        // Known contacts and strangers are never held, however long they wait.
        for key in [k('e'), k('z')] {
            assert_eq!(waiting(&p, &key, Duration::MAX, true, &yes), Arrival::Ask);
        }
    }

    /// Settings offers a few waits; anything else is the 60 s default.
    #[test]
    fn the_hold_wait_is_one_of_the_offered_choices() {
        assert_eq!(hold_after_secs(0), HOLD_AFTER);
        assert_eq!(HOLD_AFTER, Duration::from_secs(60));
        for s in HOLD_AFTER_CHOICES {
            assert_eq!(hold_after_secs(s), Duration::from_secs(s));
        }
        for s in [1, 29, 59, 61, 3600, u64::MAX] {
            assert_eq!(hold_after_secs(s), HOLD_AFTER, "{s}");
        }
        assert!(HOLD_AFTER_CHOICES.contains(&HOLD_AFTER.as_secs()));
    }

    /// Settings is the one place for the hold wait, the shared hold space and
    /// the personal relay. Its offered choices are copied into
    /// `ui/settings-panel.tsx`; they must never drift from what the core
    /// accepts, or Settings would offer a value the core quietly replaces.
    #[test]
    fn settings_offers_exactly_what_the_core_accepts() {
        let ui = include_str!("../../../ui/settings-panel.tsx");
        let has = |line: &str| assert!(ui.contains(line), "settings-panel.tsx must say: {line}");
        let waits: Vec<String> = HOLD_AFTER_CHOICES.iter().map(u64::to_string).collect();
        has(&format!(
            "export const HOLD_WAITS = [{}];",
            waits.join(", ")
        ));
        has(&format!(
            "export const DEFAULT_WAIT = {};",
            HOLD_AFTER.as_secs()
        ));

        let gib = 1u64 << 30;
        let total = crate::people::HOLD_TOTAL;
        assert_eq!(total % gib, 0);
        has(&format!(
            "export const DEFAULT_TOTAL = {} * GIB;",
            total / gib
        ));
        // Every offered total is one the core's `hold-total` accepts
        // (1 GB up to 100 times the default), and the default is offered.
        let line = ui
            .lines()
            .find_map(|l| l.strip_prefix("export const TOTAL_CHOICES = ["))
            .and_then(|l| l.split_once(']'))
            .map(|(list, _)| list)
            .expect("settings-panel.tsx lists TOTAL_CHOICES");
        let offered: Vec<u64> = line
            .split(',')
            .map(|g| g.trim().parse::<u64>().expect("whole gigabytes") * gib)
            .collect();
        assert!(offered.contains(&total), "the default total is offered");
        for t in &offered {
            assert!(
                (gib..=total * 100).contains(t),
                "{t} is outside the core's range"
            );
        }

        has(&format!(
            "export const MAX_RELAY_ADDRESS = {};",
            protocol::MAX_RELAY_ADDRESS
        ));
    }

    /// Gate (c), idle: a computer nobody has touched for the whole wait is
    /// away, and a trusted friend's request is then held without waiting.
    /// Shorter idleness, or nobody who allows holding, changes nothing.
    #[test]
    fn an_idle_computer_holds_at_once() {
        assert!(!away(Duration::ZERO, HOLD_AFTER));
        assert!(!away(Duration::from_secs(59), HOLD_AFTER));
        assert!(away(HOLD_AFTER, HOLD_AFTER));
        assert!(away(Duration::from_secs(3600), HOLD_AFTER));
        // A shorter configured wait shortens the idleness needed too.
        assert!(away(Duration::from_secs(1), Duration::from_millis(300)));
        let p = people();
        let none = More::default();
        let idle = |s| away(Duration::from_secs(s), HOLD_AFTER);
        assert_eq!(
            waiting(&p, &k('b'), Duration::ZERO, idle(30), &none),
            Arrival::Ask
        );
        assert_eq!(
            waiting(&p, &k('b'), Duration::ZERO, idle(90), &none),
            Arrival::Hold
        );
        // A 0.5 sender that said no is still asked, idle or not.
        assert_eq!(
            waiting(&p, &k('b'), Duration::ZERO, idle(90), &More::new()),
            Arrival::Ask
        );
        for key in [k('e'), k('z')] {
            assert_eq!(
                waiting(&p, &key, Duration::ZERO, idle(90), &none),
                Arrival::Ask
            );
        }
    }

    /// Gate (c): held bytes are encrypted, private and outside indexing.
    #[test]
    fn held_files_are_isolated_and_encrypted() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(d.path()).unwrap();
        assert!(v.root().ends_with("Held.noindex"));
        assert!(v.root().join(".metadata_never_index").is_file());
        let secret = "the quarterly numbers, do not share ".repeat(50);
        let held = hold(&v, &people(), &k('b'), &[("a.txt", secret.as_str())]).unwrap();
        assert!(held.sealed && held.peer == k('b'));
        assert_eq!(v.list(), vec![held.clone()]);

        let dir = v.root().join(&held.id);
        let raw = fs::read(dir.join("1.bin")).unwrap();
        assert_eq!(raw.len(), secret.len());
        assert!(!raw.windows(9).any(|w| w == b"quarterly"));
        let index = fs::read(dir.join(INDEX)).unwrap();
        assert!(!index.windows(9).any(|w| w == b"quarterly"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(v.root()), 0o700);
            assert_eq!(mode(&dir), 0o700);
            assert_eq!(mode(&dir.join("1.bin")), 0o600);
            assert_eq!(
                mode(&dir.join(INDEX)) & 0o177,
                0,
                "private, never executable"
            );
        }
        // Reopening finds it again.
        assert_eq!(Vault::open(d.path()).unwrap().list(), vec![held]);
    }

    /// Gate (d): per-person and overall quotas refuse overflow cleanly,
    /// leaving nothing behind and the earlier held transfers intact.
    #[test]
    fn quotas_reject_overflow_cleanly() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(d.path()).unwrap();
        let mut p = people();
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        p.set_hold_limits(&sam, 100, HOURS_2).unwrap();
        p.hold_total = 150;
        let (b, c) = (k('b'), k('c'));
        let sixty = "7".repeat(60);
        let sixty = sixty.as_str();

        let first = hold(&v, &p, &b, &[("a", sixty)]).unwrap();
        let refused = |r: Result<Held>| r.unwrap_err().downcast::<Refused>().unwrap().0;
        assert_eq!(
            refused(hold(&v, &p, &b, &[("b", sixty)])),
            Refusal::PersonFull
        );
        assert_eq!(v.usage(&p, &b), (60, 60));
        // Maya has her own quota, but everyone together may hold only 150.
        let second = hold(&v, &p, &c, &[("c", sixty)]).unwrap();
        assert_eq!(v.usage(&p, &c), (60, 120));
        assert_eq!(refused(hold(&v, &p, &c, &[("d", sixty)])), Refusal::AllFull);
        // Strangers and known contacts are never held at all.
        assert_eq!(
            refused(hold(&v, &p, &k('e'), &[("e", "x")])),
            Refusal::NotAllowed
        );
        assert_eq!(
            refused(hold(&v, &p, &k('z'), &[("e", "x")])),
            Refusal::NotAllowed
        );
        // A huge offer is refused whole, before a byte is stored.
        let mut huge = manifest(&[("big", "")]);
        huge.0[1].size = u64::MAX / 2;
        let r = v.begin(&p, &b, &huge, &Extra::default(), &More::default(), 0);
        assert!(r.unwrap_err().downcast::<Refused>().is_ok());

        let list = v.list();
        assert_eq!(list.len(), 2);
        assert!(list.contains(&first) && list.contains(&second));
        assert_eq!(
            fs::read_dir(v.root()).unwrap().count(),
            3,
            "marker and two transfers"
        );

        // Discarding frees the space again.
        v.discard(&first.id).unwrap();
        assert_eq!(v.usage(&p, &b), (0, 60));
        // A sender cannot write past what it offered, so past what was reserved.
        let m = manifest(&[("f", "0123456789")]);
        let open = v
            .begin(&p, &b, &m, &Extra::default(), &More::default(), 0)
            .unwrap();
        assert!(open.write(1, 5, b"0123456").is_err());
        assert!(open.write(1, u64::MAX, b"0").is_err());
        assert!(open.write(0, 0, b"").is_err(), "a folder holds no bytes");
        assert!(open.write(9, 0, b"0").is_err());
        open.write(1, 0, b"0123456789").unwrap();
        open.seal().unwrap();
    }

    /// Gate (e): only ticked files reach the save folder. Unticked ones never
    /// appear there, and the whole held transfer is gone afterwards.
    #[test]
    fn unticked_files_never_materialize() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(&d.path().join("app")).unwrap();
        let out = d.path().join("Downloads");
        fs::create_dir(&out).unwrap();
        let p = people();
        let files = [
            ("keep.jpg", "jpeg bytes"),
            ("skip.mov", "movie"),
            ("e.txt", ""),
        ];
        let held = hold(&v, &p, &k('b'), &files).unwrap();

        let got = v.unpack(&held.id, &BTreeSet::from([1, 3]), &out).unwrap();
        assert!(got.refused.is_empty());
        assert_eq!(got.saved.len(), 2);
        assert_eq!(names(&out), set(&["Trip", "Trip/keep.jpg", "Trip/e.txt"]));
        assert_eq!(fs::read(out.join("Trip/keep.jpg")).unwrap(), b"jpeg bytes");
        assert!(fs::read(out.join("Trip/e.txt")).unwrap().is_empty());
        assert!(v.list().is_empty());
        assert!(
            !v.root().join(&held.id).exists(),
            "unticked bytes are deleted"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(out.join("Trip/keep.jpg"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0, "never executable");
        }

        // Ticking nothing saves nothing and still clears the held transfer.
        let held = hold(&v, &p, &k('b'), &files).unwrap();
        let empty = d.path().join("Empty");
        fs::create_dir(&empty).unwrap();
        let got = v.unpack(&held.id, &BTreeSet::new(), &empty).unwrap();
        assert!(got.saved.is_empty() && names(&empty).is_empty());
        assert!(v.list().is_empty());
    }

    /// A held file changed on disk is refused and never saved; a transfer
    /// still arriving cannot be unpacked; a missing piece cannot be sealed.
    #[test]
    fn damaged_or_unfinished_transfers_are_refused() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(d.path()).unwrap();
        let out = d.path().join("out");
        fs::create_dir(&out).unwrap();
        let p = people();
        let held = hold(&v, &p, &k('b'), &[("a", "hello there"), ("b", "intact")]).unwrap();
        let bin = v.root().join(&held.id).join("1.bin");
        let mut raw = fs::read(&bin).unwrap();
        raw[3] ^= 1;
        fs::write(&bin, raw).unwrap();
        let got = v.unpack(&held.id, &BTreeSet::from([1, 2]), &out).unwrap();
        assert_eq!(got.refused, ["Trip/a"]);
        assert_eq!(names(&out), set(&["Trip", "Trip/b"]));
        assert_eq!(fs::read(out.join("Trip/b")).unwrap(), b"intact");

        let m = manifest(&[("c", "0123456789")]);
        let open = v
            .begin(&p, &k('b'), &m, &Extra::default(), &More::default(), 0)
            .unwrap();
        open.write(1, 0, b"01234").unwrap();
        let id = open.id().to_owned();
        assert!(!v.list()[0].sealed);
        assert!(v.unpack(&id, &BTreeSet::from([1]), &out).is_err());
        assert!(open.seal().is_err());
        // Wrong bytes of the right length are not sealed either.
        let open = v
            .begin(&p, &k('b'), &m, &Extra::default(), &More::default(), 0)
            .unwrap();
        open.write(1, 0, b"9876543210").unwrap();
        assert!(open.seal().is_err());
        assert!(v.unpack(&id, &BTreeSet::from([5]), &out).is_err());
    }

    /// A held file that cannot be read right now is not a damaged file. The
    /// sender was already told it is safe, so nothing may be deleted.
    #[cfg(unix)]
    #[test]
    fn a_disk_error_never_costs_the_held_files() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(&d.path().join("app")).unwrap();
        let out = d.path().join("out");
        fs::create_dir(&out).unwrap();
        let files = [("a", "hello there"), ("b", "intact")];
        let held = hold(&v, &people(), &k('b'), &files).unwrap();
        let bin = v.root().join(&held.id).join("2.bin");
        let mode = |m| fs::set_permissions(&bin, fs::Permissions::from_mode(m)).unwrap();
        mode(0o000);
        assert!(v.unpack(&held.id, &BTreeSet::from([1, 2]), &out).is_err());
        assert_eq!(v.list().len(), 1, "still held");
        assert!(names(&out).is_empty(), "nothing half saved");
        mode(0o600);
        let got = v.unpack(&held.id, &BTreeSet::from([1, 2]), &out).unwrap();
        assert!(got.refused.is_empty());
        assert_eq!(names(&out), set(&["Trip", "Trip/a", "Trip/b"]));
        assert_eq!(fs::read(out.join("Trip/b")).unwrap(), b"intact");
        assert!(v.list().is_empty());
    }

    /// When the save folder cannot be written, the unticked files survive
    /// too, so the person can try again and choose differently.
    #[cfg(unix)]
    #[test]
    fn a_failed_save_keeps_unticked_files() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(&d.path().join("app")).unwrap();
        let out = d.path().join("out");
        fs::create_dir(&out).unwrap();
        let files = [("a", "hello there"), ("b", "intact")];
        let held = hold(&v, &people(), &k('b'), &files).unwrap();
        fs::set_permissions(&out, fs::Permissions::from_mode(0o555)).unwrap();
        assert!(v.unpack(&held.id, &BTreeSet::from([1]), &out).is_err());
        fs::set_permissions(&out, fs::Permissions::from_mode(0o755)).unwrap();
        let got = v.unpack(&held.id, &BTreeSet::from([1, 2]), &out).unwrap();
        assert!(got.refused.is_empty(), "{:?}", got.refused);
        assert_eq!(names(&out), set(&["Trip", "Trip/a", "Trip/b"]));
    }

    /// Held files keep the date they had on the sending device, as files
    /// that are accepted straight away do.
    #[test]
    fn held_files_keep_their_dates() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(&d.path().join("app")).unwrap();
        let out = d.path().join("out");
        fs::create_dir(&out).unwrap();
        let m = manifest(&[("a", "hello")]);
        let extra = Extra {
            modified: vec![0, 1_000_000_000],
            ..Default::default()
        };
        let b = v
            .begin(&people(), &k('b'), &m, &extra, &More::default(), 0)
            .unwrap();
        b.write(1, 0, b"hello").unwrap();
        let held = b.seal().unwrap();
        v.unpack(&held.id, &BTreeSet::from([1]), &out).unwrap();
        let t = fs::metadata(out.join("Trip/a"))
            .unwrap()
            .modified()
            .unwrap();
        let secs = t.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        assert_eq!(secs, 1_000_000_000);
    }

    /// Files held from your own devices keep their program mark, like files
    /// that arrive directly. Nobody else can make a file runnable, not even
    /// by losing or gaining that place while the files wait.
    #[cfg(unix)]
    #[test]
    fn held_programs_from_your_own_devices_stay_programs() {
        use std::os::unix::fs::PermissionsExt;
        let mut own = people();
        let id = own.device(&k('b')).unwrap().0.id.clone();
        own.set_tier(&id, Tier::Own).unwrap();
        own.set_permission(&id, Perm::AwayHold, true).unwrap();
        let friend = people();
        for (arrived, saved, program) in [
            (&own, &own, true),
            (&friend, &friend, false),
            (&own, &friend, false),
            (&friend, &own, false),
        ] {
            let d = tempfile::tempdir().unwrap();
            let v = Vault::open(&d.path().join("app")).unwrap();
            let out = d.path().join("out");
            fs::create_dir(&out).unwrap();
            let m = manifest(&[("tool", "hello"), ("text", "hello")]);
            let extra = Extra {
                executable: vec![false, true, false],
                ..Default::default()
            };
            let b = v
                .begin(arrived, &k('b'), &m, &extra, &More::default(), 0)
                .unwrap();
            b.write(1, 0, b"hello").unwrap();
            b.write(2, 0, b"hello").unwrap();
            let held = b.seal().unwrap();
            for file in walkdir::WalkDir::new(v.root()) {
                let file = file.unwrap();
                if file.file_type().is_file() {
                    let mode = file.metadata().unwrap().permissions().mode();
                    assert_eq!(mode & 0o111, 0, "nothing held can run");
                }
            }
            v.unpack_for(&held.id, &BTreeSet::from([1, 2]), &out, saved)
                .unwrap();
            let runs =
                |n: &str| fs::metadata(out.join(n)).unwrap().permissions().mode() & 0o111 != 0;
            assert_eq!(runs("Trip/tool"), program);
            assert!(!runs("Trip/text"));
        }
    }

    /// The real thing: the disk with the save folder is full.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "mounts a small disk image"]
    fn a_full_disk_never_costs_the_held_files() {
        let run = |a: &[&str]| {
            let ok = std::process::Command::new("hdiutil").args(a).output();
            assert!(ok.unwrap().status.success(), "hdiutil {a:?}");
        };
        let d = tempfile::tempdir().unwrap();
        let (dmg, disk) = (d.path().join("small.dmg"), d.path().join("disk"));
        let (dmg, at) = (dmg.to_str().unwrap(), disk.to_str().unwrap());
        run(&["create", "-size", "8m", "-fs", "HFS+", "-volname", "S", dmg]);
        run(&["attach", dmg, "-mountpoint", at, "-nobrowse"]);
        let result = std::panic::catch_unwind(|| {
            let v = Vault::open(&d.path().join("app")).unwrap();
            let big = "0123456789abcdef".repeat(3 << 16);
            let held = hold(&v, &people(), &k('b'), &[("big", &big)]).unwrap();
            let fill = disk.join("fill");
            fs::write(&fill, vec![1; 6 << 20]).unwrap();
            assert!(v.unpack(&held.id, &BTreeSet::from([1]), &disk).is_err());
            assert_eq!(v.list().len(), 1, "still held");
            assert!(!disk.join("Trip").exists());
            fs::remove_file(&fill).unwrap();
            let got = v.unpack(&held.id, &BTreeSet::from([1]), &disk).unwrap();
            assert!(got.refused.is_empty());
            assert_eq!(fs::read(disk.join("Trip/big")).unwrap(), big.as_bytes());
        });
        run(&["detach", at, "-force"]);
        result.unwrap();
    }

    /// A held transfer cut off part way is found again by its sender and
    /// offer, with what arrived kept and its space still reserved, and can
    /// be finished and sealed. Only one connection writes it at a time;
    /// other senders, other offers and sealed transfers are never resumed.
    #[test]
    fn an_interrupted_hold_carries_on() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(d.path()).unwrap();
        let p = people();
        let (b, c) = (k('b'), k('c'));
        let m = manifest(&[("a", "0123456789"), ("e", "")]);
        let first = v
            .begin(&p, &b, &m, &Extra::default(), &More::default(), 0)
            .unwrap();
        first.write(1, 0, b"01234").unwrap();
        let id = first.id().to_owned();
        // Still being written: a second connection must wait.
        let busy = v.resume(&b, &m).unwrap_err();
        assert!(busy.downcast_ref::<InUse>().is_some());
        drop(first);

        assert!(v.resume(&c, &m).unwrap().is_none(), "another sender");
        let other = manifest(&[("a", "0123456789!")]);
        assert!(v.resume(&b, &other).unwrap().is_none(), "another offer");
        assert_eq!(v.usage(&p, &b), (10, 10), "space stays reserved");

        let again = v.resume(&b, &m).unwrap().unwrap();
        assert_eq!(again.id(), id);
        assert_eq!(again.stored(1), 5);
        assert_eq!(again.stored(2), 0);
        assert_eq!(again.stored(9), 0);
        assert!(
            v.resume(&b, &m)
                .unwrap_err()
                .downcast_ref::<InUse>()
                .is_some()
        );
        again.write(1, 5, b"56789").unwrap();
        assert_eq!(again.stored(1), 10);
        let held = again.seal().unwrap();
        assert_eq!(held.id, id);
        assert!(v.resume(&b, &m).unwrap().is_none(), "sealed ones are done");

        let out = d.path().join("out");
        fs::create_dir(&out).unwrap();
        let got = v.unpack(&id, &BTreeSet::from([1]), &out).unwrap();
        assert!(got.refused.is_empty());
        assert_eq!(fs::read(out.join("Trip/a")).unwrap(), b"0123456789");
    }

    /// Ids come from the window; none can reach outside the holding area.
    #[test]
    fn ids_cannot_escape_the_holding_area() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(&d.path().join("app")).unwrap();
        fs::write(d.path().join("victim"), b"keep me").unwrap();
        let upper = "A".repeat(32);
        for id in [
            "../victim",
            "..",
            "",
            "/etc",
            ".metadata_never_index",
            upper.as_str(),
        ] {
            assert!(v.discard(id).is_err(), "{id}");
            assert!(v.unpack(id, &BTreeSet::new(), d.path()).is_err(), "{id}");
        }
        assert!(d.path().join("victim").exists());
    }

    /// After a crash, held transfers that were still arriving are removed,
    /// with anything else half-made in the area; finished ones stay.
    #[test]
    fn half_arrived_transfers_are_swept() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(d.path()).unwrap();
        let p = people();
        let kept = hold(&v, &p, &k('b'), &[("a", "done")]).unwrap();
        let m = manifest(&[("b", "0123456789")]);
        let open = v
            .begin(&p, &k('b'), &m, &Extra::default(), &More::default(), 0)
            .unwrap();
        open.write(1, 0, b"01234").unwrap();
        let unfinished = open.id().to_owned();
        drop(open);
        // A folder made just before a crash, with no index yet.
        let bare = "0".repeat(32);
        fs::create_dir(v.root().join(&bare)).unwrap();
        fs::write(v.root().join(&bare).join("1.bin"), b"x").unwrap();
        let mut gone = v.sweep();
        gone.sort();
        let mut want = vec![bare.clone(), unfinished.clone()];
        want.sort();
        assert_eq!(gone, want);
        assert_eq!(v.list(), vec![kept]);
        assert!(!v.root().join(&unfinished).exists() && !v.root().join(&bare).exists());
        assert!(
            v.root().join(".metadata_never_index").is_file(),
            "the marker stays"
        );
        assert!(v.sweep().is_empty());
    }

    /// An update that was undone: a newer Bloop held a transfer in a form
    /// this build cannot read, and this build is installed again. Sweeping
    /// after the restart never removes it, and nothing here lists, expires
    /// or unpacks it; it waits intact for the newer Bloop. A damaged index is
    /// kept the same way. Its space still counts against the overall cap.
    #[test]
    fn held_transfers_from_a_newer_bloop_survive_a_rollback() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(d.path()).unwrap();
        let mut p = people();
        let kept = hold(&v, &p, &k('b'), &[("a", "done")]).unwrap();

        let newer = "1".repeat(32);
        let dir = v.root().join(&newer);
        fs::create_dir(&dir).unwrap();
        let index = br#"{"v":2,"held":{"id":"11111111111111111111111111111111","sealed":true},"keys":["future"]}"#;
        fs::write(dir.join(INDEX), index).unwrap();
        fs::write(dir.join("1.bin"), [7u8; 40]).unwrap();
        let damaged = "2".repeat(32);
        fs::create_dir(v.root().join(&damaged)).unwrap();
        fs::write(v.root().join(&damaged).join(INDEX), b"{\"held\":").unwrap();
        // A removal cut off after its key was zeroed is still finished.
        let cut = "3".repeat(32);
        fs::create_dir(v.root().join(&cut)).unwrap();
        fs::write(v.root().join(&cut).join(INDEX), [0u8; 64]).unwrap();
        fs::write(v.root().join(&cut).join("1.bin"), b"gone").unwrap();

        assert_eq!(v.sweep(), vec![cut.clone()]);
        assert!(!v.root().join(&cut).exists());
        let v = Vault::open(d.path()).unwrap();
        assert!(v.sweep().is_empty(), "a restart removes nothing more");
        assert_eq!(v.unreadable(), vec![newer.clone(), damaged.clone()]);
        assert_eq!(v.list(), vec![kept.clone()]);
        assert!(v.expire(&p, u64::MAX).contains(&kept.id));
        assert!(v.unpack(&newer, &BTreeSet::from([1]), d.path()).is_err());
        assert_eq!(fs::read(dir.join(INDEX)).unwrap(), index, "byte for byte");
        assert_eq!(fs::read(dir.join("1.bin")).unwrap(), [7u8; 40]);
        assert!(v.root().join(&damaged).join(INDEX).exists());

        // Every byte kept on disk (data and both indexes) still uses the
        // overall cap; the readable transfer expired above.
        let (_, all) = v.usage(&p, &k('b'));
        let on_disk = 40 + index.len() as u64 + b"{\"held\":".len() as u64;
        assert_eq!(all, on_disk);
        // Room for 19 more bytes only because the kept ones count.
        p.hold_total = on_disk + 19;
        let twenty = "y".repeat(20);
        let refused = hold(&v, &p, &k('b'), &[("x", twenty.as_str())]).unwrap_err();
        assert_eq!(refused.downcast::<Refused>().unwrap().0, Refusal::AllFull);
        assert_eq!(v.unreadable().len(), 2, "refusing never touches them");
    }

    /// A second Save while one is running is refused, and neither removing
    /// nor expiring takes the files from under it.
    #[test]
    fn nothing_takes_files_from_under_a_save() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(d.path()).unwrap();
        let p = people();
        let held = hold(&v, &p, &k('b'), &[("a", "x")]).unwrap();
        v.opening.lock().unwrap().insert(held.id.clone());
        let all = BTreeSet::from([1]);
        assert!(v.unpack(&held.id, &all, d.path()).is_err());
        assert!(v.discard(&held.id).is_err());
        assert!(v.expire(&p, u64::MAX / 2).is_empty());
        assert_eq!(v.list().len(), 1);
    }

    /// Whatever arrives while a save or a removal is half done is refused.
    /// Acted out at that exact point, so it does not depend on timing.
    #[test]
    fn a_save_or_removal_under_way_keeps_the_others_out() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(&d.path().join("app")).unwrap();
        let out = d.path().join("out");
        fs::create_dir(&out).unwrap();
        let all = BTreeSet::from([1, 2]);
        let files = [("a", "one"), ("b", "two")];
        let ran = Arc::new(Mutex::new(0));

        let held = hold(&v, &people(), &k('b'), &files).unwrap();
        let (id, to, chosen, seen) = (held.id.clone(), out.clone(), all.clone(), ran.clone());
        *v.midway.lock().unwrap() = Some(Box::new(move |v| {
            assert!(v.discard(&id).is_err(), "removed during a save");
            assert!(v.expire(&people(), u64::MAX / 2).is_empty());
            assert!(v.unpack(&id, &chosen, &to).is_err(), "saved twice");
            *seen.lock().unwrap() += 1;
        }));
        assert_eq!(v.unpack(&held.id, &all, &out).unwrap().saved.len(), 2);

        let held = hold(&v, &people(), &k('b'), &files).unwrap();
        let (id, to, seen) = (held.id.clone(), out.clone(), ran.clone());
        *v.midway.lock().unwrap() = Some(Box::new(move |v| {
            assert!(v.unpack(&id, &all, &to).is_err(), "saved during removal");
            *seen.lock().unwrap() += 1;
        }));
        v.discard(&held.id).unwrap();

        assert_eq!(*ran.lock().unwrap(), 2);
        assert!(v.list().is_empty());
    }

    /// Save and expiry at the same moment: one of them wins outright. A save
    /// that succeeds has every file, never a part of them.
    #[test]
    fn a_save_racing_expiry_is_all_or_nothing() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(&d.path().join("app")).unwrap();
        let p = people();
        let names: Vec<String> = (0..4).map(|i| format!("f{i}")).collect();
        let files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "data")).collect();
        for round in 0u64..30 {
            let held = hold(&v, &p, &k('b'), &files).unwrap();
            let out = d.path().join(format!("out{round}"));
            fs::create_dir(&out).unwrap();
            let all: BTreeSet<usize> = (1..=files.len()).collect();
            let got = std::thread::scope(|s| {
                let expiry = s.spawn(|| {
                    std::thread::sleep(Duration::from_micros(round % 6 * 60));
                    v.expire(&p, u64::MAX / 2)
                });
                std::thread::sleep(Duration::from_micros(round / 6 * 120));
                let got = v.unpack(&held.id, &all, &out);
                expiry.join().unwrap();
                got
            });
            if let Ok(got) = got {
                assert!(got.refused.is_empty(), "round {round}: {:?}", got.refused);
                assert_eq!(got.saved.len(), files.len(), "round {round}");
            }
            let _ = v.discard(&held.id);
        }
    }

    /// Held transfers expire after the person's limit, or sooner if the
    /// sender asked; nothing younger is touched.
    #[test]
    fn old_held_transfers_expire() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(d.path()).unwrap();
        let p = people();
        let m = manifest(&[("a", "x")]);
        let soon = More {
            expiry_hint: 60,
            ..More::new()
        };
        let a = v
            .begin(&p, &k('b'), &m, &Extra::default(), &soon, 1000)
            .unwrap();
        a.write(1, 0, b"x").unwrap();
        let a = a.seal().unwrap();
        let b = hold(&v, &p, &k('b'), &[("a", "x")]).unwrap();
        assert!(v.expire(&p, 1000 + 59_999).is_empty());
        assert_eq!(v.expire(&p, 1000 + 60_000), vec![a.id]);
        assert_eq!(v.list(), vec![b.clone()]);
        assert!(v.expire(&p, crate::people::HOLD_EXPIRY_MS).is_empty());
        assert_eq!(
            v.expire(&p, 1000 + crate::people::HOLD_EXPIRY_MS),
            vec![b.id]
        );
        assert!(v.list().is_empty());
    }
}
