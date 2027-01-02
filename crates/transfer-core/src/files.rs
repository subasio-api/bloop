use anyhow::{Context, Result, bail, ensure};
use protocol::{CHUNK, Digest, Entry, Extra, Manifest, More, Thumb, clean, free, image_kind};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
pub fn destination(root: &Path, name: &str, dir: bool) -> Result<PathBuf> {
    let mut p = root.to_owned();
    for c in clean(name)?.split('/') {
        p.push(c);
        if let Ok(m) = p.symlink_metadata() {
            ensure!(!link(&m), "Link in destination");
        }
    }
    if dir {
        fs::create_dir_all(&p)?
    } else {
        fs::create_dir_all(p.parent().unwrap())?
    }
    Ok(p)
}
pub(crate) fn link(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        m.is_symlink()
    }
}
pub fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    let mut f = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    f.write_all(data)?;
    f.as_file().sync_all()?;
    f.persist(path)?;
    Ok(())
}
/// How much is read at once. Large enough to share between processor cores.
const BATCH: usize = 16 * CHUNK;
pub fn hash(path: &Path) -> Result<Digest> {
    let mut f = File::open(path)?;
    let mut h = blake3::Hasher::new();
    if f.metadata()?.len() <= CHUNK as u64 {
        h.update_reader(f)?;
        return Ok(*h.finalize().as_bytes());
    }
    let mut buf = Vec::with_capacity(BATCH);
    loop {
        buf.clear();
        if (&mut f).take(BATCH as u64).read_to_end(&mut buf)? == 0 {
            return Ok(*h.finalize().as_bytes());
        }
        h.update_rayon(&buf);
    }
}
/// Hash a batch twice, on all cores: whole for the file, and per chunk.
fn digest_batch(h: &mut blake3::Hasher, buf: &[u8], digests: &mut Vec<Digest>) {
    if buf.len() <= CHUNK {
        h.update(buf);
        digests.push(*blake3::hash(buf).as_bytes());
        return;
    }
    let first = digests.len();
    digests.resize(first + buf.len().div_ceil(CHUNK), [0; 32]);
    rayon_core::scope(|s| {
        for (chunk, digest) in buf.chunks(CHUNK).zip(&mut digests[first..]) {
            s.spawn(move |_| *digest = *blake3::hash(chunk).as_bytes());
        }
        h.update_rayon(buf);
    });
}
fn traits(path: &Path) -> (u64, bool) {
    let Ok(m) = path.metadata() else {
        return (0, false);
    };
    let modified = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |t| t.as_secs());
    #[cfg(unix)]
    let executable =
        m.is_file() && std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o100 != 0;
    #[cfg(not(unix))]
    let executable = false;
    (modified, executable)
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Share {
    pub manifest: Manifest,
    pub sources: Vec<PathBuf>,
    pub token: Digest,
    #[serde(default)]
    pub chunks: Vec<Vec<Digest>>,
    /// Selected items left out, with the reason. Stays on this device.
    #[serde(default)]
    pub skipped: Vec<String>,
    #[serde(default)]
    pub extra: Extra,
    /// The files were listed, not read: each entry's hash only stands for its
    /// name, size and date. `bloop/2` needs no more; [`Share::full`] reads the
    /// files for a device that does.
    #[serde(default)]
    pub listed: bool,
    #[serde(skip)]
    pub full: std::sync::Arc<std::sync::OnceLock<std::sync::Arc<Share>>>,
}
/// Stands where a hash goes for a file that was not read. It differs whenever
/// the name, size or date does, so the list's id still tells versions apart.
fn unread(name: &str, size: u64, modified: u64) -> Digest {
    let mut h = blake3::Hasher::new_derive_key("bloop 2 listed file");
    h.update(&size.to_le_bytes());
    h.update(&modified.to_le_bytes());
    h.update(name.as_bytes());
    *h.finalize().as_bytes()
}
impl Share {
    /// The same list with every file read and hashed, as `bloop/1` needs. A
    /// file that changed since it was listed keeps a hash nothing matches, so
    /// it alone is refused when asked for.
    pub fn full(&self) -> Result<Share> {
        let mut full = self.clone();
        full.listed = false;
        full.full = Default::default();
        let nothing = Preparing::default();
        full.chunks = Vec::with_capacity(self.manifest.0.len());
        for (i, e) in full.manifest.0.iter_mut().enumerate() {
            let listed = self.extra.modified.get(i).copied().unwrap_or_default();
            let read = read_entry(&self.sources[i], &e.name, &nothing, true)
                .ok()
                .filter(|(got, _)| got.size == e.size && traits(&self.sources[i]).0 == listed);
            match read {
                Some((got, digests)) => {
                    e.hash = got.hash;
                    full.chunks.push(digests);
                }
                None => full.chunks.push(vec![]),
            }
        }
        Ok(full)
    }
}
/// The top-level selections behind a list of sources: every path that has no
/// other source above it, in order, once each. A shared folder lists its
/// contents too, and sending those again as well would duplicate them.
pub fn roots(sources: &[PathBuf]) -> Vec<PathBuf> {
    // Paths sort by component, so everything inside a folder follows it with
    // nothing else between. One pass after sorting finds the top ones.
    let mut order: Vec<usize> = (0..sources.len()).collect();
    order.sort_by(|&a, &b| sources[a].cmp(&sources[b]).then(a.cmp(&b)));
    let mut keep: Vec<usize> = vec![];
    for i in order {
        if keep
            .last()
            .is_none_or(|&top| !sources[i].starts_with(&sources[top]))
        {
            keep.push(i);
        }
    }
    keep.sort_unstable();
    keep.into_iter().map(|i| sources[i].clone()).collect()
}
/// What "Send again" finds when it looks at the files of an earlier send.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Again {
    /// Selections still on disk, ready to be prepared again.
    pub present: Vec<PathBuf>,
    /// Names of selections that were moved or deleted, for saying so.
    pub missing: Vec<String>,
}
/// Looks at the selections of an earlier send without reading them. A link
/// still counts as present only if it still points at something, so a
/// broken one is reported rather than failing the whole send later.
pub fn again(selections: &[PathBuf]) -> Again {
    let mut got = Again::default();
    for p in selections {
        if p.metadata().is_ok() {
            got.present.push(p.clone());
        } else {
            got.missing.push(
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.display().to_string()),
            );
        }
    }
    got
}
/// Watch or stop a selection while it is being read.
#[derive(Default)]
pub struct Preparing {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
}
impl Preparing {
    fn check(&self) -> Result<()> {
        ensure!(!self.cancel.load(Ordering::Relaxed), "Preparing canceled");
        Ok(())
    }
}
pub fn prepare(paths: Vec<PathBuf>) -> Result<Share> {
    prepare_with(paths, &Preparing::default())
}
/// Can opening this file run a program?
pub fn runs_code(e: &Entry) -> bool {
    let Some((_, ext)) = e.name.rsplit_once('.') else {
        return false;
    };
    let ext = ext.to_ascii_lowercase();
    if e.dir {
        return ext == "app";
    }
    matches!(
        ext.as_str(),
        "exe"
            | "msi"
            | "msix"
            | "bat"
            | "cmd"
            | "com"
            | "scr"
            | "pif"
            | "ps1"
            | "vbs"
            | "vbe"
            | "jse"
            | "wsf"
            | "wsh"
            | "hta"
            | "lnk"
            | "reg"
            | "jar"
            | "pkg"
            | "mpkg"
            | "dmg"
            | "iso"
            | "command"
            | "tool"
            | "sh"
            | "scpt"
            | "terminal"
            | "workflow"
            | "appimage"
            | "deb"
            | "rpm"
            | "apk"
    )
}
/// Hash the selection. Anything that cannot be sent is skipped and listed in
/// `Share::skipped`, so one link or unreadable file never blocks the rest.
pub fn prepare_with(paths: Vec<PathBuf>, progress: &Preparing) -> Result<Share> {
    gather(paths, progress, true)
}
/// The selection's names, sizes and dates, without reading what is in it, so
/// sending starts at once.
pub fn list(paths: Vec<PathBuf>) -> Result<Share> {
    list_with(paths, &Preparing::default())
}
pub fn list_with(paths: Vec<PathBuf>, progress: &Preparing) -> Result<Share> {
    gather(paths, progress, false)
}
type Opened = Result<(Entry, Vec<Digest>)>;
/// Opens several at once, in the order they came. Opening one that is new takes
/// milliseconds on Windows, where a virus scanner looks at it first.
fn read_all(
    found: Vec<(PathBuf, String)>,
    progress: &Preparing,
    read: bool,
) -> Result<Vec<((PathBuf, String), Opened)>> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: Vec<_> = found.iter().map(|_| Mutex::new(None)).collect();
    let work = || {
        while progress.check().is_ok() {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some((file, name)) = found.get(i) else {
                break;
            };
            *done[i].lock().unwrap() = Some(read_entry(file, name, progress, read));
        }
    };
    // What is read whole uses all of the processor by itself.
    let many = if read {
        1
    } else {
        found.len().div_ceil(32).min(16)
    };
    std::thread::scope(|s| {
        for _ in 1..many {
            s.spawn(work);
        }
        work();
    });
    progress.check()?;
    let done = done.into_iter().map(|one| one.into_inner().unwrap());
    let all = found.into_iter().zip(done);
    all.map(|(at, one)| Ok((at, one.context("Preparing canceled")?)))
        .collect()
}
fn gather(paths: Vec<PathBuf>, progress: &Preparing, read: bool) -> Result<Share> {
    let total = paths
        .iter()
        .flat_map(|p| walkdir::WalkDir::new(p).follow_links(false))
        .filter_map(|e| e.ok()?.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum();
    progress.total.store(total, Ordering::Relaxed);
    let mut pairs = vec![];
    let mut skipped = vec![];
    let mut used = HashSet::new();
    let mut roots = HashSet::new();
    let mut picked = HashSet::new();
    for p in paths {
        let label = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.display().to_string());
        let (p, base) = match selection(&p) {
            Ok(x) => x,
            Err(e) => {
                skipped.push(format!("{label}: {}", explain(&e)));
                continue;
            }
        };
        if !picked.insert(p.clone()) {
            continue;
        }
        // Two selections with the same name arrive side by side instead of clashing.
        let root = free(&base, |n| !roots.contains(&n.to_lowercase()));
        roots.insert(root.to_lowercase());
        let mut found = vec![];
        for item in walkdir::WalkDir::new(&p).follow_links(false) {
            let item = match item {
                Ok(item) => item,
                Err(e) => {
                    skipped.push(format!("{label}: {}", explain(&e.into())));
                    continue;
                }
            };
            let file = item.path();
            let relative = file
                .strip_prefix(&p)?
                .iter()
                .map(|c| c.to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let name = if relative.is_empty() {
                root.clone()
            } else {
                format!("{root}/{relative}")
            };
            found.push((file.to_owned(), name));
        }
        for ((file, name), entry) in read_all(found, progress, read)? {
            let (mut entry, digests) = match entry {
                Ok(x) => x,
                Err(e) => {
                    skipped.push(format!("{name}: {}", explain(&e)));
                    continue;
                }
            };
            if entry.dir {
                if !used.insert(entry.name.to_lowercase()) {
                    continue;
                }
            } else {
                entry.name = free(&entry.name, |n| !used.contains(&n.to_lowercase()));
                used.insert(entry.name.to_lowercase());
            }
            pairs.push((entry, (file, digests)));
        }
    }
    progress.check()?;
    if pairs.is_empty() {
        bail!(
            "{}",
            skipped
                .first()
                .map(|s| format!("Nothing to send. {s}"))
                .unwrap_or_else(|| "Nothing to send".into())
        );
    }
    pairs.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    let (entries, details): (_, Vec<_>) = pairs.into_iter().unzip();
    let (sources, chunks): (Vec<PathBuf>, _) = details.into_iter().unzip();
    let (modified, executable): (Vec<u64>, _) = sources.iter().map(|p| traits(p)).unzip();
    let mut manifest = Manifest(entries);
    if !read {
        for (e, &when) in manifest.0.iter_mut().zip(&modified) {
            if !e.dir {
                e.hash = unread(&e.name, e.size, when);
            }
        }
    }
    manifest.validate()?;
    Ok(Share {
        manifest,
        sources,
        chunks,
        token: rand::random(),
        skipped,
        extra: Extra {
            message: String::new(),
            modified,
            executable,
        },
        listed: !read,
        full: Default::default(),
    })
}
/// Previews for a saved device: JPEG, PNG and WebP images already small
/// enough to be their own preview, read now and only if they still match
/// what was listed. Bloop does not shrink images, so larger ones get none.
/// Cheap by design (at most a dozen 32 KB reads), so it never delays a send.
pub fn previews(share: &Share) -> More {
    let mut more = More::new();
    for (i, e) in share.manifest.0.iter().enumerate() {
        if more.thumbs.len() >= More::THUMBS {
            break;
        }
        let image = e.name.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp"
            )
        });
        if e.dir || !image || e.size == 0 || e.size > More::THUMB_BYTES as u64 {
            continue;
        }
        let Some(bytes) = share.sources.get(i).and_then(|p| fs::read(p).ok()) else {
            continue;
        };
        if bytes.len() as u64 == e.size
            && (share.listed || blake3::hash(&bytes).as_bytes() == &e.hash)
            && image_kind(&bytes).is_some()
        {
            more.thumbs.push(Thumb {
                entry: i as u32,
                bytes,
            });
        }
    }
    more
}
/// Resolve one selected path and the name it will have on the other device.
fn selection(p: &Path) -> Result<(PathBuf, String)> {
    ensure!(
        !link(&p.symlink_metadata()?),
        "Links are not sent. Select the original instead."
    );
    let p = p.canonicalize()?;
    let name = p
        .file_name()
        .context("Select a folder below the volume root")?
        .to_string_lossy()
        .into_owned();
    Ok((p, clean(&name)?))
}
fn read_entry(
    file: &Path,
    name: &str,
    progress: &Preparing,
    read: bool,
) -> Result<(Entry, Vec<Digest>)> {
    let m = file.symlink_metadata()?;
    ensure!(!link(&m), "Links are not sent");
    ensure!(m.is_file() || m.is_dir(), "Special files are not sent");
    let name = clean(name)?;
    let mut digests = Vec::new();
    let (size, hash) = if m.is_dir() {
        (0, [0; 32])
    } else if !read {
        // Opened so a file nobody may read is left out now, not mid-send.
        File::open(file)?;
        progress.done.fetch_add(m.len(), Ordering::Relaxed);
        (m.len(), [0; 32])
    } else {
        let mut source = File::open(file)?;
        let mut h = blake3::Hasher::new();
        let mut buf = vec![0; m.len().min(BATCH as u64) as usize];
        let mut remaining = m.len();
        while remaining > 0 {
            progress.check()?;
            let n = remaining.min(BATCH as u64) as usize;
            source
                .read_exact(&mut buf[..n])
                .context("Changed while it was being read")?;
            digest_batch(&mut h, &buf[..n], &mut digests);
            progress.done.fetch_add(n as u64, Ordering::Relaxed);
            remaining -= n as u64;
        }
        (m.len(), *h.finalize().as_bytes())
    };
    Ok((
        Entry {
            name,
            size,
            hash,
            dir: m.is_dir(),
        },
        digests,
    ))
}
/// The same rule for a file on disk. Links count as taken, so they are never followed.
pub fn free_path(path: &Path, available: impl Fn(&Path) -> bool) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(free(&name, |n| {
        let p = path.with_file_name(n);
        p.symlink_metadata().is_err() && available(&p)
    }))
}
/// Publish a finished file without ever replacing another one. Returns where it landed.
pub fn publish(mut from: tempfile::TempPath, path: &Path) -> Result<PathBuf> {
    let mut target = path.to_owned();
    loop {
        match from.persist_noclobber(&target) {
            Ok(()) => return Ok(target),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                from = e.path;
                target = free_path(path, |_| true);
            }
            Err(e) => return Err(e.error.into()),
        }
    }
}
/// `publish`, unless the same file is already there under this name or a
/// numbered one. Then nothing is saved and the result is `None`.
pub fn publish_new(from: tempfile::TempPath, path: &Path) -> Result<Option<PathBuf>> {
    if path.symlink_metadata().is_ok() {
        let (size, digest) = (from.metadata()?.len(), hash(&from)?);
        let here = std::cell::Cell::new(false);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        free(&name, |n| {
            let p = path.with_file_name(n);
            let Ok(m) = p.symlink_metadata() else {
                return true;
            };
            here.set(m.is_file() && m.len() == size && hash(&p).is_ok_and(|h| h == digest));
            here.get()
        });
        if here.get() {
            return Ok(None);
        }
    }
    publish(from, path).map(Some)
}
pub(crate) fn gigabytes(n: u64) -> String {
    if n < 1_000_000_000 {
        format!("{} MB", n.div_ceil(1_000_000))
    } else {
        format!("{:.1} GB", n as f64 / 1e9)
    }
}
/// Keep the original date and, from your own devices, the program mark. Some
/// disks store neither, and that is no reason to lose the file.
pub(crate) fn dress(f: &File, (modified, executable): (u64, bool)) {
    if modified > 0
        && let Some(t) = std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_secs(modified))
    {
        let _ = f.set_modified(t);
    }
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        let _ = f.set_permissions(fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = executable;
}
/// Say what went wrong in plain words. Falls back to the original message.
pub fn explain(e: &anyhow::Error) -> String {
    use std::io::ErrorKind::*;
    let kind = e.chain().find_map(|c| {
        c.downcast_ref::<std::io::Error>()
            .map(|e| e.kind())
            .or_else(|| {
                c.downcast_ref::<walkdir::Error>()
                    .and_then(|e| e.io_error())
                    .map(|e| e.kind())
            })
    });
    match kind {
        Some(StorageFull | QuotaExceeded) => "Not enough free disk space".into(),
        Some(PermissionDenied) => "No permission to open it".into(),
        Some(ReadOnlyFilesystem) => "That disk is read-only".into(),
        Some(NotFound) => "It was moved or deleted".into(),
        _ => e.to_string(),
    }
}
/// Mark a received file the way browsers mark downloads, so Gatekeeper or
/// SmartScreen checks it before it first runs. Some disks cannot store the mark.
pub fn mark_received(path: &Path) {
    if let Err(e) = quarantine(path) {
        eprintln!("Could not mark a received file for security checks: {e}");
    }
}
#[cfg(target_os = "macos")]
fn quarantine(path: &Path) -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    // The attribute Gatekeeper reads, written directly. Asking Launch Services
    // to write it also logs a row in a database shared by every app, and files
    // saved side by side queued on its lock for milliseconds each.
    // 0281 is what Launch Services writes for "some other download".
    let now = std::time::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_secs();
    let mark = format!("0281;{now:08x};Bloop;");
    let file = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: both names are NUL-terminated and `mark` is valid for its length.
    let done = unsafe {
        libc::setxattr(
            file.as_ptr(),
            c"com.apple.quarantine".as_ptr(),
            mark.as_ptr().cast(),
            mark.len(),
            0,
            libc::XATTR_NOFOLLOW,
        )
    };
    if done != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
