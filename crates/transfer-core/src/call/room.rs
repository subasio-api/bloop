//! The voice room of a group. People go in and out as they like, and nothing
//! rings. There is no server, so nobody keeps the room: it is the links of
//! everybody inside with everybody else (`protocol::call`, [`Say::Join`]).
//!
//! Who goes in knocks at the device of every member. Who is not inside only
//! remembers it for a while, which is how others see that somebody talks. That
//! is said again every now and then, and forgotten when it is not.
//!
//! Two who knock at each other at once would have two links. The one begun by
//! the lower key stays, unless the other device went in anew.
use super::*;
use std::collections::BTreeSet;
use tokio::task::JoinSet;

/// How long somebody is believed to be inside after they said so.
const BELIEVED: Duration = Duration::from_secs(75);
/// When devices without a link are told again, after going in and after that.
const AGAIN: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 30 });
/// Those that just missed each other find each other soon.
const SOON: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 3 });
/// Just gone in: who else of one's own devices says so now said it before.
const FRESH: Duration = Duration::from_secs(2);
/// Eight people, and phones beside them.
const MOST: usize = 16;

/// Who is in which room, and since when that is known.
pub(super) type Inside = BTreeMap<String, BTreeMap<String, Instant>>;

/// One other device in the room.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SeatView {
    pub device: String,
    /// The computer it talks through, for a phone.
    pub through: Option<String>,
    pub muted: bool,
    pub deaf: bool,
    /// More than a tenth of what it says is lost.
    pub weak: bool,
    pub volume: f32,
}
/// What the window shows of the room this person is in.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoomView {
    pub group: String,
    /// Whether the microphone and the speakers are open yet.
    pub open: bool,
    /// Why it ended, if not because the person left.
    pub why: Option<Why>,
    pub muted: bool,
    pub deaf: bool,
    pub mic: bool,
    /// The devices that speak right now. This one is the empty one.
    pub speaking: Vec<String>,
    pub seats: Vec<SeatView>,
    #[serde(flatten)]
    pub stage: stage::StageView,
}
#[derive(Default)]
struct Manner {
    muted: bool,
    deaf: bool,
    weak: bool,
    with: Vec<String>,
}
pub(super) struct Seat {
    pub(super) device: String,
    pub(super) phone: bool,
    /// Whether this device knocked there, and not the other way round.
    mine: bool,
    stay: u32,
    pub(super) voice: Arc<Voice>,
    pub(super) link: Connection,
    manner: Mutex<Manner>,
}
pub(super) struct Room {
    group: String,
    stay: u32,
    since: Instant,
    pub(super) table: Arc<Table>,
    seats: Mutex<Vec<Arc<Seat>>>,
    open: AtomicBool,
    why: Mutex<Option<Why>>,
    pub(super) stage: stage::Stage,
    /// Becomes true when the person leaves.
    end: watch::Sender<bool>,
    /// Somebody was lost, so knock soon.
    lost: tokio::sync::Notify,
}
impl Room {
    pub(super) fn over(&self) -> bool {
        *self.end.borrow()
    }
    fn view(&self, calls: &Calls) -> RoomView {
        let seats = self.seats.lock().unwrap().clone();
        let mut all = vec![];
        for s in &seats {
            let m = s.manner.lock().unwrap();
            all.push(SeatView {
                device: s.device.clone(),
                through: None,
                muted: m.muted,
                deaf: m.deaf,
                weak: m.weak,
                volume: calls.volume(&s.device),
            });
            all.extend(m.with.iter().map(|d| SeatView {
                device: d.clone(),
                through: Some(s.device.clone()),
                muted: false,
                deaf: false,
                weak: false,
                volume: calls.volume(&s.device),
            }));
        }
        all.sort_by(|a, b| a.device.cmp(&b.device));
        RoomView {
            group: self.group.clone(),
            open: self.open.load(Ordering::Relaxed),
            why: *self.why.lock().unwrap(),
            muted: self.table.muted(),
            deaf: self.table.deaf(),
            mic: self.table.mic(),
            speaking: self.table.speaking(),
            seats: all,
            stage: self.stage.view(),
        }
    }
    pub(super) fn sits(&self, seat: &Arc<Seat>) -> bool {
        (self.seats.lock().unwrap().iter()).any(|s| Arc::ptr_eq(s, seat))
    }
    pub(super) fn sitting(&self) -> Vec<Arc<Seat>> {
        self.seats.lock().unwrap().clone()
    }
    fn has(&self, device: &str) -> bool {
        (self.seats.lock().unwrap().iter()).any(|s| s.device == device)
    }
    /// Whether a new link to `device` is the one to keep.
    fn keeps(&self, me: &str, device: &str, mine: bool, stay: u32) -> bool {
        let seats = self.seats.lock().unwrap();
        let Some(old) = seats.iter().find(|s| s.device == device) else {
            return seats.len() < MOST;
        };
        let lower = if mine { me < device } else { device < me };
        old.stay != stay || old.mine == mine || lower
    }
    /// Who is there only through this device, for a computer, and everybody
    /// else, for a phone.
    fn with(&self, seat: &Seat) -> Vec<String> {
        let seats = self.seats.lock().unwrap();
        let others = seats.iter().filter(|s| s.device != seat.device);
        let mut all = vec![];
        for s in others.filter(|s| seat.phone || s.phone) {
            all.push(s.device.clone());
            all.extend(s.manner.lock().unwrap().with.iter().cloned());
        }
        all.sort();
        all
    }
}
/// Whatever happens to a room, the microphone closes, files get their room back
/// and the window hears of it.
struct Closing<'a>(&'a Calls, Arc<Room>);
impl Drop for Closing<'_> {
    fn drop(&mut self) {
        let Self(calls, room) = self;
        room.end.send_replace(true);
        room.stage.close();
        room.table.end();
        calls.lane.end();
        let mut now = calls.room.lock().unwrap_or_else(|e| e.into_inner());
        // A reason stays until the person has read it.
        let read = room.why.lock().map_or(true, |w| w.is_none());
        now.take_if(|r| read && Arc::ptr_eq(r, room));
        drop(now);
        calls.change();
    }
}
/// The name of a group on the wire.
fn wire(group: &str) -> String {
    group.trim_start_matches(message::group::KEY).into()
}
async fn left(end: &mut watch::Receiver<bool>) {
    let _ = end.wait_for(|end| *end).await;
}

