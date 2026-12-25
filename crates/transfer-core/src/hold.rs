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
use crate::files::{atomic, destination, link, mark_received, publish};
use crate::people::{Arrival, People, Refusal};
use anyhow::{Context, Result, bail, ensure};
use protocol::{Digest, Extra, Manifest, More, Thumb};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashSet},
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
    /// Every file arrived and matched what was offered.
    pub sealed: bool,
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

#[derive(Serialize, Deserialize)]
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
        let ix = self.index(&h.id)?;
        if !self.busy.lock().unwrap().insert(h.id.clone()) {
            return Err(InUse.into());
        }
        Ok(Some(Bundle {
            dir,
            ix,
            busy: self.busy.clone(),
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
                out.push(ix.held);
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
                sealed: false,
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
        })
    }

    /// Unpack only the ticked manifest entries into `root`, then remove the
    /// whole held transfer. Unticked files are removed before anything is
    /// unpacked and never reach `root`. A ticked file that no longer matches
    /// what was offered is listed in [`Unpacked::refused`] and not saved.
    pub fn unpack(&self, id: &str, chosen: &BTreeSet<usize>, root: &Path) -> Result<Unpacked> {
        let dir = self.dir(id)?;
        let ix = self.index(id)?;
        ensure!(ix.held.sealed, "Still arriving");
        let m = &ix.held.manifest;
        ensure!(chosen.iter().all(|&i| i < m.0.len()), "No such file");
        for i in (0..m.0.len()).filter(|i| !chosen.contains(i)) {
            let p = data(&dir, i);
            if p.symlink_metadata().is_ok() {
                fs::remove_file(p)?;
            }
        }
        let mut out = Unpacked::default();
        for &i in chosen {
            let e = &m.0[i];
            if e.dir {
                destination(root, &e.name, true)?;
                continue;
            }
            // Check first, so a damaged file leaves nothing behind in `root`.
            if !decrypt(&ix, &dir, i, &mut std::io::sink()).is_ok_and(|h| h == e.hash) {
                out.refused.push(e.name.clone());
                continue;
            }
            let target = destination(root, &e.name, false)?;
            let mut tmp = tempfile::NamedTempFile::new_in(target.parent().context("No folder")?)?;
            if !decrypt(&ix, &dir, i, tmp.as_file_mut()).is_ok_and(|h| h == e.hash) {
                out.refused.push(e.name.clone());
                continue;
            }
            tmp.as_file().sync_all()?;
            let path = publish(tmp.into_temp_path(), &target)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
            }
            mark_received(&path);
            out.saved.push(path);
        }
        wipe(&dir)?;
        Ok(out)
    }

    /// Remove a held transfer without unpacking anything.
    pub fn discard(&self, id: &str) -> Result<()> {
        let dir = self.dir(id)?;
        ensure!(dir.symlink_metadata().is_ok(), "No such held transfer");
        wipe(&dir)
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

    fn index(&self, id: &str) -> Result<Index> {
        let p = self.dir(id)?.join(INDEX);
        let m = p.symlink_metadata()?;
        ensure!(!link(&m) && m.is_file(), "Unsafe held transfer");
        let ix: Index = serde_json::from_slice(&fs::read(&p)?)?;
        ensure!(ix.held.id == id, "Mixed-up held transfer");
        ix.held.manifest.validate()?;
        Ok(ix)
    }
}

/// A held transfer while its files arrive.
pub struct Bundle {
    dir: PathBuf,
    ix: Index,
    busy: Arc<Mutex<HashSet<String>>>,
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

    /// Every file has arrived: check each against the offer and mark the
    /// transfer ready to accept. Anything missing or different is an error,
    /// and the transfer stays unsealed.
    pub fn seal(mut self) -> Result<Held> {
        for (i, e) in self.ix.held.manifest.0.iter().enumerate() {
            if e.dir {
                continue;
            }
            let h = decrypt(&self.ix, &self.dir, i, &mut std::io::sink())
                .with_context(|| format!("{} did not arrive", e.name))?;
            ensure!(h == e.hash, "{} did not arrive intact", e.name);
        }
        for i in 0..self.ix.held.manifest.0.len() {
            if let Ok(f) = OpenOptions::new().write(true).open(data(&self.dir, i)) {
                // Windows requires a writable handle for FlushFileBuffers.
                f.sync_all()?;
            }
        }
        self.ix.held.sealed = true;
        atomic(&self.dir.join(INDEX), &serde_json::to_vec(&self.ix)?)?;
        Ok(self.ix.held.clone())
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

/// Decrypt one held file into `out`, returning the hash of what came out.
fn decrypt(ix: &Index, dir: &Path, entry: usize, out: &mut impl Write) -> Result<Digest> {
    let e = &ix.held.manifest.0[entry];
    let path = data(dir, entry);
    let Ok(m) = path.symlink_metadata() else {
        ensure!(e.size == 0, "Missing");
        return Ok(*blake3::hash(&[]).as_bytes());
    };
    ensure!(!link(&m) && m.is_file() && m.len() == e.size, "Incomplete");
    let mut f = File::open(&path)?;
    let mut ks = stream(&ix.key, entry);
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0; 1 << 20];
    let mut left = e.size;
    while left > 0 {
        let n = f.read(&mut buf)?;
        if n == 0 {
            bail!("Incomplete");
        }
        let b = &mut buf[..n.min(left as usize)];
        xor(&mut ks, b);
        h.update(b);
        out.write_all(b)?;
        left -= b.len() as u64;
    }
    Ok(*h.finalize().as_bytes())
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
