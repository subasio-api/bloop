//! `bloop/2`, used when both ends offer it. The file list carries no hashes,
//! so sending starts at once. Every piece is checked against its place in
//! BLAKE3's tree, and the file's own hash follows the data, so each side
//! hashes a file once. Small files share a stream.
//!
//! A request is a file position and where to start from. Anything already held
//! comes with a fingerprint of it, and the sender carries on only if its own
//! file agrees; otherwise it starts again at byte 0.
use super::*;
use crate::tree::{Tree, piece_digest};
use told::Arriving;

/// Asked for in place of a file position: several small files at once.
pub(super) const BUNDLE: u32 = u32::MAX - 1;
/// What a bundle may hold. Both ends refuse more, so neither can make the
/// other keep more than this in memory.
pub(super) const BUNDLE_FILES: usize = 64;
pub(super) const BUNDLE_BYTES: u64 = 4 << 20;
pub(super) const BUNDLE_FILE: u64 = 256 << 10;

/// How the sender's reading of one file went.
const OK: u8 = 0;
const CHANGED: u8 = 1;
const UNREADABLE: u8 = 2;

fn why(status: u8) -> &'static str {
    match status {
        CHANGED => "Changed since it was selected. Select it again.",
        _ => "The sender could not read it",
    }
}

/// Stands for the pieces already held, so both ends can tell they agree.
pub(super) fn fingerprint(digests: &[Digest]) -> Digest {
    *blake3::hash(digests.as_flattened()).as_bytes()
}

// ---- Sending ----

enum Out {
    /// Whether the receiver's beginning agrees with this file.
    From(bool),
    Piece(Piece),
    End(u8, Digest, String),
}
/// What went wrong on this side: the status sent, and the reason shown here.
type Problem = (u8, String);
fn changed() -> Problem {
    (CHANGED, why(CHANGED).into())
}
fn unreadable(e: std::io::Error) -> Problem {
    (UNREADABLE, explain(&e.into()))
}

/// The file as it was when it was chosen, or why not.
fn open_listed(share: &Share, i: usize) -> Result<(fs::File, std::fs::Metadata), Problem> {
    let e = &share.manifest.0[i];
    let path = &share.sources[i];
    let real = path.canonicalize().map_err(unreadable)?;
    if real != *path {
        return Err((CHANGED, "Replaced by a link".into()));
    }
    let f = fs::File::open(path).map_err(unreadable)?;
    let m = f.metadata().map_err(unreadable)?;
    let listed = share.extra.modified.get(i).copied().unwrap_or_default();
    // A share made from hashes is checked against them instead of its date.
    if m.len() != e.size || share.listed && listed != 0 && seconds(&m) != listed {
        return Err(changed());
    }
    Ok((f, m))
}
fn seconds(m: &std::fs::Metadata) -> u64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |t| t.as_secs())
}
/// Nothing wrote to the file while it was being read.
fn untouched(f: &fs::File, before: &std::fs::Metadata) -> bool {
    f.metadata()
        .is_ok_and(|m| m.len() == before.len() && m.modified().ok() == before.modified().ok())
}
fn compressed(plain: Vec<u8>, squeeze: bool) -> Result<Vec<u8>> {
    if squeeze {
        let enc = zstd::bulk::compress(&plain, 1)?;
        if enc.len() < plain.len() {
            return Ok(enc);
        }
    }
    Ok(plain)
}