#[cfg(windows)]
fn quarantine(path: &Path) -> Result<()> {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    fs::write(stream, b"[ZoneTransfer]\r\nZoneId=3\r\n")?;
    Ok(())
}
#[cfg(not(any(target_os = "macos", windows)))]
fn quarantine(_: &Path) -> Result<()> {
    Ok(())
}
// Each stream writes an ordered prefix. A bit is set only after its digest is checked.
#[derive(Default, Serialize, Deserialize)]
pub struct Verified {
    pub bits: Vec<u8>,
    pub hashes: Vec<Digest>,
}
impl Verified {
    pub fn append(&mut self, h: Digest) {
        let i = self.hashes.len();
        if i.is_multiple_of(8) {
            self.bits.push(0)
        }
        self.bits[i / 8] |= 1 << (i % 8);
        self.hashes.push(h)
    }
    // Rewrite only the current 256 MiB page, even for multi-terabyte files.
    const PAGE: usize = 256;
    pub fn checkpoint(&self, meta: &Path) -> Result<()> {
        self.checkpoint_since(meta, self.hashes.len().saturating_sub(1))
    }
    /// Save every page from the one holding chunk `saved`, the number already
    /// on disk. Pages go in order, so a cut-off write still leaves a prefix.
    pub fn checkpoint_since(&self, meta: &Path, saved: usize) -> Result<()> {
        if saved >= self.hashes.len() {
            return Ok(());
        }
        for block in saved / Self::PAGE..=(self.hashes.len() - 1) / Self::PAGE {
            self.write_page(meta, block)?;
        }
        Ok(())
    }
    fn write_page(&self, meta: &Path, block: usize) -> Result<()> {
        let base = block * Self::PAGE;
        let end = self.hashes.len().min(base + Self::PAGE);
        let bytes = postcard::to_stdvec(&Self {
            bits: self.bits[base / 8..end.div_ceil(8)].to_owned(),
            hashes: self.hashes[base..end].to_owned(),
        })?;
        let mut f = tempfile::NamedTempFile::new_in(meta.parent().unwrap())?;
        f.write_all(&bytes)?;
        // After a crash recover() verifies the data on disk before trusting any bit.
        f.persist(meta.with_extension(format!("map-{block}")))?;
        Ok(())
    }
    pub fn recover(path: &Path, meta: &Path, size: u64) -> Result<Self> {
        let digest = |_, piece: &[u8]| *blake3::hash(piece).as_bytes();
        Self::recover_with(path, meta, size, digest, |_, _| {})
    }
    /// [`Verified::recover`] with the digest a piece was checked against,
    /// given its place in the file, handing each one that checks out to
    /// `seen`, in order, so the file's own hash can carry on from there.
    pub fn recover_with(
        path: &Path,
        meta: &Path,
        size: u64,
        digest: impl Fn(u64, &[u8]) -> Digest,
        mut seen: impl FnMut(&[u8], &Digest),
    ) -> Result<Self> {
        let mut ok = Self::default();
        if !path.exists() {
            return Ok(ok);
        }
        let m = path.symlink_metadata()?;
        ensure!(!link(&m) && m.is_file(), "Unsafe partial file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            ensure!(m.nlink() == 1, "Linked partial file");
        }
        let mut file = File::open(path)?;
        ensure!(
            fs::read(meta).ok().as_deref() == Some(path.as_os_str().as_encoded_bytes()),
            "Unrelated .part file exists. Move it aside and retry."
        );
        let mut buf = vec![0; CHUNK];
        for block in 0.. {
            let Ok(data) = fs::read(meta.with_extension(format!("map-{block}"))) else {
                break;
            };
            let Ok(old) = postcard::from_bytes::<Self>(&data) else {
                break;
            };
            let len = old.hashes.len();
            if len > Self::PAGE {
                break;
            }
            for (i, h) in old.hashes.into_iter().enumerate() {
                let n = size
                    .saturating_sub((ok.hashes.len() * CHUNK) as u64)
                    .min(CHUNK as u64) as usize;
                if n == 0
                    || old
                        .bits
                        .get(i / 8)
                        .is_none_or(|bits| bits & (1 << (i % 8)) == 0)
                    || file.read_exact(&mut buf[..n]).is_err()
                    || digest((ok.hashes.len() * CHUNK) as u64, &buf[..n]) != h
                {
                    return Ok(ok);
                }
                seen(&buf[..n], &h);
                ok.append(h);
            }
            if len < Self::PAGE {
                break;
            }
        }
        Ok(ok)
    }
}
#[cfg(all(test, target_os = "macos"))]
mod quarantine_tests {
    use super::*;

