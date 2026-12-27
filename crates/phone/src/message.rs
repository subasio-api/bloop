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
    lines::Lines,
    msg::{self, Answer, Ask, Content, Files, MessageId, Push, Voice},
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
        let (mut started, mut again) = (false, None);
        loop {
            if !self.may(shared, c.remote_id()) {
                return Ok(End::Done);
            }
            let next = tokio::select! {
                next = self.next(device, 0., true) => next?,
                _ = c.closed() => return Ok(End::Away),
            };
            let Some(next) = next else {
                return Ok(End::Done);
            };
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
                _ => return Ok(End::Stuck("refused")),
            }
        }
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
            let why = if next.sealed.is_some() || next.content.kind != Content::TEXT {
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
        if !self.may(shared, from) {
            return Ok(Answer::Refused);
        }
        let device = from.to_string();
        Ok(match ask {
            Some(Ask::Keys) => {
                let (identity, one_time) = self
                    .change(json!({"do": "lines"}), Lines::give_keys)
                    .await?;
                Answer::Keys { identity, one_time }
            }
            Some(Ask::Take { id, sealed }) => self.keep(shared, &device, id, &sealed).await?,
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
            // A phone holds nothing for anyone and rings nobody. It cannot
            // tell whose other computer brings something, so it waits for the
            // author.
            _ => Answer::Refused,
        })
    }
    /// Open and keep a message. When this returns `Kept`, the browser has it.
    async fn keep(
        &self,
        shared: &Shared,
        device: &str,
        id: MessageId,
        sealed: &Sealed,
    ) -> Result<Answer> {
        let mut lines = self.0.lines.lock().await;
        let name = hex(&id);
        let here = self
            .book("has", [device.into(), name.as_str().into(), JsValue::NULL])
            .await?;
        if here.is_truthy() {
            return Ok(Answer::Kept);
        }
        let mut next = lines.clone();
        let Some(text) = next.open(device, sealed)? else {
            return Ok(Answer::Unreadable);
        };
        let content = (Content::decode(&text).filter(|c| c.id == id)).context("Not a message")?;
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
            if !mail.may(&self.0, id) {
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
