//! Bloop Interact: calls, and windows shown in them. Off by default.
//!
//! A call is one connection on [`protocol::INTERACT_ALPN`]. The caller opens a
//! stream and both talk about the call on it (`protocol::call`). Between two
//! computers the voice goes beside it as datagrams, which are never sent again
//! and never wait for one another. To a phone it goes over the WebRTC channel
//! the two already have.
//!
//! The microphone and the speakers are opened when a call was accepted, and
//! not before, through [`Sound`], which the app gives. There is one call at a
//! time. A phone can call; it cannot be called.
//!
//! While two talk, each computer can show one of its windows ([`Node::share_window`]),
//! which is `crate::show`. A phone can only watch. In a room it goes to everybody
//! ([`stage`]).
mod lane;
mod room;
mod stage;
#[cfg(test)]
mod tests;

use super::*;
use direct::Order;
use iroh::endpoint::{ConnectError, SendStream};
pub use lane::Lane;
use message::speaks_neither;
use people::What;
use protocol::{
    INTERACT_ALPN,
    call::{Media, Say, put, take},
    screen::{Down, Mark, Mode, Up},
};
pub use room::{RoomView, SeatView};
use show::{Blind, Eyes, Page, Shown, Window, privacy};
pub use stage::StageView;
use tokio::sync::oneshot;
pub use voice::{Sound, Table, Tally, Voice};

/// Bytes of voice that may wait to be sent, a third of a second. What is older
/// is dropped for what is new.
pub(crate) const STALE: usize = 2 << 10;
/// How long it rings.
const RINGS: Duration = Duration::from_secs(if cfg!(test) { 4 } else { 45 });
const ANSWER: Duration = Duration::from_secs(10);
/// The other device says something every second.
const SILENT: Duration = Duration::from_secs(20);
const FEEL: Duration = Duration::from_millis(100);

