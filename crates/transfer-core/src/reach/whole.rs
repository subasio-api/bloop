//! The whole screen of this computer on another one of the same person, with its
//! mouse and keyboard ([`glass`]). Never for a phone, a friend or an agent.
//!
//! It needs, in this order: a computer of the person's own; a lease of Level 4,
//! unlocked there; and a yes of its own from the person here, because it shows
//! private windows, which nothing else in Reach ever does. All of it is looked at
//! again ten times a second. Before anything is done with mouse or keys, the person
//! at this computer comes first, and then the rules give a permit for it.
//!
//! Each side sends on a line it opened itself, because only who opens one chooses how it
//! sends. So the computer that is seen opens one in turn, once it agreed.
//!
//! What captures, shows and touches is the app's ([`Stage`], [`Seat`]).
use super::apart::{self, Apart};
use super::glass::Held;
use super::*;
use crate::people::Kind;
use ::glass::wire::{ALPN, LONGEST_SAY, Pieces};
pub use ::glass::{
    Mode,
    wire::{Codec, End, Say, Screen, Shut, pieces},
};
use iroh::endpoint::{ConnectOptions, QuicTransportConfig, RecvStream, SendStream};
use noq_proto::congestion::{Controller, ControllerFactory};
use reach_policy::Level3TimeBoxedGlass as Glass;
use std::{any::Any, sync::RwLock};

/// How often it is looked whether it may go on.
const AGAIN: Duration = Duration::from_millis(100);
/// How often a test build notes how it goes.
const NOTE: Duration = Duration::from_secs(1);
/// A line that says nothing for this long is gone.
const SILENT: Duration = Duration::from_secs(8);
/// The longest datagram. Every way takes it, so it needn't change when the way does.
const ROOM: usize = 1150;
/// What may wait to be sent. Glass hands packets over at the speed the line takes them,
/// so hardly anything does. When the line stops all the same, the oldest are thrown away:
/// a picture that waited for seconds is of no use, and would only hold up newer ones.
const WAITS: usize = 256 << 10;
/// What may wait to be read. Whoever reads does nothing else, so this never fills up.
const COMES: usize = 8 << 20;

/// Sends datagrams, all of them at once.
pub type Out = Arc<dyn Fn(Vec<Vec<u8>>) + Send + Sync>;
/// Asked before anything is done with mouse or keys, each time: whether it may be now.
/// It is told whether the pointer only moves.
pub type MayTouch = Arc<dyn Fn(bool) -> bool + Send + Sync>;

#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub screen: u32,
    pub codec: Codec,
    pub mode: Mode,
    /// What the viewer has use for: size, and pictures a second.
    pub most: (u32, u32),
    pub per_second: u32,
    /// The longest datagram.
    pub room: usize,
    /// What this computer plays is wanted too.
    pub sound: bool,
    /// What is copied here is told there.
    pub copies: bool,
}
/// Everything that shows a screen may do. It asks and sees nothing else.
pub struct Way {
    pub out: Out,
    /// Without it nothing here may be touched.
    pub may: Option<MayTouch>,
    /// What the viewer has to know. [`Say::End`] when it can't go on.
    pub say: Box<dyn FnMut(Say) + Send>,
}
/// What can show this computer's whole screen and use its mouse and keyboard. Opens
/// nothing before [`Stage::begin`].
pub trait Stage: Send + Sync {
    /// What it can send pictures in.
    fn codecs(&self) -> Vec<Codec>;
    fn screens(&self) -> Vec<Screen>;
    fn begin(&self, wanted: &Wanted, way: Way) -> Result<Box<dyn Playing>, String>;
}
/// A screen that is being shown. Dropping it ends that and lets go of every key and
/// button, before it returns.
pub trait Playing: Send + Sync {
    /// A datagram of the viewer.
    fn read(&self, datagram: &[u8]);
    /// Somebody is at this computer: nothing may stay pressed from afar.
    fn let_go(&self);
    /// The line takes another way. `narrow`: through a public relay.
    fn changed(&self, _narrow: bool) {}
    /// This was copied there, as [`pieces`] took it apart.
    fn paste(&self, _copied: &[u8]) {}
    /// How it goes, for the notes of a test build.
    fn tells(&self) -> String {
        String::new()
    }
}
/// The window here in which another computer is seen. Dropping it closes that.
pub trait Seat: Send + Sync {
    fn read(&self, datagram: &[u8]);
    fn hear(&self, say: Say);
    /// The line takes another way.
    fn changed(&self) {}
    /// The networks keep the two apart, and nothing helps, so it is slow. Or no longer.
    fn apart(&self, _is: bool) {}
    /// This was copied there, as [`pieces`] took it apart.
    fn paste(&self, _copied: &[u8]) {}
    /// The next piece of what was copied here. Asked for again and again.
    fn copied(&self) -> Option<Say> {
        None
    }
    /// The person wants to see the next screen of that computer.
    fn next_screen(&self) -> bool {
        false
    }
    /// Files the person dropped into the window.
    fn dropped(&self) -> Vec<PathBuf> {
        vec![]
    }
    /// Asked once a second: what the person should know about the line may be told.
    fn look(&self) {}
    /// Over, and why if not because the person closed it.
    fn over(&self) -> Option<Option<String>>;
    /// How it goes, for the notes of a test build.
    fn tells(&self) -> String {
        String::new()
    }
}
/// What the viewer has.
#[derive(Clone, Debug)]
pub struct Eyes {
    /// What it can show, the best first.
    pub codecs: Vec<Codec>,
    pub mode: Mode,
    pub size: (u32, u32),
    pub refresh: u32,
    pub sound: bool,
    pub copies: bool,
}
/// The most that can be copied at once, packed.
const MOST_COPIED: usize = 32 << 20;

