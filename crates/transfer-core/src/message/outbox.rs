//! Taking waiting messages to the devices they are for.
//!
//! One task looks after all of them, and sleeps while nothing waits. A device
//! is tried at once when it shows itself: it is found on the network, answers
//! a presence check or connects here. Otherwise it is tried less and less
//! often, down to every [`SLOWEST`].
use super::{
    store::{Next, State, Which, Why},
    *,
};
use iroh::endpoint::{ConnectError, ConnectOptions, ConnectingError, ConnectionError};
use protocol::{MSG_ALPN, Note};
use tokio::io::AsyncReadExt;
use tokio::{
    task::{Id, JoinSet},
    time::{Instant, sleep_until},
};

const FIRST: Duration = Duration::from_secs(30);
const SLOWEST: Duration = Duration::from_secs(10 * 60);
/// A device that keeps showing itself is still not tried more often.
const APART: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 5000 });
/// A note without an answer is not sent again, so its answer gets longer.
const NOTE_ANSWER: Duration = Duration::from_secs(20);
/// How long a call may stay silent before its addresses are looked at.
const SILENT: Duration = Duration::from_secs(2);
/// How long one address called by itself may take to answer.
const APART_WAIT: Duration = Duration::from_secs(4);
/// Endpoints open at the same time to call addresses by themselves. Each opens
/// about five files, and a Mac app may open 256. With [`AT_ONCE`] devices of six
/// addresses, each on two routes, all still get their turn before `dial` ends.
pub(super) const APART_AT_ONCE: usize = 24;
/// Devices tried at the same time.
const AT_ONCE: usize = 8;

/// How a try ended.
enum End {
    /// Nothing is left that could go now.
    Done,
    /// Nobody was there, or the connection broke.
    Away,
    /// It answered, and will not take them for now. Showing itself again
    /// changes nothing about that.
    Stuck(Why),
}
struct Try {
    ended: Instant,
    next: Instant,
    wait: Duration,
    away: bool,
}

impl Node {
    /// Runs until the endpoint closes.
    pub(crate) async fn send_messages(self: Arc<Self>) {
        let Some(messages) = &self.messages else {
            return;
        };
        let mut tries: BTreeMap<String, Try> = BTreeMap::new();
        let mut running: BTreeMap<String, (Id, Arc<Notify>)> = BTreeMap::new();
        // Devices that showed themselves during a try, which may have been on
        // its way to where they no longer are.
        let mut meanwhile: BTreeMap<String, bool> = BTreeMap::new();
        let mut tasks: JoinSet<Result<End>> = JoinSet::new();
        loop {
            let now = Instant::now();
            for (device, new) in std::mem::take(&mut *messages.nudged.lock().unwrap()) {
                if let Some((_, shown)) = running.get(&device) {
                    shown.notify_one();
                    *meanwhile.entry(device).or_default() |= new;
                } else if let Some(t) = tries.get_mut(&device) {
                    if new {
                        t.next = now;
                    } else if t.away {
                        t.next = t.next.min(t.ended + APART);
                        t.wait = FIRST;
                    }
                }
            }
            let at = now_ms();
            let waiting = messages
                .with(move |s| Ok((s.expire(at)?, s.waiting(at)?)))
                .await;
            let waiting = match waiting {
                Ok((expired, waiting)) => {
                    if expired > 0 {
                        messages.change();
                    }
                    waiting
                }
                Err(e) => {
                    eprintln!("Messages not read: {e:#}");
                    vec![]
                }
            };
            tries.retain(|d, _| waiting.contains(d));
            // Something waits for a device that may not get it now. Settings
            // can change without a word to this task, so look again.
            let mut again = (!waiting.is_empty()).then(|| now + FIRST);
            for device in waiting {
                if running.contains_key(&device) || self.which(&device).is_none() {
                    continue;
                }
                let due = tries.get(&device).map_or(now, |t| t.next);
                if due > now {
                    again = again.map(|a| a.min(due));
                } else if tasks.len() < AT_ONCE {
                    let shown = Arc::new(Notify::new());
                    let (node, to, seen) = (self.clone(), device.clone(), shown.clone());
                    let task = tasks.spawn(async move { node.attempt(&to, &seen).await });
                    running.insert(device, (task.id(), shown));
                }
            }
            tokio::select! {
                _ = self.endpoint.closed() => return,
                _ = messages.wake.notified() => {}
                Some(done) = tasks.join_next_with_id() => {
                    // One that panicked is one that failed. The others go on.
                    let (id, end) = match done {
                        Ok(done) => done,
                        Err(e) => (e.id(), Err(e.into())),
                    };
                    let found = running.iter().find(|(_, (task, _))| *task == id);
                    let Some(device) = found.map(|(d, _)| d.clone()) else {
                        continue;
                    };
                    running.remove(&device);
                    if end.is_err() {
                        let d = device.clone();
                        let _ = messages.with(move |s| s.unsure(&d)).await;
                    }
                    let shown = meanwhile.remove(&device);
                    let (away, why) = match end {
                        Ok(End::Done) => { tries.remove(&device); continue }
                        Ok(End::Stuck(why)) => (false, Some(why)),
                        Ok(End::Away) => (true, None),
                        Err(e) => { eprintln!("Message not delivered: {e:#}"); (true, None) }
                    };
                    if let Some(why) = why {
                        let device = device.clone();
                        if let Ok(true) = messages.with(move |s| s.hold(&device, why)).await {
                            messages.change();
                        }
                    }
                    let wait = tries.get(&device).map_or(FIRST, |t| (t.wait * 2).min(SLOWEST));
                    let wait = match shown {
                        Some(true) => APART,
                        Some(false) if away => APART,
                        _ => wait,
                    };
                    let ended = Instant::now();
                    tries.insert(device, Try { ended, next: ended + wait, wait, away });
                }
                _ = sleep_until(again.unwrap_or(now)), if again.is_some() => {}
            }
        }
    }