    /// The mark Gatekeeper reads: the flags macOS itself writes for a
    /// download, the time, and who saved it.
    #[test]
    fn received_files_are_marked_as_downloads() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("tool.command");
        fs::write(&p, "#!/bin/sh\n").unwrap();
        mark_received(&p);
        let out = std::process::Command::new("/usr/bin/xattr")
            .args(["-p", "com.apple.quarantine"])
            .arg(&p)
            .output()
            .unwrap();
        let mark = String::from_utf8(out.stdout).unwrap();
        let parts: Vec<&str> = mark.trim().split(';').collect();
        assert_eq!((parts[0], parts[2]), ("0281", "Bloop"), "{mark}");
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
        assert!(
            now - u64::from_str_radix(parts[1], 16).unwrap() < 60,
            "{mark}"
        );
    }
}
#[cfg(test)]
mod again_tests {
    use super::*;

    #[test]
    fn many_files_are_listed_in_order_and_listing_can_be_stopped() {
        let d = tempfile::tempdir().unwrap();
        let top = d.path().join("many");
        for i in 0..400 {
            let at = top.join(format!("{}", i % 7));
            fs::create_dir_all(&at).unwrap();
            fs::write(at.join(format!("{i:03}.txt")), vec![1; i]).unwrap();
        }
        let all = list(vec![top.clone()]).unwrap();
        let sizes: u64 = all.manifest.0.iter().map(|e| e.size).sum();
        assert_eq!((all.manifest.0.len(), sizes), (408, 399 * 200));
        for (e, at) in all.manifest.0.iter().zip(&all.sources) {
            assert!(at.ends_with(Path::new(&e.name).file_name().unwrap()));
            assert!(e.dir || fs::metadata(at).unwrap().len() == e.size);
        }
        let stopped = Preparing::default();
        stopped.cancel.store(true, Ordering::Relaxed);
        assert!(list_with(vec![top], &stopped).is_err());
    }

