//! Bloop Message: encrypted threads with trusted people. Off by default.
//!
//! A message is written to this computer's disk first and waits there. Each
//! device it is for gets it directly, whenever both are on, until that device
//! says it is on its own disk. No server ever holds one. Another computer of
//! the same person may, if it was told to: sealed, so that it cannot read it.
//!
//! A device without messages gets a short one as a note instead. A note has
//! no id, so handing the same one over twice would show it twice: when the
//! answer to a note is lost, that is said, and it is not sent again.
pub mod group;
mod key;
mod outbox;
pub(crate) use outbox::speaks_neither;
mod push;
pub mod store;
use super::*;
pub use protocol::msg::Change;
use protocol::{
    group::GroupId,
    msg::{self, Answer, Ask, Content, Files, MessageId},
};
use store::{Group, Held, Message, Store, Taken};
use tokio::{
    sync::{Notify, Semaphore},
    task::spawn_blocking,
};

/// How long an open connection may stay silent.
const IDLE: Duration = Duration::from_secs(30);
/// How long the other device may take to answer. Asking again is harmless.
const ANSWER: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 8 });

/// The state of an event that is a new message, not a transfer.
pub const ARRIVED: &str = "Message";
const NOT_ALLOWED: &str = "Messages are for people you trust. Allow them for this person first.";

pub(crate) struct Messages {
    store: Arc<Mutex<Store>>,
    /// Devices that just showed they are there, and with `true` those that
    /// have something new waiting.
    nudged: Mutex<BTreeMap<String, bool>>,
    wake: Notify,
    /// Counts every change a window would show.
    changed: watch::Sender<u64>,
    /// Whether this run was told who is trusted. See [`Node::people_loaded`].
    ready: watch::Sender<bool>,
    /// One for each endpoint that calls an address by itself.
    apart: Arc<Semaphore>,
    /// Devices whose person is writing, in which group if any, and since when
    /// that is known.
    typing: Mutex<BTreeMap<(String, Option<GroupId>), Instant>>,
    /// Devices this one shares a group with, and whether both are in it. As in
    /// the store, for the many times this is asked.
    companions: Mutex<BTreeMap<String, bool>>,
    /// What the makers of the groups call them.
    called: Mutex<BTreeMap<String, String>>,
    /// When those were last known to be there.
    seen: Mutex<BTreeMap<String, Instant>>,
    /// When a device was last told that this person is writing.
    said_typing: Mutex<BTreeMap<String, Instant>>,
}
/// How long ago a companion may have shown itself to be asked to hold something.
const RECENT: Duration = Duration::from_secs(5 * 60);
/// How long somebody counts as writing after the last word of it.
const TYPING: Duration = Duration::from_secs(6);
/// A device hears of it at most this often. The window asks for more.
const TYPING_APART: Duration = Duration::from_secs(3);

/// What the main window shows of the messages.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Overview {
    /// Counts the changes in this run.
    pub changes: u64,
    /// Messages nobody has looked at, by person.
    pub unread: BTreeMap<String, u64>,
    /// The people who are writing to this one, and let that be seen.
    pub typing: Vec<String>,
    /// The groups, with who is writing in each, by device.
    pub groups: Vec<GroupView>,
    /// Whether this computer holds messages for the person's others.
    pub holds: bool,
    /// Whether it makes phones that asked for it show that something waits.
    pub rings: bool,
}
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct GroupView {
    /// Stands for it wherever a person's id could.
    pub key: String,
    #[serde(flatten)]
    pub group: Group,
    pub typing: Vec<String>,
    /// The devices of it that were there a moment ago.
    pub there: Vec<String>,
}
/// For how long a device that showed itself is taken to be there.
const THERE: Duration = Duration::from_secs(60);
impl Messages {
    pub fn open(dir: &std::path::Path) -> Result<Self> {
        let store = Store::open(dir)?;
        let companions = store.companions()?.into_iter().collect();
        let called = group::called(&store.groups()?);
        Ok(Self {
            store: Arc::new(Mutex::new(store)),
            companions: Mutex::new(companions),
            called: Mutex::new(called),
            seen: Default::default(),
            nudged: Default::default(),
            wake: Notify::new(),
            changed: watch::channel(0).0,
            ready: watch::channel(false).0,
            apart: Arc::new(Semaphore::new(outbox::APART_AT_ONCE)),
            typing: Default::default(),
            said_typing: Default::default(),
        })
    }
    /// Use the store away from the threads that run connections. A change that
    /// began is finished even when nobody waits for it any more.
    async fn with<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Store) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let store = self.store.clone();
        // A change that panicked was rolled back, so the store is still sound.
        spawn_blocking(move || f(&mut store.lock().unwrap_or_else(|e| e.into_inner()))).await?
    }
    fn change(&self) {
        self.changed.send_modify(|n| *n += 1);
    }
    /// A device of one of the groups is there.
    fn saw(&self, device: &str) {
        if self.companions.lock().unwrap().contains_key(device) {
            let mut seen = self.seen.lock().unwrap();
            seen.insert(device.to_owned(), Instant::now());
        }
    }
    fn nudge(&self, device: &str, new: bool) {
        *(self.nudged.lock().unwrap())
            .entry(device.to_owned())
            .or_default() |= new;
        self.wake.notify_one();
    }
}

