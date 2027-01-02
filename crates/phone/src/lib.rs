//! Bloop inside a phone's browser. The phone is an ordinary paired device with
//! its own identity: it speaks `bloop/1`, so a computer or another phone needs
//! nothing special to send to it or receive from it.
#![cfg(all(target_family = "wasm", target_os = "unknown"))]
mod call;
mod glass;
mod message;
mod reach;
mod receive;
mod send;

use anyhow::{Context, Result, ensure};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, SecretKey, TransportAddr,
    endpoint::{Connection, ConnectionError, QuicTransportConfig},
};
use js_sys::{Function, Uint8Array};
use n0_future::time::{Duration, Instant, sleep, timeout};
use protocol::{
    ALPN, DIRECT_ALPN, Home, MIN_PEER_RELEASE, NOTE_ALPN, Note, OWN_HOME_WAIT, PRESENCE_ALPN,
    bloop_relays, browser_address, browser_endpoint, browser_relays, device_code,
    direct::{Direct, Inlet},
    first_home, is_bloop_relay,
    messages::{self, BUSY, CANCELED, FAILED},
    note::{REFUSED, TAKEN, check_input, is_id},
    outdated_peer,
    pairing::{Me, PAIR_ALPN, PairCode, Paired, answer, put, take},
    parse_device, settle_home,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::{oneshot, watch};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

type Js<T> = std::result::Result<T, JsError>;
fn js(e: anyhow::Error) -> JsError {
    JsError::new(&e.to_string())
}
fn json(value: serde_json::Value) -> JsValue {
    JsValue::from_str(&value.to_string())
}

/// What the page can still tell a running transfer.
#[derive(Clone, Copy, PartialEq)]
enum Wish {
    Run,
    Accept,
    Decline,
    Cancel,
}
/// An endpoint waiting on the relays of `home`, with a fresh direct channel.
/// `mail` offers messages as well; without it every device that brings one is
/// refused before a byte is read.
async fn open_endpoint(secret: &[u8; 32], home: Home, mail: bool) -> Result<(Endpoint, Direct)> {
    let direct = Direct::default();
    let mut alpns = vec![
        PRESENCE_ALPN.to_vec(),
        ALPN.to_vec(),
        NOTE_ALPN.to_vec(),
        DIRECT_ALPN.to_vec(),
    ];
    if mail {
        // First, so a computer that offers both brings messages and not notes.
        alpns.insert(0, protocol::MSG_ALPN.to_vec());
    }
    let endpoint = browser_endpoint(home)
        .secret_key(SecretKey::from_bytes(secret))
        .add_custom_transport(Arc::new(direct.clone()))
        .alpns(alpns)
        .transport_config(
            QuicTransportConfig::builder()
                .stream_receive_window((8u32 << 20).into())
                .receive_window((16u32 << 20).into())
                .send_window(ON_THE_WAY)
                .congestion_controller_factory(Arc::new(protocol::steady::SteadyConfig))
                .packet_threshold(protocol::steady::OVERTAKES)
                .time_threshold(protocol::steady::LATE)
                .build(),
        )
        .bind()
        .await?;
    Ok((endpoint, direct))
}
struct Shared {
    endpoint: Endpoint,
    direct: Direct,
    /// The relay this phone waits on, chosen once at start.
    home: Home,
    /// Called with one JSON string per change.
    tell: Function,
    /// `(transfer, file, name) -> sink`, where a sink has `write` and `close`.
    store: Function,
    /// `(device, offer) -> answer`: the page's end of a direct channel that
    /// another phone asks for. Only browsers can make one.
    joins: RefCell<Option<Function>>,
    saved: RefCell<Vec<EndpointId>>,
    wishes: RefCell<HashMap<String, watch::Sender<Wish>>>,
    partial: RefCell<HashMap<String, receive::Partial>>,
    /// Connections that carry files right now.
    carrying: RefCell<Vec<Connection>>,
    /// When a direct channel to a device was last asked for.
    opening: RefCell<HashMap<EndpointId, Instant>>,
    /// Whether the last relay connection to a device went through one of the
    /// owner's own relays. Only for showing; it decides nothing.
    via: RefCell<HashMap<EndpointId, bool>>,
    /// The release each saved computer said after its last offer, for this
    /// session only. Bounded by the saved computers.
    heard: RefCell<HashMap<EndpointId, String>>,
    /// The messages, while they are on.
    mail: Option<message::Mail>,
    /// The open line to each computer the page looks after with Bloop Reach.
    reaching: RefCell<HashMap<EndpointId, Connection>>,
    /// Dropped to stop the one `follow` there is.
    following: RefCell<Option<oneshot::Sender<()>>>,
}
/// Connections closed with this are dialed again, and files continue.
const AGAIN: u32 = 1;
/// The most a phone sends before it is confirmed. A browser's channel sends
/// again whatever got lost, and after a burst that overran the other end it does
/// so for many seconds, a few packets at a time.
const ON_THE_WAY: u64 = 512 << 10;
/// How long files wait for a direct channel that is being set up. The relays
/// are slow, and a file on them would hold up the setup itself.
const PATIENCE: Duration = Duration::from_secs(10);
impl Shared {
    /// The way to this device changed. Files let go and continue on the best one.
    fn switch(&self, id: EndpointId) {
        self.carrying.borrow_mut().retain(|c| {
            if c.remote_id() == id {
                hang_up(c, AGAIN, "interrupted");
            }
            c.close_reason().is_none()
        });
    }
    /// Wait for a direct channel, but only while one is on its way.
    async fn settle(&self, id: EndpointId) {
        while self.direct.route(id).is_none()
            && self
                .opening
                .borrow()
                .get(&id)
                .is_some_and(|at| at.elapsed() < PATIENCE)
        {
            sleep(Duration::from_millis(100)).await;
        }
    }
    /// Is there a better way to this device than the one `c` uses?
    fn outdated(&self, c: &Connection) -> bool {
        !is_direct(c) && self.direct.route(c.remote_id()).is_some()
    }
    /// Remember the release a saved computer said, and say why its offer is
    /// turned away when that release is below the minimum. Nothing said is
    /// never judged (v0.4.2 says nothing).
    fn hear(&self, id: EndpointId, said: Option<&str>) -> Option<String> {
        if let Some(r) = said {
            self.heard.borrow_mut().insert(id, r.to_owned());
        }
        outdated_peer(said, MIN_PEER_RELEASE)
    }
    /// Why sending to this computer is refused: it said an outdated release
    /// in this session. What was heard is let go with the refusal, so once the
    /// computer is updated "Try again" goes through; the phone only learns a
    /// computer's release from its offers.
    fn refuse_send(&self, id: EndpointId) -> Option<String> {
        let said = self.heard.borrow().get(&id).cloned();
        let why = outdated_peer(said.as_deref(), MIN_PEER_RELEASE)?;
        self.heard.borrow_mut().remove(&id);
        Some(why)
    }
    fn tell(&self, value: serde_json::Value) {
        let _ = self.tell.call1(&JsValue::NULL, &json(value));
    }
    /// Tell the page, and read its answer: only a literal `true` is a yes, so
    /// a page built before notes existed refuses them.
    fn ask(&self, value: serde_json::Value) -> bool {
        (self.tell.call1(&JsValue::NULL, &json(value)).ok())
            .is_some_and(|v| v.as_bool() == Some(true))
    }
    fn wish(&self, id: &str) -> watch::Receiver<Wish> {
        let (sender, receiver) = watch::channel(Wish::Run);
        self.wishes.borrow_mut().insert(id.into(), sender);
        receiver
    }
    /// The saved address, every relay a Bloop device can wait on, and the direct
    /// channel if one is open.
    fn route(&self, code: &str) -> Result<EndpointAddr> {
        let mut to = parse_device(code)?;
        to.addrs.retain(|a| a.is_relay());
        let mut to = browser_address(to);
        to.addrs.extend(browser_relays());
        to.addrs.extend(self.direct.route(to.id));
        Ok(to)
    }
}
fn is_direct(c: &Connection) -> bool {
    c.paths()
        .iter()
        .any(|p| p.is_selected() && !p.remote_addr().is_relay())
}
/// Does `c` travel through one of the owner's own relays, listed when Bloop
/// was built? Never true for a relay this build does not list, so the page
/// only calls a route fast when it is.
fn is_personal(c: &Connection) -> bool {
    c.paths().iter().any(|p| {
        p.is_selected() && matches!(p.remote_addr(), TransportAddr::Relay(r) if is_bloop_relay(r))
    })
}
/// The route of `c` in the words the page shows.
fn path_kind(c: &Connection) -> &'static str {
    if is_direct(c) {
        "Direct"
    } else if is_personal(c) {
        "Personal relay"
    } else {
        "Relay"
    }
}
async fn until(wish: &mut watch::Receiver<Wish>, wanted: Wish) {
    if wish.wait_for(|w| *w == wanted).await.is_err() {
        std::future::pending::<()>().await
    }
}
fn hang_up(c: &Connection, code: u32, reason: &str) {
    let reason: String = reason.chars().take(200).collect();
    c.close(code.into(), reason.as_bytes());
}