    /// A folder's contents are listed after it, but only the folder is a
    /// selection; unrelated paths sharing a name prefix are not mistaken for
    /// children.
    #[test]
    fn roots_leave_out_what_a_folder_already_holds() {
        let p = |s: &str| PathBuf::from(s);
        let sources = vec![
            p("/a/Trip"),
            p("/a/Trip/x.jpg"),
            p("/a/Trip/sub"),
            p("/a/Trip/sub/y.jpg"),
            p("/a/Trip2.txt"),
            p("/b/note.txt"),
            p("/b/note.txt"),
        ];
        assert_eq!(
            roots(&sources),
            [p("/a/Trip"), p("/a/Trip2.txt"), p("/b/note.txt")]
        );
        assert!(roots(&[]).is_empty());
    }

    /// Intact files go again; moved or deleted ones are named, never fatal.
    #[test]
    fn send_again_separates_what_is_still_there() {
        let d = tempfile::tempdir().unwrap();
        let kept = d.path().join("kept.txt");
        let gone = d.path().join("gone.txt");
        let dir = d.path().join("Folder");
        fs::write(&kept, "a").unwrap();
        fs::write(&gone, "b").unwrap();
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("c.txt"), "c").unwrap();
        let picked = vec![kept.clone(), gone.clone(), dir.clone()];
        let all = again(&picked);
        assert_eq!(all.present, picked);
        assert!(all.missing.is_empty());
        fs::remove_file(&gone).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        let some = again(&picked);
        assert_eq!(some.present.as_slice(), std::slice::from_ref(&kept));
        assert_eq!(some.missing, ["gone.txt", "Folder"]);
        // What is left prepares into a normal share.
        assert_eq!(prepare(some.present).unwrap().manifest.0.len(), 1);
        fs::remove_file(&kept).unwrap();
        let none = again(&picked);
        assert!(none.present.is_empty() && none.missing.len() == 3);
    }

    /// Saving rarely must still save every page passed since the last time.
    #[test]
    fn a_late_checkpoint_saves_every_page_it_passed() {
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("a.part");
        let meta = dir.path().join("a.meta");
        let chunk = vec![3u8; CHUNK];
        let digest = *blake3::hash(&chunk).as_bytes();
        let mut f = File::create(&part).unwrap();
        fs::write(&meta, part.as_os_str().as_encoded_bytes()).unwrap();
        let mut v = Verified::default();
        let mut saved = 0;
        for i in 1..=600 {
            f.write_all(&chunk).unwrap();
            v.append(digest);
            if i % 200 == 0 {
                v.checkpoint_since(&meta, saved).unwrap();
                saved = i;
            }
        }
        let mut seen = 0;
        let got = Verified::recover_with(
            &part,
            &meta,
            600 * CHUNK as u64,
            |_, p| *blake3::hash(p).as_bytes(),
            |p, _| seen += p.len(),
        )
        .unwrap();
        assert_eq!(got.hashes.len(), 600);
        assert_eq!(seen, 600 * CHUNK);
    }

    /// A checkpoint that cannot be read (damaged, or written by a newer
    /// format) never costs the partial file: nothing is trusted, nothing is
    /// deleted, and recovery returns an empty prefix so the data is fetched
    /// again. A readable checkpoint still resumes.
    #[test]
    fn an_unreadable_checkpoint_keeps_the_partial_file() {
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("a.part");
        let meta = dir.path().join("a.meta");
        let data = vec![7u8; CHUNK + 10];
        fs::write(&part, &data).unwrap();
        fs::write(&meta, part.as_os_str().as_encoded_bytes()).unwrap();
        let mut v = Verified::default();
        v.append(*blake3::hash(&data[..CHUNK]).as_bytes());
        v.checkpoint(&meta).unwrap();
        let resumed = Verified::recover(&part, &meta, data.len() as u64).unwrap();
        assert_eq!(resumed.hashes.len(), 1);
        // Replace the checkpoint with bytes this build cannot read.
        fs::write(meta.with_extension("map-0"), [0xff; 64]).unwrap();
        let again = Verified::recover(&part, &meta, data.len() as u64).unwrap();
        assert!(again.hashes.is_empty() && again.bits.is_empty());
        assert_eq!(fs::read(&part).unwrap(), data);
    }
}
#[cfg(test)]
mod preview_tests {
    use super::*;