impl Calls {
    fn inside(&self, group: &str) -> Option<Arc<Room>> {
        let room = self.room.lock().unwrap().clone()?;
        (room.group == group && !room.over()).then_some(room)
    }
    /// Remember that a device is in a room, or that it is not.
    fn remember(self: &Calls, group: &str, device: &str, there: bool) {
        let mut inside = self.inside.lock().unwrap();
        let room = inside.entry(group.into()).or_default();
        let new = match there {
            true => room.insert(device.into(), Instant::now()).is_none(),
            false => room.remove(device).is_some(),
        };
        if room.is_empty() {
            inside.remove(group);
        }
        drop(inside);
        if new {
            self.change();
        }
    }
}
impl Node {
    /// The room this person is in, or why it ended until [`Node::forget_call`].
    pub fn room_now(&self) -> Option<RoomView> {
        let calls = self.calls.as_ref()?;
        let room = calls.room.lock().unwrap().clone()?;
        Some(room.view(calls))
    }
    /// Who is in the rooms of this device's groups, as far as is known.
    pub fn rooms(&self) -> BTreeMap<String, Vec<String>> {
        let Some(calls) = &self.calls else {
            return BTreeMap::new();
        };
        let mut inside = calls.inside.lock().unwrap();
        for room in inside.values_mut() {
            room.retain(|_, said| said.elapsed() < BELIEVED);
        }
        inside.retain(|_, room| !room.is_empty());
        let mut all: BTreeMap<_, Vec<_>> = (inside.iter())
            .map(|(g, room)| (g.clone(), room.keys().cloned().collect()))
            .collect();
        drop(inside);
        // Inside one sees for oneself.
        if let Some(room) = self.room_now().filter(|r| r.why.is_none()) {
            let seats = room.seats.into_iter().map(|s| s.device).collect();
            all.insert(room.group, seats);
        }
        all
    }
    fn believe(self: &Arc<Self>, group: &str, device: &str) {
        let Some(calls) = &self.calls else { return };
        calls.remember(group, device, true);
        let node = Arc::downgrade(self);
        tokio::spawn(async move {
            sleep(BELIEVED + Duration::from_secs(1)).await;
            if let Some(calls) = node.upgrade().as_ref().and_then(|n| n.calls.as_ref()) {
                calls.change();
            }
        });
    }
    /// Go into the room of a group, out of the one this person is in.
    pub async fn join_room(self: &Arc<Self>, group: &str) -> Result<()> {
        let calls = self.calls()?;
        self.room_devices(group).await?;
        let room = Arc::new(Room {
            group: group.into(),
            stay: rand::random(),
            since: Instant::now(),
            table: calls.table(),
            seats: Mutex::default(),
            open: AtomicBool::new(false),
            why: Mutex::default(),
            stage: stage::Stage::default(),
            end: watch::channel(false).0,
            lost: tokio::sync::Notify::new(),
        });
        {
            let mut place = calls.room.lock().unwrap();
            let call = calls.now.lock().unwrap();
            ensure!(
                call.as_ref().is_none_or(|c| c.state() == State::Ended),
                "You are in a call."
            );
            if let Some(old) = &*place {
                if old.group == group && !old.over() {
                    return Ok(());
                }
                // As it was there.
                room.table.mute(old.table.muted());
                room.table.deafen(old.table.deaf());
                old.end.send_replace(true);
            }
            *place = Some(room.clone());
        }
        calls.change();
        let node = self.clone();
        tokio::spawn(async move { node.stay(room).await });
        Ok(())
    }
    /// Go out. The others go on.
    pub fn leave_room(&self) {
        let Some(calls) = &self.calls else { return };
        if let Some(room) = &*calls.room.lock().unwrap() {
            room.end.send_replace(true);
        }
    }
    /// See who is in the room of a group, for whoever has it open.
    pub async fn look_in_room(self: &Arc<Self>, group: &str) -> Result<()> {
        let calls = self.calls()?;
        if calls.inside(group).is_some() {
            return Ok(());
        }
        for device in self.room_devices(group).await? {
            let (node, group) = (self.clone(), group.to_owned());
            tokio::spawn(async move {
                let look = Say::Look {
                    group: wire(&group),
                };
                match node.knock(&device, look).await {
                    Ok((_, _, Say::Inside)) => node.believe(&group, &device),
                    Ok((_, _, Say::Outside)) => {
                        if let Some(calls) = &node.calls {
                            calls.remember(&group, &device, false);
                        }
                    }
                    _ => {}
                }
            });
        }
        Ok(())
    }
    /// Say one thing to a device, and hear what it says to that.
    pub(super) async fn knock(&self, device: &str, say: Say) -> Result<(Connection, Line, Say)> {
        let to = self.whereabouts(device.parse()?);
        let dial = |a| async { Ok(self.endpoint.connect(a, INTERACT_ALPN).await?) };
        let c = self.dial(to, dial).await?;
        let (s, r) = c.open_bi().await?;
        let mut line = Line::new(s, r);
        line.say(say).await?;
        let answer = timeout(ANSWER, line.hear()).await?;
        Ok((c, line, answer.context("Not answered")?))
    }