impl Node {
    fn messages(&self) -> Result<&Messages> {
        self.messages.as_ref().context("Messages are off.")
    }
    /// `device` is there right now. Whatever waits for it can go.
    pub(crate) fn nudge(&self, device: &str) {
        if let Some(m) = &self.messages {
            m.saw(device);
            m.nudge(device, false);
        }
    }
    /// `people` holds the saved people now. Until this is said, a device that
    /// brings messages, or calls, waits for its answer: everybody still looks like a
    /// stranger, and a friend would be refused.
    pub fn people_loaded(&self) {
        if let Some(m) = &self.messages {
            m.ready.send_replace(true);
        }
        if let Some(c) = &self.calls {
            c.ready.send_replace(true);
        }
    }
    /// Counts up whenever a message or its state changes. `None` while off.
    pub fn messages_changed(&self) -> Option<watch::Receiver<u64>> {
        Some(self.messages.as_ref()?.changed.subscribe())
    }
    /// All saved devices of a person. What was said with them stays readable
    /// when messages are no longer allowed.
    fn devices_of(&self, person: &str) -> Vec<String> {
        (self.people.lock().unwrap().person(person))
            .map(|p| p.devices.iter().map(|d| d.key.clone()).collect())
            .unwrap_or_default()
    }
    /// The devices of a person that messages may go to and come from.
    fn message_devices(&self, person: &str) -> Vec<String> {
        (self.devices_of(person).into_iter())
            .filter(|d| self.may(d, people::What::Message))
            .collect()
    }
    /// Write to a person. It is on this computer's disk when this returns, and
    /// goes out as soon as one of their devices is there.
    pub async fn write_message(
        &self,
        person: &str,
        text: &str,
        re: Option<MessageId>,
    ) -> Result<MessageId> {
        let text = msg::check_input(text)?;
        self.write(person, text, re, None).await
    }
    /// The one device of a person that files sent from their messages go to: a
    /// device that is there, else the one seen last.
    pub fn files_device(&self, person: &str) -> Result<String> {
        self.best_of(self.message_devices(person))
            .context(NOT_ALLOWED)
    }
    /// The devices files sent in a talk go to: one of each person.
    pub async fn files_devices(&self, with: &str) -> Result<Vec<String>> {
        let Some(id) = group::parse(with) else {
            return Ok(vec![self.files_device(with)?]);
        };
        let all = self.groups().await?;
        let group = all.into_iter().find(|g| g.id == id && g.here);
        let people = group.context("You are no longer in this group.")?.people;
        let to: Vec<_> = (people.into_iter().filter(|p| !p.me && !p.left))
            .filter_map(|p| self.best_of(p.devices))
            .collect();
        ensure!(!to.is_empty(), "Nobody else is in this group.");
        Ok(to)
    }
    fn best_of(&self, devices: Vec<String>) -> Option<String> {
        let last_seen = |d: &String| {
            let people = self.people.lock().unwrap();
            people.device(d).map_or(0, |(_, d)| d.last_seen)
        };
        (devices.into_iter()).max_by_key(|d| (self.reachable(d), last_seen(d)))
    }
    /// Send files to a person as part of their messages. They go to the device
    /// at `to` as an ordinary transfer: offered, accepted, verified, resumed
    /// and canceled like any other. The message says which transfer it is, and
    /// carries `preview`, a small picture, so that it is there at once.
    ///
    /// In a group they are offered to one device of everybody.
    pub async fn write_files(
        self: &Arc<Self>,
        person: &str,
        to: Vec<EndpointAddr>,
        mut share: Share,
        text: &str,
        re: Option<MessageId>,
        preview: Vec<u8>,
    ) -> Result<MessageId> {
        self.messages()?;
        let text = msg::check_caption(text)?;
        let group = group::parse(person);
        let allowed = match group {
            Some(id) => self.messages()?.with(move |s| s.fellows(id)).await?,
            None => self.message_devices(person),
        };
        ensure!(
            !to.is_empty() && to.iter().all(|a| allowed.contains(&a.id.to_string())),
            NOT_ALLOWED
        );
        let m = &share.manifest;
        let files = Files {
            transfer: *blake3::Hash::from_hex(m.id())?.as_bytes(),
            to: match group {
                Some(_) => [0; 32],
                None => *to[0].id.as_bytes(),
            },
            name: m.0[0].name.clone(),
            count: m.0.iter().filter(|e| !e.dir).count().max(1) as u32,
            total: m.total(),
            preview,
        };
        // A device without messages reads it with the offer.
        share.extra.message = text.clone();
        // One that cannot be offered to does not keep it from the others.
        let (jobs, failed): (Vec<_>, Vec<_>) = (to.into_iter())
            .map(|a| self.push(a, share.clone()))
            .partition(Result::is_ok);
        if jobs.is_empty()
            && let Some(Err(e)) = failed.into_iter().next()
        {
            return Err(e);
        }
        let written = self.write(person, text, re, Some(files)).await;
        if written.is_err() {
            for job in jobs.into_iter().flatten() {
                job.action.send_replace(Action::Cancel);
            }
        }
        written
    }
    async fn write(
        &self,
        person: &str,
        text: String,
        re: Option<MessageId>,
        files: Option<Files>,
    ) -> Result<MessageId> {
        let messages = self.messages()?;
        let group = group::parse(person);
        let devices = match group {
            Some(id) => messages.with(move |s| s.fellows(id)).await?,
            None => self.message_devices(person),
        };
        match group {
            Some(_) => ensure!(!devices.is_empty(), "Nobody else is in this group."),
            None => ensure!(!devices.is_empty(), NOT_ALLOWED),
        }
        let now = now_ms();
        let content = Content {
            kind: match files {
                Some(_) => Content::FILES,
                None => Content::TEXT,
            },
            id: rand::random(),
            at: now,
            re,
            text,
            files,
            group,
            ..Default::default()
        };
        let id = content.id;
        let to = devices.clone();
        messages.with(move |s| s.write(&to, &content, now)).await?;
        messages.change();
        devices.iter().for_each(|d| messages.nudge(d, true));
        Ok(id)
    }
    /// React to the message at `seq`, or edit or delete one of mine. It is so
    /// here when this returns, and with the others as soon as they are there.
    pub async fn alter_message(&self, seq: i64, change: msg::Change) -> Result<()> {
        let messages = self.messages()?;
        let id = rand::random();
        let change = match change {
            msg::Change::Edit { text } => msg::Change::Edit {
                text: msg::check_input(&text)?,
            },
            msg::Change::React { ref emoji, .. } => {
                ensure!(msg::Change::is_emoji(emoji), "Choose an emoji.");
                change
            }
            change => change,
        };
        let devices = messages
            .with(move |s| s.alter(seq, id, change, now_ms()))
            .await?;
        messages.change();
        devices.iter().for_each(|d| messages.nudge(d, true));
        Ok(())
    }
    /// The newest `limit` messages with a person before the one at `before`,
    /// oldest first.
    pub async fn message_thread(
        &self,
        person: &str,
        before: Option<i64>,
        limit: usize,
    ) -> Result<Vec<Message>> {
        let chat = self.chat(person);
        (self.messages()?)
            .with(move |s| s.thread(&chat, before.unwrap_or(i64::MAX), limit))
            .await
    }
    /// [`Node::message_thread`] around the message at `seq`, with at most half
    /// of the page newer than it.
    pub async fn messages_around(
        &self,
        person: &str,
        seq: i64,
        limit: usize,
    ) -> Result<Vec<Message>> {
        let chat = self.chat(person);
        (self.messages()?)
            .with(move |s| {
                let end = s.page_with(&chat, seq, limit / 2)?;
                s.thread(&chat, end, limit)
            })
            .await
    }
    /// The newest messages with a person that have every word typed, or its
    /// beginning, in them or in the names of their files.
    pub async fn search_messages(
        &self,
        person: &str,
        typed: &str,
        limit: usize,
    ) -> Result<Vec<Message>> {
        let (chat, typed) = (self.chat(person), typed.to_owned());
        (self.messages()?)
            .with(move |s| s.search(&chat, &typed, limit))
            .await
    }
    /// The messages of a person up to the one at `seq` were looked at. They
    /// hear of it only if this person chose to tell them.
    pub async fn read_messages(&self, person: &str, seq: i64) -> Result<()> {
        let messages = self.messages()?;
        let devices = self.devices_of(person);
        let tell = (self.people.lock().unwrap().person(person)).is_some_and(|p| p.receipts);
        let chat = self.chat(person);
        if messages.with(move |s| s.read(&chat, seq, tell)).await? {
            messages.change();
            if tell {
                devices.iter().for_each(|d| messages.nudge(d, true));
            }
        }
        Ok(())
    }
    /// This person is writing to `person`. Says so to those of their devices
    /// that are there, if that was turned on for them, and otherwise nothing.
    pub async fn typing_to(self: &Arc<Self>, person: &str) -> Result<()> {
        let messages = self.messages()?;
        let group = group::parse(person);
        let devices = match group {
            Some(id) => messages.with(move |s| s.fellows(id)).await?,
            None => self.message_devices(person),
        };
        for device in devices {
            if !self.tells(&device, |p| p.typing) || !self.reachable(&device) {
                continue;
            }
            {
                let mut said = messages.said_typing.lock().unwrap();
                said.retain(|_, at| at.elapsed() < TYPING_APART);
                if said.contains_key(&device) {
                    continue;
                }
                said.insert(device.clone(), Instant::now());
            }
            let node = self.clone();
            // Only a hint: when it does not get there, nothing is lost.
            tokio::spawn(async move {
                let _ = node.say_typing(&device, group).await;
            });
        }
        Ok(())
    }
    /// Whether the person behind `device` was chosen to be told something.
    fn tells(&self, device: &str, what: impl Fn(&people::Person) -> bool) -> bool {
        (self.people.lock().unwrap().device(device)).is_some_and(|(p, _)| what(p))
    }
    /// What the main window shows, or `None` while messages are off.
    pub async fn messages_overview(&self) -> Result<Option<Overview>> {
        let Some(messages) = &self.messages else {
            return Ok(None);
        };
        let changes = *messages.changed.borrow();
        let (counts, holds, rings) =
            (messages.with(|s| Ok((s.unread()?, s.mirror()?, s.rings()?)))).await?;
        let all = messages.with(|s| s.groups()).await?;
        let typing: Vec<(String, Option<GroupId>)> = {
            let mut typing = messages.typing.lock().unwrap();
            typing.retain(|_, at| at.elapsed() < TYPING);
            typing.keys().cloned().collect()
        };
        let seen: Vec<String> = {
            let mut seen = messages.seen.lock().unwrap();
            seen.retain(|_, at| at.elapsed() < RECENT);
            (seen.iter().filter(|(_, at)| at.elapsed() < THERE))
                .map(|(d, _)| d.clone())
                .collect()
        };
        let groups = (all.into_iter())
            .map(|group| {
                let of = |d: &&String| group.people.iter().any(|p| p.devices.contains(d));
                GroupView {
                    key: group::key(&group.id),
                    typing: (typing.iter().filter(|(_, g)| *g == Some(group.id)))
                        .map(|(d, _)| d.clone())
                        .collect(),
                    there: seen.iter().filter(of).cloned().collect(),
                    group,
                }
            })
            .collect();
        let people = self.people.lock().unwrap();
        let person = |d: &String| people.device(d).map(|(p, _)| p.id.clone());
        let mut unread = BTreeMap::new();
        for (device, n) in counts {
            if let Some(p) = person(&device) {
                *unread.entry(p).or_default() += n;
            }
        }
        let mut writing: Vec<String> = (typing.iter().filter(|(_, g)| g.is_none()))
            .filter_map(|(d, _)| person(d))
            .collect();
        writing.dedup();
        Ok(Some(Overview {
            changes,
            unread,
            typing: writing,
            groups,
            holds,
            rings,
        }))
    }