    fn jpeg(n: usize) -> Vec<u8> {
        let mut b = vec![0xff, 0xd8, 0xff, 0xe0];
        b.resize(n, 3);
        b
    }

    /// Only real, small images get a preview, each pointing at its own entry,
    /// and the result passes the receiver's checks unchanged.
    #[test]
    fn small_images_preview_themselves() {
        let d = tempfile::tempdir().unwrap();
        let trip = d.path().join("Trip");
        fs::create_dir(&trip).unwrap();
        fs::write(trip.join("a.jpg"), jpeg(2000)).unwrap();
        fs::write(trip.join("big.jpg"), jpeg(More::THUMB_BYTES + 1)).unwrap();
        fs::write(trip.join("fake.png"), b"not an image at all").unwrap();
        fs::write(trip.join("notes.txt"), jpeg(100)).unwrap();
        fs::write(trip.join("empty.webp"), b"").unwrap();
        let share = prepare(vec![trip]).unwrap();
        let more = previews(&share);
        let named: Vec<&str> = (more.thumbs.iter())
            .map(|t| share.manifest.0[t.entry as usize].name.as_str())
            .collect();
        assert_eq!(named, ["Trip/a.jpg"]);
        assert_eq!(more.thumbs[0].bytes, jpeg(2000));
        assert!(!more.is_empty());
        assert_eq!(more.clone().checked(&share.manifest, true), more);
    }

    /// A file changed after it was listed is not previewed: the preview
    /// would not show what arrives.
    #[test]
    fn a_changed_image_gets_no_preview() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.png");
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.resize(64, 0);
        fs::write(&p, &png).unwrap();
        let share = prepare(vec![p.clone()]).unwrap();
        assert_eq!(previews(&share).thumbs.len(), 1);
        png[40] = 1;
        fs::write(&p, &png).unwrap();
        assert!(previews(&share).is_empty());
        fs::remove_file(&p).unwrap();
        assert!(previews(&share).is_empty());
    }

    #[test]
    fn at_most_twelve_previews_are_made() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("Many");
        fs::create_dir(&dir).unwrap();
        for i in 0..20 {
            let mut b = jpeg(64);
            b[10] = i;
            fs::write(dir.join(format!("{i:02}.jpg")), b).unwrap();
        }
        let share = prepare(vec![dir]).unwrap();
        assert_eq!(previews(&share).thumbs.len(), More::THUMBS);
    }
}