/// How an attempt ended, seen from the other side's goodbye.
enum End {
    Canceled,
    Failed(String),
    /// Trying again is right.
    Lost,
    Busy,
}
/// A dropped stream looks like a normal end until the goodbye arrives.
async fn verdict(c: &Connection, e: anyhow::Error) -> End {
    let _ = timeout(Duration::from_millis(700), c.closed()).await;
    match c.close_reason() {
        Some(ConnectionError::ApplicationClosed(a)) => match a.error_code.into_inner() as u32 {
            CANCELED => End::Canceled,
            FAILED => End::Failed(
                String::from_utf8_lossy(&a.reason)
                    .chars()
                    .filter(|c| !c.is_control())
                    .collect(),
            ),
            BUSY => End::Busy,
            _ => End::Lost,
        },
        Some(_) => End::Lost,
        None => {
            hang_up(c, FAILED, &e.to_string());
            End::Failed(e.to_string())
        }
    }
}

#[wasm_bindgen]
pub struct Engine(Rc<Shared>);

#[wasm_bindgen]
impl Engine {
    /// A new identity. The page keeps it and passes it to `start` each time.
    pub fn identity() -> Vec<u8> {
        SecretKey::generate().to_bytes().to_vec()
    }
    /// Check a personal relay address with the desktop's rule
    /// (`protocol::personal_relay_choice`) and use it from the next start.
    /// Empty goes back to the relays this build lists. Returns the address as
    /// the page should keep it; a refused one changes nothing and says why.
    /// Only the page's own settings call this, never a computer.
    pub fn use_relay(choice: &str) -> Js<String> {
        let kept = protocol::personal_relay_choice(choice).map_err(js)?;
        protocol::use_personal_relay(&kept);
        Ok(kept)
    }
    /// The own relays the next start waits on, as addresses.
    pub fn relays() -> Vec<String> {
        bloop_relays().iter().map(ToString::to_string).collect()
    }
    pub async fn start(identity: Vec<u8>, tell: Function, store: Function) -> Js<Engine> {
        Self::start_home(identity, tell, store, false).await
    }
    /// Like `start`. `own_dropped` means the owner's relay was lost while the
    /// page ran (the desktop's `protocol::HomeWatch` rule, kept by the page):
    /// wait on the public relays straight away instead of trying it again.
    /// The identity is the same either way, so pairings are untouched.
    pub async fn start_home(
        identity: Vec<u8>,
        tell: Function,
        store: Function,
        own_dropped: bool,
    ) -> Js<Engine> {
        Self::start_with(identity, tell, store, own_dropped, None).await
    }
    /// Like `start_home`, with Bloop Message on when `mail` is given.
    pub async fn start_with(
        identity: Vec<u8>,
        tell: Function,
        store: Function,
        own_dropped: bool,
        mail: Option<message::Mail>,
    ) -> Js<Engine> {
        console_error_panic_hook::set_once();
        let secret: [u8; 32] = identity
            .try_into()
            .map_err(|_| JsError::new("Invalid identity"))?;
        // The owner's relay is the home when this build lists one, the same
        // rule as the desktop; the public relays if it does not answer in time.
        let mut home = first_home(&bloop_relays(), false);
        if own_dropped {
            home = settle_home(home, false);
        }
        let (mut endpoint, mut direct) = open_endpoint(&secret, home, mail.is_some())
            .await
            .map_err(js)?;
        if home == Home::Own {
            let reached = timeout(OWN_HOME_WAIT, endpoint.online()).await.is_ok();
            home = settle_home(home, reached);
            if home == Home::Fallback {
                endpoint.close().await;
                (endpoint, direct) = open_endpoint(&secret, home, mail.is_some())
                    .await
                    .map_err(js)?;
            }
        }
        let shared = Rc::new(Shared {
            endpoint,
            direct,
            home,
            tell,
            store,
            joins: Default::default(),
            saved: Default::default(),
            wishes: Default::default(),
            partial: Default::default(),
            carrying: Default::default(),
            opening: Default::default(),
            via: Default::default(),
            heard: Default::default(),
            mail,
            reaching: Default::default(),
            following: Default::default(),
        });
        spawn_local(listen(shared.clone()));
        Ok(Self(shared))
    }
    /// The code other devices save for this phone.
    pub fn code(&self) -> String {
        device_code(&self.0.endpoint.addr())
    }
    pub async fn online(&self) {
        self.0.endpoint.online().await
    }
    /// The relay this phone waits on: "own", "fallback" or "public".
    pub fn home(&self) -> String {
        self.0.home.as_str().into()
    }
    /// Is this phone connected to its home relay right now?
    pub fn connected(&self) -> bool {
        use iroh::Watcher as _;
        self.0
            .endpoint
            .home_relay_status()
            .get()
            .iter()
            .any(|r| r.is_connected())
    }
    /// Stop answering and close every connection. The page calls this on an
    /// engine it replaced; nothing stored by the page is touched.
    pub async fn close(&self) {
        self.0.endpoint.close().await
    }
    /// Only these devices may send files here.
    pub fn saved(&self, ids: Vec<String>) {
        *self.0.saved.borrow_mut() = ids.iter().filter_map(|id| id.parse().ok()).collect();
    }
    /// `(device, offer) -> Promise<answer>` for a phone that asks this one for a
    /// direct channel. Without it other phones stay on the relays.
    pub fn joins(&self, answer: Function) {
        *self.0.joins.borrow_mut() = Some(answer);
    }
    /// Show a code for another device to type. It ends with `Showing`.
    pub async fn show(&self, name: String) -> Js<Showing> {
        async {
            let code = PairCode::generate();
            // Anyone can work out this address; only the words are secret.
            let meeting = browser_endpoint(Home::Public)
                .secret_key(code.meeting())
                .alpns(vec![PAIR_ALPN.to_vec()])
                .bind()
                .await?;
            if timeout(Duration::from_secs(15), meeting.online())
                .await
                .is_err()
            {
                meeting.close().await;
                anyhow::bail!("Could not make a code. Check your connection and try again.");
            }
            let (ending, ended) = oneshot::channel::<()>();
            let (found, result) = oneshot::channel();
            let shared = self.0.clone();
            let text = code.to_string();
            spawn_local(async move {
                let me = || me(&shared, &name);
                let paired = tokio::select! {
                    r = answer(&meeting, &code, me) => Some(r),
                    // The page let go of it.
                    _ = ended => None,
                };
                meeting.close().await;
                if let Some(r) = paired {
                    let _ = found.send(r);
                }
            });
            anyhow::Ok(Showing {
                code: text,
                result: RefCell::new(Some(result)),
                _ending: ending,
            })
        }
        .await
        .map_err(js)
    }
    /// Enter the code another device shows. Returns `{id, name, route, phone}`.
    pub async fn pair(&self, code: &str, name: &str) -> Js<JsValue> {
        self.pair_with(code, name).await.map_err(js)
    }
    /// Ask a saved computer to join a direct channel. Returns its answer.
    pub async fn details(&self, route: &str, offer: &str) -> Js<String> {
        async {
            let mut to = self.0.route(route)?;
            // A channel that just died may still look open.
            to.addrs.retain(|a| a.is_relay());
            self.0.opening.borrow_mut().insert(to.id, Instant::now());
            let c = timeout(
                Duration::from_secs(15),
                self.0.endpoint.connect(to, DIRECT_ALPN),
            )
            .await??;
            let answer = timeout(Duration::from_secs(15), async {
                let (mut s, mut r) = c.open_bi().await?;
                put(&mut s, offer.as_bytes()).await?;
                take(&mut r).await
            })
            .await?;
            self.0
                .via
                .borrow_mut()
                .insert(c.remote_id(), is_personal(&c));
            c.close(0u32.into(), b"");
            Ok(String::from_utf8(answer?)?)
        }
        .await
        .map_err(js)
    }
    /// Use an open channel to this device. `send` puts one packet on it.
    pub fn channel(&self, id: &str, send: Function) -> Js<Channel> {
        let id: EndpointId = id.parse().map_err(|_| JsError::new("Invalid device"))?;
        let mut link = self.0.direct.attach(id);
        let inlet = link.inlet();
        let (closing, mut closed) = watch::channel(());
        self.0.opening.borrow_mut().remove(&id);
        self.0.switch(id);
        let shared = self.0.clone();
        spawn_local(async move {
            loop {
                tokio::select! {
                    packet = link.next() => match packet {
                        Some(p) => {
                            let _ = send.call1(&JsValue::NULL, &Uint8Array::from(&p[..]));
                        }
                        // A newer channel took over.
                        None => return,
                    },
                    _ = closed.changed() => break,
                }
            }
            drop(link);
            // The page opens another one at once.
            shared.opening.borrow_mut().insert(id, Instant::now());
            shared.switch(id);
        });
        Ok(Channel {
            inlet,
            _closing: closing,
        })
    }
    /// Is this device there? Answers with "Direct", "Personal relay" (one of
    /// the owner's own relays) or "Relay" (a shared public one).
    pub async fn reach(&self, route: &str) -> Js<String> {
        async {
            let to = self.0.route(route)?;
            let busy = |c: &&Connection| c.remote_id() == to.id && c.close_reason().is_none();
            let carrying = self.0.carrying.borrow().iter().find(busy).map(is_personal);
            if let Some(personal) = carrying {
                let kind = if personal { "Personal relay" } else { "Relay" };
                return Ok(kind.to_owned());
            }
            let c = timeout(
                Duration::from_secs(12),
                self.0.endpoint.connect(to, PRESENCE_ALPN),
            )
            .await??;
            let kind = path_kind(&c);
            self.0
                .via
                .borrow_mut()
                .insert(c.remote_id(), is_personal(&c));
            c.close(0u32.into(), b"presence");
            Ok(kind.to_owned())
        }
        .await
        .map_err(js)
    }
    /// How the last relay connection to this device travelled: "Personal
    /// relay", "Relay", or "" when there was none yet. Only for showing.
    pub fn via(&self, id: &str) -> String {
        let Ok(id) = id.parse::<EndpointId>() else {
            return String::new();
        };
        match self.0.via.borrow().get(&id) {
            Some(true) => "Personal relay".into(),
            Some(false) => "Relay".into(),
            None => String::new(),
        }
    }
    /// Send files. Progress arrives through `tell`.
    pub fn send(&self, id: String, route: String, files: Vec<web_sys::File>, message: String) {
        spawn_local(send::run(self.0.clone(), id, route, files, message));
    }
    /// `only` holds positions in the request's file list to take; leave it
    /// out to take every file. Unchosen files are never asked for.
    pub fn accept(&self, id: &str, only: Option<Vec<u32>>) {
        receive::want(&self.0, id, only);
        self.wish(id, Wish::Accept)
    }
    pub fn decline(&self, id: &str) {
        self.wish(id, Wish::Decline)
    }
    /// Reply to a saved computer about the transfer whose manifest id is `re`
    /// (the `transfer` a request or send reported). Resolves once the
    /// computer kept it; otherwise fails with a reason the page can show.
    /// Replies travel on their own connection under `NOTE_ALPN`, so a
    /// v0.4.2 computer refuses the handshake and transfers are untouched.
    pub async fn reply(&self, route: &str, re: &str, text: &str) -> Js<()> {
        self.reply_with(route, re, text).await.map_err(js)
    }
    /// Send a quick note, about no transfer, to a saved computer. Same
    /// connection, limits and answer as `reply`.
    pub async fn note(&self, route: &str, text: &str) -> Js<()> {
        self.note_with(route, text).await.map_err(js)
    }
    pub fn cancel(&self, id: &str) {
        self.wish(id, Wish::Cancel)
    }
}
impl Engine {
    async fn note_with(&self, route: &str, text: &str) -> Result<()> {
        let text = check_input(text).map_err(anyhow::Error::msg)?;
        self.deliver(route, Note::quick(&text)).await
    }
    fn wish(&self, id: &str, wish: Wish) {
        if let Some(sender) = self.0.wishes.borrow().get(id) {
            sender.send_replace(wish);
        }
    }
    async fn reply_with(&self, route: &str, re: &str, text: &str) -> Result<()> {
        const NOT_A_TRANSFER: &str = "Replies need a transfer with another device.";
        ensure!(is_id(re), NOT_A_TRANSFER);
        // Never cut short silently: the page says how long a reply may be.
        let text = check_input(text).map_err(anyhow::Error::msg)?;
        self.deliver(route, Note::reply(re, &text)).await
    }
    /// Sends one checked note to a saved computer and waits for its answer.
    async fn deliver(&self, route: &str, note: Note) -> Result<()> {
        let to = self.0.route(route)?;
        ensure!(
            self.0.saved.borrow().contains(&to.id),
            "This phone is not connected to that device"
        );
        let c = timeout(
            Duration::from_secs(15),
            self.0.endpoint.connect(to, NOTE_ALPN),
        )
        .await
        .ok()
        .and_then(|c| c.ok())
        .context(
            "Not delivered. The other device is unreachable, or its Bloop is too old for replies.",
        )?;
        let answer = timeout(Duration::from_secs(20), async {
            let (mut s, mut r) = c.open_bi().await?;
            messages::send(&mut s, &note).await?;
            s.finish()?;
            anyhow::Ok(r.read_u8().await?)
        })
        .await;
        c.close(0u32.into(), b"");
        match answer {
            Ok(Ok(TAKEN)) => Ok(()),
            Ok(Ok(_)) => anyhow::bail!(
                "The other device did not keep it. It may be busy, or no longer have this transfer."
            ),
            _ => anyhow::bail!("Not delivered. Try again."),
        }
    }
    async fn pair_with(&self, code: &str, name: &str) -> Result<JsValue> {
        let code = PairCode::parse(code)?;
        let mut to = EndpointAddr::new(code.meeting().public());
        to.addrs.extend(browser_relays());
        // A throwaway endpoint, so our identity stays private until the proof.
        let meeting = browser_endpoint(Home::Public)
            .alpns(vec![PAIR_ALPN.to_vec()])
            .bind()
            .await?;
        let since = Instant::now();
        let c = loop {
            let dial = meeting.connect(to.clone(), PAIR_ALPN);
            match timeout(Duration::from_secs(10), dial).await {
                Ok(Ok(c)) => break Ok(c),
                _ if since.elapsed() > Duration::from_secs(30) => {
                    break Err(anyhow::anyhow!(
                        "No device is showing that code. Check the number, and that the code is still on its screen."
                    ));
                }
                _ => sleep(Duration::from_secs(1)).await,
            }
        };
        let result = async {
            let c = c?;
            // The card carries our relay, so the computer can find us later.
            let _ = timeout(Duration::from_secs(5), self.0.endpoint.online()).await;
            let me = me(&self.0, name);
            let paired = timeout(Duration::from_secs(20), me.join(&c, &code)).await;
            c.close(0u32.into(), b"done");
            paired.context("The other device stopped answering. Try again.")?
        }
        .await;
        meeting.close().await;
        Ok(found(result?))
    }
}
/// What this phone tells a device it pairs with.
fn me<'a>(shared: &'a Shared, name: &'a str) -> Me<'a> {
    Me {
        secret: shared.endpoint.secret_key(),
        route: device_code(&shared.endpoint.addr()),
        name,
        phone: true,
    }
}
/// A paired device as the page keeps it.
fn found(paired: Paired) -> JsValue {
    json(serde_json::json!({
        "id": paired.id.to_string(),
        "name": paired.name,
        "route": paired.route,
        "phone": paired.phone,
    }))
}
/// A code on screen. Freeing it ends the code.
#[wasm_bindgen]
pub struct Showing {
    code: String,
    result: RefCell<Option<oneshot::Receiver<Result<Paired>>>>,
    _ending: oneshot::Sender<()>,
}
#[wasm_bindgen]
impl Showing {
    pub fn code(&self) -> String {
        self.code.clone()
    }
    /// Resolves with the device that typed the code, as `pair` does. Once.
    pub fn wait(&self) -> js_sys::Promise {
        let result = self.result.borrow_mut().take();
        wasm_bindgen_futures::future_to_promise(async move {
            let result = match result {
                Some(r) => r.await.context("Pairing stopped."),
                None => Err(anyhow::anyhow!("Pairing stopped.")),
            };
            match result.and_then(|r| r) {
                Ok(paired) => Ok(found(paired)),
                Err(e) => Err(js(e).into()),
            }
        })
    }
}
/// The page's end of a direct channel. Freeing it closes the route.
#[wasm_bindgen]
pub struct Channel {
    inlet: Inlet,
    _closing: watch::Sender<()>,
}
#[wasm_bindgen]
impl Channel {
    pub fn received(&self, packet: Vec<u8>) {
        self.inlet.received(packet)
    }
}