    /// Everything about a room, from going in to going out.
    async fn stay(self: Arc<Self>, room: Arc<Room>) {
        let Some(calls) = &self.calls else { return };
        let closing = Closing(calls, room.clone());
        let mut end = room.end.subscribe();
        calls.lane.begin();
        let sound = calls.sound.lock().unwrap().clone();
        let opened = tokio::task::spawn_blocking({
            let room = room.clone();
            move || match room.over() {
                true => Err("Left".to_owned()),
                false => sound.ok_or("No sound")?.open(room.table.clone()),
            }
        });
        let devices = match opened.await {
            Ok(Ok(devices)) => devices,
            _ => {
                if !room.over() {
                    *room.why.lock().unwrap() = Some(Why::NoSound);
                }
                return;
            }
        };
        room.open.store(true, Ordering::Relaxed);
        calls.change();
        {
            let _quick = Quick::new();
            tokio::select! {
                () = left(&mut end) => {}
                () = self.keep_room(calls, &room) => {}
            }
        }
        // The microphone and the window close first. Then the others hear of it.
        room.stage.close();
        room.table.end();
        room.end.send_replace(true);
        let there: Vec<String> = (room.seats.lock().unwrap().iter())
            .map(|s| s.device.clone())
            .collect();
        for device in &there {
            self.believe(&room.group, device);
        }
        let closed = tokio::task::spawn_blocking(move || drop(devices));
        for device in self.room_devices(&room.group).await.unwrap_or_default() {
            if there.contains(&device) {
                continue;
            }
            let (node, group) = (self.clone(), wire(&room.group));
            tokio::spawn(async move {
                let _ = node.knock(&device, Say::Left { group }).await;
            });
        }
        let _ = closed.await;
        drop(closing);
    }
    /// Finds everybody else, and shows what changes. Ends when this person is
    /// not in the group any more.
    async fn keep_room(self: &Arc<Self>, calls: &Calls, room: &Arc<Room>) {
        let mut feel = tokio::time::interval(FEEL);
        let mut shown = None;
        let mut measured: Option<String> = None;
        let mut knocks = JoinSet::new();
        // Whom a knock is on its way to.
        let mut asked = BTreeSet::new();
        let (mut next, mut rounds) = (Instant::now(), 0);
        loop {
            tokio::select! {
                _ = feel.tick() => {
                    // One way of the line is measured, always the same one: of
                    // several the shortest and the longest say nothing.
                    let one = room.seats.lock().unwrap().first().cloned();
                    let device = one.as_ref().map(|s| s.device.clone());
                    if device != measured {
                        calls.lane.begin();
                        measured = device;
                    }
                    if let Some(trip) = one.and_then(|s| trip(&s.link)) {
                        calls.lane.feel(trip);
                    }
                    let view = room.view(calls);
                    if shown.as_ref() != Some(&view) {
                        shown = Some(view);
                        calls.change();
                    }
                }
                () = room.lost.notified() => next = next.min(Instant::now() + SOON),
                Some(done) = knocks.join_next() => {
                    if let Ok(device) = done {
                        asked.remove(&device);
                    }
                }
                _ = tokio::time::sleep_until(next.into()) => {
                    let Ok(all) = self.room_devices(&room.group).await else { return };
                    // Somebody may have been taken out meanwhile.
                    for s in room.seats.lock().unwrap().iter() {
                        if !all.contains(&s.device) {
                            s.link.close(0u32.into(), b"");
                        }
                    }
                    for device in all {
                        if room.has(&device) || !asked.insert(device.clone()) {
                            continue;
                        }
                        let (node, room) = (self.clone(), room.clone());
                        knocks.spawn(async move {
                            node.enter(&room, &device).await;
                            device
                        });
                    }
                    rounds += 1;
                    next = Instant::now() + if rounds < 3 { SOON } else { AGAIN };
                }
            }
        }
    }
    /// Tell one device that this one is inside, and talk with it if it is too.
    async fn enter(self: &Arc<Self>, room: &Arc<Room>, device: &str) {
        let join = Say::Join {
            group: wire(&room.group),
            media: Media::Quic,
            stay: room.stay,
        };
        let mut end = room.end.subscribe();
        let answer = tokio::select! {
            answer = self.knock(device, join) => answer,
            () = left(&mut end) => return,
        };
        let Ok((c, line, said)) = answer else { return };
        if let Say::Accepted { quick, stay } = said
            && let Some(stay) = stay
            && room.keeps(&self.endpoint.id().to_string(), device, true, stay)
        {
            let (node, room) = (self.clone(), room.clone());
            tokio::spawn(async move {
                node.sit(&room, c, line, (Media::Quic, quick), true, stay)
                    .await;
            });
        }
    }
    /// Another device says something about a room.
    pub(super) async fn take_room(
        self: &Arc<Self>,
        c: &Connection,
        mut line: Line,
        say: Say,
    ) -> Result<()> {
        let calls = self.calls()?;
        let peer = c.remote_id().to_string();
        let (Say::Join { group, .. } | Say::Look { group } | Say::Left { group }) = &say else {
            anyhow::bail!("Not a call");
        };
        let group = format!("{}{group}", message::group::KEY);
        let members = self.room_devices(&group).await.unwrap_or_default();
        if !members.contains(&peer) {
            line.last(c, Say::Refused).await;
            return Ok(());
        }
        let room = calls.inside(&group);
        let (media, stay) = match say {
            Say::Join { media, stay, .. } => (media, stay),
            Say::Left { .. } => {
                calls.remember(&group, &peer, false);
                line.last(c, Say::Outside).await;
                return Ok(());
            }
            _ => {
                let there = if room.is_some() {
                    Say::Inside
                } else {
                    Say::Outside
                };
                line.last(c, there).await;
                return Ok(());
            }
        };
        let Some(room) = room else {
            // A phone is nowhere without a computer that is inside.
            if media == Media::Quic {
                self.believe(&group, &peer);
            }
            line.last(c, Say::Outside).await;
            return Ok(());
        };
        if media == Media::Quic && self.people.lock().unwrap().own(&peer) {
            // The same person goes on over there. Both would hear each other.
            if room.since.elapsed() > FRESH {
                *room.why.lock().unwrap() = Some(Why::Moved);
                room.end.send_replace(true);
                self.believe(&group, &peer);
            }
            line.last(c, Say::Outside).await;
            return Ok(());
        }
        if !room.keeps(&self.endpoint.id().to_string(), &peer, false, stay) {
            line.last(c, Say::Inside).await;
            return Ok(());
        }
        let quick = media == Media::Quic;
        let mine = Some(room.stay);
        line.say(Say::Accepted { quick, stay: mine }).await?;
        self.sit(&room, c.clone(), line, (media, quick), false, stay)
            .await;
        Ok(())
    }
    /// Talk with one device for as long as both are inside.
    async fn sit(
        self: &Arc<Self>,
        room: &Arc<Room>,
        c: Connection,
        mut line: Line,
        way: (Media, bool),
        mine: bool,
        stay: u32,
    ) {
        let Some(calls) = &self.calls else { return };
        let device = c.remote_id().to_string();
        let mut end = room.end.subscribe();
        let agreed = tokio::select! {
            biased;
            () = left(&mut end) => None,
            way = self.way(calls, &c, &mut line, way) => Some(way),
        };
        let voice = match agreed {
            Some(Ok(voice)) => voice,
            Some(Err(_)) => return,
            None => return line.last(&c, Say::Bye).await,
        };
        let seat = Arc::new(Seat {
            device: device.clone(),
            phone: way.0 == Media::Rtc,
            mine,
            stay,
            voice: voice.clone(),
            link: c.clone(),
            manner: Mutex::default(),
        });
        {
            let mut seats = room.seats.lock().unwrap();
            // The other link may have come first while this one was made.
            if let Some(old) = seats.iter().position(|s| s.device == device) {
                seats.remove(old).link.close(0u32.into(), b"");
            }
            seats.push(seat.clone());
            let volume = calls.volume(&device);
            (room.table).sit(&device, voice.clone(), seat.phone, volume);
        }
        calls.remember(&room.group, &device, false);
        calls.change();
        // Who comes later sees it as well.
        self.show_to(room, &seat);
        let lost = self.beside(room, &seat, &mut line, &mut end).await;
        room.table.stand_up(&voice);
        let before = {
            let mut seats = room.seats.lock().unwrap();
            let before = seats.len();
            seats.retain(|s| !Arc::ptr_eq(s, &seat));
            before != seats.len()
        };
        if before {
            room.stage.without(&device);
        }
        calls.change();
        if lost && before {
            room.lost.notify_one();
        }
        if !lost {
            line.last(&c, Say::Bye).await;
        }
        c.close(0u32.into(), b"");
    }
    /// Gives whether the connection was lost, and nobody left.
    async fn beside(
        self: &Arc<Self>,
        room: &Arc<Room>,
        seat: &Arc<Seat>,
        line: &mut Line,
        end: &mut watch::Receiver<bool>,
    ) -> bool {
        let mut feel = tokio::time::interval(FEEL);
        let (mut ticks, mut last) = (0u32, Instant::now());
        let (mut told, mut with) = (Told::default(), vec![]);
        let mut weak = voice::Weak::default();
        loop {
            tokio::select! {
                packet = seat.link.read_datagram() => match packet {
                    Ok(p) => if let Some((n, opus)) = voice::open_packet(&p) {
                        seat.voice.take(n, opus);
                    } else {
                        room.stage.packet(&seat.device, &p);
                    },
                    Err(_) => return true,
                },
                theirs = seat.link.accept_bi() => match theirs {
                    Ok((s, r)) if !seat.phone => self.watch_in_room(room, &seat.device, s, r),
                    Ok(_) => {}
                    Err(_) => return true,
                },
                say = line.hear() => {
                    last = Instant::now();
                    let mut manner = seat.manner.lock().unwrap();
                    match say {
                        Some(Say::Muted { on }) => manner.muted = on,
                        Some(Say::Deaf { on }) => manner.deaf = on,
                        Some(Say::With { mut devices }) => {
                            devices.truncate(MOST);
                            manner.with = devices;
                        }
                        Some(Say::Heard { lost }) => seat.voice.they_lose(lost),
                        Some(Say::Bye) => return false,
                        Some(_) => {}
                        None => return true,
                    }
                }
                () = left(end) => return false,
                _ = feel.tick() => {
                    if told.tell(line, &room.table).await.is_err() {
                        return true;
                    }
                    let now = room.with(seat);
                    if now != with {
                        with = now.clone();
                        if line.say(Say::With { devices: now }).await.is_err() {
                            return true;
                        }
                    }
                    ticks += 1;
                    if !ticks.is_multiple_of(10) {
                        continue;
                    }
                    if last.elapsed() > SILENT {
                        return true;
                    }
                    let lost = seat.voice.lost();
                    seat.manner.lock().unwrap().weak = weak.feel(lost);
                    if line.say(Say::Heard { lost }).await.is_err() {
                        return true;
                    }
                }
            }
        }
    }
}