    /// Try `device`, and when it is away, leave what waits with a computer of
    /// this person that holds messages, unless the device shows up meanwhile.
    async fn attempt(&self, device: &str, shown: &Notify) -> Result<End> {
        let end = self.hand_over(device, shown).await?;
        let messages = self.messages()?;
        if !matches!(end, End::Away) {
            messages.saw(device);
            let d = device.to_owned();
            messages.with(move |s| s.came(&d)).await?;
        } else {
            self.ring(messages, device).await?;
            let leave = async {
                self.leave_with_own(device).await?;
                self.leave_with_fellows(device).await
            };
            tokio::select! {
                left = leave => if let Err(e) = left {
                    eprintln!("Message not left with another computer: {e:#}");
                },
                _ = shown.notified() => {}
            }
        }
        Ok(end)
    }
    /// Make the phone `device` show that something waits, if it asked for that.
    async fn ring(&self, messages: &Messages, device: &str) -> Result<()> {
        if self.offline || self.which(device).is_none() {
            return Ok(());
        }
        let d = device.to_owned();
        let Some(push) = messages.with(move |s| s.ring(&d, now_ms())).await? else {
            return Ok(());
        };
        let (store, d) = (messages.store.clone(), device.to_owned());
        // It has nothing to do with the delivery, so that does not wait for it.
        tokio::spawn(async move {
            match super::push::ring(&push).await {
                Ok(true) => {}
                // The phone turned it off, or its browser forgot it.
                Ok(false) => drop(
                    spawn_blocking(move || {
                        let mut s = store.lock().unwrap_or_else(|e| e.into_inner());
                        s.set_ring(&d, None)
                    })
                    .await,
                ),
                // It was not rung, so the next try does it.
                Err(e) => {
                    eprintln!("Phone not told that something waits: {e:#}");
                    let again = move || {
                        let s = store.lock().unwrap_or_else(|e| e.into_inner());
                        s.came(&d)
                    };
                    let _ = spawn_blocking(again).await;
                }
            }
        });
        Ok(())
    }
    /// The first of this person's computers that agrees keeps everything that
    /// waits for `device`. It also says what it already delivered. Until it
    /// does, a message still counts as waiting here.
    pub(super) async fn leave_with_own(&self, device: &str) -> Result<()> {
        let messages = self.messages()?;
        let to = *device.parse::<EndpointId>()?.as_bytes();
        let own = self.people.lock().unwrap().own_computers();
        for mirror in own.iter().filter(|m| *m != device) {
            // It may be holding for someone else, with nothing of ours.
            let d = device.to_owned();
            let next = messages
                .with(move |s| s.next(&d, 0, false, Which::All))
                .await?;
            if next.is_none() {
                return Ok(());
            }
            let at = self.whereabouts(mirror.parse()?);
            let connected = self.dial(at, |a| async { Ok(self.reach(a, vec![]).await?) });
            let Ok(c) = connected.await else { continue };
            let done = self.leave_on(messages, device, to, &c, None).await;
            c.close(0u32.into(), b"");
            match done {
                Ok(true) => return Ok(()),
                Ok(false) => {}
                Err(e) => eprintln!("Message not left with your other computer: {e:#}"),
            }
        }
        Ok(())
    }
    /// `false` when the computer at `c` does not hold messages for `to`. With
    /// `fellow`, which it is then, only those of groups it is in as well.
    pub(super) async fn leave_on(
        &self,
        messages: &Messages,
        device: &str,
        to: [u8; 32],
        c: &Connection,
        fellow: Option<&str>,
    ) -> Result<bool> {
        // Asked before anything is sealed: what is sealed can no longer go as
        // a note.
        if ask(c, &Ask::Holds { to }).await? != Answer::Held {
            return Ok(false);
        }
        let mut after = 0;
        loop {
            let Some(way) = self.which(device) else {
                return Ok(true);
            };
            let (d, fellow) = (device.to_owned(), fellow.map(str::to_owned));
            let next = messages
                .with(move |s| {
                    let which = fellow.as_deref().map_or(way, Which::With);
                    s.next(&d, after, true, which)
                })
                .await?;
            // Without a line there is nothing to seal it on, until both are on.
            let Some((next, sealed)) = next.and_then(|mut n| n.sealed.take().map(|s| (n, s)))
            else {
                return Ok(true);
            };
            after = next.seq;
            let hold = Ask::Hold {
                to,
                id: next.id,
                sealed,
                left: next.expires.saturating_sub(now_ms()),
            };
            match ask(c, &hold).await? {
                Answer::Held => {}
                Answer::Kept => {
                    self.mark(messages, device, after, State::Delivered, Why::Away)
                        .await?;
                }
                _ => return Ok(true),
            }
        }
    }
    /// Tell `device` which of its messages were read here, if its person is to
    /// know. Asked again each time: that can be turned off while it waits.
    async fn tell_read(&self, messages: &Messages, device: &str, c: &Connection) -> Result<End> {
        loop {
            if !self.may(device, people::What::Message) {
                return Ok(End::Done);
            }
            let d = device.to_owned();
            if !self.tells(device, |p| p.receipts) {
                messages.with(move |s| s.told(&d, i64::MAX)).await?;
                return Ok(End::Done);
            }
            let read = messages.with(move |s| s.untold(&d, msg::READS)).await?;
            let Some(&(last, _)) = read.last() else {
                return Ok(End::Done);
            };
            let ids = read.into_iter().map(|(_, id)| id).collect();
            if ask(c, &Ask::Read { ids }).await? != Answer::Kept {
                return Ok(End::Stuck(Why::Refused));
            }
            let d = device.to_owned();
            messages.with(move |s| s.told(&d, last)).await?;
        }
    }
    /// Tell the devices of `person` that are there right now that this person
    /// is writing. One that is not, or does not answer at once, never hears it.
    pub(super) async fn say_typing(&self, device: &str, group: Option<GroupId>) -> Result<()> {
        let at = self.whereabouts(device.parse()?);
        let c = timeout(ANSWER, self.reach(at, vec![])).await??;
        let what = group.map_or(Ask::Typing, |group| Ask::TypingIn { group });
        let said = ask(&c, &what).await;
        c.close(0u32.into(), b"");
        said.map(drop)
    }
    /// Bring `device` what is held for it.
    async fn carry(&self, messages: &Messages, device: &str, c: &Connection) -> Result<End> {
        loop {
            if self.which(device).is_none() {
                return Ok(End::Done);
            }
            let d = device.to_owned();
            let Some(p) = messages.with(move |s| s.parcel(&d)).await? else {
                return Ok(End::Done);
            };
            let carry = Ask::Carry {
                from: *p.author.parse::<EndpointId>()?.as_bytes(),
                id: p.id,
                sealed: p.sealed,
            };
            let delivered = match ask(c, &carry).await? {
                Answer::Kept => true,
                // Its author has to seal it again.
                Answer::Unreadable | Answer::Out => false,
                _ => return Ok(End::Stuck(Why::Refused)),
            };
            messages
                .with(move |s| s.drop_parcel(p.seq, delivered))
                .await?;
        }
    }