fn read_file(
    share: &Share,
    i: usize,
    start: u64,
    known: Option<Digest>,
    tx: &mpsc::Sender<Out>,
) -> Result<()> {
    let e = &share.manifest.0[i];
    let say = |out: Out| tx.blocking_send(out).is_ok();
    let (mut f, before) = match open_listed(share, i) {
        Ok(x) => x,
        Err((status, reason)) => {
            let _ = say(Out::From(false)) && say(Out::End(status, [0; 32], reason));
            return Ok(());
        }
    };
    let mut tree = Tree::new(e.size);
    let mut at = 0;
    let piece = |f: &mut fs::File, at: u64| -> Result<Option<Vec<u8>>> {
        let mut plain = vec![0; (e.size - at).min(CHUNK as u64) as usize];
        match std::io::Read::read_exact(f, &mut plain) {
            Ok(()) => Ok(Some(plain)),
            Err(x) if x.kind() == std::io::ErrorKind::UnexpectedEof => Ok(None),
            Err(x) => Err(x.into()),
        }
    };
    // Read what the receiver already has, to see that it is the same.
    let mut held = vec![];
    while at < start {
        let Ok(Some(plain)) = piece(&mut f, at) else {
            break;
        };
        let digest = piece_digest(at, &plain, e.size);
        held.push(digest);
        tree.push(digest);
        at += plain.len() as u64;
    }
    let agrees = at == start && known.is_none_or(|k| k == fingerprint(&held));
    if !agrees {
        std::io::Seek::seek(&mut f, SeekFrom::Start(0))?;
        tree = Tree::new(e.size);
        at = 0;
    }
    if !say(Out::From(agrees)) {
        return Ok(());
    }
    let mut squeeze = compress(&e.name);
    let mut first = true;
    while at < e.size {
        let plain = match piece(&mut f, at) {
            Ok(Some(plain)) => plain,
            other => {
                let (status, reason) = match other {
                    Err(x) => (UNREADABLE, explain(&x)),
                    Ok(_) => changed(),
                };
                say(Out::End(status, [0; 32], reason));
                return Ok(());
            }
        };
        let n = plain.len();
        let digest = piece_digest(at, &plain, e.size);
        tree.push(digest);
        let bytes = compressed(plain, squeeze)?;
        if first {
            // Data that barely shrinks is sent as it is from here on.
            squeeze &= bytes.len() < n - n / 20;
            first = false;
        }
        if !say(Out::Piece(Piece {
            digest,
            bytes,
            plain: n as u64,
        })) {
            return Ok(());
        }
        at += n as u64;
    }
    let hash = tree.finish();
    let whole = untouched(&f, &before) && (share.listed || hash == e.hash);
    let (status, reason) = match whole {
        true => (OK, String::new()),
        false => changed(),
    };
    say(Out::End(status, hash, reason));
    Ok(())
}

/// Answer one request on a `bloop/2` connection.
pub(super) async fn answer(
    share: Arc<Share>,
    j: Arc<Job>,
    large: Arc<Semaphore>,
    mut s: SendStream,
    mut r: RecvStream,
    i: u32,
) -> Result<()> {
    if i == BUNDLE {
        return answer_bundle(share, j, s, r).await;
    }
    let i = i as usize;
    let start = r.read_u64().await?;
    let e = share.manifest.0.get(i).context("Invalid file index")?;
    ensure!(
        !e.dir
            && i < share.sources.len()
            && start <= e.size
            && (start == e.size || start.is_multiple_of(CHUNK as u64)),
        "Invalid range"
    );
    let mut known = [0; 32];
    if start > 0 {
        r.read_exact(&mut known).await?;
    }
    let _turn = match e.size > CHUNK as u64 {
        true => Some(large.acquire_owned().await?),
        false => None,
    };
    let (tx, mut ready) = mpsc::channel(AHEAD);
    let worker = tokio::task::spawn_blocking(move || {
        read_file(&share, i, start, (start > 0).then_some(known), &tx)
    });
    let mut problem = None;
    while let Some(out) = ready.recv().await {
        match out {
            Out::From(agrees) => {
                s.write_u8(agrees as u8).await?;
                if agrees {
                    j.update(start, true);
                }
            }
            Out::Piece(piece) => {
                j.ready().await?;
                s.write_u32(piece.bytes.len() as u32).await?;
                s.write_all(&piece.digest).await?;
                s.write_all(&piece.bytes).await?;
                j.update(piece.plain, false);
            }
            Out::End(status, hash, reason) => {
                s.write_u32(0).await?;
                s.write_u8(status).await?;
                s.write_all(&hash).await?;
                problem = (status != OK).then_some(reason);
            }
        }
    }
    worker.await??;
    s.finish()?;
    match problem {
        Some(why) => bail!(Stop::Final(why)),
        None => Ok(()),
    }
}

/// One small file read whole: its bytes as sent, how it went, and its hash.
fn read_small(share: &Share, i: usize) -> Result<(Vec<u8>, Option<Problem>, Digest, u64)> {
    let e = &share.manifest.0[i];
    let none = |problem| Ok((vec![], Some(problem), [0; 32], 0));
    let (mut f, before) = match open_listed(share, i) {
        Ok(x) => x,
        Err(problem) => return none(problem),
    };
    let mut plain = vec![0; e.size as usize];
    if std::io::Read::read_exact(&mut f, &mut plain).is_err() {
        return none(changed());
    }
    let hash = *blake3::hash(&plain).as_bytes();
    if !untouched(&f, &before) || !share.listed && hash != e.hash {
        return none(changed());
    }
    let n = plain.len() as u64;
    Ok((compressed(plain, compress(&e.name))?, None, hash, n))
}

