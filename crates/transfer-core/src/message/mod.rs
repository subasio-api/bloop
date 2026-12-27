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
mod key;
mod outbox;
pub(crate) use outbox::speaks_neither;
mod push;
pub mod store;
use super::*;
use protocol::{
    msg::{self, Answer, Ask, Content, Files, MessageId},
    ratchet::Sealed,
};
use store::{Held, Message, Store, Taken};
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
    /// Devices whose person is writing, and since when that is known.
    typing: Mutex<BTreeMap<String, Instant>>,
    /// When a device was last told that this person is writing.
    said_typing: Mutex<BTreeMap<String, Instant>>,
}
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
    /// Whether this computer holds messages for the person's others.
    pub holds: bool,
    /// Whether it makes phones that asked for it show that something waits.
    pub rings: bool,
}
impl Messages {
    pub fn open(dir: &std::path::Path) -> Result<Self> {
        Ok(Self {
            store: Arc::new(Mutex::new(Store::open(dir)?)),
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
        let last_seen = |d: &String| {
            let people = self.people.lock().unwrap();
            people.device(d).map_or(0, |(_, d)| d.last_seen)
        };
        (self.message_devices(person).into_iter())
            .max_by_key(|d| (self.reachable(d), last_seen(d)))
            .context(NOT_ALLOWED)
    }
    /// Send files to a person as part of their messages. They go to the device
    /// at `to` as an ordinary transfer: offered, accepted, verified, resumed
    /// and canceled like any other. The message says which transfer it is, and
    /// carries `preview`, a small picture, so that it is there at once.
    pub async fn write_files(
        self: &Arc<Self>,
        person: &str,
        to: EndpointAddr,
        mut share: Share,
        text: &str,
        re: Option<MessageId>,
        preview: Vec<u8>,
    ) -> Result<MessageId> {
        self.messages()?;
        let text = msg::check_caption(text)?;
        ensure!(
            self.message_devices(person).contains(&to.id.to_string()),
            NOT_ALLOWED
        );
        let m = &share.manifest;
        let files = Files {
            transfer: *blake3::Hash::from_hex(m.id())?.as_bytes(),
            to: *to.id.as_bytes(),
            name: m.0[0].name.clone(),
            count: m.0.iter().filter(|e| !e.dir).count().max(1) as u32,
            total: m.total(),
            preview,
        };
        // A device without messages reads it with the offer.
        share.extra.message = text.clone();
        let job = self.push(to, share)?;
        let written = self.write(person, text, re, Some(files)).await;
        if written.is_err() {
            job.action.send_replace(Action::Cancel);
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
        let devices = self.message_devices(person);
        ensure!(!devices.is_empty(), NOT_ALLOWED);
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
            voice: None,
        };
        let id = content.id;
        let to = devices.clone();
        messages.with(move |s| s.write(&to, &content, now)).await?;
        messages.change();
        devices.iter().for_each(|d| messages.nudge(d, true));
        Ok(id)
    }
    /// The newest `limit` messages with a person before the one at `before`,
    /// oldest first.
    pub async fn message_thread(
        &self,
        person: &str,
        before: Option<i64>,
        limit: usize,
    ) -> Result<Vec<Message>> {
        let devices = self.devices_of(person);
        (self.messages()?)
            .with(move |s| s.thread(&devices, before.unwrap_or(i64::MAX), limit))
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
        let devices = self.devices_of(person);
        (self.messages()?)
            .with(move |s| {
                let end = s.page_with(&devices, seq, limit / 2)?;
                s.thread(&devices, end, limit)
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
        let (devices, typed) = (self.devices_of(person), typed.to_owned());
        (self.messages()?)
            .with(move |s| s.search(&devices, &typed, limit))
            .await
    }
    /// The messages of a person up to the one at `seq` were looked at. They
    /// hear of it only if this person chose to tell them.
    pub async fn read_messages(&self, person: &str, seq: i64) -> Result<()> {
        let messages = self.messages()?;
        let devices = self.devices_of(person);
        let tell = (self.people.lock().unwrap().person(person)).is_some_and(|p| p.receipts);
        let all = devices.clone();
        if messages.with(move |s| s.read(&all, seq, tell)).await? {
            messages.change();
            if tell {
                devices.iter().for_each(|d| messages.nudge(d, true));
            }
        }
        Ok(())
    }
    /// This person is writing to `person`. Says so to those of their devices
    /// that are there, if that was turned on for them, and otherwise nothing.
    pub fn typing_to(self: &Arc<Self>, person: &str) -> Result<()> {
        let messages = self.messages()?;
        for device in self.message_devices(person) {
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
                let _ = node.say_typing(&device).await;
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
        let mut writing: Vec<String> = {
            let mut typing = messages.typing.lock().unwrap();
            typing.retain(|_, at| at.elapsed() < TYPING);
            typing.keys().cloned().collect()
        };
        let people = self.people.lock().unwrap();
        let person = |d: &String| people.device(d).map(|(p, _)| p.id.clone());
        let mut unread = BTreeMap::new();
        for (device, n) in counts {
            if let Some(p) = person(&device) {
                *unread.entry(p).or_default() += n;
            }
        }
        writing = writing.iter().filter_map(person).collect();
        writing.dedup();
        Ok(Some(Overview {
            changes,
            unread,
            typing: writing,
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
        if !holding && !self.may(peer, people::What::Message) {
            return Ok(Answer::Refused);
        }
        let device = peer.to_owned();
        Ok(match ask {
            None => Answer::Refused,
            Some(Ask::Keys) => {
                let (identity, one_time) = messages.with(|s| s.give_keys()).await?;
                Answer::Keys { identity, one_time }
            }
            Some(Ask::Take { id, sealed }) => {
                self.keep(messages, device, id, sealed, false).await?
            }
            Some(Ask::Carry { from, id, sealed }) => {
                let from = blake3::Hash::from(from).to_hex().to_string();
                if !self.may_carry(peer, &from) {
                    return Ok(Answer::Refused);
                }
                self.keep(messages, from, id, sealed, true).await?
            }
            Some(Ask::Typing) => {
                (messages.typing.lock().unwrap()).insert(device, Instant::now());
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
                match self.may_hold_message(peer, &to) && messages.with(|s| s.mirror()).await? {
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
                if !self.may_hold_message(peer, &to) {
                    return Ok(Answer::Refused);
                }
                let expires = now_ms() + left.min(store::EXPIRY.as_millis() as u64);
                let d = to.clone();
                let held = messages
                    .with(move |s| s.hold_for(&device, &d, id, &sealed, expires))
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
    async fn keep(
        &self,
        messages: &Messages,
        author: String,
        id: MessageId,
        sealed: Sealed,
        carried: bool,
    ) -> Result<Answer> {
        let now = now_ms();
        let from = author.clone();
        let (taken, words) = messages
            .with(move |s| {
                let taken = s.take(&author, id, &sealed, carried, now)?;
                // It is on disk. Whatever goes wrong with the notice, it is kept.
                let words = match taken {
                    Taken::New => s.words_of(&author, id).unwrap_or_default(),
                    _ => None,
                };
                Ok((taken, words))
            })
            .await?;
        Ok(match taken {
            Taken::New => {
                messages.typing.lock().unwrap().remove(&from);
                messages.change();
                if let Some(message) = words {
                    let _ = self.events.send(Progress {
                        peer: from,
                        state: ARRIVED.into(),
                        message,
                        ..Default::default()
                    });
                }
                Answer::Kept
            }
            Taken::Again => Answer::Kept,
            Taken::Unreadable => Answer::Unreadable,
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