/// Glass itself judges how much the line takes, by growing delay and before anything is
/// lost, and never sends while pictures are stuck. A second judge under it would only
/// make packets stand in line, so this one lets everything through at once.
#[derive(Clone, Copy, Debug)]
struct Through;
impl Controller for Through {
    fn on_congestion_event(&mut self, _: Instant, _: Instant, _: bool, _: bool, _: u64, _: u64) {}
    fn on_mtu_update(&mut self, _: u16) {}
    /// From here on QUIC does not spread packets out either.
    fn window(&self) -> u64 {
        1 << 33
    }
    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(*self)
    }
    fn initial_window(&self) -> u64 {
        self.window()
    }
    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}
struct Factory;
impl ControllerFactory for Factory {
    fn build(self: Arc<Self>, _: Instant, _: u16) -> Box<dyn Controller> {
        Box::new(Through)
    }
}
fn line() -> QuicTransportConfig {
    QuicTransportConfig::builder()
        .congestion_controller_factory(Arc::new(Factory))
        .datagram_send_buffer_size(WAITS)
        .datagram_receive_buffer_size(Some(COMES))
        .max_idle_timeout(SILENT.try_into().ok())
        .keep_alive_interval(Duration::from_secs(1))
        .build()
}
/// Which way a line takes, without saying where that is.
fn way(c: &Connection) -> String {
    let paths = c.paths();
    let all = paths.iter().map(|p| {
        let kind = match p.remote_addr() {
            iroh::TransportAddr::Relay(url) if protocol::is_bloop_relay(url) => "own relay",
            iroh::TransportAddr::Relay(_) => "relay",
            _ => "direct",
        };
        let used = if p.is_selected() { "" } else { " unused" };
        format!("{kind}{used} {} ms", p.stats().rtt.as_millis())
    });
    all.collect::<Vec<_>>().join(" + ")
}
/// Notices when a line takes another way.
struct Watch(Connection, Option<iroh::TransportAddr>);
impl Watch {
    fn new(c: &Connection) -> Self {
        Self(c.clone(), None)
    }
    /// Whether it took another one since it was asked last, and then whether through a
    /// relay. The first way counts too.
    fn new_way(&mut self) -> Option<bool> {
        let paths = self.0.paths();
        let now = paths.iter().find(|p| p.is_selected())?;
        let to = now.remote_addr().clone();
        let narrow = apart::narrow(&now);
        (self.1.as_ref() != Some(&to)).then(|| {
            self.1 = Some(to);
            narrow
        })
    }
}
pub(crate) async fn say(s: &mut SendStream, say: &Say) -> Result<()> {
    let bytes = say.write().map_err(|e| anyhow::anyhow!(e))?;
    Ok(timeout(ANSWER, s.write_all(&bytes)).await??)
}
/// The next thing the other one says. What a later version says is skipped.
async fn hear(r: &mut RecvStream) -> Result<Say> {
    loop {
        let mut long = [0; 4];
        r.read_exact(&mut long).await?;
        let long = u32::from_be_bytes(long) as usize;
        ensure!(long <= LONGEST_SAY, "Too long");
        let mut bytes = vec![0; long];
        r.read_exact(&mut bytes).await?;
        if let Some(say) = Say::read(&bytes) {
            return Ok(say);
        }
    }
}
/// Ends when the line or the stream does.
pub(crate) fn hears(mut r: RecvStream) -> mpsc::Receiver<Say> {
    let (tell, told) = mpsc::channel(16);
    tokio::spawn(async move {
        while let Ok(say) = hear(&mut r).await {
            if tell.send(say).await.is_err() {
                return;
            }
        }
    });
    told
}
/// Every datagram at once and on a thread of its own, so nothing else that is busy
/// holds up the picture or the hand. Ends with the line.
fn reads(c: &Connection, read: impl Fn(&[u8]) + Send + 'static) -> Result<()> {
    let (c, runs) = (c.clone(), tokio::runtime::Handle::current());
    std::thread::Builder::new()
        .name("glass line".into())
        .spawn(move || {
            runs.block_on(async {
                while let Ok(datagram) = c.read_datagram().await {
                    read(&datagram);
                }
            });
        })?;
    Ok(())
}
fn sends(c: &Connection, on: &Arc<AtomicBool>) -> Out {
    // With the settings of any other line most of a picture would wait for its turn.
    #[cfg(test)]
    assert!(c.paths().iter().all(|p| p.stats().cwnd >= 1 << 32));
    // Nor may seconds of old pictures wait here when the line is slow.
    #[cfg(test)]
    assert!(c.datagram_send_buffer_space() <= 256 << 10);
    let (c, on) = (c.clone(), on.clone());
    Arc::new(move |all| {
        for datagram in all {
            if !on.load(SeqCst) {
                return;
            }
            // One that can't go now is worth nothing later.
            let _ = c.send_datagram(datagram.into());
        }
    })
}
/// The screen that is being shown, if one is by now.
#[derive(Clone, Default)]
struct Plays(Arc<RwLock<Option<Box<dyn Playing>>>>);
impl Plays {
    fn with(&self, does: impl FnOnce(&dyn Playing)) -> bool {
        let playing = self.0.read().unwrap_or_else(|e| e.into_inner());
        playing.as_deref().map(does).is_some()
    }
    fn set(&self, new: Box<dyn Playing>) {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = Some(new);
    }
    /// Waits until all of it has ended and nothing is held any more.
    async fn clear(&self) {
        let me = self.clone();
        let ended = spawn_blocking(move || {
            let old = (me.0.write().unwrap_or_else(|e| e.into_inner())).take();
            drop(old);
        });
        let _ = ended.await;
    }
}
/// The computers whose pictures are expected here.
#[derive(Default)]
pub(crate) struct Expected(Mutex<HashMap<EndpointId, mpsc::Sender<Connection>>>);
impl Expected {
    fn from(&self, id: EndpointId) -> mpsc::Receiver<Connection> {
        let (tell, told) = mpsc::channel(1);
        let mut all = self.0.lock().unwrap();
        all.retain(|_, x| !x.is_closed());
        all.insert(id, tell);
        told
    }
    /// Who waits for pictures of this computer, if anybody still does.
    fn by(&self, id: EndpointId) -> Option<mpsc::Sender<Connection>> {
        let all = self.0.lock().unwrap();
        all.get(&id).filter(|x| !x.is_closed()).cloned()
    }
}
/// Hangs up, whatever happened.
struct HangUp(Connection);
impl Drop for HangUp {
    fn drop(&mut self) {
        self.0.close(0u32.into(), b"");
    }
}

