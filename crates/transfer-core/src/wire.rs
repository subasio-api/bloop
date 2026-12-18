use super::*;
use anyhow::bail;
use iroh::endpoint::{RecvStream, SendStream};
use std::io::SeekFrom;
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    task::JoinSet,
};

#[derive(Serialize, Deserialize)]
enum Hello {
    Get(Digest),
    Offer(Manifest),
}
async fn send<T: Serialize>(s: &mut SendStream, x: &T) -> Result<()> {
    let bytes = postcard::to_stdvec(x)?;
    ensure!(bytes.len() <= 16 << 20, "Manifest too large");
    s.write_u32(bytes.len() as u32).await?;
    s.write_all(&bytes).await?;
    Ok(())
}
async fn read<T: serde::de::DeserializeOwned>(r: &mut RecvStream) -> Result<T> {
    let n = r.read_u32().await? as usize;
    ensure!(n <= 16 << 20, "Oversized message");
    let mut bytes = vec![0; n];
    r.read_exact(&mut bytes).await?;
    Ok(postcard::from_bytes(&bytes)?)
}
impl Job {
    pub(super) fn describe(&self, m: &Manifest, sending: bool, peer: String) {
        let mut p = self.info.lock().unwrap();
        p.file = m.0[0].name.clone();
        p.total = m.total();
        p.count = m.0.iter().filter(|e| !e.dir).count();
        p.peer = peer;
        p.sending = sending;
        p.done = 0;
        p.speed = 0.;
        p.resumed = 0;
        *self.sample.lock().unwrap() = (Instant::now() - Duration::from_secs(1), 0);
    }
    async fn ready(&self) -> Result<()> {
        let mut rx = self.action.subscribe();
        if *rx.borrow() == Action::Pause {
            self.state("Paused");
            tokio::select! {r=rx.wait_for(|a| *a!=Action::Pause)=>{r?;},_=async {let c=self.conn.lock().unwrap().clone();if let Some(c)=c {c.closed().await;} else {std::future::pending::<()>().await}}=>bail!("Disconnected")}
            self.state("Transferring")
        }
        ensure!(
            !matches!(*rx.borrow(), Action::Cancel | Action::Decline),
            "Canceled"
        );
        Ok(())
    }
}
impl Node {
    async fn finish(&self, j: &Job, res: Result<()>) {
        let state = match res {
            Ok(()) => "Complete",
            Err(e) => {
                j.info.lock().unwrap().error = format!("{e:#}");
                match *j.action.borrow() {
                    Action::Cancel => "Canceled",
                    Action::Decline => "Declined",
                    _ if e.to_string() == "Declined" => "Declined",
                    _ => "Failed",
                }
            }
        };
        j.state(state);
        *j.conn.lock().unwrap() = None;
        let _ = self.events.send(j.snapshot());
    }
    pub(super) async fn run(&self, j: Arc<Job>, task: Task) {
        if let Task::Push(a, share) = &task {
            j.describe(&share.manifest, true, a.id.to_string());
            j.state("Queued");
        }
        let mut rx = j.action.subscribe();
        let target = match &task {
            Task::Push(addr, _) => addr.id,
            Task::Pull(t) => t.addr.id,
            _ => unreachable!(),
        };
        let mut discovered = self.discovered.subscribe();
        let mut delay = 1;
        let mut refresh_route = false;
        let result = loop {
            if self.endpoint.is_closed() {
                return;
            }
            let attempt = async {
                j.ready().await?;
                let hint = match &task {
                    Task::Push(a, _) => a.clone(),
                    Task::Pull(t) => t.addr.clone(),
                    _ => unreachable!(),
                };
                // A saved relay or IP can become stale when the peer roams.
                // Alternate fresh lookup with the supplied hints, allowing a
                // cached code to work without DNS as well as after a move.
                let a = if refresh_route {
                    self.fresh_route(hint.id).await
                } else {
                    self.route_to(hint)
                };
                let c = timeout(Duration::from_secs(25), self.endpoint.connect(a, ALPN)).await??;
                {
                    let (route, rtt) = presence::connection_path(&c);
                    let mut info = j.info.lock().unwrap();
                    info.error.clear();
                    info.route = route;
                    info.rtt = rtt;
                }
                *j.conn.lock().unwrap() = Some(c.clone());
                let (mut s, mut r) = c.open_bi().await?;
                match &task {
                    Task::Push(_, share) => {
                        send(&mut s, &Hello::Offer(share.manifest.clone())).await?;
                        serve(c, j.clone(), Arc::new((**share).clone()), s, r).await
                    }
                    Task::Pull(t) => {
                        send(&mut s, &Hello::Get(t.token)).await?;
                        let m: Manifest = read(&mut r).await?;
                        self.receive(c, j.clone(), m, s, r).await
                    }
                    _ => unreachable!(),
                }
            };
            let res = tokio::select! {res=attempt=>res,_=rx.wait_for(|a|*a==Action::Cancel)=>break Err(anyhow::anyhow!("Stopped"))};
            if res.is_ok() {
                break res;
            }
            let err = res.as_ref().unwrap_err();

            let dropped = j
                .conn
                .lock()
                .unwrap()
                .take()
                .is_none_or(|c| c.close_reason().is_some());
            if !dropped
                && !err.chain().any(|e| {
                    e.is::<iroh::endpoint::ReadExactError>() || e.is::<iroh::endpoint::WriteError>()
                })
            {
                break res;
            }
            if matches!(
                err.to_string().as_str(),
                "Declined" | "Canceled" | "Share unavailable"
            ) {
                break res;
            }
            refresh_route = !refresh_route;
            {
                let mut info = j.info.lock().unwrap();
                info.error = if self.offline {
                    "No direct connection yet. Check local network access or use internet mode."
                        .into()
                } else {
                    "Connection interrupted or peer unreachable. Retrying automatically.".into()
                };
                info.speed = 0.;
            }
            j.state(if matches!(task, Task::Push(..)) {
                "Queued"
            } else {
                "Reconnecting"
            });
            tokio::select! {
                _ = sleep(Duration::from_secs(delay)) => {},
                _ = rx.changed() => {},
                _ = async {
                    while discovered.changed().await.is_ok() {
                        if *discovered.borrow_and_update() == target { break }
                    }
                } => { delay = 1; }
            }
            delay = (delay * 2).min(12);
        };
        self.finish(&j, result).await
    }
    pub(super) async fn handle(&self, c: Connection) -> Result<()> {
        let (mut s, mut r) = timeout(Duration::from_secs(20), c.accept_bi()).await??;
        let hello: Hello = timeout(Duration::from_secs(30), read(&mut r)).await??;
        let (j, share, m) = match hello {
            Hello::Get(key) => {
                let share = self
                    .shares
                    .lock()
                    .unwrap()
                    .values()
                    .find(|x| x.token == key)
                    .cloned();
                let Some(share) = share else {
                    send(&mut s, &Manifest(vec![])).await?;
                    s.finish()?;
                    let _ = s.stopped().await;
                    bail!("Share unavailable")
                };
                let j = self.jobs.lock().unwrap()[&share.manifest.id()].clone();
                {
                    let mut current = j.conn.lock().unwrap();
                    ensure!(
                        current
                            .as_ref()
                            .is_none_or(|conn| conn.close_reason().is_some()),
                        "Ticket in use"
                    );
                    *current = Some(c.clone());
                }
                send(&mut s, &share.manifest).await?;
                (j, Some(share.clone()), share.manifest.clone())
            }
            Hello::Offer(m) => {
                m.validate()?;
                let id = format!("in-{}-{}", c.remote_id(), m.id());
                let mut jobs = self.jobs.lock().unwrap();
                let j = Job::new(id.clone());
                if let Some(old) = jobs.get(&id) {
                    if old
                        .conn
                        .lock()
                        .unwrap()
                        .as_ref()
                        .is_some_and(|c| c.close_reason().is_none())
                    {
                        bail!("Already receiving")
                    }
                    if *old.action.borrow() == Action::Accept
                        && !matches!(
                            old.snapshot().state.as_str(),
                            "Complete" | "Canceled" | "Declined"
                        )
                    {
                        j.action.send_replace(Action::Accept);
                    }
                }
                *j.conn.lock().unwrap() = Some(c.clone());
                jobs.insert(id, j.clone());
                (j, None, m)
            }
        };
        *j.conn.lock().unwrap() = Some(c.clone());
        let mut rx = j.action.subscribe();
        let ticket = share.is_some();
        let work = async {
            if let Some(share) = share {
                serve(c, j.clone(), share, s, r).await
            } else {
                self.receive(c, j.clone(), m, s, r).await
            }
        };
        let result = tokio::select! {r=work=>r,_=rx.wait_for(|a|*a==Action::Cancel)=>Err(anyhow::anyhow!("Canceled"))};
        if ticket && result.is_err() && *j.action.borrow() != Action::Cancel {
            *j.conn.lock().unwrap() = None;
            j.state("Sharing");
            return Ok(());
        }
        if ticket && result.is_ok() {
            self.revoke(&j);
        }
        self.finish(&j, result).await;
        Ok(())
    }
    async fn receive(
        &self,
        c: Connection,
        j: Arc<Job>,
        m: Manifest,
        mut s: SendStream,
        mut r: RecvStream,
    ) -> Result<()> {
        ensure!(!m.0.is_empty(), "Share unavailable");
        m.validate()?;
        let peer = c.remote_id().to_string();
        j.describe(&m, false, peer.clone());
        {
            let mut p = j.info.lock().unwrap();
            (p.route, p.rtt) = presence::connection_path(&c);
        }
        let id = m.id();
        let root = self.folder.lock().unwrap().clone();
        let approval = self.store.join(format!("{peer}-{id}.approved"));
        let previous = fs::read(&approval).is_ok_and(|v| v == root.as_os_str().as_encoded_bytes());
        if !previous && !self.trusted.lock().unwrap().contains(&peer) {
            j.state("Request");
            let _ = self.events.send(j.snapshot());
            let mut rx = j.action.subscribe();
            tokio::select! {a=rx.wait_for(|a|matches!(a,Action::Accept|Action::Decline|Action::Cancel))=>{a?;},_=c.closed()=>bail!("Disconnected")}
            if *rx.borrow() != Action::Accept {
                s.write_u8(0).await?;
                s.finish()?;
                let _ = s.stopped().await;
                bail!("Declined")
            }
            atomic(&approval, root.as_os_str().as_encoded_bytes())?;
        }

        let state = self.store.join("resume").join(&id);
        fs::create_dir_all(&state)?;
        let lock = fs::File::create(state.join("lock"))?;
        fs2::FileExt::try_lock_exclusive(&lock)?;
        atomic(&state.join("manifest.json"), &serde_json::to_vec(&m)?)?;
        tokio::fs::create_dir_all(&root).await?;
        let root = root.canonicalize()?;
        s.write_u8(1).await?;
        j.state("Transferring");
        let mut tasks = JoinSet::new();
        for (i, e) in m.0.into_iter().enumerate() {
            let path = destination(&root, &e.name, e.dir)?;
            if i == 0 {
                j.info.lock().unwrap().path = Some(path.clone())
            }
            if e.dir {
                continue;
            }
            if tasks.len() == 4 {
                tasks.join_next().await.unwrap()??;
            }
            tasks.spawn(fetch(
                c.clone(),
                j.clone(),
                i,
                e,
                path,
                state.join(i.to_string()),
            ));
        }
        while let Some(t) = tasks.join_next().await {
            t??
        }
        s.write_u8(2).await?;
        s.finish()?;
        ensure!(r.read_u8().await? == 2, "Missing receipt");
        let _ = fs::remove_file(approval);
        Ok(())
    }
}
async fn serve(
    c: Connection,
    j: Arc<Job>,
    share: Arc<Share>,
    mut s: SendStream,
    mut r: RecvStream,
) -> Result<()> {
    j.describe(&share.manifest, true, c.remote_id().to_string());
    j.state("Awaiting acceptance");
    ensure!(r.read_u8().await? == 1, "Declined");
    j.state("Transferring");
    let mut tasks = JoinSet::new();
    loop {
        tokio::select! {
        b=r.read_u8()=>{ensure!(b?==2,"Missing confirmation");break}
        Some(t)=tasks.join_next(),if !tasks.is_empty()=>{t??;}
        stream=c.accept_bi(),if tasks.len()<4=>{
        let (s,r)=stream?;
        tasks.spawn(produce(share.clone(),j.clone(),s,r));
        }
        }
    }
    while let Some(t) = tasks.join_next().await {
        t??
    }
    s.write_u8(2).await?;
    s.finish()?;
    let _ = s.stopped().await;
    Ok(())
}
async fn produce(
    share: Arc<Share>,
    j: Arc<Job>,
    mut s: SendStream,
    mut r: RecvStream,
) -> Result<()> {
    let i = r.read_u32().await? as usize;
    let start = r.read_u64().await?;
    let e = share.manifest.0.get(i).context("Invalid file index")?;
    ensure!(
        !e.dir && start <= e.size && (start == e.size || start.is_multiple_of(CHUNK as u64)),
        "Invalid range"
    );
    let path = &share.sources[i];
    ensure!(path.canonicalize()? == *path, "Source link changed");
    if share.chunks.is_empty() {
        let src = path.clone();
        ensure!(
            tokio::task::spawn_blocking(move || hash(&src)).await?? == e.hash,
            "Source changed. Select it again."
        );
    }
    let mut f = File::open(path).await?;
    f.seek(SeekFrom::Start(start)).await?;
    j.update(start, true);
    let mut left = e.size - start;
    let mut buf = vec![0; CHUNK];
    while left > 0 {
        j.ready().await?;
        let n = left.min(CHUNK as u64) as usize;
        f.read_exact(&mut buf[..n]).await?;
        let hash = blake3::hash(&buf[..n]);
        if let Some(digests) = share.chunks.get(i) {
            ensure!(
                digests.get(((e.size - left) / CHUNK as u64) as usize) == Some(hash.as_bytes()),
                "Source changed. Select it again."
            );
        }
        let enc = if compress(&e.name) {
            zstd::bulk::compress(&buf[..n], 1)?
        } else {
            vec![]
        };
        let bytes = if !enc.is_empty() && enc.len() < n {
            &enc[..]
        } else {
            &buf[..n]
        };
        s.write_u32(bytes.len() as u32).await?;
        s.write_all(hash.as_bytes()).await?;
        s.write_all(bytes).await?;
        j.update(n as u64, false);
        left -= n as u64;
    }
    s.finish()?;
    Ok(())
}
async fn fetch(
    c: Connection,
    j: Arc<Job>,
    i: usize,
    e: Entry,
    path: PathBuf,
    meta: PathBuf,
) -> Result<()> {
    let part = path.with_file_name(format!(
        "{}.part",
        path.file_name().unwrap().to_string_lossy()
    ));
    ensure!(!part.is_symlink(), "Unsafe partial file");
    let p = path.clone();
    let tmp = part.clone();
    let checkpoint = meta.clone();
    let (mut verified, exists) = tokio::task::spawn_blocking(move || -> Result<_> {
        if p.exists() {
            ensure!(
                hash(&p)? == e.hash,
                "Destination already exists with different contents"
            );
            return Ok((Verified::default(), true));
        }
        Ok((Verified::recover(&tmp, &checkpoint, e.size)?, false))
    })
    .await??;
    let start = if exists {
        e.size
    } else {
        (verified.hashes.len() as u64 * CHUNK as u64).min(e.size)
    };
    let (mut s, mut r) = c.open_bi().await?;
    s.write_u32(i as u32).await?;
    s.write_u64(start).await?;
    s.finish()?;
    j.update(start, true);
    if exists {
        return Ok(());
    }
    let fresh = !part.try_exists()?;
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(fresh);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW).mode(0o600);
    }
    let handle = opts.open(&part)?;
    fs2::FileExt::try_lock_exclusive(&handle)?;
    if fresh {
        atomic(&meta, part.as_os_str().as_encoded_bytes())?;
    } else {
        ensure!(
            fs::read(&meta)? == part.as_os_str().as_encoded_bytes(),
            "Partial file belongs to another transfer"
        );
    }
    let mut f = File::from_std(handle);
    f.set_len(start).await?;
    f.seek(SeekFrom::Start(start)).await?;
    let mut left = e.size - start;
    while left > 0 {
        j.ready().await?;
        let n = left.min(CHUNK as u64) as usize;
        let len = r.read_u32().await? as usize;
        ensure!(len > 0 && len <= n, "Invalid frame length");
        let mut digest = [0; 32];
        r.read_exact(&mut digest).await?;
        let mut bytes = vec![0; len];
        r.read_exact(&mut bytes).await?;
        if len < n {
            bytes = zstd::bulk::decompress(&bytes, n)?
        }
        ensure!(
            bytes.len() == n && blake3::hash(&bytes).as_bytes() == &digest,
            "Invalid chunk"
        );
        f.write_all(&bytes).await?;
        f.flush().await?;
        verified.append(digest);
        let checkpoint = meta.clone();
        verified = tokio::task::spawn_blocking(move || -> Result<_> {
            verified.checkpoint(&checkpoint)?;
            Ok(verified)
        })
        .await??;
        j.update(n as u64, false);
        left -= n as u64;
    }
    f.sync_all().await?;
    drop(f);
    tokio::task::spawn_blocking(move || -> Result<()> {
        ensure!(hash(&part)? == e.hash, "Full file verification failed");
        tempfile::TempPath::try_from_path(part)?.persist_noclobber(path)?;
        for i in 0..verified.hashes.len().div_ceil(256) {
            let _ = fs::remove_file(meta.with_extension(format!("map-{i}")));
        }
        let _ = fs::remove_file(meta);
        Ok(())
    })
    .await??;
    Ok(())
}
