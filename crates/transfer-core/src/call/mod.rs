//! Bloop Interact: calls. Off by default, and unfinished: it has no screen yet
//! ([`Module::built`]).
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
mod lane;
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
};
use tokio::sync::oneshot;
pub use voice::{Sound, Tally, Voice};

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
}
/// What the window shows of a call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct View {
    pub peer: String,
    pub incoming: bool,
    pub state: State,
    pub why: Option<Why>,
    pub muted: bool,
    pub they_muted: bool,
    /// Whether there is a microphone right now. Without one the person can
    /// still listen.
    pub mic: bool,
    /// More than a tenth of what the other device says is lost.
    pub weak: bool,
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
    voice: Mutex<Option<Arc<Voice>>>,
}
/// Everything there is of calls while the module is on.
pub(crate) struct Calls {
    now: Mutex<Option<Arc<Call>>>,
    changed: watch::Sender<u64>,
    sound: Mutex<Option<Arc<dyn Sound>>>,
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
            changed: watch::channel(0).0,
            sound: Mutex::default(),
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
    /// Begin a call unless there is one.
    fn begin(&self, peer: &str, incoming: bool) -> Option<Arc<Call>> {
        let mut now = self.now.lock().unwrap();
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
                mic: true,
                weak: false,
            }),
            wish: watch::channel(Wish::Wait).0,
            voice: Mutex::default(),
        });
        *now = Some(call.clone());
        drop(now);
        self.change();
        Some(call)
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
}
/// Whatever happens to a call, also when its task panics or is dropped, the
/// microphone closes, files get their room back and the window hears of it.
struct Over<'a>(&'a Calls, Arc<Call>, Why);
impl Drop for Over<'_> {
    fn drop(&mut self) {
        if let Some(voice) = self
            .1
            .voice
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            voice.end();
        }
        self.0.lane.end();
        let why = self.2;
        self.0.show(&self.1, |v| {
            v.state = State::Ended;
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
    /// The call there is, or the last one, until [`Node::forget_call`].
    pub fn call_now(&self) -> Option<View> {
        let call = self.calls.as_ref()?.now.lock().unwrap().clone()?;
        let view = call.view.lock().unwrap().clone();
        Some(view)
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
    pub fn mute_call(&self, on: bool) {
        let Some(calls) = &self.calls else { return };
        let Some(call) = calls.now.lock().unwrap().clone() else {
            return;
        };
        // At once, and before anything is said about it.
        if let Some(voice) = call.voice.lock().unwrap().as_ref() {
            voice.mute(on);
        }
        calls.show(&call, |v| v.muted = on);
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
        if line.say(Say::Call { media: Media::Quic }).await.is_err() {
            return Why::Lost;
        }
        let until = tokio::time::Instant::now() + RINGS + ANSWER;
        loop {
            tokio::select! {
                say = line.hear() => match say {
                    Some(Say::Ringing) => calls.show(call, |v| v.state = State::Ringing),
                    Some(Say::Accepted) => break,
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
        }
        self.talk(call, &c, line, Media::Quic).await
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
        let Some(Say::Call { media }) = timeout(ANSWER, line.hear()).await? else {
            anyhow::bail!("Not a call");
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
        over.2 = self.ring_here(calls, &call, c, line, media).await;
        Ok(())
    }
    async fn ring_here(
        self: &Arc<Self>,
        calls: &Calls,
        call: &Arc<Call>,
        c: &Connection,
        mut line: Line,
        media: Media,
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
        if line.say(Say::Accepted).await.is_err() {
            return Why::Lost;
        }
        self.talk(call, c, line, media).await
    }
    /// The way for the voice. For a phone it is agreed on first.
    async fn way(
        &self,
        calls: &Calls,
        c: &Connection,
        line: &mut Line,
        media: Media,
    ) -> Result<Arc<Voice>, Why> {
        if media == Media::Quic {
            let out = c.clone();
            let send = move |n, opus: &[u8]| {
                let _ = out.send_datagram(voice::seal_packet(n, opus).into());
            };
            return Voice::new(voice::Lane::Quic, Box::new(send)).map_err(|_| Why::NoSound);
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
        media: Media,
    ) -> Why {
        let Ok(calls) = self.calls() else {
            return Why::Off;
        };
        let voice = match self.way(calls, c, &mut line, media).await {
            Ok(voice) => voice,
            Err(why) => return why,
        };
        // Muted before it began counts, and so does muting right now.
        {
            let mut place = call.voice.lock().unwrap();
            voice.mute(call.view.lock().unwrap().muted);
            *place = Some(voice.clone());
        }
        calls.lane.begin();
        let sound = calls.sound.lock().unwrap().clone();
        let opened = tokio::task::spawn_blocking({
            let voice = voice.clone();
            move || sound.ok_or("No sound")?.open(voice)
        });
        let devices = match opened.await {
            Ok(Ok(devices)) => {
                calls.show(call, |v| (v.state, v.mic) = (State::Talking, voice.mic()));
                devices
            }
            _ => {
                line.last(c, Say::Bye).await;
                return Why::NoSound;
            }
        };
        let why = self.while_talking(calls, call, c, &mut line, &voice).await;
        voice.end();
        // Closing a device may take a moment, and nobody should wait for it.
        let closed = tokio::task::spawn_blocking(move || drop(devices));
        if why != Why::Lost {
            line.last(c, Say::Bye).await;
        }
        let _ = closed.await;
        why
    }
    async fn while_talking(
        &self,
        calls: &Calls,
        call: &Call,
        c: &Connection,
        line: &mut Line,
        voice: &Voice,
    ) -> Why {
        let peer = c.remote_id().to_string();
        let mut wish = call.wish.subscribe();
        let mut feel = tokio::time::interval(FEEL);
        let (mut ticks, mut said, mut last) = (0u32, false, Instant::now());
        loop {
            tokio::select! {
                packet = c.read_datagram() => match packet {
                    Ok(p) => if let Some((n, opus)) = voice::open_packet(&p) {
                        voice.take(n, opus);
                    },
                    Err(_) => return Why::Lost,
                },
                say = line.hear() => {
                    last = Instant::now();
                    match say {
                        Some(Say::Muted { on }) => calls.show(call, |v| v.they_muted = on),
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
                    if voice.muted() != said {
                        said = !said;
                        if line.say(Say::Muted { on: said }).await.is_err() {
                            return Why::Lost;
                        }
                    }
                    // It can be pulled out and come back.
                    calls.show(call, |v| v.mic = voice.mic());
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
                    calls.show(call, |v| v.weak = lost > 10);
                    if line.say(Say::Heard { lost }).await.is_err() {
                        return Why::Lost;
                    }
                }
            }
        }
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
fn trip(c: &Connection) -> Option<Duration> {
    let paths = c.paths();
    let path = paths.iter().find(|p| p.is_selected());
    Some(path.or(paths.iter().next())?.stats().rtt)
}