/// Says whether the other computer may go on, and whether it may do this one thing.
struct Judge {
    reach: Weak<Reach>,
    node: Weak<Node>,
    device: String,
    peer: PeerKey,
    lease: String,
    all: work::Operator,
    glass: Mutex<Arc<Session<Glass>>>,
    /// The person's yes. False once they took it back.
    yes: Arc<AtomicBool>,
    /// The mouse and keyboard. Nothing is touched if it can't be noticed whether
    /// somebody sits here.
    held: Option<Held>,
}
fn ends(why: Denied) -> End {
    match why {
        Denied::Locked => End::Locked,
        _ => End::NotAllowed,
    }
}
impl Judge {
    fn new(
        node: &Arc<Node>,
        reach: &Arc<Reach>,
        device: &str,
        peer: PeerKey,
    ) -> Result<Judge, End> {
        let found = reach.desk(|d| {
            let given = d.gate.leases_of(peer);
            let given = given.iter().find(|g| g.scope == Scope::Level4Operator);
            let lease = given.ok_or(Denied::NoLease)?.id.to_string();
            let all = d.session::<Level4Operator>(peer, &lease)?;
            all.is_open()?;
            let Some(yes) = d.whole.get(&peer).cloned() else {
                return Ok(None);
            };
            let glass = Mutex::new(d.session::<Glass>(peer, &lease)?);
            Ok(Some((lease, all, yes, glass)))
        });
        let (lease, all, yes, glass) = found.map_err(ends)?.ok_or(End::Ask)?;
        let held = (reach.grip()).filter(|h| h.lock().is_ok_and(|h| h.is_some()));
        Ok(Judge {
            reach: Arc::downgrade(reach),
            node: Arc::downgrade(node),
            device: device.into(),
            peer,
            lease,
            all,
            glass,
            yes,
            held,
        })
    }
    fn session(&self) -> Arc<Session<Glass>> {
        (self.glass.lock().unwrap_or_else(|e| e.into_inner())).clone()
    }
    /// Asked ten times a second, also when nothing comes from afar.
    fn allowed(&self) -> Result<(), End> {
        let own = (self.node.upgrade()).is_some_and(|n| n.own_computer(&self.device));
        if !own {
            return Err(End::NotYours);
        }
        self.all.is_open().map_err(ends)?;
        if !self.yes.load(SeqCst) {
            return Err(End::NotAllowed);
        }
        // What stands beside an open lease lasts four hours at most, and is given
        // again for as long as that one is open.
        if self.session().check().is_err() {
            let reach = self.reach.upgrade().ok_or(End::NotAllowed)?;
            let new = reach.desk(|d| d.session::<Glass>(self.peer, &self.lease));
            *self.glass.lock().unwrap_or_else(|e| e.into_inner()) = new.map_err(ends)?;
        }
        Ok(())
    }
    /// Whether somebody sits at this computer. None while an agent's touch, which
    /// looks for itself, has the mouse.
    fn person(&self) -> Option<bool> {
        let mut grip = self.held.as_ref()?.try_lock().ok()?;
        Some(show::person_first(&mut **grip.as_mut()?).is_err())
    }
    fn may(&self, moves: bool) -> bool {
        // Whoever has it for a moment gives it back at once, but for an agent.
        let until = Instant::now() + Duration::from_millis(2);
        let person = loop {
            match self.person() {
                None if self.held.is_some() && Instant::now() < until => std::thread::yield_now(),
                found => break found,
            }
        };
        if person != Some(false) || !self.yes.load(SeqCst) {
            return false;
        }
        if !moves && let Some(pilot) = self.reach.upgrade().and_then(|r| r.pilot()) {
            pilot.take_over(self.peer);
        }
        self.all.used().is_ok() && self.session().input().is_ok()
    }
}
/// Takes away what the window shows about it, whatever happened.
struct Uses<'a>(&'a Reach);
impl<'a> Uses<'a> {
    fn new(reach: &'a Reach, peer: PeerKey) -> Self {
        reach.playing.fetch_add(1, SeqCst);
        let _ = reach.desk(|d| {
            d.uses = Some(peer);
            Ok(())
        });
        reach.change();
        Uses(reach)
    }
}
impl Drop for Uses<'_> {
    fn drop(&mut self) {
        let _ = self.0.desk(|d| {
            d.uses = None;
            Ok(())
        });
        self.0.playing.fetch_sub(1, SeqCst);
        self.0.change();
    }
}