    /// Whether this computer holds sealed messages for the person's other
    /// computers while those are off. Off at first.
    pub async fn holds_messages(&self) -> Result<bool> {
        self.messages()?.with(|s| s.mirror()).await
    }
    pub async fn set_holds_messages(&self, on: bool) -> Result<()> {
        let messages = self.messages()?;
        messages.with(move |s| s.set_mirror(on)).await?;
        messages.change();
        Ok(())
    }
    /// The voice note `note` from `author`, as far as it is here: its type and
    /// its sound in base64.
    pub async fn voice_note(
        &self,
        author: &str,
        note: MessageId,
    ) -> Result<(&'static str, String)> {
        let author = author.to_owned();
        let sound = (self.messages()?)
            .with(move |s| s.voice(&author, note))
            .await?;
        let kind = msg::Voice::kind(&sound).context("This voice note is not here.")?;
        Ok((kind, protocol::base64(&sound)))
    }
    /// Whether phones that asked for it are told that something waits, through
    /// the notification service of their browser. Off at first.
    pub async fn set_rings_phones(&self, on: bool) -> Result<()> {
        let messages = self.messages()?;
        messages.with(move |s| s.set_rings(on)).await?;
        messages.change();
        Ok(())
    }
    /// Whether to hold something of `peer`'s for `to`. Only for the person's
    /// own computers, and only for someone this computer may write to.
    fn may_hold_message(&self, peer: &str, to: &str) -> bool {
        let own = self.people.lock().unwrap().own(peer);
        own && peer != to && self.may(to, people::What::Message)
    }
    /// Whether `peer` may bring what `from` wrote: both are computers of one
    /// person, and that person may write here.
    fn may_carry(&self, peer: &str, from: &str) -> bool {
        let same = (self.people.lock().unwrap().siblings(from))
            .is_ok_and(|all| all.iter().any(|d| d == peer));
        same && peer != from && self.may(from, people::What::Message)
    }