async fn answer_bundle(
    share: Arc<Share>,
    j: Arc<Job>,
    mut s: SendStream,
    mut r: RecvStream,
) -> Result<()> {
    let count = r.read_u32().await? as usize;
    ensure!((1..=BUNDLE_FILES).contains(&count), "Invalid bundle");
    let mut wanted = Vec::with_capacity(count);
    let mut total = 0;
    for _ in 0..count {
        let i = r.read_u32().await? as usize;
        let e = share.manifest.0.get(i).context("Invalid file index")?;
        ensure!(
            !e.dir && i < share.sources.len() && e.size <= BUNDLE_FILE,
            "Invalid bundle"
        );
        total += e.size;
        wanted.push(i);
    }
    ensure!(total <= BUNDLE_BYTES, "Invalid bundle");
    // Some are read ahead: the line never waits for the disk, and memory stays bounded.
    let mut wanted = wanted.into_iter();
    let mut ahead = std::collections::VecDeque::new();
    loop {
        while ahead.len() < 8
            && let Some(i) = wanted.next()
        {
            let files = share.clone();
            ahead.push_back((
                i,
                tokio::task::spawn_blocking(move || read_small(&files, i)),
            ));
        }
        let Some((i, read)) = ahead.pop_front() else {
            break;
        };
        j.ready().await?;
        let (bytes, problem, hash, n) = read.await??;
        s.write_u32(bytes.len() as u32).await?;
        s.write_all(&bytes).await?;
        s.write_u8(problem.as_ref().map_or(OK, |p| p.0)).await?;
        s.write_all(&hash).await?;
        match problem {
            None => j.update(n, false),
            // This file alone is left out.
            Some((_, why)) => j.note(format!("{}: {why}", share.manifest.0[i].name)),
        }
    }
    s.finish()?;
    Ok(())
}

// ---- Receiving ----

/// What follows a file's last piece, or ends it early.
async fn trailer(r: &mut RecvStream) -> Result<(u8, Digest)> {
    let status = r.read_u8().await?;
    let mut hash = [0; 32];
    r.read_exact(&mut hash).await?;
    Ok((status, hash))
}
pub(super) enum Frame {
    Piece(Digest, Vec<u8>, Arriving),
    End(u8, Digest),
}
pub(super) async fn next_frame(j: &Arc<Job>, r: &mut RecvStream, n: usize) -> Result<Frame> {
    let len = r.read_u32().await? as usize;
    if len == 0 {
        let (status, hash) = trailer(r).await?;
        return Ok(Frame::End(status, hash));
    }
    ensure!(len <= n, "Invalid frame length");
    let mut digest = [0; 32];
    r.read_exact(&mut digest).await?;
    let (bytes, arriving) = told::piece(j, r, len, n).await?;
    Ok(Frame::Piece(digest, bytes, arriving))
}
/// The end of a file, which must be where the pieces stop.
pub(super) async fn end_of_file(j: &Arc<Job>, r: &mut RecvStream) -> Result<Digest> {
    match next_frame(j, r, 0).await.context(Net)? {
        Frame::End(OK, hash) => Ok(hash),
        Frame::End(status, _) => bail!(Stop::Final(why(status).into())),
        Frame::Piece(..) => bail!("More than was offered"),
    }
}
/// Ask for a file from `start`, showing what is held. True when the sender
/// carries on from there.
pub(super) async fn request(
    c: &Connection,
    i: usize,
    start: u64,
    held: Digest,
) -> Result<(RecvStream, bool)> {
    let (mut s, mut r) = c.open_bi().await?;
    s.write_u32(i as u32).await?;
    s.write_u64(start).await?;
    if start > 0 {
        s.write_all(&held).await?;
    }
    s.finish()?;
    let agrees = r.read_u8().await? == 1;
    Ok((r, agrees))
}

/// One file to take.
pub(super) struct Want {
    pub i: usize,
    pub e: Entry,
    pub path: PathBuf,
    pub meta: PathBuf,
    pub traits: (u64, bool),
}

