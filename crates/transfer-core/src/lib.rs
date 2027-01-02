pub mod call;
mod direct;
mod files;
pub mod hold;
#[doc(hidden)]
pub mod lab;
pub mod lane;
pub mod message;
pub mod modules;
mod notes;
mod pairing;
pub mod people;
mod presence;
pub mod reach;
pub mod settings_file;
pub mod show;
/// Kept while files move. Windows wakes programs only every 16 ms unless one asks for
/// more, and what is sent waits for exactly that: a line of 100 Mbit/s carried half.
pub struct Quick(#[cfg(windows)] glass::win::Awake);
impl Quick {
    #[expect(clippy::new_without_default, reason = "it does something")]
    pub fn new() -> Self {
        Self(
            #[cfg(windows)]
            glass::win::Awake::new(),
        )
    }
}
mod tree;
pub mod update;
mod ways;
mod wire;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
pub use files::*;
use futures_lite::StreamExt;
use iroh::{
    Endpoint, SecretKey, TransportAddr,
    endpoint::{Connection, QuicTransportConfig, presets},
};
pub use iroh::{EndpointAddr, EndpointId};
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
/// A checked preview as the page draws it: its image type and base64 bytes.
/// `None` when the bytes are not a real image.
pub fn thumb_view(t: &Thumb) -> Option<serde_json::Value> {
    let kind = protocol::image_kind(&t.bytes)?;
    Some(serde_json::json!({"type": kind, "data": protocol::base64(&t.bytes)}))
}
pub use modules::{Module, Modules};
pub use notes::{QUICK_NOTES, REPLIES, Reply};
pub use pairing::{CODE_LIFE, Showing};
pub use presence::Presence;
pub use protocol::{
    ALPN, ALPN2, CHUNK, Digest, Entry, Extra, Home, HomeWatch, Manifest, More, OwnRetry,
    PRESENCE_ALPN, Thumb, bloop_relays, clean, compress, device_code, fingerprint,
    pairing::{PairCode, Paired},
    parse_device, personal_relay_choice, use_personal_relay,
};
use protocol::{
    DIRECT_ALPN, NOTE_ALPN, allowed_relay, direct::Direct, free, is_bloop_relay, listed_relay,
    messages::*, public_relays,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, watch},
    time::{sleep, timeout},
};
/// Where a test build writes down how it goes, so that nobody has to guess what went
/// wrong on two computers. In others nothing is ever set here, and nothing written.
/// Never names, keys or addresses.
pub static NOTES: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();
pub(crate) fn note(text: impl FnOnce() -> String) {
    if let Some(write) = NOTES.get() {
        write(&text());
    }
}
pub fn home() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        // Test builds set this so they never share an identity with the real app.
        .join(option_env!("BLOOP_DATA_NAME").unwrap_or("Bloop"))
}
pub fn downloads() -> PathBuf {
    dirs::download_dir().unwrap_or_else(|| home().join("Received"))
}
/// The name people gave this computer. Networks can replace the host name with
/// something like `vl965-172-31.wireless.example.edu`, so that is the fallback.
pub fn name() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        #[cfg(target_os = "macos")]
        if let Ok(out) = std::process::Command::new("/usr/sbin/scutil")
            .args(["--get", "ComputerName"])
            .output()
            && out.status.success()
            && let name = String::from_utf8_lossy(&out.stdout)
            && !name.trim().is_empty()
        {
            return name.trim().chars().take(50).collect();
        }
        let host = hostname::get().unwrap_or_default();
        let host = host.to_string_lossy();
        host.split('.')
            .next()
            .unwrap_or_default()
            .chars()
            .take(50)
            .collect()
    })
    .clone()
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Ticket {
    pub addr: EndpointAddr,
    token: Digest,
}
impl Ticket {
    pub fn text(&self) -> Result<String> {
        Ok(format!("bloop1-{}", B64.encode(postcard::to_stdvec(self)?)))
    }
    pub fn parse(s: &str) -> Result<Self> {
        ensure!(s.len() < 8192, "Ticket too long");
        Ok(postcard::from_bytes(
            &B64.decode(
                s.trim()
                    .strip_prefix("bloop1-")
                    .context("Invalid Bloop ticket")?,
            )?,
        )?)
    }
}
#[derive(Clone, Serialize)]
pub struct Peer {
    #[serde(skip)]
    pub route: String,
    pub name: String,
    pub id: EndpointId,
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Progress {
    pub id: String,
    pub file: String,
    pub count: usize,
    pub total: u64,
    pub done: u64,
    pub speed: f64,
    pub route: String,
    pub rtt: u64,
    pub state: String,
    pub peer: String,
    pub sending: bool,
    pub path: Option<PathBuf>,
    pub error: String,
    pub resumed: u64,
    /// No bytes have moved for a few seconds.
    pub stalled: bool,
    /// Files that were not saved. The others were.
    pub failed: usize,
    /// Per-file remarks: skipped, renamed or not saved.
    pub notes: Vec<String>,
    /// What the sender wrote along with the files.
    pub message: String,
    /// How many of the files can run code when opened.
    pub programs: usize,
    /// When it ended, in milliseconds since 1970. Unique within the history.
    pub at: u64,
    /// The files wait in the receiver's holding area until its person
    /// reviews them in Ready to Accept. Set on both sides.
    pub held: bool,
    /// What was picked to send, as paths on this computer, for the history's
    /// file list and "Send again". Empty for received transfers. Never sent.
    pub sources: Vec<PathBuf>,
    /// Where each received file was saved on this computer, for the
    /// history's file list. At most [`LISTED`]. Empty for sends. Never sent.
    pub received: Vec<PathBuf>,
    /// The manifest id of the transfer, which replies about it name. Empty
    /// for entries that cannot be replied to, such as phone uploads.
    pub transfer: String,
    /// Replies about this transfer from both sides, oldest first. For a
    /// quick note (state `Note`) the note itself is `message`.
    pub replies: Vec<Reply>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Run,
    Pause,
    Cancel,
    Accept,
    Decline,
}
pub struct Job {
    pub info: Mutex<Progress>,
    pub action: watch::Sender<Action>,
    sample: Mutex<(Instant, u64)>,
    moved: Mutex<Instant>,
    /// Bytes of pieces that are not whole yet. Shown, but not counted.
    arriving: AtomicU64,
    /// What went out, and how much of it was there before, once the receiver itself says
    /// how much it has. Only that is shown then.
    sent: Mutex<Option<(u64, u64)>>,
    /// Sender and manifest of a transfer that is being saved here.
    incoming: Mutex<Option<(String, String)>>,
    /// The held transfer being filled and not yet confirmed. It outlives a
    /// lost connection so the sender can carry on; any other end removes it.
    holding: Mutex<Option<String>>,
    files: Mutex<Vec<(String, u64)>>,
    /// Checked previews, each `entry` being a position in `files`.
    previews: Mutex<Vec<Thumb>>,
    /// The files picked when accepting, if not all of them.
    only: Mutex<Option<Vec<u32>>>,
    conn: Mutex<Option<Connection>>,
    changed: tokio::sync::Notify,
}
impl Job {
    fn new(id: String) -> Arc<Self> {
        Arc::new(Self {
            info: Mutex::new(Progress {
                id,
                state: "Connecting".into(),
                ..Default::default()
            }),
            sample: Mutex::new((Instant::now(), 0)),
            moved: Mutex::new(Instant::now()),
            arriving: AtomicU64::new(0),
            sent: Mutex::new(None),
            incoming: Mutex::new(None),
            holding: Mutex::new(None),
            files: Default::default(),
            previews: Default::default(),
            only: Mutex::new(None),
            action: watch::channel(Action::Run).0,
            conn: Mutex::new(None),
            changed: Default::default(),
        })
    }
    pub fn snapshot(&self) -> Progress {
        let mut p = {
            let info = self.info.lock().unwrap();
            let mut p = info.clone();
            if matches!(p.state.as_str(), "Transferring" | "Holding") {
                p.done = self.so_far(&info);
            }
            p
        };
        if p.state == "Transferring"
            && p.done < p.total
            && self.moved.lock().unwrap().elapsed() > Duration::from_secs(3)
        {
            p.stalled = true;
            p.speed = 0.;
        }
        p
    }
    /// Names and sizes to look through before accepting.
    pub fn files(&self) -> Vec<(String, u64)> {
        self.files.lock().unwrap().clone()
    }
    /// Checked previews of [`files`](Self::files), each `entry` being a
    /// position in that list.
    pub fn previews(&self) -> Vec<Thumb> {
        self.previews.lock().unwrap().clone()
    }
    /// Accept a request, taking only the files in `only`: positions in
    /// [`Job::files`], ascending, each once. `None` takes every file. Files
    /// left out are never asked for, so they never reach the save folder,
    /// and every sender, v0.4.2 included, finishes normally without them.
    /// A choice that does not fit the request declines it.
    pub fn accept(&self, only: Option<Vec<u32>>) {
        *self.only.lock().unwrap() = only;
        self.action.send_replace(Action::Accept);
    }
    fn ended(&self) -> bool {
        ended(&self.info.lock().unwrap().state)
    }
    fn note(&self, text: String) {
        let mut p = self.info.lock().unwrap();
        if p.notes.len() < 100 && !p.notes.contains(&text) {
            p.notes.push(text)
        }
    }
    fn canceled(&self) -> bool {
        *self.action.borrow() == Action::Cancel
    }
    pub fn disconnect(&self) {
        if let Some(c) = self.conn.lock().unwrap().as_ref() {
            c.close(1u32.into(), b"interrupted")
        }
    }
    fn state(&self, state: &str) {
        *self.moved.lock().unwrap() = Instant::now();
        self.info.lock().unwrap().state = state.into();
        self.changed.notify_waiters()
    }
    /// Everything that is there, with the pieces that are not whole yet.
    fn so_far(&self, p: &Progress) -> u64 {
        let all = p.done + self.arriving.load(Ordering::Relaxed);
        all.min(p.total.max(p.done))
    }
    fn update(&self, n: u64, resumed: bool) {
        let mut p = self.info.lock().unwrap();
        if let Some((sent, before)) = &mut *self.sent.lock().unwrap() {
            *sent += n;
            *before += if resumed { n } else { 0 };
            return;
        }
        p.done += n;
        if resumed {
            p.resumed += n;
            self.sample.lock().unwrap().1 += n;
        }
        self.feel(&mut p);
    }
    /// Something moved: how fast is it?
    fn feel(&self, p: &mut Progress) {
        *self.moved.lock().unwrap() = Instant::now();
        let mut s = self.sample.lock().unwrap();
        let t = s.0.elapsed().as_secs_f64();
        if t >= 0.25 {
            let all = self.so_far(p);
            let now = all.saturating_sub(s.1) as f64 / t / 1e6;
            // Even, so that it can be read, but there at once when it begins.
            p.speed = match now > p.speed * 2. {
                true => now,
                false => now + (p.speed - now) * (-t).exp(),
            };
            *s = (Instant::now(), all);
            if let Some(c) = self.conn.lock().unwrap().as_ref() {
                (p.route, p.rtt) = presence::connection_path(c);
            }
        }
    }
    pub async fn wait(&self) -> Result<()> {
        loop {
            let changed = self.changed.notified();
            let p = self.snapshot();
            match p.state.as_str() {
                "Complete" | "Held" => return Ok(()),
                "Failed" | "Canceled" | "Declined" => anyhow::bail!("{} {}", p.state, p.error),
                _ => changed.await,
            }
        }
    }
}
/// `Held` means the files arrived into the holding area, not the save folder.
pub fn ended(state: &str) -> bool {
    matches!(
        state,
        "Complete" | "Held" | "Failed" | "Canceled" | "Declined"
    )
}
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
const HISTORY: usize = 100;
/// The most saved files one history entry lists by path.
pub const LISTED: usize = 500;
/// The file a history entry lists at position `i`: a selection it sent, or
/// a file it saved. Only paths the history recorded itself are ever given
/// back, never one chosen by the caller, and only while something is there.
pub fn listed_file(history: &[Progress], at: u64, i: usize) -> Result<PathBuf> {
    let entry = history
        .iter()
        .find(|p| p.at == at)
        .context("That transfer is no longer in the history")?;
    let list = if entry.sending {
        &entry.sources
    } else {
        &entry.received
    };
    let path = list.get(i).context("That file is not listed")?;
    ensure!(
        path.symlink_metadata().is_ok(),
        "That file was moved or deleted."
    );
    Ok(path.clone())
}
/// The history saved at `path` by an earlier launch, followed by `current`:
/// what this launch recorded before the saved history was asked for. An
/// unreadable or missing log is not worth stopping for and counts as empty.
pub(crate) fn load_history(path: &std::path::Path, mut current: Vec<Progress>) -> Vec<Progress> {
    let mut saved: Vec<Progress> = fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    saved.append(&mut current);
    saved
}
/// What the window says about held transfers this build cannot read, when
/// there are any. See [`hold::Vault::unreadable`].
pub(crate) fn unreadable_held_warning(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("One held transfer was saved by a newer Bloop or could not be read. It is kept untouched for a newer Bloop and still counts toward the held storage limit.".into()),
        n => Some(format!("{n} held transfers were saved by a newer Bloop or could not be read. They are kept untouched for a newer Bloop and still count toward the held storage limit.")),
    }
}

