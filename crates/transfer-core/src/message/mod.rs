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
pub mod store;
use super::*;
use protocol::{
    msg::{self, Answer, Ask, Content, MessageId},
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
    /// brings messages waits for its answer: everybody still looks like a
    /// stranger, and a friend would be refused.
    pub fn people_loaded(&self) {
        if let Some(m) = &self.messages {
            m.ready.send_replace(true);
        }
    }
    /// Counts up whenever a message or its state changes. `None` while off.
    pub fn messages_changed(&self) -> Option<watch::Receiver<u64>> {
        Some(self.messages.as_ref()?.changed.subscribe())
    }
    /// The devices of a person that messages may go to and come from.
    fn message_devices(&self, person: &str) -> Vec<String> {
        let devices: Vec<String> = (self.people.lock().unwrap().person(person))
            .map(|p| p.devices.iter().map(|d| d.key.clone()).collect())
            .unwrap_or_default();
        (devices.into_iter())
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
        let messages = self.messages()?;
        let devices = self.message_devices(person);
        ensure!(
            !devices.is_empty(),
            "Messages are for people you trust. Allow them for this person first."
        );
        let now = now_ms();
        let content = Content {
            kind: Content::TEXT,
            id: rand::random(),
            at: now,
            re,
            text: msg::check_input(text)?,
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
        // What was said stays readable when messages are no longer allowed.
        let devices: Vec<String> = (self.people.lock().unwrap().person(person))
            .map(|p| p.devices.iter().map(|d| d.key.clone()).collect())
            .unwrap_or_default();
        (self.messages()?)
            .with(move |s| s.thread(&devices, before.unwrap_or(i64::MAX), limit))
            .await
    }
    /// The newest messages with every word typed, or its beginning, in them.
    pub async fn search_messages(&self, typed: &str, limit: usize) -> Result<Vec<Message>> {
        let typed = typed.to_owned();
        (self.messages()?)
            .with(move |s| s.search(&typed, limit))
            .await
    }

    /// Whether this computer holds sealed messages for the person's other
    /// computers while those are off. Off at first.
    pub async fn holds_messages(&self) -> Result<bool> {
        self.messages()?.with(|s| s.mirror()).await
    }
    pub async fn set_holds_messages(&self, on: bool) -> Result<()> {
        self.messages()?.with(move |s| s.set_mirror(on)).await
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
        let taken = messages
            .with(move |s| s.take(&author, id, &sealed, carried, now))
            .await?;
        Ok(match taken {
            Taken::New => {
                messages.change();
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