/// Where a file goes, and a file of the same size already there, which the
/// sender is asked about before anything is written.
fn find(w: &Want, names: &HashSet<String>) -> (PathBuf, Option<PathBuf>) {
    if let Some(part) = fs::read(&w.meta).ok().and_then(owned_part)
        && part.parent() == w.path.parent()
        && let target = part.with_extension("")
        && target.symlink_metadata().is_err()
    {
        return (target, None);
    }
    let folder = w.e.name.rsplit_once('/').map(|(dir, _)| dir);
    let name = w.path.file_name().unwrap_or_default().to_string_lossy();
    let mut same = None;
    let same_cell = std::cell::RefCell::new(&mut same);
    let chosen = free(&name, |n| {
        let full = folder.map_or(n.to_owned(), |dir| format!("{dir}/{n}"));
        if n != name && names.contains(&full.to_lowercase()) {
            return false;
        }
        let p = w.path.with_file_name(n);
        match p.symlink_metadata() {
            Err(_) => part_of(&p).symlink_metadata().is_err(),
            Ok(m) => {
                if m.is_file() && !link(&m) && m.len() == w.e.size {
                    let mut same = same_cell.borrow_mut();
                    if same.is_none() {
                        **same = Some(p);
                    }
                }
                false
            }
        }
    });
    (w.path.with_file_name(chosen), same)
}
/// The pieces of a file already on disk, and the hash they make.
fn pieces_of(path: &Path, size: u64) -> Result<(Vec<Digest>, Digest)> {
    let mut f = fs::File::open(path)?;
    let mut buf = vec![0; size.min(CHUNK as u64) as usize];
    let (mut tree, mut digests, mut at) = (Tree::new(size), vec![], 0);
    while at < size {
        let n = (size - at).min(CHUNK as u64) as usize;
        std::io::Read::read_exact(&mut f, &mut buf[..n])?;
        let digest = piece_digest(at, &buf[..n], size);
        tree.push(digest);
        digests.push(digest);
        at += n as u64;
    }
    Ok((digests, tree.finish()))
}

/// What is here already, and so what to ask for.
enum Here {
    /// A file of this size: its name, its pieces and the hash they make.
    Same(PathBuf, Digest, Digest),
    /// Nothing, or the beginning of this file.
    Part(Verified, Tree),
}
fn look(w: &Want, names: &HashSet<String>) -> Result<(PathBuf, Here)> {
    let size = w.e.size;
    let (target, same) = find(w, names);
    if let Some(p) = same {
        // Nothing to compare in an empty file.
        if size == 0 {
            return Ok((target, Here::Same(p, [0; 32], [0; 32])));
        }
        if let Ok((digests, hash)) = pieces_of(&p, size) {
            return Ok((target, Here::Same(p, fingerprint(&digests), hash)));
        }
    }
    let mut tree = Tree::new(size);
    let verified = Verified::recover_with(
        &part_of(&target),
        &w.meta,
        size,
        |at, piece| piece_digest(at, piece, size),
        |_, digest| tree.push(*digest),
    )?;
    Ok((target, Here::Part(verified, tree)))
}
/// Forget what was kept of a file, so it starts over.
fn drop_checkpoints(meta: &Path, pieces: usize) {
    for i in 0..pieces.div_ceil(256) {
        let _ = fs::remove_file(meta.with_extension(format!("map-{i}")));
    }
}