impl Reach {
    /// Somebody sees a window or all of this computer right now.
    pub fn shows(&self) -> bool {
        self.playing.load(SeqCst) > 0 || self.desk(|d| Ok(d.sees.is_some())).unwrap_or(false)
    }
    /// Lets a computer the person allowed show and use all of this one, once they said
    /// yes to that too. Opens nothing.
    pub fn set_stage(&self, stage: Arc<dyn Stage>) {
        *self.stage.lock().unwrap() = Some(stage);
    }
    pub(super) fn stage(&self) -> Option<Arc<dyn Stage>> {
        self.stage.lock().unwrap().clone()
    }
    /// The person here says whether a device that may use this computer may also see all
    /// of its screen, private windows too. Only for code that told them so and acts on
    /// their click. It lasts as long as the permission it belongs to.
    pub fn allow_screen(&self, device: &str, yes: bool) -> Result<()> {
        let peer = peer_key(device)?;
        let done = self.desk(|d| {
            if !yes {
                d.no_screen(peer);
                return self.remember_screen(device, false);
            }
            let all = |g: &Given| g.scope == Scope::Level4Operator;
            if !d.gate.leases_of(peer).iter().any(all) {
                return Err(Denied::NoLease);
            }
            self.remember_screen(device, true)?;
            d.yes_screen(peer);
            Ok(())
        });
        self.change();
        Ok(done?)
    }
}
impl Desk {
    pub(super) fn yes_screen(&mut self, peer: PeerKey) {
        let yes = || Arc::new(AtomicBool::new(true));
        self.whole.entry(peer).or_insert_with(yes);
    }
    /// What goes on ends within a tenth of a second.
    pub(super) fn no_screen(&mut self, peer: PeerKey) {
        if let Some(yes) = self.whole.remove(&peer) {
            yes.store(false, SeqCst);
        }
    }
}