    /// Where `device` was when last checked, and where discovery sees it now.
    pub(crate) fn whereabouts(&self, id: EndpointId) -> EndpointAddr {
        let hint = (self.presence.lock().unwrap().get(&id.to_string())).map(|e| e.hint.clone());
        self.route_to(hint.unwrap_or_else(|| EndpointAddr::new(id)))
    }
    /// Connect for messages, or for one of `others`.
    ///
    /// The endpoint calls every address it remembers for a device at once, and
    /// cannot be told to forget one. When another device was given an old one,
    /// its answer can end the call or leave it hanging, also at the right
    /// address. So the addresses known now are then called one by one.
    pub(super) async fn reach(
        &self,
        to: EndpointAddr,
        others: Vec<Vec<u8>>,
    ) -> Result<Connection, ConnectError> {
        // A second call names no address when discovery is silent.
        let mut known = to.clone();
        known.addrs.extend(self.whereabouts(to.id).addrs);
        let first = call(&self.endpoint, to, others.clone());
        tokio::pin!(first);
        let mut failed = match timeout(SILENT, &mut first).await {
            Ok(Err(e)) if someone_else(&e) => Some(e),
            Ok(c) => return c,
            Err(_) => None,
        };
        if failed.is_none() && !self.remembers_more(&known).await {
            match first.as_mut().await {
                Err(e) if someone_else(&e) => failed = Some(e),
                c => return c,
            }
        }
        let apart = self.reach_apart(known, others);
        if let Some(e) = failed {
            return apart.await.ok_or(e);
        }
        let first = async {
            match first.await {
                Ok(c) => Some(c),
                Err(e) => {
                    failed = Some(e);
                    None
                }
            }
        };
        let c = tokio::select! {
            Some(c) = apart => Some(c),
            Some(c) = first => Some(c),
            else => None,
        };
        match (c, failed) {
            (Some(c), _) => Ok(c),
            (None, Some(e)) => Err(e),
            (None, None) => unreachable!("the first call ended without a word"),
        }
    }
    /// Whether the endpoint also calls network addresses that are not in
    /// `known`, where the device may no longer be.
    async fn remembers_more(&self, known: &EndpointAddr) -> bool {
        let Some(info) = self.endpoint.remote_info(known.id).await else {
            return false;
        };
        info.into_addrs()
            .any(|a| a.addr().is_ip() && !known.addrs.contains(a.addr()))
    }
    /// Call each network address in `to` by itself, from a short-lived endpoint
    /// with this device's identity that remembers nothing. It lasts as long as
    /// the connection it makes. It uses no relay: there, this identity would
    /// push out the running one. Only [`APART_AT_ONCE`] are open; the others wait.
    pub(super) async fn reach_apart(
        &self,
        to: EndpointAddr,
        others: Vec<Vec<u8>>,
    ) -> Option<Connection> {
        let slots = self.messages.as_ref()?.apart.clone();
        let mut calls = JoinSet::new();
        for ip in to.ip_addrs().copied() {
            let (secret, others) = (self.endpoint.secret_key().clone(), others.clone());
            let at = EndpointAddr::new(to.id).with_ip_addr(ip);
            let slots = slots.clone();
            calls.spawn(async move {
                // Given back only after the endpoint is gone.
                let slot = slots.acquire_owned().await.ok()?;
                let apart = Endpoint::builder(presets::Minimal)
                    .clear_relay_transports()
                    .clear_address_lookup()
                    .secret_key(secret)
                    .bind()
                    .await
                    .ok()?;
                match timeout(APART_WAIT, call(&apart, at, others)).await {
                    Ok(Ok(c)) => Some((slot, apart, c)),
                    _ => {
                        apart.close().await;
                        None
                    }
                }
            });
        }
        while let Some(done) = calls.join_next().await {
            let Ok(Some((slot, apart, c))) = done else {
                continue;
            };
            let (over, running) = (c.weak_handle(), self.endpoint.clone());
            tokio::spawn(async move {
                tokio::select! {
                    _ = over.closed() => {}
                    _ = running.closed() => {}
                }
                apart.close().await;
                drop(slot);
            });
            return Some(c);
        }
        None
    }
    /// Give `device` everything that waits for it, oldest first. `shown` says
    /// that it showed itself meanwhile.
    async fn hand_over(&self, device: &str, shown: &Notify) -> Result<End> {
        trip(device);
        let messages = self.messages()?;
        let id: EndpointId = device.parse()?;
        let mut after = 0;
        'connect: loop {
            let old = AtomicBool::new(false);
            let at = self.whereabouts(id);
            let dialing = self.dial(at.clone(), |a| async {
                let c = self.reach(a, vec![NOTE_ALPN.to_vec()]).await;
                if let Err(e) = &c
                    && speaks_neither(e)
                {
                    old.store(true, Ordering::Relaxed);
                }
                Ok(c?)
            });
            tokio::pin!(dialing);
            let connected = loop {
                tokio::select! {
                    c = &mut dialing => break c,
                    // Nothing was sent yet, so leave an old address at once.
                    _ = shown.notified() => if self.whereabouts(id) != at {
                        continue 'connect;
                    }
                }
            };
            let c = match connected {
                Ok(c) => c,
                Err(_) if old.load(Ordering::Relaxed) => return Ok(End::Stuck(Why::TooOld)),
                Err(_) => return Ok(End::Away),
            };
            if c.alpn() == MSG_ALPN {
                let mut end = self.drain(messages, device, &c).await;
                if matches!(end, Ok(End::Done)) {
                    end = self.tell_read(messages, device, &c).await;
                }
                if matches!(end, Ok(End::Done)) {
                    end = self.carry(messages, device, &c).await;
                }
                c.close(0u32.into(), b"");
                return end;
            }
            // One connection carries one note.
            let end = self.note(messages, device, &c, &mut after).await;
            c.close(0u32.into(), b"");
            if let Some(end) = end? {
                // What is held for it cannot go as a note, nor what was read,
                // so that still waits.
                let d = device.to_owned();
                let more = messages
                    .with(move |s| Ok(s.parcel(&d)?.is_some() || !s.untold(&d, 1)?.is_empty()));
                if matches!(end, End::Done) && more.await? {
                    return Ok(End::Stuck(Why::Away));
                }
                return Ok(end);
            }
        }
    }
    async fn drain(&self, messages: &Messages, device: &str, c: &Connection) -> Result<End> {
        let name = || device.to_owned();
        // One new line serves every message whose own does not work, and each
        // is sealed again only once.
        let (mut started, mut again, mut asked) = (false, None, false);
        // Before anything of a group, who is in it.
        let mut listed = self.bring_lists(messages, device, c).await?;
        let mut twice = false;
        loop {
            // Blocked, or no longer trusted, since the last one.
            let Some(way) = self.which(device) else {
                return Ok(End::Done);
            };
            let d = name();
            if !asked && messages.with(move |s| s.puzzles(&d)).await? {
                asked = true;
                let what = match ask(c, &Ask::Can).await? {
                    Answer::Can { what } => what,
                    // An older Bloop, or one that does not let this device
                    // write. The latter refuses this as well.
                    _ => match ask(c, &Ask::Read { ids: vec![] }).await? {
                        Answer::Kept => 0,
                        _ => return Ok(End::Stuck(Why::Refused)),
                    },
                };
                let d = name();
                messages.with(move |s| s.able(&d, what)).await?;
            }
            let d = name();
            let next = messages.with(move |s| s.next(&d, 0, true, way)).await?;
            let Some(next) = next else {
                let (d, since) = (device.to_owned(), expired_at(now_ms()));
                let more = messages.with(move |s| Ok(!s.untold_lists(&d, since)?.is_empty()));
                if !more.await? {
                    return Ok(End::Done);
                }
                // A group from just now, or one whose list the device would not
                // have, because it does not know who made it. That one waits.
                if !listed || twice {
                    return Ok(End::Stuck(Why::Refused));
                }
                twice = true;
                listed = self.bring_lists(messages, device, c).await?;
                continue;
            };
            if next.kind == store::GONE {
                // It cannot be done there, and the store said so already.
                messages.change();
                continue;
            }
            let Some(sealed) = next.sealed else {
                ensure!(!started, "No line to this device");
                started = true;
                if !self.start_line(messages, device, c).await? {
                    return Ok(End::Stuck(Why::Refused));
                }
                continue;
            };
            let line = sealed.line.clone();
            let take = Ask::Take {
                id: next.id,
                sealed,
            };
            step();
            let answer = ask(c, &take).await?;
            step();
            let d = name();
            match answer {
                Answer::Kept => {
                    messages
                        .with(move |s| s.mark(next.seq, &d, State::Delivered, Why::Away))
                        .await?;
                    messages.change();
                }
                Answer::Out => {
                    self.mark(messages, device, next.seq, State::Out, Why::Away)
                        .await?;
                }
                Answer::Unreadable => {
                    ensure!(again != Some(next.seq), "This device cannot open messages");
                    again = Some(next.seq);
                    messages.with(move |s| s.unseal(&d, &line)).await?;
                    if !started {
                        started = true;
                        if !self.start_line(messages, device, c).await? {
                            return Ok(End::Stuck(Why::Refused));
                        }
                    }
                }
                _ => return Ok(End::Stuck(Why::Refused)),
            }
        }
    }
    /// Ask for keys and start a line with them, used from now on. `false` when
    /// the device gives none.
    async fn start_line(&self, messages: &Messages, device: &str, c: &Connection) -> Result<bool> {
        let Answer::Keys { identity, one_time } = ask(c, &Ask::Keys).await? else {
            return Ok(false);
        };
        let d = device.to_owned();
        messages
            .with(move |s| s.start(&d, identity, one_time))
            .await?;
        Ok(true)
    }
    /// The first message after `after` that can go as a note, or how the try
    /// ends because there is none.
    async fn for_note(
        &self,
        messages: &Messages,
        device: &str,
        after: &mut i64,
    ) -> Result<Result<Next, End>> {
        loop {
            if !self.may(device, people::What::Message) {
                // Somebody from a group who has messages off.
                return Ok(Err(End::Stuck(Why::Off)));
            }
            let (d, from) = (device.to_owned(), *after);
            let next = messages
                .with(move |s| s.next(&d, from, false, Which::All))
                .await?;
            let Some(next) = next else {
                return Ok(Err(match after {
                    0 => End::Done,
                    _ => End::Stuck(Why::Away),
                }));
            };
            if next.kind == Content::FILES && next.sealed.is_none() && !next.grouped {
                // The offer of the files says all of it to a device without
                // messages, so there is nothing to hand over.
                *after = next.seq;
                self.mark(messages, device, next.seq, State::Noted, Why::Away)
                    .await?;
                continue;
            }
            let Some(why) = no_note(&next) else {
                return Ok(Ok(next));
            };
            *after = next.seq;
            self.mark(messages, device, next.seq, State::Waiting, why)
                .await?;
        }
    }
    /// Hand over one message as a note. `None` means there are more.
    async fn note(
        &self,
        messages: &Messages,
        device: &str,
        c: &Connection,
        after: &mut i64,
    ) -> Result<Option<End>> {
        let next = match self.for_note(messages, device, after).await? {
            Ok(next) => next,
            Err(end) => return Ok(Some(end)),
        };
        let Ok((mut s, mut r)) = c.open_bi().await else {
            return Ok(Some(End::Away));
        };
        // From here on it may arrive, whatever happens to this side.
        self.mark(messages, device, next.seq, State::Noting, Why::Away)
            .await?;
        step();
        let exchange = async {
            send(&mut s, &Note::quick(&next.text)).await?;
            s.finish()?;
            anyhow::Ok(r.read_u8().await?)
        };
        let answer = timeout(NOTE_ANSWER, exchange).await;
        step();
        let (state, why, end) = match answer {
            Ok(Ok(protocol::note::TAKEN)) => (State::Noted, Why::Away, None),
            // Not kept, so it can be tried again.
            Ok(Ok(_)) => (State::Waiting, Why::Refused, Some(End::Stuck(Why::Refused))),
            _ => (State::Unsure, Why::Away, Some(End::Away)),
        };
        self.mark(messages, device, next.seq, state, why).await?;
        if end.is_some() {
            return Ok(end);
        }
        Ok(self.for_note(messages, device, after).await?.err())
    }
    async fn mark(
        &self,
        messages: &Messages,
        device: &str,
        seq: i64,
        state: State,
        why: Why,
    ) -> Result<()> {
        let device = device.to_owned();
        messages
            .with(move |s| s.mark(seq, &device, state, why))
            .await?;
        messages.change();
        Ok(())
    }
}