    /// Answer what a device asks on [`protocol::MSG_ALPN`] until it is done.
    pub(super) async fn take_messages(&self, c: &Connection) -> Result<()> {
        let peer = c.remote_id().to_string();
        let mut ready = self.messages()?.ready.subscribe();
        timeout(ANSWER, ready.wait_for(|ready| *ready))
            .await
            .context("Still starting")??;
        while let Ok(Ok((mut s, mut r))) = timeout(IDLE, c.accept_bi()).await {
            let ask = timeout(ANSWER, msg::take::<Ask>(&mut r)).await??;
            let answer = self.answer(&peer, ask).await?;
            step();
            msg::put(&mut s, &answer).await?;
            step();
        }
        Ok(())
    }
    async fn answer(&self, peer: &str, ask: Option<Ask>) -> Result<Answer> {
        let messages = self.messages()?;
        // Asked each time: a person can be blocked while connected.
        // Holding has its own rule: the person's own computers do not write to
        // each other, so they have no such permission.
        let holding = matches!(ask, Some(Ask::Holds { .. } | Ask::Hold { .. }));
        // A list proves by itself whether it is to be believed.
        let list = matches!(ask, Some(Ask::Group { .. }));
        // Somebody known only from a group does only what a group needs.
        let of_group = matches!(
            ask,
            Some(
                Ask::Can | Ask::Keys | Ask::Take { .. } | Ask::Carry { .. } | Ask::TypingIn { .. }
            )
        );
        if !holding
            && !list
            && !self.may(peer, people::What::Message)
            && !(of_group && self.in_group_with(peer))
        {
            return Ok(Answer::Refused);
        }
        let device = peer.to_owned();
        Ok(match ask {
            None => Answer::Refused,
            Some(Ask::Can) => Answer::Can {
                what: msg::CHANGES | msg::GROUPS,
            },
            Some(Ask::Group { signed }) => self.take_list(peer, signed).await?,
            Some(Ask::TypingIn { group }) => {
                let d = device.clone();
                if messages.with(move |s| s.fellows(group)).await?.contains(&d) {
                    let mut typing = messages.typing.lock().unwrap();
                    typing.insert((device, Some(group)), Instant::now());
                }
                messages.change();
                Answer::Kept
            }
            Some(Ask::Keys) => {
                let (identity, one_time) = messages.with(|s| s.give_keys()).await?;
                Answer::Keys { identity, one_time }
            }
            Some(Ask::Take { id, sealed }) => {
                self.keep(messages, device, id, sealed, false).await?
            }
            Some(Ask::Carry { from, id, sealed }) => {
                let from = blake3::Hash::from(from).to_hex().to_string();
                if !self.may_carry(peer, &from) && !self.may_pass_on(peer, &from).await? {
                    return Ok(Answer::Refused);
                }
                self.keep(messages, from, id, sealed, true).await?
            }
            Some(Ask::Typing) => {
                (messages.typing.lock().unwrap()).insert((device, None), Instant::now());
                messages.change();
                Answer::Kept
            }
            Some(Ask::Read { ids }) => {
                if messages.with(move |s| s.was_read(&device, &ids)).await? {
                    messages.change();
                }
                Answer::Kept
            }
            Some(Ask::Wake { push }) => {
                let push = match push.map(msg::Push::checked) {
                    Some(None) => return Ok(Answer::Refused),
                    push => push.flatten(),
                };
                let set = move |s: &mut Store| s.set_ring(&device, push.as_ref());
                match messages.with(set).await? {
                    true => Answer::Kept,
                    false => Answer::Refused,
                }
            }
            Some(Ask::Holds { to }) => {
                let to = blake3::Hash::from(to).to_hex();
                let own = self.may_hold_message(peer, &to) && messages.with(|s| s.mirror()).await?;
                match own || self.may_pass_on(peer, &to).await? {
                    true => Answer::Held,
                    false => Answer::Refused,
                }
            }
            Some(Ask::Hold {
                to,
                id,
                sealed,
                left,
            }) => {
                let to = blake3::Hash::from(to).to_hex().to_string();
                let fellow = self.may_pass_on(peer, &to).await?;
                if !fellow && !self.may_hold_message(peer, &to) {
                    return Ok(Answer::Refused);
                }
                let expires = now_ms() + left.min(store::EXPIRY.as_millis() as u64);
                let d = to.clone();
                let held = messages
                    .with(move |s| s.hold_for(&device, &d, id, &sealed, expires, fellow))
                    .await?;
                match held {
                    Held::New => {
                        messages.nudge(&to, true);
                        Answer::Held
                    }
                    Held::Already => Answer::Held,
                    Held::Delivered => Answer::Kept,
                    Held::No => Answer::Refused,
                }
            }
        })
    }
}

/// A point where the tests kill the process. Nothing outside tests.
#[cfg(not(test))]
#[inline(always)]
fn step() {}
#[cfg(not(test))]
#[inline(always)]
fn trip(_device: &str) {}
#[cfg(test)]
use tests::{step, trip};

#[cfg(test)]
mod tests;
