//! Bloop Message on the phone: `bloop/msg/1`, as a computer speaks it.
//!
//! The page keeps the messages, encrypted, in the browser (`web/messages.ts`);
//! this seals, opens and carries them. The rules are those of the computer's
//! engine. A change of a line and what it means are saved in one step, and
//! nothing leaves before that. A message is sealed once, and the same bytes go
//! out until the computer says it is on its disk.
use super::*;
use iroh::endpoint::{ConnectError, ConnectOptions, ConnectingError, TransportErrorCode};
use js_sys::{Promise, Reflect};
use protocol::{
    MSG_ALPN,
    group::{GroupId, List, Signed},
    lines::Lines,
    msg::{self, Answer, Ask, Change, Content, Files, MessageId, Push, Voice},
    ratchet::Sealed,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Mutex;
use wasm_bindgen_futures::JsFuture;

/// How long an open connection may stay silent.
const IDLE: Duration = Duration::from_secs(30);
/// How long the computer may take to answer. Asking again is harmless.
const ANSWER: Duration = Duration::from_secs(10);
/// A note without an answer is not sent again, so its answer gets longer.
const NOTE_ANSWER: Duration = Duration::from_secs(20);

/// The page's store failed. Trying again at once would not help.
const LOST: &str = "This phone could not keep it";

struct Inner {
    /// Held from reading the lines until a change of them is saved.
    lines: Mutex<Lines>,
    /// The page's store: `has`, `next` and `commit`.
    book: JsValue,
    /// The computers messages may go to and come from.
    friends: RefCell<Vec<EndpointId>>,
}
/// The phone's end of every conversation. The page makes one and gives it to
/// each engine it starts, so two engines at once share the lines.
#[wasm_bindgen]
#[derive(Clone)]
pub struct Mail(Rc<Inner>);

#[wasm_bindgen]
impl Mail {
    /// `saved` is what `commit` was last given as the lines, or nothing the
    /// first time.
    pub fn open(book: JsValue, saved: Option<Vec<u8>>) -> Js<Mail> {
        let lines = match saved {
            Some(bytes) => Lines::load(&bytes),
            None => Lines::new(),
        };
        Ok(Self(Rc::new(Inner {
            lines: Mutex::new(lines.map_err(js)?),
            book,
            friends: Default::default(),
        })))
    }
    /// The same, for another engine.
    pub fn share(&self) -> Mail {
        self.clone()
    }
    /// Only these computers may write, and be written to.
    pub fn friends(&self, ids: Vec<String>) {
        *self.0.friends.borrow_mut() = ids.iter().filter_map(|id| id.parse().ok()).collect();
    }
    /// Forget everything said with a computer, and how.
    pub async fn forget(&self, device: &str) -> Js<()> {
        self.change(json!({"do": "forget", "device": device}), |l| {
            l.forget(device);
            Ok(())
        })
        .await
        .map_err(js)
    }
}

/// The next thing that waits for a computer, as the page keeps it.
#[derive(Deserialize)]
struct Item {
    seq: f64,
    id: String,
    kind: u8,
    at: u64,
    re: Option<String>,
    text: String,
    files: Option<FilesView>,
    voice: Option<VoiceView>,
    change: Option<ChangeView>,
    left: Option<u32>,
    /// The key of the group it was written in.
    group: Option<String>,
    /// The list of that group, when this device is not known to have it.
    list: Option<Kept>,
}
/// The list of a group as the page keeps it.
#[derive(Serialize, Deserialize)]
struct Kept {
    turn: u32,
    list: String,
    signature: String,
}
impl Kept {
    fn of(signed: &Signed, turn: u32) -> Self {
        Self {
            turn,
            list: hex(&signed.list),
            signature: hex(&signed.signature),
        }
    }
    fn signed(&self) -> Result<Signed> {
        Ok(Signed {
            list: unhex_all(&self.list)?,
            signature: unhex_all(&self.signature)?,
        })
    }
}
/// A [`Change`] as the page writes it.
#[derive(Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
enum ChangeView {
    React { emoji: String, on: bool },
    Edit { text: String },
    Delete,
}
impl From<ChangeView> for Change {
    fn from(c: ChangeView) -> Self {
        match c {
            ChangeView::React { emoji, on } => Self::React { emoji, on },
            ChangeView::Edit { text } => Self::Edit { text },
            ChangeView::Delete => Self::Delete,
        }
    }
}
impl From<Change> for ChangeView {
    fn from(c: Change) -> Self {
        match c {
            Change::React { emoji, on } => Self::React { emoji, on },
            Change::Edit { text } => Self::Edit { text },
            Change::Delete => Self::Delete,
        }
    }
}
#[derive(Serialize, Deserialize)]
struct FilesView {
    transfer: String,
    to: String,
    /// They were sent to this very phone.
    #[serde(default)]
    here: bool,
    name: String,
    count: u32,
    total: u64,
}
#[derive(Serialize, Deserialize)]
struct VoiceView {
    note: String,
    part: u16,
    last: bool,
    ms: u32,
}
struct Next {
    seq: f64,
    id: MessageId,
    /// Its id as the page writes it.
    name: String,
    content: Content,
    sealed: Option<Sealed>,
    /// To be brought before it.
    list: Option<Kept>,
}
/// Before the id of a group where otherwise a device's is, as on a computer.
fn key(group: &GroupId) -> String {
    format!("g:{}", hex(group))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn unhex<const N: usize>(text: &str) -> Result<[u8; N]> {
    let mut out = [0; N];
    ensure!(text.is_ascii() && text.len() == 2 * N, "Not an id");
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[2 * i..2 * i + 2], 16)?;
    }
    Ok(out)
}
fn unhex_all(text: &str) -> Result<Vec<u8>> {
    ensure!(text.is_ascii() && text.len().is_multiple_of(2), "Not bytes");
    (0..text.len() / 2)
        .map(|i| Ok(u8::from_str_radix(&text[2 * i..2 * i + 2], 16)?))
        .collect()
}
fn bytes_at(object: &JsValue, name: &str) -> Option<Vec<u8>> {
    let v = Reflect::get(object, &name.into()).ok()?;
    v.is_instance_of::<Uint8Array>()
        .then(|| Uint8Array::from(v).to_vec())
}