/// Whatever is from before this waited too long at `now`.
pub(super) fn expired_at(now: u64) -> u64 {
    now.saturating_sub(super::store::EXPIRY.as_millis() as u64)
}
/// Why this message cannot go as a note, if it cannot.
fn no_note(next: &Next) -> Option<Why> {
    if next.sealed.is_some() || next.kind != Content::TEXT || next.grouped {
        // It may have arrived as a message with only the answer lost. A note
        // would then be a second one.
        Some(Why::Off)
    } else if next.text.chars().count() > Note::TEXT {
        Some(Why::TooLong)
    } else {
        None
    }
}
pub(super) async fn ask(c: &Connection, ask: &Ask) -> Result<Answer> {
    timeout(ANSWER, async {
        let (mut s, mut r) = c.open_bi().await?;
        msg::put(&mut s, ask).await?;
        let answer = msg::take(&mut r).await?;
        Ok(answer.unwrap_or(Answer::Refused))
    })
    .await?
}
async fn call(
    from: &Endpoint,
    to: EndpointAddr,
    others: Vec<Vec<u8>>,
) -> Result<Connection, ConnectError> {
    let opts = ConnectOptions::new().with_additional_alpns(others);
    Ok(from.connect_with_opts(to, MSG_ALPN, opts).await?.await?)
}
/// The connection error in `e`, if it got that far.
fn broken(e: &ConnectError) -> Option<&ConnectionError> {
    match e {
        ConnectError::Connection { source, .. } => Some(source),
        ConnectError::Connecting {
            source: ConnectingError::ConnectionError { source, .. },
            ..
        } => Some(source),
        _ => None,
    }
}
/// The device is there, and its Bloop knows neither messages nor notes.
pub(crate) fn speaks_neither(e: &ConnectError) -> bool {
    // TLS alert 120, "no application protocol".
    let none = noq_proto::TransportErrorCode::crypto(120);
    matches!(broken(e), Some(ConnectionError::ConnectionClosed(c)) if c.error_code == none)
}
/// Whoever answered has another key than the device that was called.
fn someone_else(e: &ConnectError) -> bool {
    // TLS alert 48, "unknown CA", raised on this side.
    let unknown = noq_proto::TransportErrorCode::crypto(48);
    matches!(broken(e), Some(ConnectionError::TransportError(t)) if t.code == unknown)
}