/// Take one file on its own stream, carrying on from what is already here.
pub(super) async fn fetch(
    c: &Connection,
    j: &Arc<Job>,
    w: Want,
    names: Arc<HashSet<String>>,
) -> Result<()> {
    let size = w.e.size;
    let (w, target, here) = tokio::task::spawn_blocking(move || -> Result<_> {
        let (target, here) = look(&w, &names)?;
        Ok((w, target, here))
    })
    .await??;
    let (mut verified, mut tree) = (Verified::default(), Tree::new(size));
    let mut start = 0;
    let mut r = match here {
        Here::Same(existing, held, hash) => {
            if size == 0 {
                j.saved(&w.path, existing);
                return Ok(());
            }
            let (mut r, agrees) = request(c, w.i, size, held).await.context(Net)?;
            if agrees {
                j.update(size, true);
                // The sender's hash of the whole file has the last word.
                ensure!(
                    end_of_file(j, &mut r).await? == hash,
                    "Full file verification failed"
                );
                j.saved(&w.path, existing);
                return Ok(());
            }
            r
        }
        Here::Part(kept, sum) => {
            (verified, tree) = (kept, sum);
            start = (verified.hashes.len() as u64 * CHUNK as u64).min(size);
            let (r, agrees) = request(c, w.i, start, fingerprint(&verified.hashes))
                .await
                .context(Net)?;
            if !agrees && start > 0 {
                // The sender's file begins differently now.
                drop_checkpoints(&w.meta, verified.hashes.len());
                (verified, tree, start) = (Verified::default(), Tree::new(size), 0);
            }
            r
        }
    };
    j.update(start, true);
    let part = part_of(&target);
    if size <= CHUNK as u64 {
        j.ready().await?;
        let piece = match size {
            0 => None,
            n => match next_frame(j, &mut r, n as usize).await.context(Net)? {
                Frame::Piece(digest, bytes, here) => Some((digest, bytes, here)),
                Frame::End(status, _) => bail!(Stop::Final(why(status).into())),
            },
        };
        let hash = end_of_file(j, &mut r).await?;
        let _turn = WRITING.acquire().await?;
        let job = j.clone();
        let (path, saved) = tokio::task::spawn_blocking(move || -> Result<_> {
            let (digest, bytes, here) = match piece {
                Some((d, b, here)) => (Some(d), b, here),
                None => (None, vec![], Arriving::new(&job)),
            };
            let saved = store(&w, here, part, &target, bytes, digest, hash)?;
            Ok((w.path, saved))
        })
        .await??;
        j.saved(&path, saved);
        return Ok(());
    }
    let handle = open_part(&part, &w.meta)?;
    handle.set_len(start)?;
    let mut file = handle;
    std::io::Seek::seek(&mut file, SeekFrom::Start(start))?;
    let writer = Writer {
        file,
        sum: Sum::Pieces(tree),
        saved: verified.hashes.len(),
        size,
        verified,
        meta: w.meta.clone(),
        at: Instant::now(),
    };
    let (tx, writing) = write_behind(writer);
    let received = async {
        let mut left = size - start;
        while left > 0 {
            j.ready_after(save_now(&tx)).await?;
            let n = left.min(CHUNK as u64) as usize;
            match next_frame(j, &mut r, n).await.context(Net)? {
                Frame::Piece(digest, bytes, here) => {
                    if (tx.send(Incoming::Piece(digest, bytes, n, here)).await).is_err() {
                        return Ok(None);
                    }
                }
                Frame::End(status, _) => return Ok(Some(status)),
            }
            left -= n as u64;
        }
        anyhow::Ok(None)
    }
    .await;
    drop(tx);
    let (writer, written) = writing.await?;
    written?;
    let pieces = writer.verified.hashes.len();
    if let Some(status) = received? {
        // What arrived of a changed file is of no further use.
        if status == CHANGED {
            drop(writer);
            drop_checkpoints(&w.meta, pieces);
            let _ = fs::remove_file(&part);
            let _ = fs::remove_file(&w.meta);
        }
        bail!(Stop::Final(why(status).into()));
    }
    let hash = end_of_file(j, &mut r).await?;
    finish(writer, hash, part, target, w, j).await
}

/// Check one piece that is a whole file, write it and name it.
fn store(
    w: &Want,
    here: Arriving,
    part: PathBuf,
    target: &Path,
    mut bytes: Vec<u8>,
    digest: Option<Digest>,
    hash: Digest,
) -> Result<PathBuf> {
    let n = w.e.size as usize;
    if bytes.len() < n {
        bytes = zstd::bulk::decompress(&bytes, n)?
    }
    // For a file of one piece, the piece's digest is the file's hash.
    let got = *blake3::hash(&bytes).as_bytes();
    ensure!(
        bytes.len() == n && got == hash && digest.is_none_or(|d| d == got),
        "Invalid chunk"
    );
    ensure!(!here.job.canceled(), "Canceled");
    let mut f = open_part(&part, &w.meta)?;
    f.set_len(0)?;
    std::io::Write::write_all(&mut f, &bytes)?;
    here.land(n as u64);
    let saved = name_part(f, part, target, w.traits, true)?;
    let _ = fs::remove_file(&w.meta);
    Ok(saved)
}