impl Mail {
    /// Ask the page's store. It may take its time.
    async fn book(&self, method: &str, args: [JsValue; 3]) -> Result<JsValue> {
        let f: Function = Reflect::get(&self.0.book, &method.into())
            .ok()
            .and_then(|f| f.dyn_into().ok())
            .context(LOST)?;
        let [a, b, c] = args;
        let answer = f
            .call3(&self.0.book, &a, &b, &c)
            .map_err(|_| anyhow::anyhow!(LOST))?;
        JsFuture::from(Promise::resolve(&answer))
            .await
            .map_err(|_| anyhow::anyhow!(LOST))
    }
    async fn commit(
        &self,
        what: serde_json::Value,
        lines: Option<&Lines>,
        bytes: Option<&[u8]>,
    ) -> Result<()> {
        let array = |b: &[u8]| JsValue::from(Uint8Array::from(b));
        let lines = lines.map(|l| l.save()).transpose()?;
        let args = [
            json(what),
            lines.map_or(JsValue::UNDEFINED, |l| array(&l)),
            bytes.map_or(JsValue::UNDEFINED, array),
        ];
        self.book("commit", args).await.map(drop)
    }
    /// Change the lines and save that together with `what` it means.
    async fn change<T>(
        &self,
        what: serde_json::Value,
        f: impl FnOnce(&mut Lines) -> Result<T>,
    ) -> Result<T> {
        let mut lines = self.0.lines.lock().await;
        let mut next = lines.clone();
        let out = f(&mut next)?;
        self.commit(what, Some(&next), None).await?;
        *lines = next;
        Ok(out)
    }
    fn may(&self, shared: &Shared, id: EndpointId) -> bool {
        shared.saved.borrow().contains(&id) && self.0.friends.borrow().contains(&id)
    }
    /// Whether `id` may write in groups: one nobody here knows, or one that may
    /// write here anyway. Not one this person turned messages off for.
    fn fellow(&self, shared: &Shared, id: EndpointId) -> bool {
        !shared.saved.borrow().contains(&id) || self.0.friends.borrow().contains(&id)
    }
    /// Whether these are in one group with this phone.
    async fn together(&self, a: &str, b: &str) -> Result<bool> {
        let found = self
            .book("together", [a.into(), b.into(), JsValue::NULL])
            .await?;
        Ok(found.is_truthy())
    }
    async fn told(&self, device: &str, group: &str, turn: u32) -> Result<()> {
        let what = json!({"do": "told", "device": device, "group": group, "turn": turn});
        self.commit(what, None, None).await
    }
    /// What waits for `device` after the one at `after`. With `wait`, a voice
    /// note that is being spoken to it is waited for.
    async fn next(&self, device: &str, after: f64, wait: bool) -> Result<Option<Next>> {
        let found = self
            .book("next", [device.into(), after.into(), wait.into()])
            .await?;
        if found.is_null() || found.is_undefined() {
            return Ok(None);
        }
        let text = Reflect::get(&found, &"item".into())
            .ok()
            .and_then(|v| v.as_string())
            .context("Not a message")?;
        let item: Item = serde_json::from_str(&text)?;
        let bytes = bytes_at(&found, "bytes").unwrap_or_default();
        let id = unhex(&item.id)?;
        let mut content = Content {
            kind: item.kind,
            id,
            at: item.at,
            re: item.re.as_deref().map(unhex).transpose()?,
            text: item.text,
            files: None,
            voice: None,
            change: item.change.map(Change::from),
            left: item.left,
            group: (item.group.as_deref())
                .map(|g| unhex(g.strip_prefix("g:").unwrap_or(g)))
                .transpose()?,
        };
        if let Some(f) = item.files {
            content.files = Some(Files {
                transfer: unhex(&f.transfer)?,
                to: unhex(&f.to)?,
                name: f.name,
                count: f.count,
                total: f.total,
                preview: bytes,
            });
        } else if let Some(v) = item.voice {
            content.voice = Some(Voice {
                note: unhex(&v.note)?,
                part: v.part,
                last: v.last,
                ms: v.ms,
                bytes,
            });
        }
        let sealed = bytes_at(&found, "sealed")
            .map(|b| postcard::from_bytes(&b))
            .transpose()?;
        Ok(Some(Next {
            seq: item.seq,
            id,
            name: item.id,
            content,
            sealed,
            list: item.list,
        }))
    }
    async fn mark(&self, device: &str, next: &Next, state: &str, why: &str) -> Result<()> {
        let what =
            json!({"do": "mark", "device": device, "id": next.name, "state": state, "why": why});
        self.commit(what, None, None).await
    }
    /// Seal it, unless it was already. `None` without a line to `device`.
    async fn seal(&self, device: &str, next: &Next) -> Result<Option<Sealed>> {
        if let Some(sealed) = &next.sealed {
            return Ok(Some(sealed.clone()));
        }
        let mut lines = self.0.lines.lock().await;
        let mut changed = lines.clone();
        let Some(sealed) = changed.seal(device, &next.content.encode()?)? else {
            return Ok(None);
        };
        let what = json!({"do": "seal", "device": device, "id": next.name, "line": sealed.line});
        let bytes = postcard::to_stdvec(&sealed)?;
        self.commit(what, Some(&changed), Some(&bytes)).await?;
        *lines = changed;
        Ok(Some(sealed))
    }
    /// `false` when the computer gives no keys.
    async fn start_line(&self, device: &str, c: &Connection) -> Result<bool> {
        let Answer::Keys { identity, one_time } = ask(c, &Ask::Keys).await? else {
            return Ok(false);
        };
        self.change(json!({"do": "lines"}), |l| {
            l.start(device, identity, one_time)
        })
        .await?;
        Ok(true)
    }
    /// Give the computer at `c` everything that waits for it, oldest first.
    async fn drain(&self, shared: &Shared, device: &str, c: &Connection) -> Result<End> {
        // One new line serves every message whose own does not work, and each
        // is sealed again only once.
        let (mut started, mut again, mut able) = (false, None, None);
        loop {
            if !self.fellow(shared, c.remote_id()) {
                return Ok(End::Done);
            }
            let next = tokio::select! {
                next = self.next(device, 0., true) => next?,
                _ = c.closed() => return Ok(End::Away),
            };
            let Some(mut next) = next else {
                return Ok(End::Done);
            };
            if next.content.group.is_none() && !self.may(shared, c.remote_id()) {
                return Ok(End::Done);
            }
            if let (Some(group), Some(list)) = (&next.content.group, &next.list) {
                if let Some(end) = self
                    .bring(shared, device, c, &key(group), list, &next)
                    .await?
                {
                    return Ok(end);
                }
                continue;
            }
            // Sealed, it stays what it is. Whoever has groups has changes.
            if let Some(change) = &next.content.change
                && next.sealed.is_none()
                && next.content.group.is_none()
            {
                let what = match able {
                    Some(what) => what,
                    None => match ask(c, &Ask::Can).await? {
                        Answer::Can { what } => what,
                        _ => 0,
                    },
                };
                able = Some(what);
                if what & msg::CHANGES == 0 {
                    let Some(text) = change.plain() else {
                        self.mark(device, &next, "unable", "away").await?;
                        continue;
                    };
                    next.content.kind = Content::TEXT;
                    next.content.text = text;
                    next.content.change = None;
                }
            }
            let Some(sealed) = self.seal(device, &next).await? else {
                ensure!(!started, "No line to this computer");
                started = true;
                if !self.start_line(device, c).await? {
                    return Ok(End::Stuck("refused"));
                }
                continue;
            };
            let line = sealed.line.clone();
            let take = Ask::Take {
                id: next.id,
                sealed,
            };
            match ask(c, &take).await? {
                Answer::Kept => self.mark(device, &next, "delivered", "away").await?,
                Answer::Unreadable => {
                    ensure!(again != Some(next.id), "This computer cannot open messages");
                    again = Some(next.id);
                    let what = json!({"do": "unseal", "device": device, "line": line});
                    self.change(what, |l| {
                        l.drop_line(device, &line);
                        Ok(())
                    })
                    .await?;
                    if !started {
                        started = true;
                        if !self.start_line(device, c).await? {
                            return Ok(End::Stuck("refused"));
                        }
                    }
                }
                Answer::Out => self.mark(device, &next, "out", "away").await?,
                _ => return Ok(End::Stuck("refused")),
            }
        }
    }
    /// Give a device the list of a group before what was written in it. With an
    /// end, nothing more can go now.
    async fn bring(
        &self,
        shared: &Shared,
        device: &str,
        c: &Connection,
        group: &str,
        list: &Kept,
        next: &Next,
    ) -> Result<Option<End>> {
        let signed = list.signed()?;
        match ask(c, &Ask::Group { signed }).await? {
            Answer::Kept => self.told(device, group, list.turn).await?,
            // Not in it any more, by a newer list than this one.
            Answer::Out => {
                let what = json!({"do": "shut", "device": device, "group": group});
                self.commit(what, None, None).await?;
            }
            Answer::Group { signed } => {
                let newer =
                    (signed.open()).is_some_and(|l| key(&l.id()) == group && l.turn > list.turn);
                if !newer {
                    return Ok(Some(End::Stuck("refused")));
                }
                self.take_list(shared, c.remote_id(), signed).await?;
            }
            // An older Bloop refuses this too, but not what it knows.
            _ => match ask(c, &Ask::Read { ids: vec![] }).await? {
                Answer::Kept => match ask(c, &Ask::Can).await? {
                    Answer::Can { what } if what & msg::GROUPS != 0 => {
                        return Ok(Some(End::Stuck("refused")));
                    }
                    _ => self.mark(device, next, "unable", "away").await?,
                },
                _ => return Ok(Some(End::Stuck("refused"))),
            },
        }
        Ok(None)
    }
    /// Somebody brought the list of a group.
    async fn take_list(&self, shared: &Shared, peer: EndpointId, signed: Signed) -> Result<Answer> {
        let Some(list) = signed.open().filter(|_| self.fellow(shared, peer)) else {
            return Ok(Answer::Refused);
        };
        let (group, me) = (key(&list.id()), *shared.endpoint.id().as_bytes());
        let here = self
            .book(
                "group",
                [group.as_str().into(), JsValue::NULL, JsValue::NULL],
            )
            .await?;
        let here: Option<Kept> = (here.as_string())
            .map(|text| serde_json::from_str(&text))
            .transpose()?;
        let maker = EndpointId::from_bytes(&list.maker)?;
        match here {
            Some(kept) if kept.turn > list.turn => {
                let signed = kept.signed()?;
                let named = |l: List| l.place(peer.as_bytes()).is_some();
                return Ok(match signed.open().is_some_and(named) {
                    true => Answer::Group { signed },
                    false => Answer::Out,
                });
            }
            Some(kept) if kept.turn == list.turn => {}
            // In a new group only by somebody who may write here.
            None if !self.may(shared, maker) || list.place(&me).is_none() => {
                return Ok(Answer::Refused);
            }
            _ => {
                let people: Vec<_> = (list.people.iter())
                    .map(|m| {
                        let devices: Vec<_> = m.devices.iter().map(|d| hex(d)).collect();
                        json!({"name": m.name, "since": m.since, "devices": devices})
                    })
                    .collect();
                let what = json!({
                    "do": "join", "group": group, "me": hex(&me), "name": list.name,
                    "people": people, "kept": Kept::of(&signed, list.turn),
                });
                self.commit(what, None, None).await?;
            }
        }
        self.told(&peer.to_string(), &group, list.turn).await?;
        Ok(Answer::Kept)
    }
    /// The first message after `after` that can go as a note.
    async fn for_note(&self, device: &str, after: &mut f64) -> Result<Option<Next>> {
        loop {
            let Some(next) = self.next(device, *after, false).await? else {
                return Ok(None);
            };
            // The offer of the files said all of it already.
            if next.content.kind == Content::FILES && next.sealed.is_none() {
                *after = next.seq;
                self.mark(device, &next, "noted", "away").await?;
                continue;
            }
            // Sealed, it may have arrived with only the answer lost. A note
            // would then be a second one. And nobody can write down a voice.
            let why = if next.sealed.is_some()
                || next.content.kind != Content::TEXT
                || next.content.group.is_some()
            {
                "off"
            } else if next.content.text.chars().count() > Note::TEXT {
                "too-long"
            } else {
                return Ok(Some(next));
            };
            *after = next.seq;
            self.mark(device, &next, "waiting", why).await?;
        }
    }
    /// Hand over one message as a note. `None` means there may be more.
    async fn note(&self, device: &str, c: &Connection, after: &mut f64) -> Result<Option<End>> {
        let over = |after: f64| match after {
            0. => End::Done,
            _ => End::Stuck("away"),
        };
        let Some(next) = self.for_note(device, after).await? else {
            return Ok(Some(over(*after)));
        };
        let Ok((mut s, mut r)) = c.open_bi().await else {
            return Ok(Some(End::Away));
        };
        // From here on it may arrive, whatever happens to this side.
        self.mark(device, &next, "noting", "away").await?;
        let answer = timeout(NOTE_ANSWER, async {
            messages::send(&mut s, &Note::quick(&next.content.text)).await?;
            s.finish()?;
            anyhow::Ok(r.read_u8().await?)
        })
        .await;
        let (state, why, end) = match answer {
            Ok(Ok(TAKEN)) => ("noted", "away", None),
            // Not kept, so it can be tried again.
            Ok(Ok(_)) => ("waiting", "refused", Some(End::Stuck("refused"))),
            _ => ("unsure", "away", Some(End::Away)),
        };
        self.mark(device, &next, state, why).await?;
        if end.is_some() {
            return Ok(end);
        }
        match self.for_note(device, after).await? {
            Some(_) => Ok(None),
            None => Ok(Some(over(*after))),
        }
    }