/// Where a call stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// Looking for the other device.
    Calling,
    /// It rings, there or here.
    Ringing,
    Talking,
    Ended,
}
/// Why it ended. The window has a sentence for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Why {
    /// One of the two hung up.
    Over,
    Declined,
    /// Nobody answered.
    NoAnswer,
    Busy,
    Away,
    /// Calls are off there, or its Bloop is too old for them.
    Off,
    /// Calls with this person are not allowed, here or there.
    NotAllowed,
    /// The connection broke.
    Lost,
    /// The sound of this computer could not be opened.
    NoSound,
    /// There is no direct way to the phone.
    NoChannel,
    /// This person went on at another device of theirs.
    Moved,
}
/// What the window shows of a call.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct View {
    pub peer: String,
    pub incoming: bool,
    pub state: State,
    pub why: Option<Why>,
    pub muted: bool,
    pub they_muted: bool,
    /// Nobody is heard here right now, and nothing is said.
    pub deaf: bool,
    pub they_deaf: bool,
    /// The devices that speak right now. This one is the empty one.
    pub speaking: Vec<String>,
    /// How loud they are here, 1 being as they are.
    pub volume: f32,
    /// Whether there is a microphone right now. Without one the person can
    /// still listen.
    pub mic: bool,
    /// More than a tenth of what the other device says is lost.
    pub weak: bool,
    /// The program whose window is shown to them.
    pub shares: Option<String>,
    /// How much of it the line can take right now.
    pub picture: Mode,
    /// They show a window here.
    pub watches: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wish {
    Wait,
    Answer,
    End,
}
struct Call {
    view: Mutex<View>,
    wish: watch::Sender<Wish>,
    table: Arc<Table>,
    voice: Mutex<Option<Arc<Voice>>>,
    /// The connection while the two talk.
    link: Mutex<Option<Connection>>,
    /// Ends what is shown from here.
    showing: Mutex<Option<watch::Sender<bool>>>,
    /// What is shown here: its packets go in, and what is said about it.
    watching: Mutex<Option<Watching>>,
}
struct Watching {
    packets: mpsc::Sender<Vec<u8>>,
    ups: mpsc::Sender<Up>,
}
/// Everything there is of calls while the module is on.
pub(crate) struct Calls {
    now: Mutex<Option<Arc<Call>>>,
    /// The room this person is in. There is a call or a room, never both.
    room: Mutex<Option<Arc<room::Room>>>,
    /// Who is known to be in which room, while this device is not in it.
    inside: Mutex<room::Inside>,
    volumes: Mutex<BTreeMap<String, f32>>,
    push: AtomicBool,
    changed: watch::Sender<u64>,
    sound: Mutex<Option<Arc<dyn Sound>>>,
    eyes: Mutex<Option<Arc<dyn Eyes>>>,
    /// The page that shows windows, while there is one.
    page: Mutex<Option<Page>>,
    /// Whether this run was told who is trusted. See [`Node::people_loaded`].
    pub(crate) ready: watch::Sender<bool>,
    pub(crate) lane: Arc<Lane>,
    /// The open channels to phones.
    channels: Mutex<BTreeMap<EndpointId, mpsc::Sender<Order>>>,
}
impl Default for Calls {
    fn default() -> Self {
        Self {
            now: Mutex::default(),
            room: Mutex::default(),
            inside: Mutex::default(),
            volumes: Mutex::default(),
            push: AtomicBool::new(false),
            changed: watch::channel(0).0,
            sound: Mutex::default(),
            eyes: Mutex::default(),
            page: Mutex::default(),
            ready: watch::channel(false).0,
            lane: Arc::default(),
            channels: Mutex::default(),
        }
    }
}
impl Calls {
    /// A channel to this phone is about to open. The newest one counts.
    pub(crate) fn channel(&self, id: EndpointId) -> mpsc::Receiver<Order> {
        let (to, orders) = mpsc::channel(64);
        let mut all = self.channels.lock().unwrap();
        all.retain(|_, c| !c.is_closed());
        all.insert(id, to);
        orders
    }
    /// Where people talk, as this person wants it.
    fn table(&self) -> Arc<Table> {
        let table = Table::new();
        table.push_to_talk(self.push.load(Ordering::Relaxed));
        table
    }
    fn volume(&self, who: &str) -> f32 {
        self.volumes.lock().unwrap().get(who).copied().unwrap_or(1.)
    }
    /// What there is of a call or a room right now.
    fn talks(&self) -> Option<Arc<Table>> {
        if let Some(room) = (self.room.lock().unwrap().as_ref()).filter(|r| !r.over()) {
            return Some(room.table.clone());
        }
        let now = self.now.lock().unwrap();
        let call = now.as_ref().filter(|c| c.state() != State::Ended)?;
        Some(call.table.clone())
    }
    /// Begin a call unless there is one, or a room.
    fn begin(&self, peer: &str, incoming: bool) -> Option<Arc<Call>> {
        // In this order everywhere.
        let room = self.room.lock().unwrap();
        let mut now = self.now.lock().unwrap();
        if room.as_ref().is_some_and(|r| !r.over()) {
            return None;
        }
        if now.as_ref().is_some_and(|c| c.state() != State::Ended) {
            return None;
        }
        let call = Arc::new(Call {
            view: Mutex::new(View {
                peer: peer.into(),
                incoming,
                state: State::Calling,
                why: None,
                muted: false,
                they_muted: false,
                deaf: false,
                they_deaf: false,
                speaking: vec![],
                volume: self.volume(peer),
                mic: true,
                weak: false,
                shares: None,
                picture: Mode::Moving,
                watches: false,
            }),
            wish: watch::channel(Wish::Wait).0,
            table: self.table(),
            voice: Mutex::default(),
            link: Mutex::default(),
            showing: Mutex::default(),
            watching: Mutex::default(),
        });
        *now = Some(call.clone());
        drop((now, room));
        self.change();
        Some(call)
    }
    /// The room this person is in right now.
    fn in_room(&self) -> Option<Arc<room::Room>> {
        self.room.lock().unwrap().clone().filter(|r| !r.over())
    }
    fn change(&self) {
        self.changed.send_modify(|n| *n += 1);
    }
    /// Change what the window shows, and say so if it is different.
    fn show(&self, call: &Call, change: impl FnOnce(&mut View)) {
        let mut view = call.view.lock().unwrap();
        let before = view.clone();
        change(&mut view);
        let new = *view != before;
        drop(view);
        if new {
            self.change();
        }
    }
}
impl Call {
    fn state(&self) -> State {
        self.view.lock().unwrap().state
    }
    fn close_pictures(&self) {
        let free = |e: std::sync::PoisonError<_>| e.into_inner();
        self.link.lock().unwrap_or_else(free).take();
        let showing = self
            .showing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(end) = showing {
            end.send_replace(true);
        }
        self.watching
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
    }
}
/// A window shown in a call.
struct InCall(Arc<Node>, Arc<Call>, String);
impl show::Host for InCall {
    fn holds(&self) -> Result<(), String> {
        let talking = self.1.state() == State::Talking && self.0.may(&self.2, What::Call);
        talking.then_some(()).ok_or_else(|| "over".into())
    }
    fn voice_lost(&self) -> u8 {
        let voice = self.1.voice.lock().unwrap().clone();
        voice.map_or(0, |v| v.lost().max(v.theirs()))
    }
    fn page(&self) -> Option<Page> {
        self.0.calls.as_ref()?.page.lock().unwrap().clone()
    }
    fn mode(&self, mode: Mode) {
        if let Some(calls) = &self.0.calls {
            calls.show(&self.1, |v| v.picture = mode);
        }
    }
}
/// Whatever happens to a call, also when its task panics or is dropped, the
/// microphone closes, files get their room back and the window hears of it.
struct Over<'a>(&'a Calls, Arc<Call>, Why);
impl Drop for Over<'_> {
    fn drop(&mut self) {
        let voice = &self.1.voice;
        voice.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.1.table.end();
        self.1.close_pictures();
        self.0.lane.end();
        let why = self.2;
        self.0.show(&self.1, |v| {
            v.state = State::Ended;
            (v.shares, v.watches) = (None, false);
            v.speaking.clear();
            v.why = Some(why);
        });
    }
}