/// What [`set_aside_damaged`] did with the history file.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Aside {
    /// Missing, or readable by this build: nothing to do.
    Sound,
    /// Unreadable (damaged, or written by a newer Bloop) and kept under this
    /// file name beside it.
    Kept(String),
    /// Unreadable, and it could be neither moved nor copied aside. It must
    /// not be saved over.
    Stuck,
}

/// A history file that exists but cannot be read is kept aside, so the next
/// save does not overwrite it. An earlier kept copy is never replaced: the
/// first is `history.damaged.json`, later ones `history.damaged-2.json` and
/// so on. If renaming fails it is copied instead.
pub(crate) fn set_aside_damaged(path: &std::path::Path) -> Aside {
    match fs::read(path) {
        Ok(b) if serde_json::from_slice::<Vec<Progress>>(&b).is_err() => {
            let name = (1..1000u32)
                .map(|n| match n {
                    1 => "history.damaged.json".to_string(),
                    n => format!("history.damaged-{n}.json"),
                })
                .find(|name| path.with_file_name(name).symlink_metadata().is_err());
            let Some(name) = name else {
                return Aside::Stuck;
            };
            let to = path.with_file_name(&name);
            let kept = fs::rename(path, &to).is_ok()
                || fs::copy(path, &to).is_ok_and(|n| n == b.len() as u64);
            if kept {
                Aside::Kept(name)
            } else {
                Aside::Stuck
            }
        }
        _ => Aside::Sound,
    }
}
type Map<V> = Mutex<BTreeMap<String, V>>;
pub struct Node {
    pub endpoint: Endpoint,
    /// Direct channels to phones. Browsers cannot use the ordinary routes.
    direct: Direct,
    expected: reach::whole::Expected,
    lanes: lane::Lanes,
    /// Where files make room for a voice or a screen.
    lane: Option<Arc<call::Lane>>,
    pub peers: Map<Peer>,
    discovered: watch::Sender<EndpointId>,
    presence: Map<presence::Entry>,
    pub discovery_available: bool,
    pub restore_warnings: Mutex<Vec<String>>,
    pub jobs: Map<Arc<Job>>,
    pub folder: Mutex<PathBuf>,
    pub trusted: Mutex<Vec<String>>,
    /// Saved devices. Everyone else is a stranger and gets one request at a time.
    pub known: Mutex<Vec<String>>,
    pub blocked: Mutex<Vec<String>>,
    /// Decline strangers without asking.
    pub known_only: AtomicBool,
    history: Mutex<Vec<Progress>>,
    /// Replies sent about a transfer whose history entry does not exist yet,
    /// as (device, transfer, reply). They join the entry when it is recorded.
    early_replies: Mutex<Vec<(String, String, Reply)>>,
    keep_history: AtomicBool,
    pub offline: bool,
    advertised: String,
    store: PathBuf,
    shares: Map<Arc<Share>>,
    /// Unfinished sends and downloads that can be tried again.
    tasks: Map<Task>,
    /// Offers canceled here a moment ago. Older senders retry by themselves.
    refused: Map<Instant>,
    events: mpsc::UnboundedSender<Progress>,
    /// The people behind saved devices. Decides who may have files held
    /// here when nobody answers. Empty means nobody.
    pub people: Mutex<people::People>,
    /// How long a request waits for an answer before it may be held.
    pub hold_after: Mutex<Duration>,
    /// Nobody is using this computer: it has been idle at least as long as a
    /// request waits. Set by the app through [`Node::set_idle`]; never set
    /// means present, so only the timer holds.
    away: watch::Sender<bool>,
    /// The holding area, opened when first needed.
    vault: Mutex<Option<Arc<hold::Vault>>>,
    /// The relay this device waits on, chosen once at start.
    pub home: protocol::Home,
    /// Speaks only `bloop/1`; set by tests standing in for an older version.
    old: bool,
    /// This copy's release number, said after offers to saved devices (see
    /// `protocol::decode_release`). Empty says nothing, as v0.4.2 does.
    pub release: Mutex<String>,
    /// Release numbers saved devices said about themselves this run, by
    /// device key. The app saves them with the device (`People::hear_release`).
    heard: Map<String>,
    /// The optional modules this run started with. Changing one means
    /// binding again, because the offered protocols are fixed here.
    modules: Modules,
    /// The messages, while that module is on.
    messages: Option<message::Messages>,
    /// The call there is, while that module is on.
    calls: Option<call::Calls>,
    /// What the person allows their own devices, once the app has set it.
    reach: watch::Sender<Option<Arc<reach::Reach>>>,
    /// The computers this one looks after now.
    reaching: reach::Lines,
}
/// An endpoint waiting on the relays of `home`, with its direct channel to
/// phones. A fresh channel each time, so a closed endpoint keeps nothing.
async fn open_endpoint(
    secret: SecretKey,
    home: protocol::Home,
    flow: lab::Flow,
    modules: Modules,
    lane: Option<&Arc<call::Lane>>,
) -> Result<(Endpoint, Direct)> {
    let mut builder = if home == protocol::Home::None {
        Endpoint::builder(presets::Minimal)
            .clear_relay_transports()
            .clear_address_lookup()
    } else {
        let builder = Endpoint::builder(presets::N0);
        match protocol::home_relay_mode(home, &bloop_relays()) {
            Some(mode) => builder.relay_mode(mode),
            None => builder,
        }
    };
    if flow.channels_only {
        builder = builder.clear_ip_transports();
    }
    let direct = Direct::default();
    // This order decides when a device offers several, so a module comes
    // before what stands in for it: messages before notes.
    let mut alpns = modules.alpns();
    alpns.extend([
        PRESENCE_ALPN.to_vec(),
        ALPN2.to_vec(),
        ALPN.to_vec(),
        DIRECT_ALPN.to_vec(),
        NOTE_ALPN.to_vec(),
    ]);
    #[cfg(test)]
    if flow.wall {
        builder = builder.path_selector(Arc::new(lab::Wall));
    }
    let endpoint = builder
        .secret_key(secret)
        .add_custom_transport(Arc::new(direct.clone()))
        .alpns(alpns)
        .transport_config(flow.config(lane))
        .bind()
        .await?;
    if flow.old {
        endpoint.set_alpns(vec![
            PRESENCE_ALPN.to_vec(),
            ALPN.to_vec(),
            DIRECT_ALPN.to_vec(),
            NOTE_ALPN.to_vec(),
        ]);
    }
    Ok((endpoint, direct))
}
/// Does the owner's relay answer this device right now? Asked while the device
/// waits on the public relays ([`protocol::Home::Fallback`]), so it can go back
/// to the owner's relay without a restart (see [`protocol::OwnRetry`]).
///
/// The running engine is left alone. A short-lived endpoint with this
/// device's identity (so the relay's allowlist judges it exactly as it would
/// the device) connects to the owner's relays only, publishes no address,
/// accepts no connections, and closes after at most [`protocol::OWN_HOME_WAIT`].
/// Always `false` when this build lists no relay of its own.
pub async fn own_relay_answers(store: &std::path::Path) -> bool {
    let Some(mode) = protocol::home_relay_mode(protocol::Home::Own, &bloop_relays()) else {
        return false;
    };
    let Ok(bytes) = fs::read(store.join("identity")) else {
        return false;
    };
    let Ok(bytes) = <[u8; 32]>::try_from(bytes) else {
        return false;
    };
    let probe = Endpoint::builder(presets::Minimal)
        .clear_address_lookup()
        .relay_mode(mode)
        .secret_key(SecretKey::from_bytes(&bytes))
        .bind()
        .await;
    let Ok(probe) = probe else {
        return false;
    };
    let reached = timeout(protocol::OWN_HOME_WAIT, probe.online())
        .await
        .is_ok();
    probe.close().await;
    reached
}
#[derive(Clone, Serialize, Deserialize)]
enum Task {
    Pull(Ticket),
    Push(EndpointAddr, Box<Share>),
    Serve(Box<Share>),
}
impl Node {
    pub async fn bind(
        store: PathBuf,
        folder: PathBuf,
        offline: bool,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Progress>)> {
        Self::bind_named(store, folder, offline, name()).await
    }
    pub async fn bind_named(
        store: PathBuf,
        folder: PathBuf,
        offline: bool,
        advertised: String,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Progress>)> {
        Self::bind_home(store, folder, offline, advertised, false).await
    }
    /// Like [`Node::bind_named`]. `own_dropped` means the owner's relay was
    /// lost while Bloop ran (see [`protocol::HomeWatch`]): wait on the public
    /// relays straight away instead of trying it again. The desktop binds
    /// again with `false` once [`own_relay_answers`] (see
    /// [`protocol::OwnRetry`]). The identity, saved devices and pending
    /// transfers are the same either way.
    pub async fn bind_home(
        store: PathBuf,
        folder: PathBuf,
        offline: bool,
        advertised: String,
        own_dropped: bool,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Progress>)> {
        let none = Modules::NONE;
        Self::bind_modules(store, folder, offline, advertised, own_dropped, none).await
    }
    /// Like [`Node::bind_home`], with the optional modules in `modules` on.
    pub async fn bind_modules(
        store: PathBuf,
        folder: PathBuf,
        offline: bool,
        advertised: String,
        own_dropped: bool,
        modules: Modules,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Progress>)> {
        let flow = lab::Flow {
            pace: lab::Pace::chosen(std::env::var("BLOOP_CC").ok(), &store),
            ..Default::default()
        };
        Self::bind_flow(
            store,
            folder,
            offline,
            advertised,
            own_dropped,
            flow,
            modules.finished(),
        )
        .await
    }
    async fn bind_flow(
        store: PathBuf,
        folder: PathBuf,
        offline: bool,
        advertised: String,
        own_dropped: bool,
        flow: lab::Flow,
        mut modules: Modules,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Progress>)> {
        fs::create_dir_all(&store)?;
        let key = store.join("identity");
        if !key.exists() {
            let mut f = tempfile::NamedTempFile::new_in(&store)?;
            std::io::Write::write_all(&mut f, &SecretKey::generate().to_bytes())?;
            if let Err(e) = f.persist_noclobber(&key)
                && !key.exists()
            {
                return Err(e.into());
            }
        }
        let secret =
            SecretKey::from_bytes(&fs::read(key)?.try_into().ok().context("Invalid identity")?);
        // Messages that do not open are left alone and said. The rest of Bloop
        // works, and other devices see one without messages.
        let mut warnings = vec![];
        let messages = match (modules.on(Module::Message)).then(|| message::Messages::open(&store))
        {
            Some(Ok(m)) => Some(m),
            Some(Err(e)) => {
                modules.set(Module::Message, false);
                warnings.push(format!("Messages are unavailable. {e:#}."));
                None
            }
            None => None,
        };
        // The owner's relay is the home when this build lists one. If it does
        // not answer in time (down, blocked, or this device is not on its
        // allowlist), wait on the public relays instead, as before.
        let mut home = protocol::first_home(&bloop_relays(), offline);
        if own_dropped {
            home = protocol::settle_home(home, false);
        }
        let lane = (modules.on(Module::Interact) || modules.on(Module::Reach))
            .then(Arc::<call::Lane>::default);
        let calls = modules.on(Module::Interact).then(|| {
            let mut calls = call::Calls::default();
            calls.lane = lane.clone().unwrap_or_default();
            calls
        });
        let (mut endpoint, mut direct) =
            open_endpoint(secret.clone(), home, flow, modules, lane.as_ref()).await?;
        if home == protocol::Home::Own {
            let reached = timeout(protocol::OWN_HOME_WAIT, endpoint.online())
                .await
                .is_ok();
            home = protocol::settle_home(home, reached);
            if home == protocol::Home::Fallback {
                eprintln!("Own relay not reached; waiting on the public relays");
                endpoint.close().await;
                (endpoint, direct) =
                    open_endpoint(secret, home, flow, modules, lane.as_ref()).await?;
            }
        }
        // Multicast can be unavailable on restricted networks. It must not
        // prevent the internet transport or manually paired devices from working.
        // Unit tests of internet mode must not take the shortcut across this computer.
        let mdns = ((offline || !cfg!(test)) && !flow.alone).then(|| {
            MdnsAddressLookup::builder()
                .service_name("bloop")
                .build(endpoint.id())
        });
        let discovery_available = matches!(mdns, Some(Ok(_)));
        let stream = match mdns {
            Some(Ok(mdns)) => {
                let stream = mdns.subscribe().await;
                endpoint
                    .address_lookup()?
                    .add(LocalName(mdns, advertised.clone()));
                Some(stream)
            }
            Some(Err(e)) => {
                eprintln!("Local discovery unavailable: {e}");
                None
            }
            None => None,
        };
        let (events, rx) = mpsc::unbounded_channel();
        let node = Arc::new(Self {
            discovered: watch::channel(endpoint.id()).0,
            endpoint,
            direct,
            expected: Default::default(),
            lanes: Default::default(),
            peers: Default::default(),
            presence: Default::default(),
            discovery_available,
            restore_warnings: Mutex::new(warnings),
            jobs: Default::default(),
            folder: Mutex::new(folder),
            trusted: Default::default(),
            known: Default::default(),
            blocked: Default::default(),
            known_only: Default::default(),
            history: Default::default(),
            early_replies: Default::default(),
            keep_history: Default::default(),
            offline,
            advertised: advertised.clone(),
            store,
            shares: Default::default(),
            tasks: Default::default(),
            refused: Default::default(),
            events,
            people: Default::default(),
            hold_after: Mutex::new(hold::HOLD_AFTER),
            away: watch::channel(false).0,
            vault: Default::default(),
            home,
            old: flow.old,
            release: Default::default(),
            heard: Default::default(),
            modules,
            messages,
            calls,
            lane,
            reach: watch::channel(None).0,
            reaching: Default::default(),
        });
        if node.modules.on(Module::Reach) {
            node.find_lane_key();
        }
        if node.messages.is_some() {
            tokio::spawn(node.clone().send_messages());
        }
        if let Some(mut stream) = stream {
            let n = node.clone();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        event = stream.next() => match event {
                            Some(event) => n.discovery(event),
                            None => break,
                        },
                        _ = n.endpoint.closed() => break,
                    }
                }
            });
        }
        let n = node.clone();
        tokio::spawn(async move {
            while let Some(incoming) = n.endpoint.accept().await {
                let n = n.clone();
                tokio::spawn(async move {
                    if let Ok(c) = incoming.await {
                        n.nudge(&c.remote_id().to_string());
                        if c.alpn() == PRESENCE_ALPN {
                            // The authenticated handshake is the presence proof.
                            let _ = timeout(Duration::from_secs(5), c.closed()).await;
                            c.close(0u32.into(), b"presence");
                        } else if c.alpn() == DIRECT_ALPN {
                            if let Err(e) = n.open_direct(&c).await {
                                eprintln!("No direct channel: {e:#}");
                            }
                            c.close(0u32.into(), b"");
                        } else if c.alpn() == NOTE_ALPN {
                            if let Err(e) = n.take_note(&c).await {
                                eprintln!("Note not received: {e:#}");
                            }
                            c.close(0u32.into(), b"");
                        } else if c.alpn() == protocol::MSG_ALPN {
                            if let Err(e) = n.take_messages(&c).await {
                                eprintln!("Message not received: {e:#}");
                            }
                            c.close(0u32.into(), b"");
                        } else if c.alpn() == protocol::REACH_ALPN {
                            if let Err(e) = n.take_reach(&c).await {
                                eprintln!("Request not answered: {e:#}");
                            }
                            c.close(0u32.into(), b"");
                        } else if c.alpn() == glass::wire::ALPN {
                            if let Err(e) = n.take_screen(&c).await {
                                eprintln!("Screen not shown: {e:#}");
                            }
                            c.close(0u32.into(), b"");
                        } else if c.alpn() == protocol::INTERACT_ALPN {
                            if let Err(e) = n.take_call(&c).await {
                                eprintln!("Call not taken: {e:#}");
                            }
                            c.close(0u32.into(), b"");
                        } else if let Err(e) = n.handle(c.clone()).await {
                            wire::refuse(&c, &e);
                            eprintln!("Incoming transfer interrupted: {e}");
                        }
                    }
                });
            }
        });
        Ok((node, rx))
    }
    fn discovery(&self, event: DiscoveryEvent) {
        match event {
            DiscoveryEvent::Discovered { endpoint_info, .. } => {
                let id = endpoint_info.endpoint_id;
                if id == self.endpoint.id() {
                    return;
                }
                let name = endpoint_info
                    .user_data()
                    .map(|x| {
                        x.to_string()
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(50)
                            .collect::<String>()
                    })
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| fingerprint(id));
                let mut addr = EndpointAddr::new(id);
                for ip in endpoint_info.data.ip_addrs().take(16) {
                    addr = addr.with_ip_addr(*ip);
                }
                if !self.offline {
                    for relay in endpoint_info
                        .data
                        .relay_urls()
                        .filter(|r| allowed_relay(r))
                        .take(4)
                    {
                        addr = addr.with_relay_url(relay.clone());
                    }
                }
                let route = device_code(&addr);
                let mut peers = self.peers.lock().unwrap();
                if peers.len() < 1024 || peers.contains_key(&id.to_string()) {
                    peers.insert(id.to_string(), Peer { name, id, route });
                    self.discovered.send_replace(id);
                    drop(peers);
                    self.nudge(&id.to_string());
                }
            }
            DiscoveryEvent::Expired { endpoint_id } => {
                self.peers.lock().unwrap().remove(&endpoint_id.to_string());
            }
            _ => {}
        }
    }
    pub fn share(self: &Arc<Self>, s: Share) -> Result<(String, Arc<Job>)> {
        let t = Ticket {
            addr: self.endpoint.addr(),
            token: s.token,
        };
        let j = self.launch(Task::Serve(Box::new(s)))?;
        let mut ticket = t;
        ticket.token = self
            .shares
            .lock()
            .unwrap()
            .get(&j.snapshot().id)
            .context("Ticket expired")?
            .token;
        Ok((ticket.text()?, j))
    }
    /// Regenerate the route for an existing share without changing its token.
    pub fn ticket_for(&self, job_id: &str) -> Result<String> {
        let share = self
            .shares
            .lock()
            .unwrap()
            .get(job_id)
            .cloned()
            .context("This ticket is no longer available")?;
        Ticket {
            addr: self.endpoint.addr(),
            token: share.token,
        }
        .text()
    }
    pub fn pull(self: &Arc<Self>, t: Ticket) -> Result<Arc<Job>> {
        ensure!(
            t.addr.id != self.endpoint.id(),
            "Open this ticket on the other computer"
        );
        self.launch(Task::Pull(t))
    }
    pub fn push(self: &Arc<Self>, addr: EndpointAddr, s: Share) -> Result<Arc<Job>> {
        ensure!(addr.id != self.endpoint.id(), "Choose a different computer");
        self.ensure_peer_current(&addr.id.to_string())?;
        self.launch(Task::Push(addr, Box::new(s)))
    }
    /// Release numbers saved devices said about themselves this run.
    pub fn heard_releases(&self) -> BTreeMap<String, String> {
        self.heard.lock().unwrap().clone()
    }
    /// The optional modules this run started with.
    pub fn modules(&self) -> Modules {
        self.modules
    }
    /// Whether `key` may do `what` here. For a module's permission its switch
    /// comes first: while it is off, nothing granted to a person counts.
    pub fn may(&self, key: &str, what: people::What) -> bool {
        Module::of(what).is_none_or(|m| self.modules.on(m))
            && self.people.lock().unwrap().may(key, what)
    }
    /// What `peer` said about its release this run, else what is saved for it.
    fn peer_caps(&self, peer: &str) -> (Option<String>, Vec<String>) {
        let said = self.heard.lock().unwrap().get(peer).cloned();
        let caps = (self.people.lock().unwrap().device(peer))
            .map(|(_, d)| d.caps.iter().cloned().collect())
            .unwrap_or_default();
        (said, caps)
    }
    /// Refuse to start sending to a device known to run a release below
    /// [`update::MIN_PEER`]. A device that never said one is never guessed.
    pub fn ensure_peer_current(&self, peer: &str) -> Result<()> {
        let (said, caps) = self.peer_caps(peer);
        update::ensure_peer_current(
            said.as_deref(),
            caps.iter().map(String::as_str),
            update::MIN_PEER,
        )
    }
    /// Remember what a saved device said about its release, and say why its
    /// offer is turned away when that release is below [`update::MIN_PEER`].
    fn hear(&self, peer: &str, said: Option<&str>) -> Option<String> {
        if let Some(r) = said
            && self.saved(peer)
        {
            let mut heard = self.heard.lock().unwrap();
            // Bounded by the saved devices, which are bounded themselves.
            heard.insert(peer.to_owned(), r.to_owned());
        }
        let (_, caps) = self.peer_caps(peer);
        update::refuse_offer(said, caps.iter().map(String::as_str), update::MIN_PEER)
    }
    /// Try a failed or canceled transfer again. Files that already arrived are kept.
    pub fn retry(self: &Arc<Self>, id: &str) -> Result<Arc<Job>> {
        let task = self
            .tasks
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .context("Select the files again to resend them")?;
        self.launch(task)
    }
    /// Can `retry` do anything for this job?
    pub fn can_retry(&self, id: &str) -> bool {
        self.tasks.lock().unwrap().contains_key(id)
    }
    /// List files that arrived some other way, such as from a phone's browser.
    pub fn record_received(&self, from: &str, files: Vec<(PathBuf, u64)>) {
        let Some((path, _)) = files.first() else {
            return;
        };
        let j = Job::new(format!("{}-{:032x}", from, rand::random::<u128>()));
        {
            let mut p = j.info.lock().unwrap();
            p.file = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            p.path = Some(path.clone());
            p.received = files.iter().take(LISTED).map(|f| f.0.clone()).collect();
            p.count = files.len();
            p.total = files.iter().map(|f| f.1).sum();
            p.done = p.total;
            p.peer = from.into();
            p.state = "Complete".into();
        }
        let p = j.snapshot();
        self.remember(&j);
        let mut jobs = self.jobs.lock().unwrap();
        jobs.insert(p.id.clone(), j);
        self.let_go(&mut jobs);
        drop(jobs);
        let _ = self.events.send(p);
    }
    /// The holding area. Opening it the first time removes transfers left
    /// half-arrived by an earlier run: nothing arrives before it is open.
    fn vault(&self) -> Result<Arc<hold::Vault>> {
        let mut v = self.vault.lock().unwrap();
        if let Some(v) = v.as_ref() {
            return Ok(v.clone());
        }
        let opened = Arc::new(hold::Vault::open(&self.store)?);
        opened.sweep();
        if let Some(w) = unreadable_held_warning(opened.unreadable().len()) {
            self.restore_warnings.lock().unwrap().push(w);
        }
        *v = Some(opened.clone());
        Ok(opened)
    }
    /// Tell the core how long nobody has touched this computer. A locked
    /// screen counts as untouched. Once that reaches the hold wait, waiting
    /// requests from people who allow holding are held at once, and new ones
    /// are held as they arrive, instead of waiting out the timer. Touching
    /// the computer again clears it. Nothing about it leaves this computer.
    pub fn set_idle(&self, idle: Duration) {
        let away = hold::away(idle, *self.hold_after.lock().unwrap());
        self.away
            .send_if_modified(|a| std::mem::replace(a, away) != away);
    }
    /// Whether the last [`Node::set_idle`] found nobody using this computer.
    pub fn is_away(&self) -> bool {
        *self.away.borrow()
    }
    /// Held transfers ready to accept, oldest first. Ones kept longer than
    /// their person allows, or than the sender asked, are removed first.
    pub fn held(&self) -> Vec<hold::Held> {
        let Ok(v) = self.vault() else {
            return vec![];
        };
        let people = self.people.lock().unwrap().clone();
        v.expire(&people, now_ms());
        v.list().into_iter().filter(|h| h.sealed).collect()
    }
    /// Save the chosen entries of a held transfer to the save folder, then
    /// remove the whole held transfer, unchosen files included. `chosen` are
    /// positions in its manifest. Choosing nothing just removes it.
    pub fn unpack_held(
        &self,
        id: &str,
        chosen: &std::collections::BTreeSet<usize>,
    ) -> Result<hold::Unpacked> {
        let v = self.vault()?;
        let held = (v.list().into_iter())
            .find(|h| h.id == id)
            .context("This held transfer is no longer here")?;
        let root = self.folder.lock().unwrap().clone();
        fs::create_dir_all(&root)?;
        let people = self.people.lock().unwrap().clone();
        let got = v.unpack_for(id, chosen, &root, &people)?;
        let files = (got.saved.iter())
            .map(|p| (p.clone(), p.metadata().map_or(0, |m| m.len())))
            .collect();
        self.record_received(&held.peer, files);
        Ok(got)
    }
    /// Remove a held transfer without saving anything.
    pub fn discard_held(&self, id: &str) -> Result<()> {
        self.vault()?.discard(id)
    }
    /// Finished transfers, oldest first.
    pub fn history(&self) -> Vec<Progress> {
        self.history.lock().unwrap().clone()
    }
    /// Keep the history on disk between launches, or only until Bloop quits.
    pub fn keep_history(&self, keep: bool) {
        let path = self.store.join("history.json");
        let was = self.keep_history.swap(keep, Ordering::Relaxed);
        if !keep {
            let _ = fs::remove_file(path);
            return;
        }
        let mut history = self.history.lock().unwrap();
        if !was {
            match set_aside_damaged(&path) {
                Aside::Sound => {}
                Aside::Kept(name) => self.restore_warnings.lock().unwrap().push(format!(
                    "The saved transfer history could not be read. It was kept as {name}."
                )),
                Aside::Stuck => {
                    // Never save over a history this build cannot read.
                    self.keep_history.store(false, Ordering::Relaxed);
                    self.restore_warnings.lock().unwrap().push(
                        "The saved transfer history could not be read or moved aside, so Bloop will not save history over it until it is moved.".into(),
                    );
                    return;
                }
            }
            let current = std::mem::take(&mut *history);
            *history = load_history(&path, current);
        }
        self.write_history(&history);
    }
    /// The file at position `i` of a history entry's file list, for showing
    /// it in its folder. See [`listed_file`].
    pub fn history_file(&self, at: u64, i: usize) -> Result<PathBuf> {
        listed_file(&self.history.lock().unwrap(), at, i)
    }
    /// For "Send again": the history entry ended at `at` and what is left of
    /// the files it sent. Received entries and entries from before this was
    /// kept have nothing to send again.
    pub fn send_again(&self, at: u64) -> Result<(Progress, Again)> {
        let entry = self
            .history
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.at == at)
            .cloned()
            .context("That transfer is no longer in the history")?;
        ensure!(
            entry.sending && !entry.sources.is_empty(),
            "Select the files again to send them"
        );
        let found = again(&entry.sources);
        Ok((entry, found))
    }
    pub fn clear_history(&self) {
        let mut history = self.history.lock().unwrap();
        history.clear();
        let _ = fs::remove_file(self.store.join("history.json"));
    }
    fn write_history(&self, history: &[Progress]) {
        if self.keep_history.load(Ordering::Relaxed)
            && let Err(e) = serde_json::to_vec(history)
                .map_err(Into::into)
                .and_then(|b| atomic(&self.store.join("history.json"), &b))
        {
            eprintln!("Could not save the transfer history: {e}");
        }
    }
    fn remember(&self, j: &Job) {
        let mut p = j.snapshot();
        p.notes.truncate(20);
        self.record(p);
    }
    /// Add an entry to the history and return the time it was given, which
    /// is unique within the history.
    fn record(&self, mut p: Progress) -> u64 {
        let mut history = self.history.lock().unwrap();
        // A retry replaces the attempt it repeats, and keeps its replies.
        let mut replies = vec![];
        history.retain(|old| {
            let keep = old.id != p.id || old.state == "Complete";
            if !keep {
                replies.extend(old.replies.iter().cloned());
            }
            keep
        });
        replies.append(&mut p.replies);
        {
            let mut early = self.early_replies.lock().unwrap();
            if !early.is_empty() && !p.peer.is_empty() && p.state != notes::NOTE {
                replies.extend(notes::take_early(&mut early, &p.peer, &p.transfer));
            }
        }
        replies.truncate(REPLIES);
        p.replies = replies;
        p.at = now_ms().max(history.last().map_or(0, |last| last.at + 1));
        let at = p.at;
        history.push(p);
        let extra = history.len().saturating_sub(HISTORY);
        history.drain(..extra);
        self.write_history(&history);
        at
    }
    /// Stop everything a device is sending here.
    pub fn stop_from(&self, peer: &str) {
        for j in self.jobs.lock().unwrap().values() {
            let p = j.snapshot();
            if p.peer == peer && !p.sending && !ended(&p.state) {
                j.action.send_replace(if p.state == "Request" {
                    Action::Decline
                } else {
                    Action::Cancel
                });
            }
        }
    }
    /// Keep as many ended transfers as the history does, and the file lists
    /// for trying them again. Older ones go, so a Bloop that runs for weeks
    /// does not grow. Transfers that are still going always stay.
    fn let_go(&self, jobs: &mut BTreeMap<String, Arc<Job>>) {
        let mut over: Vec<_> = jobs
            .iter()
            .filter(|(_, j)| j.ended())
            .map(|(id, j)| (*j.moved.lock().unwrap(), id.clone()))
            .collect();
        if over.len() <= HISTORY {
            return;
        }
        over.sort();
        over.truncate(over.len() - HISTORY);
        let mut tasks = self.tasks.lock().unwrap();
        for (_, id) in over {
            jobs.remove(&id);
            tasks.remove(&id);
        }
    }
    /// Is an unfinished transfer still going to read this file?
    pub fn needs(&self, path: &std::path::Path) -> bool {
        let reads = |s: &Share| s.sources.iter().any(|p| p == path);
        self.shares.lock().unwrap().values().any(|s| reads(s))
            || self.tasks.lock().unwrap().values().any(|t| match t {
                Task::Push(_, s) | Task::Serve(s) => reads(s),
                Task::Pull(_) => false,
            })
    }
    /// Is anything moving right now?
    pub fn moving(&self) -> bool {
        self.jobs.lock().unwrap().values().any(|j| {
            let p = j.snapshot();
            p.state == "Holding" || (p.state == "Transferring" && !p.stalled)
        })
    }
    /// Would an offer from this device be one too many? Strangers get one open
    /// request each and three together, so nobody can bury the screen.
    fn crowded(&self, jobs: &BTreeMap<String, Arc<Job>>, peer: &str, id: &str) -> bool {
        let known = self.known.lock().unwrap().clone();
        let trusted = self.trusted.lock().unwrap().clone();
        let stranger = |id: &str| !known.iter().chain(&trusted).any(|k| k == id);
        if !stranger(peer) {
            return false;
        }
        let open: Vec<_> = jobs
            .iter()
            .filter(|(other, j)| *other != id && !j.ended() && *j.action.borrow() == Action::Run)
            .filter_map(|(other, _)| other.strip_prefix("in-")?.split('-').next())
            .filter(|other| stranger(other))
            .collect();
        open.len() >= 3 || open.contains(&peer)
    }
    fn revoke(&self, j: &Job) {
        let id = j.snapshot().id;
        self.shares.lock().unwrap().remove(&id);
        let _ = fs::remove_file(self.store.join(format!("{id}.job")));
    }
    pub fn restore(self: &Arc<Self>) -> Result<()> {
        for e in fs::read_dir(&self.store)? {
            let path = e?.path();
            if path.extension().is_some_and(|x| x == "job") {
                let result = (|| -> Result<()> {
                    let task: Task = serde_json::from_slice(&fs::read(&path)?)?;
                    self.launch(task)?;
                    Ok(())
                })();
                if let Err(e) = result {
                    eprintln!("Could not restore pending job {}: {e:#}", path.display());
                    self.restore_warnings.lock().unwrap().push("A pending transfer could not be restored. Its source files and saved job are preserved.".into());
                }
            }
        }
        Ok(())
    }
    fn launch(self: &Arc<Self>, task: Task) -> Result<Arc<Job>> {
        ensure!(
            !self.endpoint.is_closed(),
            "Connection mode changed. Retry the transfer."
        );
        match &task {
            Task::Serve(s) | Task::Push(_, s) => {
                s.manifest.validate()?;
                ensure!(
                    s.sources.len() == s.manifest.0.len(),
                    "Invalid saved source list"
                );
                ensure!(
                    s.chunks.is_empty() || s.chunks.len() == s.sources.len(),
                    "Invalid saved chunk list"
                );
            }
            Task::Pull(_) => {}
        }
        let id = match &task {
            Task::Serve(s) => s.manifest.id(),
            Task::Push(a, s) => format!("{}-{}", a.id, s.manifest.id()),
            Task::Pull(t) => format!("get-{}", blake3::hash(&t.token)),
        };
        // Worked out before the lock, which everything else waits on.
        let picked = match &task {
            Task::Serve(s) | Task::Push(_, s) => roots(&s.sources),
            Task::Pull(_) => vec![],
        };
        let mut jobs = self.jobs.lock().unwrap();
        if let Some(j) = jobs.get(&id)
            && !j.ended()
        {
            return Ok(j.clone());
        }
        let j = Job::new(id.clone());
        j.info.lock().unwrap().sources = picked;
        let path = self.store.join(format!("{id}.job"));
        atomic(&path, &serde_json::to_vec(&task)?)?;
        jobs.insert(id.clone(), j.clone());
        self.let_go(&mut jobs);
        drop(jobs);
        if !matches!(task, Task::Serve(_)) {
            self.tasks.lock().unwrap().insert(id.clone(), task.clone());
        }
        let node = self.clone();
        let job = j.clone();
        if let Task::Serve(s) = task {
            job.describe(&s.manifest, true, "".into());
            job.message(&s.extra);
            job.skipped(&s);
            job.state("Sharing");
            self.shares.lock().unwrap().insert(id.clone(), Arc::new(*s));
            tokio::spawn(async move {
                let mut rx = job.action.subscribe();
                loop {
                    tokio::select! {
                        _=rx.wait_for(|x| *x==Action::Cancel)=>{
                            node.revoke(&job);
                            job.state("Canceled");
                            node.remember(&job);
                            break;
                        }
                        _=sleep(Duration::from_secs(2))=>{
                            if node.endpoint.is_closed()||!node.shares.lock().unwrap().contains_key(&id){break}
                        }
                    }
                }
            });
        } else {
            tokio::spawn(async move {
                node.run(job.clone(), task).await;
                // A new send may have reused this manifest while the old job finished.
                let jobs = node.jobs.lock().unwrap();
                if !node.endpoint.is_closed()
                    && jobs
                        .get(&id)
                        .is_some_and(|current| Arc::ptr_eq(current, &job))
                {
                    let _ = fs::remove_file(path);
                }
            });
        }
        Ok(j)
    }
}
/// What "Send again" asks for: the history entry's time, and optionally the
/// id of another saved computer to send to instead of the original one. A bare
/// number means the original computer. Anything else is refused.
pub fn again_request(value: &str) -> Result<(u64, Option<String>)> {
    let value = value.trim();
    if let Ok(at) = value.parse::<u64>() {
        return Ok((at, None));
    }
    let data: serde_json::Value =
        serde_json::from_str(value).context("That transfer is no longer in the history")?;
    let at = data["at"]
        .as_u64()
        .context("That transfer is no longer in the history")?;
    let to = match &data["to"] {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) if s.is_empty() => None,
        serde_json::Value::String(s) => Some(s.clone()),
        _ => anyhow::bail!("Choose a computer"),
    };
    Ok((at, to))
}
use iroh::{
    Watcher,
    address_lookup::{self, AddressLookup, EndpointData},
};
#[derive(Debug)]
struct LocalName(MdnsAddressLookup, String);
impl AddressLookup for LocalName {
    fn publish(&self, data: &EndpointData) {
        let mut local = data.clone();
        local.set_user_data(self.1.parse().ok());
        self.0.publish(&local)
    }
    fn resolve(
        &self,
        id: EndpointId,
    ) -> Option<
        std::pin::Pin<
            Box<
                dyn futures_lite::Stream<Item = Result<address_lookup::Item, address_lookup::Error>>
                    + Send,
            >,
        >,
    > {
        self.0.resolve(id)
    }
}
impl Node {
    pub fn online(&self) -> bool {
        self.endpoint
            .home_relay_status()
            .get()
            .iter()
            .any(|x| x.is_connected())
    }
    /// Would moving this device to other relays now interrupt something?
    pub fn home_move_blocked(&self) -> bool {
        self.in_call()
            || self
                .jobs
                .lock()
                .unwrap()
                .values()
                .any(|j| protocol::blocks_home_move(&j.snapshot().state))
    }
    pub fn relay_diagnostic(&self) -> &'static str {
        if self.offline {
            return "Disabled";
        }
        let relays = self.endpoint.home_relay_status().get();
        if relays.iter().any(|r| r.is_connected()) {
            match self.home {
                protocol::Home::Own => "Connected to your relay",
                protocol::Home::Fallback => {
                    "Connected to a public relay · your relay was not reached"
                }
                _ => "Connected",
            }
        } else if relays.iter().any(|r| r.is_protocol_incompatible()) {
            "Relay protocol incompatible — update Bloop"
        } else if relays.iter().any(|r| r.auth_denied_reason().is_some()) {
            "Relay access denied"
        } else if relays.iter().any(|r| r.last_error().is_some()) {
            "Relay connection failed — retrying"
        } else {
            "Connecting to relay"
        }
    }
}
#[cfg(test)]
mod launch_tests {
    use super::*;