/// Answer computers that look for this phone or send to it.
async fn listen(shared: Rc<Shared>) {
    while let Some(incoming) = shared.endpoint.accept().await {
        let shared = shared.clone();
        spawn_local(async move {
            let Ok(c) = incoming.await else { return };
            if c.alpn() == PRESENCE_ALPN {
                if ensure_saved(&shared, &c).is_ok() {
                    // Another phone woke up. The page may open a channel now.
                    let from = c.remote_id().to_string();
                    shared.tell(serde_json::json!({"state": "Here", "from": from}));
                }
                let _ = timeout(Duration::from_secs(5), c.closed()).await;
            } else if c.alpn() == DIRECT_ALPN {
                let _ = join(&shared, &c).await;
                hang_up(&c, 0, "");
            } else if c.alpn() == NOTE_ALPN {
                if take_note(&shared, &c).await.is_err() {
                    hang_up(&c, FAILED, "Not delivered");
                }
            } else if c.alpn() == protocol::MSG_ALPN {
                // Offered only while messages are on.
                if let Some(mail) = &shared.mail {
                    let _ = mail.take(&shared, &c).await;
                }
                hang_up(&c, 0, "");
            } else if let Err(e) = receive::handle(&shared, &c).await {
                hang_up(&c, FAILED, &e.to_string());
            }
        });
    }
}
/// Another phone asks for a direct channel. Our addresses are only for devices
/// the person connected, and the connection proves who asks.
async fn join(shared: &Shared, c: &Connection) -> Result<()> {
    ensure_saved(shared, c)?;
    let joins = shared.joins.borrow().clone().context("Not offered")?;
    let id = c.remote_id();
    let answer = timeout(Duration::from_secs(15), async {
        let (mut s, mut r) = c.accept_bi().await?;
        let offer = String::from_utf8(take(&mut r).await?)?;
        // Files wait for the channel, as they do at the other end.
        shared.opening.borrow_mut().insert(id, Instant::now());
        let made = joins
            .call2(&JsValue::NULL, &id.to_string().into(), &offer.into())
            .map_err(|_| anyhow::anyhow!("No channel"))?;
        let made = wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(&made))
            .await
            .ok()
            .and_then(|v| v.as_string())
            .context("No channel")?;
        put(&mut s, made.as_bytes()).await?;
        s.finish()?;
        anyhow::Ok(())
    })
    .await?;
    answer?;
    // The other phone hangs up once it has read the answer.
    let _ = timeout(Duration::from_secs(5), c.closed()).await;
    Ok(())
}
/// The largest note frame read, well above `Note::TEXT` characters.
const NOTE_BYTES: usize = 8 * 1024;
/// Read one reply or quick note from a saved computer and answer whether the
/// page kept it. Devices that are not saved are hung up on before a byte is
/// read. The page holds the history, so it decides whether a reply is about a
/// transfer it had with that very computer; nothing is stored by the engine.
async fn take_note(shared: &Shared, c: &Connection) -> Result<()> {
    ensure_saved(shared, c)?;
    let wait = Duration::from_secs(10);
    let (mut s, mut r) = timeout(wait, c.accept_bi()).await??;
    let bytes = timeout(wait, async {
        let n = r.read_u32().await? as usize;
        ensure!(n <= NOTE_BYTES, "Oversized note");
        let mut bytes = vec![0; n];
        r.read_exact(&mut bytes).await?;
        anyhow::Ok(bytes)
    })
    .await??;
    let from = c.remote_id().to_string();
    let kept = Note::decode(&bytes).is_some_and(|note| shared.ask(heard(&from, &note)));
    s.write_u8(if kept { TAKEN } else { REFUSED }).await?;
    s.finish()?;
    // Let the answer arrive before the connection goes.
    let _ = timeout(Duration::from_secs(5), c.closed()).await;
    Ok(())
}
/// What the page is asked about a checked note: a `Reply` names its transfer,
/// a quick `Note` names none.
fn heard(from: &str, note: &Note) -> serde_json::Value {
    if note.re.is_empty() {
        serde_json::json!({"state": "Note", "from": from, "message": note.text})
    } else {
        serde_json::json!({
            "state": "Reply", "from": from, "transfer": note.re, "message": note.text,
        })
    }
}
fn ensure_saved(shared: &Shared, c: &Connection) -> Result<()> {
    ensure!(
        shared.saved.borrow().contains(&c.remote_id()),
        "This phone is not connected to that device"
    );
    Ok(())
}