/// The stream of a call, with a reader of its own: reading a frame must not be
/// given up halfway.
struct Line {
    s: SendStream,
    heard: mpsc::Receiver<Option<Say>>,
    reader: tokio::task::JoinHandle<()>,
}
impl Line {
    fn new(s: SendStream, mut r: iroh::endpoint::RecvStream) -> Self {
        let (tx, heard) = mpsc::channel(16);
        let reader = tokio::spawn(async move {
            while let Ok(say) = take::<Say>(&mut r).await {
                if tx.send(say).await.is_err() {
                    return;
                }
            }
        });
        Self { s, heard, reader }
    }
    /// The next thing this version knows, or `None` when the line is gone.
    async fn hear(&mut self) -> Option<Say> {
        loop {
            if let Some(say) = self.heard.recv().await? {
                return Some(say);
            }
        }
    }
    async fn say(&mut self, say: Say) -> Result<()> {
        timeout(ANSWER, put(&mut self.s, &say)).await?
    }
    /// The last word. It still has to get there.
    async fn last(&mut self, c: &Connection, say: Say) {
        if self.say(say).await.is_ok() && self.s.finish().is_ok() {
            let _ = timeout(Duration::from_secs(1), self.s.stopped()).await;
        }
        c.close(0u32.into(), b"");
    }
}
impl Drop for Line {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

impl Node {
    fn calls(&self) -> Result<&Calls> {
        self.calls.as_ref().context("Calls are off.")
    }
    /// What opens the microphone and speakers. Without it nobody can talk.
    pub fn set_sound(&self, sound: Arc<dyn Sound>) {
        if let Some(calls) = &self.calls {
            *calls.sound.lock().unwrap() = Some(sound);
        }
    }
    /// What can see this computer's windows. Without it none can be shown.
    pub fn set_eyes(&self, eyes: Arc<dyn Eyes>) {
        if let Some(calls) = &self.calls {
            *calls.eyes.lock().unwrap() = Some(eyes);
        }
    }
    /// Where windows are drawn, theirs and what they see of this computer's.
    /// Everything comes again from the beginning. `None` when nobody looks.
    pub fn set_page(&self, page: Option<Page>) {
        let Some(calls) = &self.calls else { return };
        let there = page.is_some();
        *calls.page.lock().unwrap() = page;
        if there {
            self.on_window(Up::Anew { all: true });
        }
    }
    /// The windows a person may choose from, each with whether it is private
    /// unless they say otherwise. It may wait for the system.
    pub fn windows_to_share(&self) -> Result<Vec<(Window, bool)>, Blind> {
        let calls = self.calls.as_ref().ok_or(Blind::Failed)?;
        let eyes = calls.eyes.lock().unwrap().clone().ok_or(Blind::Failed)?;
        let judged = |w: Window| match privacy::judge(&w) {
            privacy::Judged::Never => None,
            how => Some((w, how == privacy::Judged::AskFirst)),
        };
        Ok(eyes.windows()?.into_iter().filter_map(judged).collect())
    }
    /// Show a window to who one talks with. `asked`: the person chose it
    /// although it is private at first.
    pub fn share_window(self: &Arc<Self>, window: u32, asked: bool) -> Result<(), Blind> {
        let calls = self.calls.as_ref().ok_or(Blind::Failed)?;
        let eyes = calls.eyes.lock().unwrap().clone().ok_or(Blind::Failed)?;
        let room = calls.in_room();
        let call = calls.now.lock().unwrap().clone();
        if room.is_none() && call.is_none() {
            return Err(Blind::Failed);
        }
        let window = eyes.window(window).ok_or(Blind::Gone)?;
        if !privacy::may_show(&window, asked) {
            return Err(Blind::Private);
        }
        if let Some(room) = room {
            self.show_in_room(&room, eyes, Shown { window, asked });
            return Ok(());
        }
        let call = call.ok_or(Blind::Failed)?;
        let link = call.link.lock().unwrap().clone().ok_or(Blind::Failed)?;
        let (end, ended) = watch::channel(false);
        // The one before it ends.
        let old = call.showing.lock().unwrap().replace(end.clone());
        if let Some(old) = old {
            old.send_replace(true);
        }
        let app = window.app.clone();
        calls.show(&call, |v| (v.shares, v.picture) = (Some(app), Mode::Moving));
        let node = self.clone();
        tokio::spawn(async move {
            let host = Arc::new(InCall(
                node.clone(),
                call.clone(),
                link.remote_id().to_string(),
            ));
            if let Ok(Ok((s, r))) = timeout(ANSWER, link.open_bi()).await {
                show::show(&link, s, r, eyes, Shown { window, asked }, host, ended).await;
            }
            // Unless another window took its place meanwhile.
            let mut now = call.showing.lock().unwrap();
            if now.as_ref().is_some_and(|e| e.same_channel(&end)) {
                *now = None;
                drop(now);
                if let Some(calls) = &node.calls {
                    calls.show(&call, |v| v.shares = None);
                }
            }
        });
        Ok(())
    }
    pub fn stop_sharing(&self) {
        let room = self.calls.as_ref().and_then(Calls::in_room);
        if room.is_some_and(|room| room.stage.stop())
            && let Some(calls) = &self.calls
        {
            calls.change();
        }
        let call = self
            .calls
            .as_ref()
            .and_then(|c| c.now.lock().unwrap().clone());
        let showing = call.and_then(|c| {
            let end = c.showing.lock().unwrap().take()?;
            Some((c, end))
        });
        if let Some((call, end)) = showing {
            end.send_replace(true);
            if let Some(calls) = &self.calls {
                calls.show(&call, |v| v.shares = None);
            }
        }
    }
    /// Say something about the window they show, such as where one points.
    pub fn on_window(&self, up: Up) {
        if let Some(room) = self.calls.as_ref().and_then(Calls::in_room) {
            room.stage.says(up);
            return;
        }
        let call = self
            .calls
            .as_ref()
            .and_then(|c| c.now.lock().unwrap().clone());
        if let Some(call) = call
            && let Some(w) = &*call.watching.lock().unwrap()
        {
            let _ = w.ups.try_send(up);
        }
    }
    /// They show a window. One at a time.
    fn watch_theirs(
        self: &Arc<Self>,
        call: &Arc<Call>,
        s: SendStream,
        r: iroh::endpoint::RecvStream,
    ) {
        let (packets, arrived) = mpsc::channel(512);
        let (ups, says) = mpsc::channel(64);
        let mine = packets.clone();
        // Dropping the one before ends it.
        *call.watching.lock().unwrap() = Some(Watching { packets, ups });
        let (node, call) = (self.clone(), call.clone());
        tokio::spawn(async move {
            let Some(calls) = &node.calls else { return };
            calls.show(&call, |v| v.watches = true);
            let page = |message| {
                let to = calls.page.lock().unwrap().clone();
                if let Some(to) = to {
                    to(message);
                }
            };
            show::watch_window(s, r, arrived, says, page).await;
            let mut now = call.watching.lock().unwrap();
            if now.as_ref().is_none_or(|w| w.packets.same_channel(&mine)) {
                *now = None;
                drop(now);
                calls.show(&call, |v| v.watches = false);
            }
        });
    }
    /// The call there is, or the last one, until [`Node::forget_call`].
    pub fn call_now(&self) -> Option<View> {
        let call = self.calls.as_ref()?.now.lock().unwrap().clone()?;
        let view = call.view.lock().unwrap().clone();
        Some(view)
    }
    /// A call would end with the engine.
    pub fn in_call(&self) -> bool {
        self.calls.as_ref().is_some_and(|c| c.talks().is_some())
    }
    /// How the voice arrives here, for the person who looks into it.
    pub fn call_tally(&self) -> Option<Tally> {
        let call = self.calls.as_ref()?.now.lock().unwrap().clone()?;
        let voice = call.voice.lock().unwrap().clone()?;
        Some(voice.tally())
    }
    /// Counts up whenever something about the call changes. `None` while off.
    pub fn call_changed(&self) -> Option<watch::Receiver<u64>> {
        Some(self.calls.as_ref()?.changed.subscribe())
    }
    pub fn forget_call(&self) {
        if let Some(calls) = &self.calls {
            let mut room = calls.room.lock().unwrap();
            room.take_if(|r| r.over());
            drop(room);
            let mut now = calls.now.lock().unwrap();
            now.take_if(|c| c.state() == State::Ended);
            drop(now);
            calls.change();
        }
    }
    fn wish(&self, wish: Wish) {
        if let Some(call) = (self.calls.as_ref()).and_then(|c| c.now.lock().unwrap().clone()) {
            call.wish.send_replace(wish);
        }
    }
    pub fn answer_call(&self) {
        self.wish(Wish::Answer);
    }
    /// Hang up, decline, or stop calling.
    pub fn end_call(&self) {
        self.wish(Wish::End);
    }
    /// Out of whatever this person is in, before the network starts anew.
    pub async fn hang_up(&self) {
        self.end_call();
        self.leave_room();
        // The other side hears of it first, unless that takes long.
        let gone = async {
            while self.in_call() {
                sleep(Duration::from_millis(50)).await;
            }
        };
        let _ = timeout(Duration::from_secs(5), gone).await;
    }
    pub fn mute_call(&self, on: bool) {
        let Some(calls) = &self.calls else { return };
        // At once, and before anything is said about it.
        if let Some(table) = calls.talks() {
            table.mute(on);
            if !on {
                table.deafen(false);
            }
            self.manner(&table);
        }
    }
    /// Hear nobody for a while, and say nothing either.
    pub fn deafen_call(&self, on: bool) {
        if let Some(table) = self.calls.as_ref().and_then(Calls::talks) {
            table.deafen(on);
            self.manner(&table);
        }
    }
    /// The window shows at once what was just chosen.
    fn manner(&self, table: &Table) {
        let Some(calls) = &self.calls else { return };
        let call = calls.now.lock().unwrap().clone();
        if let Some(call) = call.filter(|c| std::ptr::eq(&*c.table, table)) {
            calls.show(&call, |v| (v.muted, v.deaf) = (table.muted(), table.deaf()));
        }
        calls.change();
    }
    /// How loud a device is here, now and in later calls. 1 is as it is.
    pub fn volume_of(&self, device: &str, volume: f32) {
        let Some(calls) = &self.calls else { return };
        let volume = if volume.is_finite() { volume } else { 1. };
        (calls.volumes.lock().unwrap()).insert(device.into(), volume);
        if let Some(table) = calls.talks() {
            table.volume(device, volume);
        }
        let call = calls.now.lock().unwrap().clone();
        if let Some(call) = call {
            calls.show(&call, |v| {
                if v.peer == device {
                    v.volume = volume;
                }
            });
        }
    }
    /// Only say something while a key is held, now and in later calls.
    pub fn push_to_talk(&self, on: bool) {
        let Some(calls) = &self.calls else { return };
        calls.push.store(on, Ordering::Relaxed);
        if let Some(table) = calls.talks() {
            table.push_to_talk(on);
        }
    }
    /// The key is held, or not any more.
    pub fn talk_key(&self, held: bool) {
        if let Some(table) = self.calls.as_ref().and_then(Calls::talks) {
            table.key(held);
        }
    }
    /// How loud the microphone is right now, if somebody talks.
    pub fn mic_level(&self) -> Option<f32> {
        Some(self.calls.as_ref()?.talks()?.level())
    }
    /// Call a device. How it goes is in [`Node::call_now`].
    pub fn call(self: &Arc<Self>, to: EndpointAddr) -> Result<()> {
        let calls = self.calls()?;
        let peer = to.id.to_string();
        ensure!(
            self.may(&peer, What::Call),
            "Calls with them are not allowed."
        );
        let call = calls.begin(&peer, false).context("You are in a call.")?;
        let node = self.clone();
        tokio::spawn(async move {
            let Ok(calls) = node.calls() else { return };
            let mut over = Over(calls, call.clone(), Why::Lost);
            over.2 = node.place_call(&call, to).await;
        });
        Ok(())
    }
    async fn place_call(self: &Arc<Self>, call: &Arc<Call>, to: EndpointAddr) -> Why {
        let Ok(calls) = self.calls() else {
            return Why::Off;
        };
        let mut wish = call.wish.subscribe();
        let off = AtomicBool::new(false);
        let dialing = self.dial(to, |a| async {
            let c = self.endpoint.connect(a, INTERACT_ALPN).await;
            if c.as_ref().is_err_and(|e: &ConnectError| speaks_neither(e)) {
                off.store(true, Ordering::Relaxed);
            }
            Ok(c?)
        });
        let c = tokio::select! {
            c = dialing => match c {
                Ok(c) => c,
                Err(_) if off.load(Ordering::Relaxed) => return Why::Off,
                Err(_) => return Why::Away,
            },
            _ = hung_up(&mut wish) => return Why::Over,
        };
        let Ok((s, r)) = c.open_bi().await else {
            return Why::Lost;
        };
        let mut line = Line::new(s, r);
        let quick = true;
        let media = Media::Quic;
        if line.say(Say::Call { media, quick }).await.is_err() {
            return Why::Lost;
        }
        let until = tokio::time::Instant::now() + RINGS + ANSWER;
        let quick = loop {
            tokio::select! {
                say = line.hear() => match say {
                    Some(Say::Ringing) => calls.show(call, |v| v.state = State::Ringing),
                    Some(Say::Accepted { quick, .. }) => break quick,
                    Some(Say::Declined) => return Why::Declined,
                    Some(Say::Busy) => return Why::Busy,
                    Some(Say::Refused) => return Why::NotAllowed,
                    Some(Say::Bye) => return Why::NoAnswer,
                    Some(_) => {}
                    None => return Why::Lost,
                },
                _ = hung_up(&mut wish) => {
                    line.last(&c, Say::Bye).await;
                    return Why::Over;
                }
                _ = tokio::time::sleep_until(until) => {
                    line.last(&c, Say::Bye).await;
                    return Why::NoAnswer;
                }
            }
        };
        self.talk(call, &c, line, (media, quick)).await
    }
    /// Another device calls.
    pub(super) async fn take_call(self: &Arc<Self>, c: &Connection) -> Result<()> {
        let calls = self.calls()?;
        let peer = c.remote_id().to_string();
        // Until the app has started, a friend still looks like a stranger.
        let mut ready = calls.ready.subscribe();
        timeout(ANSWER, ready.wait_for(|ready| *ready))
            .await
            .context("Still starting")??;
        let (s, r) = timeout(ANSWER, c.accept_bi()).await??;
        let mut line = Line::new(s, r);
        let (media, quick) = match timeout(ANSWER, line.hear()).await? {
            Some(Say::Call { media, quick }) => (media, quick && media == Media::Quic),
            Some(say) => return self.take_room(c, line, say).await,
            None => anyhow::bail!("Not a call"),
        };
        if !self.may(&peer, What::Call) {
            line.last(c, Say::Refused).await;
            return Ok(());
        }
        let Some(call) = calls.begin(&peer, true) else {
            line.last(c, Say::Busy).await;
            return Ok(());
        };
        let mut over = Over(calls, call.clone(), Why::Lost);
        over.2 = self.ring_here(calls, &call, c, line, (media, quick)).await;
        Ok(())
    }
    async fn ring_here(
        self: &Arc<Self>,
        calls: &Calls,
        call: &Arc<Call>,
        c: &Connection,
        mut line: Line,
        way: (Media, bool),
    ) -> Why {
        if line.say(Say::Ringing).await.is_err() {
            return Why::Lost;
        }
        calls.show(call, |v| v.state = State::Ringing);
        let mut wish = call.wish.subscribe();
        let until = tokio::time::Instant::now() + RINGS;
        let wished = loop {
            tokio::select! {
                w = decided(&mut wish) => break w,
                say = line.hear() => match say {
                    // They gave up.
                    Some(Say::Bye) => return Why::NoAnswer,
                    Some(_) => {}
                    None => return Why::Lost,
                },
                _ = tokio::time::sleep_until(until) => {
                    line.last(c, Say::Bye).await;
                    return Why::NoAnswer;
                }
            }
        };
        if wished == Wish::End {
            line.last(c, Say::Declined).await;
            return Why::Declined;
        }
        let (quick, stay) = (way.1, None);
        if line.say(Say::Accepted { quick, stay }).await.is_err() {
            return Why::Lost;
        }
        self.talk(call, c, line, way).await
    }
    /// The way for the voice. For a phone it is agreed on first.
    async fn way(
        &self,
        calls: &Calls,
        c: &Connection,
        line: &mut Line,
        (media, quick): (Media, bool),
    ) -> Result<Arc<Voice>, Why> {
        if media == Media::Quic {
            let out = c.clone();
            let send = move |n, opus: &[u8]| {
                let _ = out.send_datagram(voice::seal_packet(n, opus).into());
            };
            let lane = match quick {
                true => voice::Lane::Quick,
                false => voice::Lane::Quic,
            };
            return Voice::new(lane, Box::new(send)).map_err(|_| Why::NoSound);
        }
        let channel = calls.channels.lock().unwrap().get(&c.remote_id()).cloned();
        let Some(channel) = channel.filter(|c| !c.is_closed()) else {
            line.last(c, Say::NoChannel).await;
            return Err(Why::NoChannel);
        };
        let out = channel.clone();
        // A full channel drops it, as a network does.
        let send = move |n, opus: &[u8]| {
            let _ = out.try_send(Order::Say(n, opus.to_vec()));
        };
        let voice = Voice::new(voice::Lane::Rtc, Box::new(send)).map_err(|_| Why::NoSound)?;
        let agreed = timeout(ANSWER, async {
            loop {
                match line.hear().await.ok_or(Why::Lost)? {
                    Say::Offer { sdp } => {
                        let (tx, answer) = oneshot::channel();
                        let order = Order::Voice(sdp, voice.clone(), tx);
                        channel.send(order).await.map_err(|_| Why::NoChannel)?;
                        let sdp = (answer.await.map_err(|_| Why::NoChannel)?)
                            .map_err(|_| Why::NoChannel)?;
                        return line.say(Say::Answer { sdp }).await.map_err(|_| Why::Lost);
                    }
                    Say::Bye => return Err(Why::Over),
                    _ => {}
                }
            }
        });
        match agreed.await.unwrap_or(Err(Why::Lost)) {
            Ok(()) => Ok(voice),
            Err(why) => {
                if why == Why::NoChannel {
                    line.last(c, Say::NoChannel).await;
                }
                Err(why)
            }
        }
    }
    async fn talk(
        self: &Arc<Self>,
        call: &Arc<Call>,
        c: &Connection,
        mut line: Line,
        way: (Media, bool),
    ) -> Why {
        let Ok(calls) = self.calls() else {
            return Why::Off;
        };
        // Agreeing on a way to a phone may take seconds. Who hangs up meanwhile
        // must not have their microphone opened after that.
        let mut wish = call.wish.subscribe();
        let agreed = tokio::select! {
            biased;
            _ = hung_up(&mut wish) => None,
            way = self.way(calls, c, &mut line, way) => Some(way),
        };
        let voice = match agreed {
            Some(Ok(voice)) => voice,
            Some(Err(why)) => return why,
            None => {
                line.last(c, Say::Bye).await;
                return Why::Over;
            }
        };
        *call.voice.lock().unwrap() = Some(voice.clone());
        let peer = c.remote_id().to_string();
        let volume = calls.volume(&peer);
        (call.table).sit(&peer, voice.clone(), way.0 == Media::Rtc, volume);
        calls.lane.begin();
        let sound = calls.sound.lock().unwrap().clone();
        let opened = tokio::task::spawn_blocking({
            let call = call.clone();
            move || {
                if *call.wish.borrow() == Wish::End {
                    return Err("Hung up".into());
                }
                sound.ok_or("No sound")?.open(call.table.clone())
            }
        });
        let devices = match opened.await {
            Ok(Ok(devices)) => {
                calls.show(call, |v| {
                    (v.state, v.mic) = (State::Talking, call.table.mic())
                });
                devices
            }
            _ => {
                line.last(c, Say::Bye).await;
                return match *call.wish.borrow() == Wish::End {
                    true => Why::Over,
                    false => Why::NoSound,
                };
            }
        };
        *call.link.lock().unwrap() = Some(c.clone());
        let _quick = Quick::new();
        let why = self.while_talking(calls, call, c, &mut line, &voice).await;
        call.table.end();
        call.close_pictures();
        // Closing a device may take a moment, and nobody should wait for it.
        let closed = tokio::task::spawn_blocking(move || drop(devices));
        if why != Why::Lost {
            line.last(c, Say::Bye).await;
        }
        let _ = closed.await;
        why
    }
    async fn while_talking(
        self: &Arc<Self>,
        calls: &Calls,
        call: &Arc<Call>,
        c: &Connection,
        line: &mut Line,
        voice: &Voice,
    ) -> Why {
        let peer = c.remote_id().to_string();
        let mut wish = call.wish.subscribe();
        let mut feel = tokio::time::interval(FEEL);
        let (mut ticks, mut last) = (0u32, Instant::now());
        let mut told = Told::default();
        let mut weak = voice::Weak::default();
        loop {
            tokio::select! {
                packet = c.read_datagram() => match packet {
                    Ok(p) => if let Some((n, opus)) = voice::open_packet(&p) {
                        voice.take(n, opus);
                    } else if let Some(w) = &*call.watching.lock().unwrap() {
                        // Full means lost, as on any network.
                        let _ = w.packets.try_send(p.to_vec());
                    },
                    Err(_) => return Why::Lost,
                },
                theirs = c.accept_bi() => match theirs {
                    Ok((s, r)) => self.watch_theirs(call, s, r),
                    Err(_) => return Why::Lost,
                },
                say = line.hear() => {
                    last = Instant::now();
                    match say {
                        Some(Say::Muted { on }) => calls.show(call, |v| v.they_muted = on),
                        Some(Say::Deaf { on }) => calls.show(call, |v| v.they_deaf = on),
                        Some(Say::Heard { lost }) => voice.they_lose(lost),
                        Some(Say::Bye) => return Why::Over,
                        Some(_) => {}
                        None => return Why::Lost,
                    }
                }
                _ = hung_up(&mut wish) => return Why::Over,
                _ = feel.tick() => {
                    if let Some(trip) = trip(c) {
                        calls.lane.feel(trip);
                    }
                    if told.tell(line, &call.table).await.is_err() {
                        return Why::Lost;
                    }
                    // It can be pulled out and come back.
                    let table = &call.table;
                    calls.show(call, |v| (v.mic, v.speaking) = (table.mic(), table.speaking()));
                    ticks += 1;
                    if !ticks.is_multiple_of(10) {
                        continue;
                    }
                    // Asked again all the time: a person can be blocked meanwhile.
                    if !self.may(&peer, What::Call) {
                        return Why::NotAllowed;
                    }
                    if last.elapsed() > SILENT {
                        return Why::Lost;
                    }
                    let lost = voice.lost();
                    let weak = weak.feel(lost);
                    calls.show(call, |v| v.weak = weak);
                    if line.say(Say::Heard { lost }).await.is_err() {
                        return Why::Lost;
                    }
                }
            }
        }
    }
}
/// What the other device was told about this one.
#[derive(Default)]
struct Told {
    muted: bool,
    deaf: bool,
}
impl Told {
    async fn tell(&mut self, line: &mut Line, table: &Table) -> Result<()> {
        let (muted, deaf) = (table.muted() || table.deaf(), table.deaf());
        if self.muted != muted {
            line.say(Say::Muted { on: muted }).await?;
        }
        if self.deaf != deaf {
            line.say(Say::Deaf { on: deaf }).await?;
        }
        *self = Self { muted, deaf };
        Ok(())
    }
}
/// The person here wants no more of the call.
async fn hung_up(wish: &mut watch::Receiver<Wish>) {
    let _ = wish.wait_for(|w| *w == Wish::End).await;
}
/// The person here answers or declines.
async fn decided(wish: &mut watch::Receiver<Wish>) -> Wish {
    let wish = wish.wait_for(|w| *w != Wish::Wait).await;
    wish.map_or(Wish::End, |w| *w)
}
/// The round trip on the way the connection uses now.
pub(crate) fn trip(c: &Connection) -> Option<Duration> {
    let paths = c.paths();
    let path = paths.iter().find(|p| p.is_selected());
    Some(path.or(paths.iter().next())?.stats().rtt)
}