    /// Answer what a computer asks on [`MSG_ALPN`] until it is done.
    pub(super) async fn take(&self, shared: &Shared, c: &Connection) -> Result<()> {
        while let Ok(Ok((mut s, mut r))) = timeout(IDLE, c.accept_bi()).await {
            let ask = timeout(ANSWER, msg::take::<Ask>(&mut r)).await??;
            let answer = self.answer(shared, c.remote_id(), ask).await?;
            msg::put(&mut s, &answer).await?;
        }
        Ok(())
    }
    async fn answer(&self, shared: &Shared, from: EndpointId, ask: Option<Ask>) -> Result<Answer> {
        let device = from.to_string();
        // Who only shares a group may write there, and nothing else. A list
        // speaks for itself.
        let allowed = match &ask {
            Some(Ask::Group { .. }) => true,
            _ if self.may(shared, from) => true,
            Some(
                Ask::Can | Ask::Keys | Ask::Take { .. } | Ask::Carry { .. } | Ask::TypingIn { .. },
            ) => self.fellow(shared, from) && self.together(&device, &device).await?,
            _ => false,
        };
        if !allowed {
            return Ok(Answer::Refused);
        }
        Ok(match ask {
            Some(Ask::Group { signed }) => self.take_list(shared, from, signed).await?,
            Some(Ask::TypingIn { group }) => {
                let what = json!({"do": "typing", "device": key(&group), "who": device});
                self.commit(what, None, None).await?;
                Answer::Kept
            }
            // What somebody of the same group left with another one.
            Some(Ask::Carry { from, id, sealed }) => {
                let author = EndpointId::from_bytes(&from)?;
                let name = author.to_string();
                if !self.fellow(shared, author) || !self.together(&device, &name).await? {
                    return Ok(Answer::Refused);
                }
                self.keep(shared, author, id, &sealed, true).await?
            }
            Some(Ask::Keys) => {
                let (identity, one_time) = self
                    .change(json!({"do": "lines"}), Lines::give_keys)
                    .await?;
                Answer::Keys { identity, one_time }
            }
            Some(Ask::Take { id, sealed }) => self.keep(shared, from, id, &sealed, false).await?,
            Some(Ask::Typing) => {
                self.commit(json!({"do": "typing", "device": device}), None, None)
                    .await?;
                Answer::Kept
            }
            Some(Ask::Read { ids }) => {
                let ids: Vec<_> = ids.iter().take(msg::READS).map(|id| hex(id)).collect();
                let what = json!({"do": "read", "device": device, "ids": ids});
                self.commit(what, None, None).await?;
                Answer::Kept
            }
            Some(Ask::Can) => Answer::Can {
                what: msg::CHANGES | msg::GROUPS,
            },
            // A phone holds nothing for anyone and rings nobody.
            _ => Answer::Refused,
        })
    }
    /// Open and keep a message. When this returns `Kept`, the browser has it.
    async fn keep(
        &self,
        shared: &Shared,
        from: EndpointId,
        id: MessageId,
        sealed: &Sealed,
        carried: bool,
    ) -> Result<Answer> {
        let device = &from.to_string();
        let mut lines = self.0.lines.lock().await;
        let name = hex(&id);
        let here = self
            .book("has", [device.into(), name.as_str().into(), JsValue::NULL])
            .await?;
        if here.is_truthy() {
            return Ok(Answer::Kept);
        }
        let mut next = lines.clone();
        // Only its author can begin a line.
        if carried && !next.has(device, &sealed.line) {
            return Ok(Answer::Unreadable);
        }
        let Some(text) = next.open(device, sealed)? else {
            return Ok(Answer::Unreadable);
        };
        let content = (Content::decode(&text).filter(|c| c.id == id)).context("Not a message")?;
        let group = content.group.as_ref().map(key);
        let belongs = match &group {
            Some(group) => {
                let in_it = [group.as_str().into(), device.as_str().into(), JsValue::NULL];
                self.book("writes", in_it).await?.is_truthy()
            }
            None => !carried && self.may(shared, from),
        };
        if !belongs {
            return Ok(Answer::Out);
        }
        let me = shared.endpoint.id();
        let files = content.files.as_ref().map(|f| FilesView {
            transfer: hex(&f.transfer),
            to: hex(&f.to),
            here: f.to == *me.as_bytes(),
            name: f.name.clone(),
            count: f.count,
            total: f.total,
        });
        let voice = content.voice.as_ref().map(|v| VoiceView {
            note: hex(&v.note),
            part: v.part,
            last: v.last,
            ms: v.ms,
        });
        let bytes = match (&content.files, &content.voice) {
            (Some(f), _) => Some(&f.preview[..]),
            (_, Some(v)) => Some(&v.bytes[..]),
            _ => None,
        };
        let what = json!({
            "do": "take", "device": device, "id": name, "kind": content.kind,
            "re": content.re.map(|id| hex(&id)), "text": content.text,
            "files": files, "voice": voice,
            "change": content.change.clone().map(ChangeView::from),
            "group": group, "left": content.left,
        });
        self.commit(what, Some(&next), bytes.filter(|b| !b.is_empty()))
            .await?;
        *lines = next;
        Ok(Answer::Kept)
    }
}

