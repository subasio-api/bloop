use super::*;
use anyhow::bail;
use iroh::endpoint::{ConnectOptions, ConnectionError, RecvStream, SendStream};
use std::{collections::HashSet, fs, io::SeekFrom, path::Path};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::{Semaphore, mpsc},
    task::JoinSet,
};

mod help;
mod told;
mod v2;

const BY_PEER: &str = "Canceled on the other device";

/// An error that is already known to be about more than the connection.
#[derive(Debug)]
enum Stop {
    Busy,
    /// The person on the receiving side said no.
    Declined,
    /// The ticket asked for is no longer shared.
    Ended,
    Final(String),
}
impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Stop::Busy => f.write_str("Busy"),
            Stop::Declined => f.write_str("Declined"),
            Stop::Ended => f.write_str("Share unavailable"),
            Stop::Final(reason) => f.write_str(reason),
        }
    }
}
impl std::error::Error for Stop {}
/// Marks an error as coming from the network rather than from this device's files.
#[derive(Debug)]
struct Net;
impl std::fmt::Display for Net {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Connection interrupted")
    }
}

/// How one attempt ended.
enum End {
    Done,
    /// Empty when canceled here.
    Canceled(&'static str),
    Declined,
    Failed(String),
    /// The link was lost. Trying again is right.
    Lost,
    /// The other device is still finishing an earlier attempt.
    Busy,
    /// The other app ended the connection without saying why.
    Dropped,
}
fn close(c: &Connection, code: u32, reason: &str) {
    let reason: String = reason.chars().take(200).collect();
    c.close(code.into(), reason.as_bytes())
}
/// Tell the sender why a connection was turned away before a transfer began.
pub(super) fn refuse(c: &Connection, e: &anyhow::Error) {
    match e.downcast_ref::<Stop>() {
        Some(Stop::Busy) => close(c, BUSY, "Busy"),
        _ => close(c, FAILED, &explain(e)),
    }
}
/// Decide what an error means. A dropped stream looks like a normal end of file
/// until the close arrives, so give the close a moment before judging.
async fn verdict(c: &Connection, j: &Job, e: anyhow::Error) -> End {
    let action = *j.action.borrow();
    match action {
        // The transfer can see the cancel and stop before the task watching
        // for it runs, so the other device is told here too. Without this
        // the connection is only dropped, and it calls back.
        Action::Cancel => {
            close(c, CANCELED, "Canceled");
            return End::Canceled("");
        }
        Action::Decline => return End::Declined,
        _ => {}
    }
    match e.downcast_ref::<Stop>() {
        Some(Stop::Busy) => {
            close(c, BUSY, "Busy");
            return End::Busy;
        }
        Some(Stop::Final(reason)) => {
            close(c, FAILED, reason);
            return End::Failed(reason.clone());
        }
        Some(Stop::Declined) => return End::Declined,
        Some(Stop::Ended) => {
            return End::Failed("This ticket has ended. Ask for a new one.".into());
        }
        None => {}
    }
    lost(c).await;
    match c.close_reason() {
        Some(ConnectionError::ApplicationClosed(a)) => match a.error_code.into_inner() as u32 {
            CANCELED => End::Canceled(BY_PEER),
            FAILED => End::Failed(
                String::from_utf8_lossy(&a.reason)
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(200)
                    .collect(),
            ),
            BUSY => End::Busy,
            _ => End::Dropped,
        },
        Some(_) => End::Lost,
        None => {
            let reason = explain(&e);
            close(c, FAILED, &reason);
            End::Failed(reason)
        }
    }
}
async fn lost(c: &Connection) -> bool {
    let _ = timeout(Duration::from_millis(700), c.closed()).await;
    c.close_reason().is_some()
}
impl Job {
    pub(super) fn message(&self, extra: &Extra) {
        self.info.lock().unwrap().message = extra.message.clone();
    }
    pub(super) fn describe(&self, m: &Manifest, sending: bool, peer: String) {
        let mut p = self.info.lock().unwrap();
        p.file = m.0[0].name.clone();
        p.total = m.total();
        p.count = m.0.iter().filter(|e| !e.dir).count();
        p.programs = m.0.iter().filter(|e| runs_code(e)).count();
        p.peer = peer;
        p.sending = sending;
        // Replies name the transfer by its manifest, which both sides know.
        p.transfer = m.id();
        p.done = 0;
        p.speed = 0.;
        p.resumed = 0;
        p.failed = 0;
        *self.sent.lock().unwrap() = None;
        *self.sample.lock().unwrap() = (Instant::now() - Duration::from_secs(1), 0);
    }
    pub(super) fn skipped(&self, share: &Share) {
        for item in &share.skipped {
            self.note(format!("Skipped {item}"));
        }
    }
    /// Remember where a file landed, and say so if it was renamed.
    fn saved(&self, wanted: &Path, actual: PathBuf) {
        if actual != wanted
            && let (Some(a), Some(b)) = (wanted.file_name(), actual.file_name())
        {
            self.note(format!(
                "{} saved as {}",
                a.to_string_lossy(),
                b.to_string_lossy()
            ));
        }
        let mut p = self.info.lock().unwrap();
        // A retry meets the files it already saved again.
        if p.received.len() < LISTED && !p.received.contains(&actual) {
            p.received.push(actual.clone());
        }
        p.path.get_or_insert(actual);
    }
    async fn ready(&self) -> Result<()> {
        self.ready_after(async {}).await
    }
    /// [`Job::ready`], finishing `settle` before a pause is announced, so the
    /// progress shown with it is the progress that is kept.
    async fn ready_after(&self, settle: impl Future<Output = ()>) -> Result<()> {
        let mut rx = self.action.subscribe();
        if *rx.borrow() == Action::Pause {
            settle.await;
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
    /// A device saved here, as opposed to a stranger.
    pub(super) fn saved(&self, peer: &str) -> bool {
        self.known.lock().unwrap().iter().any(|k| k == peer)
            || self.trusted.lock().unwrap().iter().any(|k| k == peer)
    }
    async fn finish(&self, j: &Job, end: End) {
        let held = {
            let p = j.info.lock().unwrap();
            p.held && !p.sending
        };
        let (state, error) = match end {
            End::Done if held => ("Held", String::new()),
            End::Done => ("Complete", String::new()),
            End::Canceled(by) => ("Canceled", by.into()),
            End::Declined => ("Declined", String::new()),
            End::Failed(reason) => ("Failed", reason),
            End::Lost | End::Busy | End::Dropped => ("Failed", "Connection lost".into()),
        };
        if state == "Canceled" {
            self.discard(j);
        }
        // A held transfer left unfinished, because the sender never came
        // back or it was stopped, is removed with everything that arrived.
        let unfinished = j.holding.lock().unwrap().take();
        if let Some(id) = unfinished.filter(|_| state != "Held")
            && let Ok(v) = self.vault()
        {
            let _ = v.discard(&id);
        }
        if state == "Complete" {
            let id = j.snapshot().id;
            self.tasks.lock().unwrap().remove(&id);
        }
        j.info.lock().unwrap().error = error;
        *j.conn.lock().unwrap() = None;
        // Previews are only for deciding, and can be the largest part.
        j.previews.lock().unwrap().clear();
        j.state(state);
        self.remember(j);
        let _ = self.events.send(j.snapshot());
    }
    /// Forget an approval and remove unfinished files. Finished ones stay.
    fn discard(&self, j: &Job) {
        let Some((peer, id)) = j.incoming.lock().unwrap().take() else {
            return;
        };
        let _ = fs::remove_file(self.store.join(format!("{peer}-{id}.approved")));
        let _ = fs::remove_file(self.store.join(format!("{peer}-{id}.only")));
        let state = self.store.join("resume").join(&id);
        let Ok(lock) = fs::File::open(state.join("lock")) else {
            return;
        };
        // Someone else may be sending the same files.
        if fs2::FileExt::try_lock_exclusive(&lock).is_err() {
            return;
        }
        for item in fs::read_dir(&state).into_iter().flatten().flatten() {
            if item
                .file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
                && let Some(part) = fs::read(item.path()).ok().and_then(owned_part)
            {
                let _ = fs::remove_file(part);
            }
        }
        drop(lock);
        let _ = fs::remove_dir_all(state);
    }
    pub(super) async fn run(self: &Arc<Self>, j: Arc<Job>, task: Task) {
        if let Task::Push(a, share) = &task {
            j.describe(&share.manifest, true, a.id.to_string());
            j.skipped(share);
            j.message(&share.extra);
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
        let mut dropped = 0;
        let mut busy;
        let end = loop {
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
                let mut c = self.connect(hint.clone()).await?;
                // A device that speaks only `bloop/1` needs the files hashed
                // before it is offered them. That can take longer than it
                // waits on an open connection, so read first and call again.
                if let Task::Push(_, share) = &task
                    && c.alpn() == ALPN
                    && share.listed
                    && share.full.get().is_none()
                {
                    close(&c, 0, "Reading the files first");
                    j.info.lock().unwrap().error =
                        "Reading the files for an older Bloop on the other device.".into();
                    j.state("Queued");
                    full(share).await?;
                    c = self.connect(hint).await?;
                    j.info.lock().unwrap().error.clear();
                }
                {
                    let (route, rtt) = presence::connection_path(&c);
                    let mut info = j.info.lock().unwrap();
                    info.error.clear();
                    info.route = route;
                    info.rtt = rtt;
                }
                *j.conn.lock().unwrap() = Some(c.clone());
                let _along = ways::Along::new(&self.endpoint, &c, &j);
                let (mut s, mut r) = c.open_bi().await?;
                match &task {
                    Task::Push(a, share) => {
                        let share = match share.full.get() {
                            Some(full) if c.alpn() == ALPN => &**full,
                            _ => &**share,
                        };
                        let offer = Hello::Offer(share.manifest.clone());
                        // Strangers never get previews or intent: their offer is
                        // written exactly as before. A saved device may hold
                        // these files if nobody answers in time.
                        let more = if self.saved(&a.id.to_string()) {
                            More {
                                held_ok: true,
                                ..previews(share)
                            }
                        } else {
                            More::default()
                        };
                        // This copy's release follows the block, so a saved
                        // device can tell an outdated copy apart. It is never
                        // written without the block it trails.
                        let release = self.release.lock().unwrap().clone();
                        if more.is_empty() {
                            send(&mut s, &(offer, &share.extra)).await?;
                        } else if protocol::release_label(&release).is_none() {
                            send(&mut s, &(offer, &share.extra, &more)).await?;
                        } else {
                            send(&mut s, &(offer, &share.extra, &more, release.as_str())).await?;
                        }
                        serve(self, c, j.clone(), Arc::new(share.clone()), s, r).await
                    }
                    Task::Pull(t) => {
                        send(&mut s, &Hello::Get(t.token)).await?;
                        let (m, extra) = read(&mut r).await?;
                        // Someone who asked for a ticket is there to answer.
                        self.receive(c, j.clone(), m, extra, None, false, s, r)
                            .await
                    }
                    _ => unreachable!(),
                }
            };
            tokio::pin!(attempt);
            let res = tokio::select! {
                res = &mut attempt => res,
                _ = until_canceled(&mut rx) => {
                    j.state("Canceled");
                    let c = j.conn.lock().unwrap().clone();
                    if let Some(c) = c {
                        close(&c, CANCELED, "Canceled");
                        let _ = attempt.await;
                    }
                    break End::Canceled("");
                }
            };
            let c = j.conn.lock().unwrap().take();
            // It worked a moment ago, so there is no reason to wait longer each time.
            let p = j.snapshot();
            if c.is_some() && p.done > p.resumed {
                delay = 1;
            }
            let end = match (res, c) {
                (Ok(()), _) => End::Done,
                (Err(e), Some(c)) => verdict(&c, &j, e).await,
                (Err(_), None) if j.canceled() => End::Canceled(""),
                (Err(_), None) => End::Lost,
            };
            busy = matches!(end, End::Busy);
            match end {
                End::Lost | End::Busy => {}
                // Older versions drop the connection both when they fail and when
                // they quit. Give up only if the app is there and keeps refusing.
                End::Dropped => {
                    let p = j.snapshot();
                    dropped = if p.done > p.resumed { 1 } else { dropped + 1 };
                    if dropped >= 6 {
                        break End::Failed("The other device keeps stopping this transfer. Check Bloop there, then retry.".into());
                    }
                }
                end => break end,
            }
            {
                let mut info = j.info.lock().unwrap();
                info.error = if busy {
                    "Waiting for the other device to answer an earlier request.".into()
                } else if self.offline {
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
        self.finish(&j, end).await
    }
    /// Call a device, asking for `bloop/2` and settling for `bloop/1`.
    async fn connect(&self, hint: EndpointAddr) -> Result<Connection> {
        self.dial(hint, |a| async {
            if self.old {
                return Ok(self.endpoint.connect(a, ALPN).await?);
            }
            let also = ConnectOptions::new().with_additional_alpns(vec![ALPN.to_vec()]);
            Ok(self
                .endpoint
                .connect_with_opts(a, ALPN2, also)
                .await?
                .await?)
        })
        .await
    }
    pub(super) async fn handle(self: &Arc<Self>, c: Connection) -> Result<()> {
        let (mut s, mut r) = timeout(Duration::from_secs(20), c.accept_bi()).await??;
        let (hello, extra, more, said) =
            timeout(Duration::from_secs(30), read_release(&mut r)).await??;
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
                    bail!(Stop::Ended)
                };
                let j = self.jobs.lock().unwrap()[&share.manifest.id()].clone();
                {
                    let mut current = j.conn.lock().unwrap();
                    if current
                        .as_ref()
                        .is_some_and(|conn| conn.close_reason().is_none())
                    {
                        bail!(Stop::Busy)
                    }
                    *current = Some(c.clone());
                }
                let share = match c.alpn() == ALPN && share.listed {
                    true => full(&share).await?,
                    false => share,
                };
                send(&mut s, &(&share.manifest, &share.extra)).await?;
                let m = share.manifest.clone();
                (j, Some(share), m)
            }
            Hello::Offer(m) => {
                m.validate()?;
                let offered = m.id();
                let id = format!("in-{}-{offered}", c.remote_id());
                let refused = {
                    let mut refused = self.refused.lock().unwrap();
                    refused.retain(|_, at| at.elapsed() < Duration::from_secs(20));
                    refused.contains_key(&id)
                };
                let peer = c.remote_id().to_string();
                let blocked = self.blocked.lock().unwrap().contains(&peer);
                // Something already accepted may always continue.
                let approved = self
                    .store
                    .join(format!("{peer}-{offered}.approved"))
                    .exists();
                let stranger = self.known_only.load(Ordering::Relaxed)
                    && !approved
                    && !self.known.lock().unwrap().contains(&peer)
                    && !self.trusted.lock().unwrap().contains(&peer);
                // Canceled here, and the sender did not hear it: the word that
                // ends a connection can get lost on a busy computer. 0.4.2
                // does not know the code and says no release, so it hears the
                // plain no below.
                if refused && (c.alpn() == ALPN2 || said.is_some()) {
                    close(&c, CANCELED, "Canceled");
                    return Ok(());
                }
                if refused || blocked || stranger {
                    s.write_u8(0).await?;
                    s.finish()?;
                    let _ = s.stopped().await;
                    return Ok(());
                }
                // A device that says it runs an outdated release is turned
                // away before anything is asked or written, with the reason
                // on its own screen. Nothing saved here changes.
                if let Some(why) = self.hear(&peer, said.as_deref()) {
                    bail!(Stop::Final(why))
                }
                let mut jobs = self.jobs.lock().unwrap();
                if !approved && self.crowded(&jobs, &peer, &id) {
                    bail!(Stop::Busy)
                }
                let j = Job::new(id.clone());
                j.info.lock().unwrap().peer = peer;
                if let Some(old) = jobs.get(&id) {
                    if old
                        .conn
                        .lock()
                        .unwrap()
                        .as_ref()
                        .is_some_and(|c| c.close_reason().is_none())
                    {
                        bail!(Stop::Busy)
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
                self.let_go(&mut jobs);
                (j, None, m)
            }
        };
        *j.conn.lock().unwrap() = Some(c.clone());
        let along = ways::Along::new(&self.endpoint, &c, &j);
        let mut rx = j.action.subscribe();
        let ticket = share.is_some();
        let link = c.clone();
        let work = async {
            if let Some(share) = share {
                serve(self, link, j.clone(), share, s, r).await
            } else {
                self.receive(link, j.clone(), m, extra, Some(more), said.is_some(), s, r)
                    .await
            }
        };
        tokio::pin!(work);
        let end = tokio::select! {
            res = &mut work => match res {
                Ok(()) => End::Done,
                Err(e) => verdict(&c, &j, e).await,
            },
            _ = until_canceled(&mut rx) => {
                j.state("Canceled");
                // Before the sender can call back.
                if !ticket {
                    let id = j.snapshot().id;
                    self.refused.lock().unwrap().insert(id, Instant::now());
                }
                close(&c, CANCELED, "Canceled");
                // Let running writes stop before their files are removed.
                let _ = work.await;
                End::Canceled("")
            }
        };
        drop(along);
        if self.endpoint.is_closed() {
            return Ok(());
        }
        if ticket {
            match end {
                End::Done => self.revoke(&j),
                End::Canceled("") => {}
                // The ticket stays open for another try.
                end => {
                    let mut info = j.info.lock().unwrap();
                    info.speed = 0.;
                    info.error = match end {
                        End::Failed(reason) => reason,
                        End::Declined => "Declined on the other device".into(),
                        End::Canceled(by) => by.into(),
                        _ => String::new(),
                    };
                    drop(info);
                    *j.conn.lock().unwrap() = None;
                    j.state("Sharing");
                    return Ok(());
                }
            }
            self.finish(&j, end).await;
            return Ok(());
        }
        let end = match end {
            End::Lost | End::Busy | End::Dropped => match self.await_sender(&j, &mut rx).await {
                Some(end) => end,
                None => return Ok(()),
            },
            end => end,
        };
        if matches!(end, End::Canceled("")) {
            let id = j.snapshot().id;
            self.refused.lock().unwrap().insert(id, Instant::now());
        }
        self.finish(&j, end).await;
        Ok(())
    }
    /// The sender dials again after a lost link and replaces this job. `None`
    /// means it did, or that Bloop is closing.
    async fn await_sender(&self, j: &Arc<Job>, rx: &mut watch::Receiver<Action>) -> Option<End> {
        *j.conn.lock().unwrap() = None;
        let id = {
            let mut p = j.info.lock().unwrap();
            p.speed = 0.;
            p.error = "Waiting for the sender to reconnect.".into();
            p.id.clone()
        };
        j.state("Reconnecting");
        let since = Instant::now();
        loop {
            tokio::select! {
                _ = until_canceled(rx) => return Some(End::Canceled("")),
                _ = sleep(Duration::from_secs(1)) => {}
            }
            if self.endpoint.is_closed()
                || !self
                    .jobs
                    .lock()
                    .unwrap()
                    .get(&id)
                    .is_some_and(|now| Arc::ptr_eq(now, j))
            {
                return None;
            }
            if since.elapsed() > Duration::from_secs(600) {
                return Some(End::Failed(
                    "The sender did not come back. They can send it again to continue.".into(),
                ));
            }
        }
    }
    /// `more` is what followed an offer pushed here, and `None` for a ticket
    /// this side asked for: only pushed offers may be held. `said`: the sender said its
    /// release.
    #[allow(clippy::too_many_arguments)]
    async fn receive(
        self: &Arc<Self>,
        c: Connection,
        j: Arc<Job>,
        m: Manifest,
        extra: Extra,
        more: Option<More>,
        said: bool,
        mut s: SendStream,
        mut r: RecvStream,
    ) -> Result<()> {
        ensure!(!m.0.is_empty(), Stop::Ended);
        m.validate()?;
        let peer = c.remote_id().to_string();
        j.describe(&m, false, peer.clone());
        let extra = extra.checked(m.0.len());
        j.message(&extra);
        let more = more.map(|x| x.checked(&m, self.saved(&peer)));
        {
            let mut p = j.info.lock().unwrap();
            (p.route, p.rtt) = presence::connection_path(&c);
        }
        let id = m.id();
        *j.incoming.lock().unwrap() = Some((peer.clone(), id.clone()));
        let root = self.folder.lock().unwrap().clone();
        let approval = self.store.join(format!("{peer}-{id}.approved"));
        let previous = fs::read(&approval).is_ok_and(|v| v == root.as_os_str().as_encoded_bytes());
        let ask = !previous && !self.trusted.lock().unwrap().contains(&peer);
        let state = self.store.join("resume").join(&id);
        // The files picked when this was accepted, kept beside the approval so
        // a resumed transfer still leaves the others out.
        let choice = self.store.join(format!("{peer}-{id}.only"));
        let all = m.chosen(None)?;
        let mut picked = all.clone();
        if previous && let Ok(saved) = fs::read(&choice) {
            let only: Vec<u32> = serde_json::from_slice(&saved).unwrap_or_default();
            picked = m.chosen(Some(&only)).map_err(|_| {
                Stop::Final("The files chosen earlier could not be read. Send them again.".into())
            })?;
        }
        // A held transfer whose connection dropped carries on into the
        // holding area when the sender dials again, without asking again.
        if ask
            && let Some(more) = more.as_ref()
            && let Some(bundle) = self.resume_hold(&peer, &m, more).map_err(|_| Stop::Busy)?
        {
            return self.hold_into(c, j, m, more, said, bundle, s, r).await;
        }
        if ask {
            *j.files.lock().unwrap() =
                m.0.iter()
                    .filter(|e| !e.dir)
                    .take(500)
                    .map(|e| (e.name.clone(), e.size))
                    .collect();
            // Previews follow the listed files, so each is found by its place
            // in that list. Ones for files past the list are left out.
            if let Some(more) = &more {
                let places: std::collections::HashMap<usize, u32> = (m.0.iter().enumerate())
                    .filter(|(_, e)| !e.dir)
                    .take(500)
                    .enumerate()
                    .map(|(n, (i, _))| (i, n as u32))
                    .collect();
                *j.previews.lock().unwrap() = (more.thumbs.iter())
                    .filter_map(|t| {
                        let entry = *places.get(&(t.entry as usize))?;
                        Some(Thumb {
                            entry,
                            bytes: t.bytes.clone(),
                        })
                    })
                    .collect();
            }
            if let Some((need, free)) = shortage(&m, &all, &root, &state) {
                j.info.lock().unwrap().error = format!(
                    "Not enough disk space: {} needed, {} free. Make room before accepting.",
                    gigabytes(need),
                    gigabytes(free)
                );
            }
            j.state("Request");
            let _ = self.events.send(j.snapshot());
            let mut rx = j.action.subscribe();
            let hold_after = *self.hold_after.lock().unwrap();
            let mut away = self.away.subscribe();
            // A request nobody answers in time, or that finds or is left on
            // a computer nobody is using, may move into the holding area,
            // once, if its person allows it and there is room.
            let mut waiting = more.is_some();
            let held = loop {
                let locked = tokio::select! {
                    a = rx.wait_for(|a| matches!(a, Action::Accept | Action::Decline | Action::Cancel)) => {
                        a?;
                        break None;
                    }
                    _ = c.closed() => bail!("Disconnected"),
                    _ = sleep(hold_after), if waiting => false,
                    Ok(_) = away.wait_for(|a| *a), if waiting => true,
                };
                waiting = false;
                let more = more.as_ref().context("Not an offer")?;
                match self.begin_hold(&peer, &m, &extra, more, locked) {
                    Ok(Some(bundle)) => break Some(bundle),
                    Ok(None) => {}
                    Err(e) => {
                        j.note(format!("Not held: {e}"));
                        let _ = self.events.send(j.snapshot());
                    }
                }
            };
            if let Some(bundle) = held {
                let more = more.unwrap_or_default();
                return self.hold_into(c, j, m, &more, said, bundle, s, r).await;
            }
            let accepted = *rx.borrow() == Action::Accept;
            let only = j.only.lock().unwrap().clone();
            let chosen = match &only {
                None => Some(all.clone()),
                Some(o) => m.chosen(Some(o)).ok(),
            };
            let Some(chosen) = chosen.filter(|_| accepted) else {
                s.write_u8(0).await?;
                s.finish()?;
                let _ = s.stopped().await;
                bail!(Stop::Declined)
            };
            picked = chosen;
            j.info.lock().unwrap().error.clear();
            // The choice is written first, so an approval never outlives it.
            if let Some(only) = only.filter(|_| picked.len() < all.len()) {
                atomic(&choice, &serde_json::to_vec(&only)?)?;
            } else {
                let _ = fs::remove_file(&choice);
            }
            atomic(&approval, root.as_os_str().as_encoded_bytes())?;
        }
        if picked.len() < all.len() {
            let mut p = j.info.lock().unwrap();
            p.total = m.size_of(&picked);
            p.count = picked.len();
            p.programs = picked.iter().filter(|&&i| runs_code(&m.0[i])).count();
            drop(p);
            j.note(format!(
                "Left out {} of {} files",
                all.len() - picked.len(),
                all.len()
            ));
        }
        if shortage(&m, &picked, &root, &state).is_some() {
            bail!(Stop::Final(
                "Not enough free disk space on the receiving computer".into()
            ))
        }

        if !ask && !state.exists() {
            let mut p = j.snapshot();
            p.state = "Receiving".into();
            let _ = self.events.send(p);
        }
        fs::create_dir_all(&state)?;
        let lock = fs::File::create(state.join("lock"))?;
        if fs2::FileExt::try_lock_exclusive(&lock).is_err() {
            bail!(Stop::Busy)
        }
        atomic(&state.join("manifest.json"), &serde_json::to_vec(&m)?)?;
        tokio::fs::create_dir_all(&root).await?;
        let root = root.canonicalize()?;
        s.write_u8(1).await?;
        j.state("Transferring");
        let _quick = Quick::new();
        let _told = told::Telling::new(&c, &j, said).await;
        let _helps = help::Helps::new(self, &c);
        let names: Arc<HashSet<String>> =
            Arc::new(m.0.iter().map(|e| e.name.to_lowercase()).collect());
        let count = picked.len();
        let take = taken(&m, &picked);
        let mut failures: Vec<String> = vec![];
        let mut missing = 0;
        // Only your own devices may mark files as programs. Accepting a
        // friend's files without asking does not make them one.
        let own = self.trusted.lock().unwrap().contains(&peer) && {
            let people = self.people.lock().unwrap();
            people.device(&peer).is_none() || people.own(&peer)
        };
        // Files left out are never asked for. The sender serves only what is
        // asked and finishes when told this side is done.
        let two = c.alpn() == ALPN2;
        // Small files waiting to share a stream, and how many bytes they are.
        let mut bundle: Vec<v2::Want> = vec![];
        let mut bundled = 0;
        let mut entries = (m.0.into_iter().enumerate())
            .filter(|(i, _)| take[*i])
            .peekable();
        let mut tasks = JoinSet::new();
        // One file's problem is recorded and the others carry on. Only a lost
        // connection or a cancel ends the loop.
        loop {
            // Small files spend their time waiting, so many go at once: each on
            // its own stream on `bloop/1`, several to a stream on `bloop/2`.
            let room = |tasks: usize, size: u64| match two {
                true => tasks < 8,
                false => tasks < if size <= CHUNK as u64 { 32 } else { 4 },
            };
            while let Some((i, e)) = entries.next_if(|(_, e)| room(tasks.len(), e.size)) {
                let name = e.name.clone();
                let dir = e.dir;
                let path = match destination(&root, &name, dir) {
                    Ok(path) => path,
                    Err(e) => {
                        missing += usize::from(!dir);
                        failures.push(format!("{name}: {}", explain(&e)));
                        continue;
                    }
                };
                if dir {
                    j.info.lock().unwrap().path.get_or_insert(path);
                    continue;
                }
                let (c, j, names) = (c.clone(), j.clone(), names.clone());
                let meta = state.join(i.to_string());
                let traits = (
                    extra.modified.get(i).copied().unwrap_or_default(),
                    own && extra.executable.get(i).copied().unwrap_or_default(),
                );
                if !two {
                    tasks.spawn(async move {
                        let done = fetch(c, j, i, e, path, meta, names, traits).await;
                        anyhow::Ok(vec![(name, done)])
                    });
                    continue;
                }
                let size = e.size;
                let want = v2::Want {
                    i,
                    e,
                    path,
                    meta,
                    traits,
                };
                if size > v2::BUNDLE_FILE {
                    tasks.spawn(async move {
                        let done = v2::fetch(&c, &j, want, names).await;
                        Ok(vec![(name, done)])
                    });
                    continue;
                }
                if !bundle.is_empty()
                    && (bundle.len() == v2::BUNDLE_FILES || bundled + size > v2::BUNDLE_BYTES)
                {
                    let full = std::mem::take(&mut bundle);
                    bundled = 0;
                    tasks.spawn(async move { v2::fetch_bundle(&c, &j, full, names).await });
                }
                bundled += size;
                bundle.push(want);
            }
            // The last few, once nothing more is left to join them.
            if entries.peek().is_none() && !bundle.is_empty() {
                let (c, j, names) = (c.clone(), j.clone(), names.clone());
                let rest = std::mem::take(&mut bundle);
                tasks.spawn(async move { v2::fetch_bundle(&c, &j, rest, names).await });
            }
            let Some(done) = tasks.join_next().await else {
                break;
            };
            let results = match done? {
                Ok(results) => results,
                Err(e) => {
                    while tasks.join_next().await.is_some() {}
                    return Err(e);
                }
            };
            for (name, result) in results {
                let Err(e) = result else { continue };
                if j.canceled() || c.close_reason().is_some() || e.is::<Net>() && lost(&c).await {
                    while tasks.join_next().await.is_some() {}
                    return Err(e);
                }
                let why = if e.is::<Net>() {
                    "The sender could not read it".into()
                } else {
                    explain(&e)
                };
                missing += 1;
                failures.push(format!("{name}: {why}"));
            }
        }
        if let Some(first) = failures.first() {
            for f in &failures {
                j.note(f.clone());
            }
            j.info.lock().unwrap().failed = missing;
            let more = match failures.len() {
                1 => String::new(),
                n => format!(" (and {} more)", n - 1),
            };
            bail!(Stop::Final(if count == 1 {
                first.clone()
            } else {
                format!("Saved {} of {count} files. {first}{more}", count - missing)
            }))
        }
        // Small files were only handed to the disk. Make it write them down
        // before telling the sender they are safe.
        lock.sync_all()?;
        s.write_u8(2).await?;
        s.finish()?;
        ensure!(r.read_u8().await? == 2, "Missing receipt");
        let _ = fs::remove_file(choice);
        let _ = fs::remove_file(approval);
        drop(lock);
        let _ = fs::remove_dir_all(state);
        Ok(())
    }
    /// Start holding a request nobody answered, either because the wait ran
    /// out or, with `locked`, because nobody is using this computer. `None`
    /// when its person does not hold, or the sender said no; an error when
    /// there is no room. The request then stays a request.
    fn begin_hold(
        &self,
        peer: &str,
        m: &Manifest,
        extra: &Extra,
        more: &More,
        locked: bool,
    ) -> Result<Option<hold::Bundle>> {
        let book = self.people.lock().unwrap().clone();
        let waited = if locked {
            Duration::ZERO
        } else {
            hold::HOLD_AFTER
        };
        if hold::waiting(&book, peer, waited, locked, more) != people::Arrival::Hold {
            return Ok(None);
        }
        let vault = self.vault()?;
        Ok(Some(vault.begin(&book, peer, m, extra, more, now_ms())?))
    }
    /// The held transfer from `peer` for this offer that lost its connection
    /// part way, to fill the rest of. If its person no longer allows holding,
    /// or the sender now says no, what arrived is removed and `None` comes
    /// back, so the offer is asked like any other. An error means an earlier
    /// connection is still writing it.
    fn resume_hold(&self, peer: &str, m: &Manifest, more: &More) -> Result<Option<hold::Bundle>> {
        let Ok(vault) = self.vault() else {
            return Ok(None);
        };
        let bundle = match vault.resume(peer, m) {
            Ok(Some(b)) => b,
            Err(e) if e.is::<hold::InUse>() => return Err(e),
            _ => return Ok(None),
        };
        let book = self.people.lock().unwrap().clone();
        if hold::waiting(&book, peer, hold::HOLD_AFTER, true, more) == people::Arrival::Hold {
            return Ok(Some(bundle));
        }
        let id = bundle.id().to_owned();
        drop(bundle);
        let _ = vault.discard(&id);
        Ok(None)
    }
    /// Take every file of the offer into the holding area, encrypted, then
    /// tell the sender it is done. Nothing reaches the save folder. Anything
    /// short of every file arriving intact removes what arrived.
    #[allow(clippy::too_many_arguments)]
    async fn hold_into(
        self: &Arc<Self>,
        c: Connection,
        j: Arc<Job>,
        m: Manifest,
        more: &More,
        said: bool,
        bundle: hold::Bundle,
        mut s: SendStream,
        mut r: RecvStream,
    ) -> Result<()> {
        let _quick = Quick::new();
        let id = bundle.id().to_owned();
        *j.holding.lock().unwrap() = Some(id.clone());
        // What an earlier connection already stored is not fetched again.
        // The sender resumes only at whole pieces.
        let wanted: Vec<(usize, u64, u64)> = (m.0.iter().enumerate())
            .filter(|(_, e)| !e.dir && e.size > 0)
            .map(|(i, e)| {
                let have = bundle.stored(i);
                let start = if have >= e.size {
                    e.size
                } else {
                    have - have % CHUNK as u64
                };
                (i, e.size, start)
            })
            .collect();
        if c.alpn() == ALPN2 {
            bundle.expect_hashes();
        }
        let bundle = Arc::new(bundle);
        let filled = async {
            j.files.lock().unwrap().clear();
            j.info.lock().unwrap().error.clear();
            s.write_u8(1).await?;
            j.state("Holding");
            let _ = self.events.send(j.snapshot());
            // Only a 0.5 sender that agreed to holding hears about it.
            if more.held_ok {
                let _ = tell_held(&c).await;
            }
            let _told = told::Telling::new(&c, &j, said).await;
            let _helps = help::Helps::new(self, &c);
            let mut wanted = wanted.into_iter().peekable();
            let mut tasks = JoinSet::new();
            loop {
                // Small files spend their time waiting, so many go at once.
                while let Some((i, size, start)) = wanted.next_if(|(_, size, _)| {
                    tasks.len() < if *size <= CHUNK as u64 { 32 } else { 4 }
                }) {
                    let (c, j, b) = (c.clone(), j.clone(), bundle.clone());
                    tasks.spawn(keep(c, j, b, i, size, start));
                }
                let Some(done) = tasks.join_next().await else {
                    break;
                };
                if let Err(e) = done? {
                    tasks.abort_all();
                    while tasks.join_next().await.is_some() {}
                    return Err(e);
                }
            }
            anyhow::Ok(())
        }
        .await;
        // What waited to be read is still read after the connection went. The
        // sender cannot hear then that all of it is here, so it stays open
        // for when the sender dials again.
        let filled = filled.and_then(|()| match c.close_reason() {
            Some(gone) => Err(gone.into()),
            None => Ok(()),
        });
        let sealed: Result<hold::Held> = match filled {
            Ok(()) => match Arc::try_unwrap(bundle) {
                Ok(b) => tokio::task::spawn_blocking(move || b.seal())
                    .await
                    .map_err(anyhow::Error::from)
                    .and_then(|x| x)
                    .map_err(|e| Stop::Final(format!("Not held: {e}")).into()),
                Err(_) => Err(anyhow::anyhow!("Still arriving")),
            },
            Err(e) => {
                // Let a reconnecting sender carry on with it.
                drop(bundle);
                Err(e)
            }
        };
        let whole = sealed.is_ok();
        let confirmed = match sealed {
            Ok(_) => {
                async {
                    // Every byte is down before the sender hears it may stop.
                    s.write_u8(2).await?;
                    s.finish()?;
                    ensure!(r.read_u8().await? == 2, "Missing receipt");
                    anyhow::Ok(())
                }
                .await
            }
            Err(e) => Err(e),
        };
        match confirmed {
            Ok(()) => {
                j.holding.lock().unwrap().take();
                {
                    let mut p = j.info.lock().unwrap();
                    p.held = true;
                    p.path = None;
                    p.received.clear();
                }
                j.note("Held until you review it in Ready to Accept".into());
                Ok(())
            }
            Err(e) => {
                // A dropped connection keeps what arrived, still encrypted and
                // reserved, for the sender to finish when it dials again (see
                // `resume_hold`); the job removes it if that never happens.
                // A cancel, a bad file, or a transfer that arrived whole but
                // was never confirmed is removed now: the sender offers it
                // afresh.
                let again = !whole && !j.canceled() && !e.is::<Stop>() && lost(&c).await;
                if !again {
                    j.holding.lock().unwrap().take();
                    if let Ok(v) = self.vault() {
                        let _ = v.discard(&id);
                    }
                }
                Err(e)
            }
        }
    }
}
/// Tell a sender its files are being kept in the holding area here.
async fn tell_held(c: &Connection) -> Result<()> {
    let (mut s, _answer) = c.open_bi().await?;
    s.write_u32(HELD).await?;
    s.write_u64(0).await?;
    s.finish()?;
    Ok(())
}
/// Take one file into the holding area, checking every piece as it comes.
/// Pieces already stored, up to `start`, are not asked for again.
async fn keep(
    c: Connection,
    j: Arc<Job>,
    b: Arc<hold::Bundle>,
    i: usize,
    size: u64,
    start: u64,
) -> Result<()> {
    if c.alpn() == ALPN2 {
        return v2::keep(c, &j, b, i, size, start).await;
    }
    let mut r = async {
        let (mut s, r) = c.open_bi().await?;
        s.write_u32(i as u32).await?;
        s.write_u64(start).await?;
        s.finish()?;
        Ok::<_, anyhow::Error>(r)
    }
    .await
    .context(Net)?;
    j.update(start, true);
    let mut at = start;
    while at < size {
        j.ready().await?;
        let n = (size - at).min(CHUNK as u64) as usize;
        let (digest, mut bytes, here) = frame(&j, &mut r, n).await.context(Net)?;
        if bytes.len() < n {
            bytes = zstd::bulk::decompress(&bytes, n)?
        }
        ensure!(
            bytes.len() == n && blake3::hash(&bytes).as_bytes() == &digest,
            "Invalid chunk"
        );
        let (b, offset) = (b.clone(), at);
        tokio::task::spawn_blocking(move || b.write(i, offset, &bytes)).await??;
        here.land(n as u64);
        at += n as u64;
    }
    Ok(())
}
/// Which manifest entries to make: the picked files, and the folders they sit
/// in. With every file picked, every folder too, empty ones included.
fn taken(m: &Manifest, picked: &[usize]) -> Vec<bool> {
    let mut take = vec![false; m.0.len()];
    for &i in picked {
        take[i] = true;
    }
    let every = picked.len() == m.0.iter().filter(|e| !e.dir).count();
    let mut parents = HashSet::new();
    if !every {
        for &i in picked {
            let name = &m.0[i].name;
            for (k, _) in name.match_indices('/') {
                parents.insert(&name[..k]);
            }
        }
    }
    for (t, e) in take.iter_mut().zip(&m.0) {
        if e.dir && (every || parents.contains(e.name.as_str())) {
            *t = true;
        }
    }
    take
}
/// Bytes needed and free, if the picked files cannot fit. Parts that already
/// arrived are not counted twice. Disks that cannot say are assumed to fit.
fn shortage(m: &Manifest, picked: &[usize], root: &Path, state: &Path) -> Option<(u64, u64)> {
    let disk = root.ancestors().find(|p| p.exists())?;
    let free = fs2::available_space(disk).ok()?;
    if m.size_of(picked) <= free {
        return None;
    }
    let need = picked
        .iter()
        .map(|&i| {
            let e = &m.0[i];
            let size = |p: PathBuf| p.metadata().map_or(0, |m| m.len());
            let part = fs::read(state.join(i.to_string()))
                .ok()
                .and_then(owned_part)
                .map_or(0, size);
            if size(root.join(&e.name)) == e.size {
                0
            } else {
                e.size.saturating_sub(part)
            }
        })
        .fold(0u64, u64::saturating_add);
    (need > free).then_some((need, free))
}
/// `wait_for` hands back a lock guard; do not hold it across an await.
async fn until_canceled(rx: &mut watch::Receiver<Action>) {
    if rx.wait_for(|a| *a == Action::Cancel).await.is_err() {
        std::future::pending::<()>().await
    }
}
async fn serve(
    node: &Arc<Node>,
    c: Connection,
    j: Arc<Job>,
    share: Arc<Share>,
    mut s: SendStream,
    mut r: RecvStream,
) -> Result<()> {
    j.describe(&share.manifest, true, c.remote_id().to_string());
    j.state("Awaiting acceptance");
    ensure!(r.read_u8().await? == 1, Stop::Declined);
    j.state("Transferring");
    let _quick = Quick::new();
    let mut tasks = JoinSet::new();
    let large = Arc::new(Semaphore::new(LARGE));
    loop {
        tokio::select! {
        b=r.read_u8()=>{ensure!(b?==2,"Missing confirmation");break}
        Some(t)=tasks.join_next(),if !tasks.is_empty()=>{
            let (i, result): (Option<usize>, Result<()>) = t?;
            if let Err(e) = result {
                if c.close_reason().is_some() { return Err(e) }
                // The receiver leaves this file out and carries on.
                if let (Some(i), Some(Stop::Final(why))) = (i, e.downcast_ref()) {
                    j.note(format!("{}: {why}", share.manifest.0[i].name));
                }
            }
        }
        stream=c.accept_bi(),if tasks.len()<32=>{
        let (s,r)=stream?;
        let line = (node.clone(),c.clone());
        tasks.spawn(produce(line,share.clone(),j.clone(),large.clone(),s,r));
        }
        }
    }
    while tasks.join_next().await.is_some() {}
    // All of it is there now.
    j.arrived();
    s.write_u8(2).await?;
    s.finish()?;
    let _ = s.stopped().await;
    Ok(())
}
/// The share with its files hashed, read once however many ask.
async fn full(share: &Share) -> Result<Arc<Share>> {
    if let Some(full) = share.full.get() {
        return Ok(full.clone());
    }
    let listed = share.clone();
    let full = tokio::task::spawn_blocking(move || listed.full()).await??;
    Ok(share.full.get_or_init(|| Arc::new(full)).clone())
}
/// Problems with the file itself come back as `Stop::Final`.
fn source<T>(r: Result<T>) -> Result<T> {
    r.map_err(|e| Stop::Final(explain(&e)).into())
}
async fn produce(
    (node, c): (Arc<Node>, Connection),
    share: Arc<Share>,
    j: Arc<Job>,
    large: Arc<Semaphore>,
    s: SendStream,
    mut r: RecvStream,
) -> (Option<usize>, Result<()>) {
    let two = c.alpn() == ALPN2;
    match r.read_u32().await {
        Ok(HELD) => {
            j.info.lock().unwrap().held = true;
            j.note("Held for recipient — waiting for them to review".into());
            (None, Ok(()))
        }
        Ok(TOLD) => {
            // Beside the files, as it only ends with the connection.
            tokio::spawn(told::hear(j, r));
            (None, Ok(()))
        }
        Ok(HELP) => {
            tokio::spawn(help::answers(node, c, s, r));
            (None, Ok(()))
        }
        Ok(i) if two => (
            Some(i as usize).filter(|i| *i < share.sources.len()),
            v2::answer(share, j, large, s, r, i).await,
        ),
        Ok(i) => (
            Some(i as usize).filter(|i| *i < share.sources.len()),
            stream(share, j, large, s, r, i as usize).await,
        ),
        Err(e) => (None, Err(e.into())),
    }
}
async fn stream(
    share: Arc<Share>,
    j: Arc<Job>,
    large: Arc<Semaphore>,
    mut s: SendStream,
    mut r: RecvStream,
    i: usize,
) -> Result<()> {
    let start = r.read_u64().await?;
    let e = share.manifest.0.get(i).context("Invalid file index")?;
    ensure!(
        !e.dir && start <= e.size && (start == e.size || start.is_multiple_of(CHUNK as u64)),
        "Invalid range"
    );
    let path = &share.sources[i];
    source((|| {
        ensure!(path.canonicalize()? == *path, "Replaced by a link");
        Ok(())
    })())?;
    if share.chunks.is_empty() {
        let src = path.clone();
        let now = source(tokio::task::spawn_blocking(move || hash(&src)).await?)?;
        source(unchanged(now == e.hash))?;
    }
    // Bounds the memory a receiver can make this side use.
    let _turn = match e.size > CHUNK as u64 {
        true => Some(large.acquire_owned().await?),
        false => None,
    };
    j.update(start, true);
    // Reading, checking and compressing run ahead on a worker, so the link
    // never waits for the disk. The channel is short: memory stays bounded.
    let (tx, mut ready) = mpsc::channel(AHEAD);
    let worker = tokio::task::spawn_blocking(move || {
        if let Err(e) = read_ahead(&share, i, start, &tx) {
            let _ = tx.blocking_send(Err(e));
        }
    });
    while let Some(piece) = ready.recv().await {
        let piece: Piece = piece?;
        j.ready().await?;
        s.write_u32(piece.bytes.len() as u32).await?;
        s.write_all(&piece.digest).await?;
        s.write_all(&piece.bytes).await?;
        j.update(piece.plain, false);
    }
    worker.await?;
    s.finish()?;
    Ok(())
}
/// Pieces read before the link is ready for them, per file.
const AHEAD: usize = 2;
/// Files over one piece that are sent at once. A receiver asks for this many.
const LARGE: usize = 4;
struct Piece {
    digest: Digest,
    /// Compressed when that made it smaller.
    bytes: Vec<u8>,
    /// Its length before compression.
    plain: u64,
}
fn read_ahead(share: &Share, i: usize, start: u64, tx: &mpsc::Sender<Result<Piece>>) -> Result<()> {
    let e = &share.manifest.0[i];
    let mut f = source(fs::File::open(&share.sources[i]).map_err(Into::into))?;
    std::io::Seek::seek(&mut f, SeekFrom::Start(start))?;
    let mut at = start;
    // Judged by the first piece: data that barely shrinks is sent as it is.
    let mut squeeze = compress(&e.name);
    while at < e.size {
        let n = (e.size - at).min(CHUNK as u64) as usize;
        let mut plain = vec![0; n];
        source(match std::io::Read::read_exact(&mut f, &mut plain) {
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => unchanged(false),
            other => other.map_err(Into::into),
        })?;
        let digest = *blake3::hash(&plain).as_bytes();
        if let Some(digests) = share.chunks.get(i) {
            source(unchanged(
                digests.get((at / CHUNK as u64) as usize) == Some(&digest),
            ))?;
        }
        let mut bytes = plain;
        if squeeze {
            let enc = zstd::bulk::compress(&bytes, 1)?;
            if at == start {
                squeeze = enc.len() < n - n / 20;
            }
            if enc.len() < n {
                bytes = enc;
            }
        }
        let piece = Piece {
            digest,
            bytes,
            plain: n as u64,
        };
        // The stream is gone, so nothing more is wanted.
        if tx.blocking_send(Ok(piece)).is_err() {
            return Ok(());
        }
        at += n as u64;
    }
    Ok(())
}
fn unchanged(same: bool) -> Result<()> {
    ensure!(same, "Changed since it was selected. Select it again.");
    Ok(())
}
fn part_of(path: &Path) -> PathBuf {
    path.with_file_name(format!(
        "{}.part",
        path.file_name().unwrap_or_default().to_string_lossy()
    ))
}
/// Read back the partial file recorded in a checkpoint.
fn owned_part(recorded: Vec<u8>) -> Option<PathBuf> {
    let part = PathBuf::from(String::from_utf8(recorded).ok()?);
    let m = part.symlink_metadata().ok()?;
    (m.is_file() && !link(&m) && part.extension().is_some_and(|x| x == "part")).then_some(part)
}
/// Where a file will be saved, and whether the same file is already there.
/// A different file with this name is left alone and ours gets a number.
fn place(path: &Path, e: &Entry, meta: &Path, names: &HashSet<String>) -> (PathBuf, bool) {
    if let Some(part) = fs::read(meta).ok().and_then(owned_part)
        && part.parent() == path.parent()
        && let target = part.with_extension("")
        && target.symlink_metadata().is_err()
    {
        return (target, false);
    }
    let folder = e.name.rsplit_once('/').map(|(dir, _)| dir);
    let here = std::cell::Cell::new(false);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let chosen = free(&name, |n| {
        let full = folder.map_or(n.to_owned(), |dir| format!("{dir}/{n}"));
        if n != name && names.contains(&full.to_lowercase()) {
            return false;
        }
        let p = path.with_file_name(n);
        match p.symlink_metadata() {
            Err(_) => part_of(&p).symlink_metadata().is_err(),
            Ok(m) => {
                let same = m.is_file()
                    && !link(&m)
                    && m.len() == e.size
                    && hash(&p).is_ok_and(|h| h == e.hash);
                here.set(same);
                same
            }
        }
    });
    (path.with_file_name(chosen), here.get())
}
async fn frame(
    j: &Arc<Job>,
    r: &mut RecvStream,
    n: usize,
) -> Result<(Digest, Vec<u8>, told::Arriving)> {
    let len = r.read_u32().await? as usize;
    ensure!(len > 0 && len <= n, "Invalid frame length");
    let mut digest = [0; 32];
    r.read_exact(&mut digest).await?;
    let (bytes, here) = told::piece(j, r, len, n).await?;
    Ok((digest, bytes, here))
}
static WRITING: Semaphore = Semaphore::const_new(32);
/// Run a writer on a worker, fed through a short channel.
fn write_behind(
    mut writer: Writer,
) -> (
    mpsc::Sender<Incoming>,
    tokio::task::JoinHandle<(Writer, Result<()>)>,
) {
    let (tx, mut pieces) = mpsc::channel::<Incoming>(AHEAD);
    let writing = tokio::task::spawn_blocking(move || {
        let mut result = Ok(());
        while let Some(piece) = pieces.blocking_recv() {
            result = writer.take(piece);
            if result.is_err() {
                break;
            }
        }
        // Stopped early or not, what was checked is remembered.
        let result = result.and(writer.save());
        (writer, result)
    });
    (tx, writing)
}
/// Check a whole file against its hash and give it its name.
async fn finish(
    writer: Writer,
    hash: Digest,
    part: PathBuf,
    target: PathBuf,
    w: v2::Want,
    j: &Arc<Job>,
) -> Result<()> {
    let job = j.clone();
    let (path, saved) = tokio::task::spawn_blocking(move || -> Result<_> {
        let Writer {
            file,
            sum,
            verified,
            ..
        } = writer;
        ensure!(sum.finish() == hash, "Full file verification failed");
        ensure!(!job.canceled(), "Canceled");
        let saved = name_part(file, part, &target, w.traits, false)?;
        for i in 0..verified.hashes.len().div_ceil(256) {
            let _ = fs::remove_file(w.meta.with_extension(format!("map-{i}")));
        }
        let _ = fs::remove_file(&w.meta);
        Ok((w.path, saved))
    })
    .await??;
    j.saved(&path, saved);
    Ok(())
}
/// Open the unfinished file this transfer owns, or start it.
fn open_part(part: &Path, meta: &Path) -> Result<fs::File> {
    let fresh = !part.try_exists()?;
    let mut opts = fs::OpenOptions::new();
    opts.read(true).write(true).create_new(fresh);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW).mode(0o600);
    }
    let handle = opts.open(part)?;
    fs2::FileExt::try_lock_exclusive(&handle)?;
    if fresh {
        // If power fails first, the unfinished file is simply not reused.
        fs::write(meta, part.as_os_str().as_encoded_bytes())?;
    } else {
        ensure!(
            fs::read(meta)? == part.as_os_str().as_encoded_bytes(),
            "Partial file belongs to another transfer"
        );
    }
    Ok(handle)
}
/// Give a checked file its name, marked as a download.
fn name_part(
    f: fs::File,
    part: PathBuf,
    target: &Path,
    traits: (u64, bool),
    small: bool,
) -> Result<PathBuf> {
    mark_received(&part);
    dress(&f, traits);
    settle(&f, small)?;
    // Windows cannot rename a file that is still open.
    drop(f);
    publish(tempfile::TempPath::try_from_path(part)?, target)
}
/// What the network hands the writer of one file.
enum Incoming {
    /// A piece's digest, its bytes as sent, its length once unpacked, and that it is shown
    /// already.
    Piece(Digest, Vec<u8>, usize, told::Arriving),
    /// Remember what is here now: nothing more is coming for a while.
    Save(tokio::sync::oneshot::Sender<()>),
}
/// Have the writer catch up and remember what it has.
async fn save_now(tx: &mpsc::Sender<Incoming>) {
    let (done, saved) = tokio::sync::oneshot::channel();
    if tx.send(Incoming::Save(done)).await.is_ok() {
        let _ = saved.await;
    }
}
/// How often a partial file's progress is remembered. A crash fetches at most
/// this much again.
const SAVE_EVERY: usize = 64;
const SAVE_AFTER: Duration = Duration::from_secs(2);
/// The file's hash as it builds up.
enum Sum {
    /// `bloop/1`: pieces carry their own hashes, and the file is hashed too.
    Whole(Box<blake3::Hasher>),
    /// `bloop/2`: the pieces' digests combine into the file's hash.
    Pieces(crate::tree::Tree),
}
impl Sum {
    fn finish(self) -> Digest {
        match self {
            Sum::Whole(h) => *h.finalize().as_bytes(),
            Sum::Pieces(tree) => tree.finish(),
        }
    }
}
struct Writer {
    file: fs::File,
    sum: Sum,
    /// The file's full size.
    size: u64,
    verified: Verified,
    meta: PathBuf,
    /// Pieces already remembered on disk, and when.
    saved: usize,
    at: Instant,
}
impl Writer {
    fn take(&mut self, piece: Incoming) -> Result<()> {
        let (digest, mut bytes, n, here) = match piece {
            Incoming::Piece(digest, bytes, n, here) => (digest, bytes, n, here),
            Incoming::Save(done) => {
                self.save()?;
                let _ = done.send(());
                return Ok(());
            }
        };
        if bytes.len() < n {
            bytes = zstd::bulk::decompress(&bytes, n)?
        }
        ensure!(bytes.len() == n, "Invalid chunk");
        match &mut self.sum {
            // The piece and the file are hashed side by side. A bad piece
            // ends this file, so it does not matter that the file hash saw it.
            Sum::Whole(hasher) => {
                let (got, ()) = rayon_core::join(
                    || blake3::hash(&bytes),
                    || {
                        hasher.update(&bytes);
                    },
                );
                ensure!(got.as_bytes() == &digest, "Invalid chunk");
            }
            Sum::Pieces(tree) => {
                let at = (self.verified.hashes.len() * CHUNK) as u64;
                let got = crate::tree::piece_digest(at, &bytes, self.size);
                ensure!(got == digest, "Invalid chunk");
                tree.push(got);
            }
        }
        std::io::Write::write_all(&mut self.file, &bytes)?;
        self.verified.append(digest);
        if self.verified.hashes.len() - self.saved >= SAVE_EVERY || self.at.elapsed() >= SAVE_AFTER
        {
            self.save()?;
        }
        here.land(n as u64);
        Ok(())
    }
    fn save(&mut self) -> Result<()> {
        self.verified.checkpoint_since(&self.meta, self.saved)?;
        self.saved = self.verified.hashes.len();
        self.at = Instant::now();
        Ok(())
    }
}
/// Get a file onto the disk. A Mac can queue many small files and flush the
/// drive once at the end, which `receive` does; elsewhere each is flushed.
pub(crate) fn settle(f: &fs::File, small: bool) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    if small {
        use std::os::fd::AsRawFd;
        // SAFETY: the descriptor belongs to `f`, which outlives the call.
        return match unsafe { libc::fsync(f.as_raw_fd()) } {
            0 => Ok(()),
            _ => Err(std::io::Error::last_os_error()),
        };
    }
    let _ = small;
    f.sync_all()
}
#[allow(clippy::too_many_arguments)]
async fn fetch(
    c: Connection,
    j: Arc<Job>,
    i: usize,
    e: Entry,
    path: PathBuf,
    meta: PathBuf,
    names: Arc<HashSet<String>>,
    traits: (u64, bool),
) -> Result<()> {
    // One chunk either arrives or it does not, so there is nothing to resume.
    let small = e.size <= CHUNK as u64;
    let (wanted, entry, checkpoint) = (path.clone(), e.clone(), meta.clone());
    let recorded = checkpoint.clone();
    let (target, exists, verified, hasher) = tokio::task::spawn_blocking(move || -> Result<_> {
        let (target, exists) = place(&wanted, &entry, &checkpoint, &names);
        // The whole file's hash, carried on from what is already here so
        // nothing is read a second time at the end.
        let mut hasher = blake3::Hasher::new();
        let verified = if exists {
            Verified::default()
        } else {
            Verified::recover_with(
                &part_of(&target),
                &checkpoint,
                entry.size,
                |_, piece| *blake3::hash(piece).as_bytes(),
                |piece, _| {
                    hasher.update(piece);
                },
            )?
        };
        Ok((target, exists, verified, hasher))
    })
    .await??;
    let part = part_of(&target);
    let start = if exists {
        e.size
    } else {
        (verified.hashes.len() as u64 * CHUNK as u64).min(e.size)
    };
    let mut r = async {
        let (mut s, r) = c.open_bi().await?;
        s.write_u32(i as u32).await?;
        s.write_u64(start).await?;
        s.finish()?;
        Ok::<_, anyhow::Error>(r)
    }
    .await
    .context(Net)?;
    j.update(start, true);
    if exists {
        j.saved(&path, target);
        return Ok(());
    }
    if small {
        // One piece: check it, write it and name it in one trip to a worker.
        let piece = match e.size as usize {
            0 => None,
            n => {
                j.ready().await?;
                let (digest, bytes, here) = frame(&j, &mut r, n).await.context(Net)?;
                Some((digest, bytes, n, here))
            }
        };
        let job = j.clone();
        // Many files can be on their way at once, but a disk makes them
        // queue for the same folder, so only a few are written together.
        let _turn = WRITING.acquire().await?;
        let saved = tokio::task::spawn_blocking(move || -> Result<PathBuf> {
            let (bytes, here) = match piece {
                None => (vec![], told::Arriving::new(&job)),
                Some((digest, mut bytes, n, here)) => {
                    if bytes.len() < n {
                        bytes = zstd::bulk::decompress(&bytes, n)?
                    }
                    ensure!(
                        bytes.len() == n && blake3::hash(&bytes).as_bytes() == &digest,
                        "Invalid chunk"
                    );
                    (bytes, here)
                }
            };
            ensure!(
                *blake3::hash(&bytes).as_bytes() == e.hash,
                "Full file verification failed"
            );
            ensure!(!job.canceled(), "Canceled");
            let mut f = open_part(&part, &meta)?;
            f.set_len(0)?;
            std::io::Write::write_all(&mut f, &bytes)?;
            here.land(bytes.len() as u64);
            name_part(f, part, &target, traits, true)
        })
        .await??;
        let _ = fs::remove_file(recorded);
        j.saved(&path, saved);
        return Ok(());
    }
    let handle = open_part(&part, &meta)?;
    handle.set_len(start)?;
    let mut file = handle;
    std::io::Seek::seek(&mut file, SeekFrom::Start(start))?;
    let writer = Writer {
        file,
        sum: Sum::Whole(Box::new(hasher)),
        size: e.size,
        saved: verified.hashes.len(),
        verified,
        meta: meta.clone(),
        at: Instant::now(),
    };
    let (tx, writing) = write_behind(writer);
    let received = async {
        let mut left = e.size - start;
        while left > 0 {
            j.ready_after(save_now(&tx)).await?;
            let n = left.min(CHUNK as u64) as usize;
            let (digest, bytes, here) = frame(&j, &mut r, n).await.context(Net)?;
            // Only a failed writer stops listening; its error says why.
            if (tx.send(Incoming::Piece(digest, bytes, n, here)).await).is_err() {
                break;
            }
            left -= n as u64;
        }
        anyhow::Ok(())
    }
    .await;
    drop(tx);
    let (writer, written) = writing.await?;
    written?;
    received?;
    let Writer {
        file: f,
        sum,
        verified,
        ..
    } = writer;
    let job = j.clone();
    let saved = tokio::task::spawn_blocking(move || -> Result<PathBuf> {
        ensure!(sum.finish() == e.hash, "Full file verification failed");
        ensure!(!job.canceled(), "Canceled");
        let saved = name_part(f, part, &target, traits, false)?;
        for i in 0..verified.hashes.len().div_ceil(256) {
            let _ = fs::remove_file(meta.with_extension(format!("map-{i}")));
        }
        let _ = fs::remove_file(meta);
        Ok(saved)
    })
    .await??;
    j.saved(&path, saved);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, size: u64) -> Entry {
        Entry {
            name: name.into(),
            size,
            hash: [0; 32],
            dir: size == 0 && !name.contains('.'),
        }
    }

    /// Ticked files and the folders above them are made; unticked files and
    /// folders holding only unticked files are not. Taking everything keeps
    /// empty folders, as before.
    #[test]
    fn only_ticked_files_and_their_folders_are_made() {
        let m = Manifest(vec![
            entry("Trip", 0),
            entry("Trip/a.jpg", 5),
            entry("Trip/Skip", 0),
            entry("Trip/Skip/b.mov", 9),
            entry("Trip/Empty", 0),
            entry("Trip/Deep", 0),
            entry("Trip/Deep/Er", 0),
            entry("Trip/Deep/Er/c.txt", 3),
        ]);
        assert!(m.0[0].dir && m.0[6].dir && !m.0[7].dir);
        let all = m.chosen(None).unwrap();
        assert_eq!(taken(&m, &all), vec![true; 8]);
        let some = m.chosen(Some(&[0, 2])).unwrap();
        assert_eq!(
            taken(&m, &some),
            [true, true, false, false, false, true, true, true]
        );
        assert_eq!(m.size_of(&some), 8);
        let one = m.chosen(Some(&[1])).unwrap();
        assert_eq!(
            taken(&m, &one),
            [true, false, true, true, false, false, false, false]
        );
    }
}