/// How many pictures a second are of use.
fn per_second(mode: Mode, seen_at: u32, made_at: Option<u32>) -> u32 {
    let wanted = match mode {
        Mode::Game => seen_at.max(120),
        _ => seen_at,
    };
    let made = made_at.filter(|hz| *hz >= 24).unwrap_or(240);
    wanted.min(made).clamp(24, 240)
}
#[cfg(test)]
#[test]
fn a_game_is_shown_as_often_as_it_is_drawn_and_nothing_more_often() {
    assert_eq!(per_second(Mode::Automatic, 60, Some(144)), 60);
    assert_eq!(per_second(Mode::Game, 60, Some(144)), 120);
    assert_eq!(per_second(Mode::Game, 144, Some(240)), 144);
    // The pictures there are share what the line takes: none may be reserved for more.
    assert_eq!(per_second(Mode::Game, 144, Some(60)), 60);
    assert_eq!(per_second(Mode::Sharp, 120, Some(60)), 60);
    assert_eq!(per_second(Mode::Game, 60, Some(0)), 120);
}

/// How the other computer asked, after its first words.
struct Asked {
    codecs: Vec<Codec>,
    size: (u32, u32),
    refresh: u32,
}
impl Node {
    /// A saved computer of this person. Phones never.
    pub(crate) fn own_computer(&self, id: &str) -> bool {
        let computer =
            |p: &crate::people::People| p.device(id).is_some_and(|(_, d)| d.kind == Kind::Computer);
        self.own_device(id) && computer(&self.people.lock().unwrap())
    }
    /// The line for [`wanted`].
    /// Another computer wants to see and use all of this one.
    pub(crate) async fn take_screen(self: &Arc<Self>, c: &Connection) -> Result<()> {
        let device = c.remote_id().to_string();
        let peer = peer_key(&device)?;
        let greeting = async || -> Result<_> {
            let (s, mut r) = timeout(ANSWER, c.accept_bi()).await??;
            let first = timeout(ANSWER, hear(&mut r)).await??;
            Ok((s, r, first))
        };
        let mut said = None;
        if let Some(waits) = self.expected.by(c.remote_id()) {
            // It may want to see this one at the same moment.
            let greeting = greeting().await?;
            if greeting.2 == Say::Pictures {
                let _ = waits.try_send(c.clone());
                c.closed().await;
                return Ok(());
            }
            said = Some(greeting);
        }
        let reach = self.the_reach().await?;
        let _place = (reach.connections.try_acquire()).context("Too many devices at once")?;
        let (mut s, r, first) = match said {
            Some(said) => said,
            None => greeting().await?,
        };
        let Say::Hello {
            codecs,
            w,
            h,
            refresh,
            ..
        } = first
        else {
            anyhow::bail!("Not a greeting");
        };
        let asked = Asked {
            codecs,
            size: (w, h),
            refresh,
        };
        let why = (self
            .screen_for(c, &reach, &device, peer, asked, &mut s, hears(r))
            .await)
            .unwrap_or_else(|why| why);
        say(&mut s, &Say::End(why)).await?;
        s.finish()?;
        let _ = timeout(ANSWER, s.stopped()).await;
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    async fn screen_for(
        self: &Arc<Self>,
        c: &Connection,
        reach: &Arc<Reach>,
        device: &str,
        peer: PeerKey,
        asked: Asked,
        s: &mut SendStream,
        mut told: mpsc::Receiver<Say>,
    ) -> Result<End, End> {
        if !self.own_computer(device) {
            return Err(End::NotYours);
        }
        // All of this may wait for the disk or the system.
        let (node, at, who) = (self.clone(), reach.clone(), device.to_owned());
        let ready = spawn_blocking(move || {
            let judge = Judge::new(&node, &at, &who, peer)?;
            // Only after the rules: who is not allowed learns nothing else.
            let stage = at.stage().ok_or(End::NoScreen)?;
            let place = (at.showing.clone().try_acquire_owned()).map_err(|_| End::Busy)?;
            let subject = "the whole screen, private windows too";
            judge.session().observe(subject).map_err(ends)?;
            let screens = stage.screens();
            Ok((Arc::new(judge), stage, place, screens))
        });
        let (judge, stage, _place, screens) = ready.await.map_err(|_| End::Broken)??;
        if screens.is_empty() {
            return Err(End::NoScreen);
        }
        let can = stage.codecs();
        let codec = asked.codecs.iter().find(|c| can.contains(c)).copied();
        let codec = codec.ok_or(End::NoCodec)?;
        // More pictures than there are at the source would only each be worse. Fewer than
        // the screen shows are never asked for, but a game may have use for more: then the
        // one that is shown is fresher, also on a slower screen.
        let there = screens
            .iter()
            .map(|s| (s.id, s.refresh))
            .collect::<Vec<_>>();
        let welcome = Say::Welcome { codec, screens };
        say(s, &welcome).await.map_err(|_| End::Closed)?;

        // The way it came is the way back.
        let paths = c.paths();
        let addrs = paths.iter().map(|p| p.remote_addr().clone());
        let back = EndpointAddr::from_parts(c.remote_id(), addrs.collect::<Vec<_>>());
        let options = ConnectOptions::new().with_transport_config(line());
        let pictures = async {
            let line = HangUp(self.dial_far(&back, ALPN, options).await?);
            let (mut s, _) = line.0.open_bi().await?;
            say(&mut s, &Say::Pictures).await?;
            Ok::<_, anyhow::Error>((line, s))
        };
        let (pictures, _open) = match timeout(ANSWER, pictures).await {
            Ok(Ok(both)) => both,
            Ok(Err(e)) => {
                crate::note(|| format!("No line for the pictures: {e:#}"));
                eprintln!("No line for the pictures: {e:#}");
                return Err(End::Broken);
            }
            Err(_) => return Err(End::Broken),
        };
        let pictures = &pictures.0;

        let _uses = Uses::new(reach, peer);
        let on = Arc::new(AtomicBool::new(true));
        let playing = Plays::default();
        let ears = playing.clone();
        reads(c, move |datagram| {
            ears.with(|p| p.read(datagram));
        })
        .map_err(|_| End::Broken)?;
        let (tell, mut says) = mpsc::unbounded_channel();
        let (mut share, mut copied) = ((false, false), Pieces::default());
        let begin = async |mode: Mode, screen: u32, share: (bool, bool)| -> Result<(), End> {
            playing.clear().await;
            let (stage, judge, tell) = (stage.clone(), judge.clone(), tell.clone());
            let wanted = Wanted {
                screen,
                codec,
                mode,
                most: asked.size,
                per_second: per_second(
                    mode,
                    asked.refresh,
                    there.iter().find(|s| s.0 == screen).map(|s| s.1),
                ),
                room: pictures.max_datagram_size().unwrap_or(ROOM).min(ROOM),
                sound: share.0,
                copies: share.1,
            };
            let out = sends(pictures, &on);
            let new = spawn_blocking(move || {
                let may = (judge.held.is_some()).then(|| {
                    let judge = judge.clone();
                    Arc::new(move |moves| judge.may(moves)) as MayTouch
                });
                let only_look = may.is_none();
                let told = tell.clone();
                let way = Way {
                    out,
                    may,
                    say: Box::new(move |s| drop(told.send(s))),
                };
                let new = stage.begin(&wanted, way);
                if only_look {
                    let _ = tell.send(Say::Shut(Some(Shut::Hands)));
                }
                new
            });
            match new.await {
                Ok(Ok(new)) => {
                    playing.set(new);
                    Ok(())
                }
                Ok(Err(why)) => {
                    crate::note(|| format!("The screen can't be shown: {why}"));
                    eprintln!("The screen can't be shown: {why}");
                    Err(End::NoScreen)
                }
                Err(_) => Err(End::Broken),
            }
        };
        let tells = tell.clone();
        let apart = Apart::new(self, c, true, move |say| drop(tells.send(say)));
        let mut again = tokio::time::interval(AGAIN);
        again.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let (since, mut person) = (Instant::now(), false);
        let mut noted = Instant::now();
        let mut watch = Watch::new(pictures);
        let mut room = self.lane.as_ref().and_then(|l| l.screen());
        crate::note(|| format!("This screen is shown: {codec:?}, {}", way(pictures)));
        let why = loop {
            tokio::select! {
                // First, so that nothing else can hold it up.
                biased;
                _ = again.tick() => {
                    if let Err(why) = judge.allowed() {
                        break why;
                    }
                    if let Some(room) = &mut room {
                        room.feel(crate::call::trip(pictures));
                    }
                    if noted.elapsed() >= NOTE {
                        noted = Instant::now();
                        playing.with(|p| {
                            crate::note(|| format!("host: {}, {}", p.tells(), way(pictures)));
                        });
                    }
                    if playing.with(|_| {})
                        && let Some(narrow) = watch.new_way()
                    {
                        playing.with(|p| p.changed(narrow));
                        crate::note(|| format!("The way is now {}", way(pictures)));
                    }
                    let now = judge.person().unwrap_or(person);
                    let there = playing.with(|p| if now { p.let_go() });
                    if !there && since.elapsed() > ANSWER {
                        break End::Closed;
                    }
                    if now != person {
                        person = now;
                        if say(s, &Say::Person(now)).await.is_err() {
                            break End::Closed;
                        }
                    }
                }
                _ = c.closed() => break End::Closed,
                _ = pictures.closed() => break End::Broken,
                next = told.recv() => match next {
                    Some(Say::Choose { mode, screen }) => {
                        if let Err(why) = begin(mode, screen, share).await {
                            break why;
                        }
                    }
                    Some(Say::Share { sound, copies }) => share = (sound, copies),
                    // Pasting is as good as typing, so the same is asked first.
                    Some(Say::Copied { last, bytes }) => {
                        if let Some(all) = copied.add(last, &bytes, MOST_COPIED)
                            && share.1
                            && judge.held.is_some()
                            && judge.may(false)
                        {
                            playing.with(|p| p.paste(&all));
                        }
                    }
                    Some(Say::End(_)) | None => break End::Closed,
                    Some(Say::Help(help)) => apart.hear(help),
                    Some(_) => {}
                },
                Some(next) = says.recv() => match next {
                    Say::End(why) => break why,
                    next => if say(s, &next).await.is_err() {
                        break End::Closed;
                    },
                },
            }
        };
        crate::note(|| {
            let gone = (c.close_reason(), pictures.close_reason());
            format!("This screen is no longer shown: {why:?}, lines {gone:?}")
        });
        // Nothing leaves any more, and then nothing is held any more.
        on.store(false, SeqCst);
        playing.clear().await;
        Ok(why)
    }

    /// See and use all of another computer of this person. `open` makes the window once
    /// that computer agreed. Returns when it is over, with the reason: `closed`, `away`,
    /// `off`, one of [`End::word`], or `window` when the window here failed. Dropping it
    /// ends it too.
    pub async fn screen_far(
        self: &Arc<Self>,
        to: &EndpointAddr,
        eyes: Eyes,
        open: impl FnOnce(Codec, &Screen, Out) -> Result<Arc<dyn Seat>, String> + Send + 'static,
    ) -> &'static str {
        let seen = async {
            if !self.own_computer(&to.id.to_string()) {
                return Ok("not-yours");
            }
            let options = ConnectOptions::new().with_transport_config(line());
            let c = match self.dial_far(to, ALPN, options).await {
                Ok(c) => c,
                Err(e) => return Ok(far::off(&e).word()),
            };
            self.see(&c, eyes, open).await
        };
        seen.await.unwrap_or("away")
    }
    async fn see(
        self: &Arc<Self>,
        c: &Connection,
        eyes: Eyes,
        open: impl FnOnce(Codec, &Screen, Out) -> Result<Arc<dyn Seat>, String> + Send + 'static,
    ) -> Result<&'static str> {
        let _hang_up = HangUp(c.clone());
        let mut comes = self.expected.from(c.remote_id());
        let (mut s, r) = c.open_bi().await?;
        let hello = Say::Hello {
            codecs: eyes.codecs,
            mode: eyes.mode,
            w: eyes.size.0,
            h: eyes.size.1,
            refresh: eyes.refresh,
        };
        say(&mut s, &hello).await?;
        let mut told = hears(r);
        let (codec, screens) = match timeout(ANSWER, told.recv()).await? {
            Some(Say::Welcome { codec, screens }) => (codec, screens),
            Some(Say::End(why)) => return Ok(why.word()),
            _ => return Ok("away"),
        };
        let screen = screens.first().cloned().context("No screen")?;
        let (mut at, mut copied) = (0, Pieces::default());
        let out = sends(c, &Arc::new(AtomicBool::new(true)));
        let seat = spawn_blocking(move || open(codec, &screen, out)).await?;
        let seat = match seat {
            Ok(seat) => seat,
            Err(why) => {
                crate::note(|| format!("No window for the other computer: {why}"));
                eprintln!("No window for the other computer: {why}");
                return Ok("window");
            }
        };
        let line = tokio::select! {
            line = timeout(ANSWER, comes.recv()) => HangUp(line?.context("Another one waits")?),
            Some(Say::End(why)) = told.recv() => return Ok(why.word()),
        };
        let eyes_of = Arc::downgrade(&seat);
        reads(&line.0, move |datagram| {
            if let Some(seat) = eyes_of.upgrade() {
                seat.read(datagram);
            }
        })?;
        let choose = |at: usize| Say::Choose {
            mode: eyes.mode,
            screen: screens[at].id,
        };
        let share = Say::Share {
            sound: eyes.sound,
            copies: eyes.copies,
        };
        say(&mut s, &share).await?;
        say(&mut s, &choose(0)).await?;
        let (tell, mut says) = mpsc::unbounded_channel();
        let apart = Apart::new(self, c, false, move |say| drop(tell.send(say)));
        let mut slow = false;
        let mut again = tokio::time::interval(Duration::from_millis(30));
        let mut noted = Instant::now();
        let mut watch = Watch::new(&line.0);
        let mut room = self.lane.as_ref().and_then(|l| l.screen());
        crate::note(|| {
            format!(
                "Another screen is seen: {codec:?}, {:?}, {}",
                eyes.mode,
                way(&line.0)
            )
        });
        let why = loop {
            tokio::select! {
                _ = again.tick() => {
                    if let Some(room) = &mut room {
                        room.feel(crate::call::trip(&line.0));
                    }
                    if noted.elapsed() >= NOTE {
                        noted = Instant::now();
                        crate::note(|| format!("viewer: {}, {}", seat.tells(), way(&line.0)));
                        seat.look();
                    }
                    if watch.new_way().is_some() {
                        seat.changed();
                        crate::note(|| format!("The way is now {}", way(&line.0)));
                    }
                    if slow != apart.slow() {
                        slow = !slow;
                        seat.apart(slow);
                    }
                    if seat.next_screen() && screens.len() > 1 {
                        at = (at + 1) % screens.len();
                        if say(&mut s, &choose(at)).await.is_err() {
                            break "away";
                        }
                    }
                    if let Some(piece) = seat.copied().filter(|_| eyes.copies)
                        && say(&mut s, &piece).await.is_err()
                    {
                        break "away";
                    }
                    let dropped = seat.dropped();
                    if !dropped.is_empty() {
                        // As if it were sent from the main window, and shown there.
                        let (node, to) = (self.clone(), EndpointAddr::new(c.remote_id()));
                        spawn_blocking(move || list(dropped).and_then(|all| node.push(to, all)));
                    }
                    let Some(over) = seat.over() else { continue };
                    // So that nothing there waits for the line to break.
                    if say(&mut s, &Say::End(End::Closed)).await.is_ok() {
                        let _ = s.finish();
                        let _ = timeout(Duration::from_secs(1), s.stopped()).await;
                    }
                    break match over {
                        None => "closed",
                        Some(why) => {
                            crate::note(|| format!("The window failed: {why}"));
                            eprintln!("The window failed: {why}");
                            "window"
                        }
                    };
                }
                next = told.recv() => match next {
                    Some(Say::End(why)) => break why.word(),
                    Some(Say::Help(help)) => apart.hear(help),
                    Some(Say::Copied { last, bytes }) => {
                        if let Some(all) = copied.add(last, &bytes, MOST_COPIED)
                            && eyes.copies
                        {
                            seat.paste(&all);
                        }
                    }
                    Some(next) => seat.hear(next),
                    None => break "away",
                },
                Some(next) = says.recv() => if say(&mut s, &next).await.is_err() {
                    break "away";
                },
            }
        };
        crate::note(|| {
            let gone = (c.close_reason(), line.0.close_reason());
            format!("Another screen is no longer seen: {why}, lines {gone:?}")
        });
        let _ = spawn_blocking(move || drop(seat)).await;
        Ok(why)
    }
}