/// Take several small files over one stream. Each is checked and saved on its
/// own, and one that fails leaves the others alone.
pub(super) async fn fetch_bundle(
    c: &Connection,
    j: &Arc<Job>,
    wanted: Vec<Want>,
    names: Arc<HashSet<String>>,
) -> Result<Vec<(String, Result<()>)>> {
    // Anything with something already here is asked about by itself.
    let looked = names.clone();
    let (new, old) = tokio::task::spawn_blocking(move || {
        let mut new = vec![];
        let mut old = vec![];
        for w in wanted {
            match find(&w, &looked) {
                (target, None) if !part_of(&target).exists() => new.push((w, target)),
                _ => old.push(w),
            }
        }
        (new, old)
    })
    .await?;
    let mut done = vec![];
    for w in old {
        let name = w.e.name.clone();
        let result = fetch(c, j, w, names.clone()).await;
        match result {
            Err(e) if e.is::<Net>() || j.canceled() => return Err(e),
            result => done.push((name, result)),
        }
    }
    if new.is_empty() {
        return Ok(done);
    }
    let mut r = async {
        let (mut s, r) = c.open_bi().await?;
        s.write_u32(BUNDLE).await?;
        s.write_u32(new.len() as u32).await?;
        for (w, _) in &new {
            s.write_u32(w.i as u32).await?;
        }
        s.finish()?;
        anyhow::Ok(r)
    }
    .await
    .context(Net)?;
    // Each file is written and counted as soon as it is here, so a slow link
    // shows progress and a pause loses at most the file that was arriving.
    // Each waits until it is really on the disk, so several do that together.
    let mut saving = JoinSet::new();
    let mut failed = None;
    for (w, target) in new {
        if let Err(e) = j.ready().await {
            failed = Some(e);
            break;
        }
        let arrived = async {
            let len = r.read_u32().await? as usize;
            ensure!(len as u64 <= w.e.size, "Invalid frame length");
            let (bytes, here) = told::piece(j, &mut r, len, w.e.size as usize).await?;
            let (status, hash) = trailer(&mut r).await?;
            anyhow::Ok((bytes, status, hash, here))
        };
        let (bytes, status, hash, here) = match arrived.await {
            Ok(one) => one,
            Err(e) => {
                failed = Some(e.context(Net));
                break;
            }
        };
        let turn = WRITING.acquire().await?;
        saving.spawn_blocking(move || {
            let _turn = turn;
            let saved = if status == OK {
                store(&w, here, part_of(&target), &target, bytes, None, hash)
            } else {
                Err(Stop::Final(why(status).into()).into())
            };
            (w.e.name.clone(), w.path, saved)
        });
    }
    // Nothing may still be written once this has ended.
    while let Some(saved) = saving.join_next().await {
        let (name, path, saved) = saved?;
        done.push((name, saved.map(|saved| j.saved(&path, saved))));
    }
    match failed {
        Some(e) => Err(e),
        None => Ok(done),
    }
}

/// Take one file into the holding area, checking every piece as it comes.
pub(super) async fn keep(
    c: Connection,
    j: &Arc<Job>,
    b: Arc<hold::Bundle>,
    i: usize,
    size: u64,
    start: u64,
) -> Result<()> {
    let stored = b.clone();
    let (held, mut tree) = tokio::task::spawn_blocking(move || -> Result<_> {
        let held = stored.pieces(i, start)?;
        let mut tree = Tree::new(size);
        for digest in &held {
            tree.push(*digest);
        }
        Ok((held, tree))
    })
    .await??;
    let (mut r, agrees) = request(&c, i, start, fingerprint(&held))
        .await
        .context(Net)?;
    let mut at = start;
    if !agrees && start > 0 {
        (at, tree) = (0, Tree::new(size));
    }
    j.update(at, true);
    while at < size {
        j.ready().await?;
        let n = (size - at).min(CHUNK as u64) as usize;
        let (digest, mut bytes, here) = match next_frame(j, &mut r, n).await.context(Net)? {
            Frame::Piece(digest, bytes, here) => (digest, bytes, here),
            Frame::End(status, _) => bail!(Stop::Final(why(status).into())),
        };
        let b = b.clone();
        let offset = at;
        let got = tokio::task::spawn_blocking(move || -> Result<Digest> {
            if bytes.len() < n {
                bytes = zstd::bulk::decompress(&bytes, n)?
            }
            let got = piece_digest(offset, &bytes, size);
            ensure!(bytes.len() == n && got == digest, "Invalid chunk");
            b.write(i, offset, &bytes)?;
            Ok(got)
        })
        .await??;
        tree.push(got);
        here.land(n as u64);
        at += n as u64;
    }
    let hash = end_of_file(j, &mut r).await?;
    ensure!(tree.finish() == hash, "Full file verification failed");
    b.hashed(i, hash);
    Ok(())
}