    /// Bloop runs for weeks in the tray. Transfers that ended are let go of
    /// like old history, and ones still going never are.
    #[tokio::test]
    async fn ended_transfers_do_not_pile_up() -> Result<()> {
        let d = tempfile::tempdir()?;
        let file = d.path().join("a.txt");
        fs::write(&file, "hello")?;
        let (a, _events) = Node::bind(d.path().join("a"), d.path().join("out"), true).await?;
        let to = || EndpointAddr::new(SecretKey::generate().public());
        let going = a.push(to(), prepare(vec![file.clone()])?)?.snapshot().id;
        let failed = a.push(to(), prepare(vec![file.clone()])?)?;
        failed.state("Failed");
        let failed = failed.snapshot().id;
        assert!(a.can_retry(&failed));
        for i in 0..HISTORY + 30 {
            a.record_received(&format!("phone {i}"), vec![(file.clone(), 5)]);
        }
        {
            let jobs = a.jobs.lock().unwrap();
            assert!(jobs.contains_key(&going), "still going");
            assert!(!jobs.contains_key(&failed), "the oldest go first");
            let last = format!("phone {}-", HISTORY + 29);
            assert!(jobs.keys().any(|id| id.starts_with(&last)));
            assert_eq!(jobs.len(), HISTORY + 1);
        }
        assert!(a.can_retry(&going));
        assert!(!a.can_retry(&failed), "nor is its file list kept");
        a.endpoint.close().await;
        Ok(())
    }

    /// Sending the same files again after they ended starts a new transfer,
    /// whichever way the last one ended.
    #[tokio::test]
    async fn an_ended_transfer_never_stands_in_for_a_new_one() -> Result<()> {
        let d = tempfile::tempdir()?;
        let file = d.path().join("a.txt");
        fs::write(&file, "hello")?;
        let (a, _events) = Node::bind(d.path().join("a"), d.path().join("out"), true).await?;
        let to = EndpointAddr::new(SecretKey::generate().public());
        // Nothing here awaits, so the transfer task never gets to run and
        // change the state set by hand.
        for state in ["Complete", "Held", "Failed", "Canceled", "Declined"] {
            let first = a.push(to.clone(), prepare(vec![file.clone()])?)?;
            first.state(state);
            let again = a.push(to.clone(), prepare(vec![file.clone()])?)?;
            assert!(!Arc::ptr_eq(&first, &again), "{state}");
            again.state("Canceled");
        }
        a.endpoint.close().await;
        Ok(())
    }
}