/// How a try ended.
enum End {
    Done,
    /// Nobody was there, or the connection broke.
    Away,
    /// It answered, and will not take them for now.
    Stuck(&'static str),
}
async fn ask(c: &Connection, ask: &Ask) -> Result<Answer> {
    timeout(ANSWER, async {
        let (mut s, mut r) = c.open_bi().await?;
        msg::put(&mut s, ask).await?;
        Ok(msg::take(&mut r).await?.unwrap_or(Answer::Refused))
    })
    .await?
}
/// The computer is there, and its Bloop knows nothing that was asked for.
pub(super) fn speaks_neither(e: &ConnectError) -> bool {
    // TLS alert 120, "no application protocol".
    let none = TransportErrorCode::crypto(120);
    let broken = match e {
        ConnectError::Connection { source, .. } => source,
        ConnectError::Connecting {
            source: ConnectingError::ConnectionError { source, .. },
            ..
        } => source,
        _ => return false,
    };
    matches!(broken, ConnectionError::ConnectionClosed(c) if c.error_code == none)
}

#[wasm_bindgen]
impl Engine {
    /// Take everything that waits for a computer there. Says how it ended:
    /// "done", "away", or why the computer does not take it.
    pub async fn hand_over(&self, route: &str) -> Js<String> {
        let end = self.hand(route).await.map_err(js)?;
        Ok(match end {
            End::Done => "done",
            End::Away => "away",
            End::Stuck(why) => why,
        }
        .into())
    }
    /// Tell a computer how to ring this phone when something waits, or with an
    /// empty `endpoint` to stop. Resolves with whether it will.
    pub async fn wake_me(
        &self,
        route: &str,
        endpoint: &str,
        public: Vec<u8>,
        private: Vec<u8>,
    ) -> Js<bool> {
        async {
            let push = match endpoint {
                "" => None,
                _ => Some(Push {
                    endpoint: endpoint.into(),
                    public,
                    private: (private.try_into()).map_err(|_| anyhow::anyhow!("Not a key"))?,
                }),
            };
            let c = self.call(route, false).await?;
            let said = ask(&c, &Ask::Wake { push }).await;
            c.close(0u32.into(), b"");
            Ok(said? == Answer::Kept)
        }
        .await
        .map_err(js)
    }
}
impl Engine {
    /// Connect to a computer for messages, or for notes if it has none.
    async fn call(&self, route: &str, or_note: bool) -> Result<Connection> {
        let to = self.0.route(route)?;
        let others = match or_note {
            true => vec![NOTE_ALPN.to_vec()],
            false => vec![],
        };
        let opts = ConnectOptions::new().with_additional_alpns(others);
        let dial = async {
            anyhow::Ok(
                (self.0.endpoint.connect_with_opts(to, MSG_ALPN, opts))
                    .await?
                    .await
                    .map_err(ConnectError::from)?,
            )
        };
        timeout(Duration::from_secs(15), dial).await?
    }
    async fn hand(&self, route: &str) -> Result<End> {
        let mail = (self.0.mail.as_ref()).context("Messages are off.")?;
        let id = parse_device(route)?.id;
        let device = id.to_string();
        let mut after = 0.;
        let end = loop {
            if !mail.fellow(&self.0, id) {
                return Ok(End::Done);
            }
            let c = match self.call(route, true).await {
                Ok(c) => c,
                Err(e) if e.downcast_ref().is_some_and(speaks_neither) => {
                    break End::Stuck("too-old");
                }
                Err(_) => return Ok(End::Away),
            };
            // One connection carries many messages, or one note.
            let end = match c.alpn() == MSG_ALPN {
                true => mail.drain(&self.0, &device, &c).await.map(Some),
                false => mail.note(&device, &c, &mut after).await,
            };
            c.close(0u32.into(), b"");
            match end {
                Ok(Some(end)) => break end,
                Ok(None) => {}
                Err(e) if e.to_string() == LOST => return Err(e),
                // It broke off. Whatever was asked last, asking again is
                // harmless.
                Err(_) => break End::Away,
            }
        };
        if let End::Stuck(why) = end
            && why != "away"
        {
            let what = json!({"do": "hold", "device": device, "why": why});
            mail.commit(what, None, None).await?;
        }
        Ok(end)
    }
}
