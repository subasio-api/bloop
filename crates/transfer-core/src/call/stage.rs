//! A window shown in a voice room. There is no server, so it goes to everybody by itself,
//! each as fast as their line takes it. Nobody's line is then worse for somebody else's.
//!
//! One window at a time: who shows one ends the one before, whoever showed it. Phones only
//! listen.
use super::room::{Room, Seat};
use super::*;
use screen::{Encoder, Frame, Seen, Source};
use std::sync::{Condvar, Weak};

/// What goes on with windows in a room.
#[derive(Default)]
pub(super) struct Stage {
    showing: Mutex<Option<Showing>>,
    watching: Mutex<Option<(String, Watching)>>,
}
#[derive(Clone)]
struct Showing {
    shown: Shown,
    eyes: Arc<dyn Eyes>,
    end: watch::Sender<bool>,
    /// Who sees it. The first one's picture is also the one on the page here.
    to: Arc<Mutex<Vec<(String, Mode)>>>,
}
/// What the window here says about it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StageView {
    /// The program whose window is shown to them.
    pub shares: Option<String>,
    /// How much of it every line can take right now.
    pub picture: Mode,
    /// The device that shows a window here.
    pub watches: Option<String>,
}
impl Stage {
    pub fn view(&self) -> StageView {
        let showing = self.showing.lock().unwrap();
        let worst = showing.as_ref().and_then(|s| {
            let rank = |m: &Mode| {
                [Mode::Moving, Mode::Still, Mode::VoiceOnly]
                    .iter()
                    .position(|x| x == m)
            };
            s.to.lock()
                .unwrap()
                .iter()
                .map(|(_, mode)| *mode)
                .max_by_key(rank)
        });
        StageView {
            shares: showing.as_ref().map(|s| s.shown.window.app.clone()),
            picture: worst.unwrap_or(Mode::Moving),
            watches: self.watching.lock().unwrap().as_ref().map(|w| w.0.clone()),
        }
    }
    /// Nothing is shown from here any more.
    pub fn stop(&self) -> bool {
        let now = self
            .showing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        now.inspect(|s| _ = s.end.send_replace(true)).is_some()
    }
    /// All of it is over, also while something panics.
    pub fn close(&self) {
        self.stop();
        self.watching
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
    }
    pub fn packet(&self, from: &str, packet: &[u8]) {
        if let Some((_, w)) = self
            .watching
            .lock()
            .unwrap()
            .as_ref()
            .filter(|w| w.0 == from)
        {
            // Full means lost, as on any network.
            let _ = w.packets.try_send(packet.to_vec());
        }
    }
    pub fn says(&self, up: Up) {
        if let Some((_, w)) = &*self.watching.lock().unwrap() {
            let _ = w.ups.try_send(up);
        }
    }
    /// Somebody went out.
    pub fn without(&self, device: &str) {
        self.watching.lock().unwrap().take_if(|w| w.0 == device);
    }
}

/// A window shown to one of them.
struct InRoom(Arc<Node>, Arc<Room>, Arc<Seat>, Showing);
impl InRoom {
    fn first(&self) -> bool {
        let to = self.3.to.lock().unwrap();
        to.first()
            .is_some_and(|(device, _)| *device == self.2.device)
    }
}
impl show::Host for InRoom {
    fn holds(&self) -> Result<(), String> {
        let there = !self.1.over() && self.1.sits(&self.2);
        there.then_some(()).ok_or_else(|| "over".into())
    }
    fn voice_lost(&self) -> u8 {
        self.2.voice.lost().max(self.2.voice.theirs())
    }
    fn page(&self) -> Option<Page> {
        let calls = self.0.calls.as_ref()?;
        calls.page.lock().unwrap().clone().filter(|_| self.first())
    }
    fn mark(&self, mark: Mark) {
        // The first one's are on the page already.
        let page = self
            .0
            .calls
            .as_ref()
            .and_then(|c| c.page.lock().unwrap().clone());
        if let Some(page) = page.filter(|_| !self.first()) {
            page(show::said_here(&Down::Mark(mark)));
        }
    }
    fn mode(&self, mode: Mode) {
        for (device, now) in &mut *self.3.to.lock().unwrap() {
            if *device == self.2.device {
                *now = mode;
            }
        }
        if let Some(calls) = &self.0.calls {
            calls.change();
        }
    }
}

impl Node {
    pub(super) fn show_in_room(
        self: &Arc<Self>,
        room: &Arc<Room>,
        eyes: Arc<dyn Eyes>,
        shown: Shown,
    ) {
        let asked = shown.asked;
        let showing = Showing {
            shown,
            eyes: Arc::new(Together::new(eyes, asked)),
            end: watch::channel(false).0,
            to: Arc::default(),
        };
        room.stage.close();
        *room.stage.showing.lock().unwrap() = Some(showing);
        for seat in room.sitting() {
            self.show_to(room, &seat);
        }
        if let Some(calls) = &self.calls {
            calls.change();
        }
    }
    /// Show one of them what is shown, if anything is.
    pub(super) fn show_to(self: &Arc<Self>, room: &Arc<Room>, seat: &Arc<Seat>) {
        let Some(now) = room
            .stage
            .showing
            .lock()
            .unwrap()
            .clone()
            .filter(|_| !seat.phone)
        else {
            return;
        };
        let (node, room, seat) = (self.clone(), room.clone(), seat.clone());
        let ended = now.end.subscribe();
        tokio::spawn(async move {
            let Some(calls) = &node.calls else { return };
            let device = seat.device.clone();
            let Ok(Ok((s, r))) = timeout(ANSWER, seat.link.open_bi()).await else {
                return;
            };
            now.to.lock().unwrap().push((device.clone(), Mode::Moving));
            let (c, eyes, shown) = (seat.link.clone(), now.eyes.clone(), now.shown.clone());
            let host = InRoom(node.clone(), room.clone(), seat, now.clone());
            let why = show::show(&c, s, r, eyes, shown, Arc::new(host), ended).await;
            now.to.lock().unwrap().retain(|(d, _)| *d != device);
            // With the line to one of them it is over for that one, with the window for all.
            if !["over", "lost"].contains(&why.as_str()) {
                let mut showing = room.stage.showing.lock().unwrap();
                showing.take_if(|s| s.end.same_channel(&now.end));
                now.end.send_replace(true);
            }
            calls.change();
        });
    }
    /// One of them shows a window.
    pub(super) fn watch_in_room(
        self: &Arc<Self>,
        room: &Arc<Room>,
        device: &str,
        s: SendStream,
        r: iroh::endpoint::RecvStream,
    ) {
        let (packets, arrived) = mpsc::channel(512);
        let (ups, says) = mpsc::channel(64);
        let mine = packets.clone();
        room.stage.close();
        *room.stage.watching.lock().unwrap() = Some((device.into(), Watching { packets, ups }));
        let (node, room) = (self.clone(), room.clone());
        tokio::spawn(async move {
            let Some(calls) = &node.calls else { return };
            calls.change();
            let page = |message| {
                let to = calls.page.lock().unwrap().clone();
                if let Some(to) = to {
                    to(message);
                }
            };
            show::watch_window(s, r, arrived, says, page).await;
            let mut now = room.stage.watching.lock().unwrap();
            now.take_if(|w| w.1.packets.same_channel(&mine));
            drop(now);
            calls.change();
        });
    }
}

/// One capture for all who look. Windows gives a program its screen only once.
struct Together {
    eyes: Arc<dyn Eyes>,
    /// The person chose it although it is private at first.
    asked: bool,
    open: Mutex<Weak<One>>,
}
struct One {
    eyes: Arc<dyn Eyes>,
    window: u32,
    most: (usize, usize),
    asked: bool,
    now: Mutex<Taken>,
    came: Condvar,
}
#[derive(Default)]
struct Taken {
    /// Missing while one of them waits for the next picture.
    source: Option<Box<dyn Source>>,
    busy: bool,
    gone: bool,
    last: Frame,
    /// Counts the pictures, so that each who looks knows what is new.
    n: u64,
}
struct Look(Arc<One>, u64);
impl Together {
    fn new(eyes: Arc<dyn Eyes>, asked: bool) -> Self {
        let open = Mutex::default();
        Self { eyes, asked, open }
    }
}
impl Eyes for Together {
    fn windows(&self) -> Result<Vec<Window>, Blind> {
        self.eyes.windows()
    }
    fn window(&self, id: u32) -> Option<Window> {
        self.eyes.window(id)
    }
    fn open(&self, window: u32, most: (usize, usize)) -> Result<Box<dyn Source>, Blind> {
        let mut open = self.open.lock().unwrap();
        if let Some(one) = open.upgrade() {
            return Ok(Box::new(Look(one, 0)));
        }
        let taken = Taken {
            source: Some(self.eyes.open(window, most)?),
            ..Default::default()
        };
        let one = Arc::new(One {
            eyes: self.eyes.clone(),
            window,
            most,
            asked: self.asked,
            now: Mutex::new(taken),
            came: Condvar::new(),
        });
        *open = Arc::downgrade(&one);
        Ok(Box::new(Look(one, 0)))
    }
    fn encoder(&self, w: usize, h: usize) -> Result<Box<dyn Encoder>, Blind> {
        self.eyes.encoder(w, h)
    }
}
impl One {
    /// Whether what was just taken may be kept for the others: the window can have turned
    /// private, and by the time they look be as it was.
    fn may_keep(&self) -> bool {
        let now = self.eyes.window(self.window);
        now.is_some_and(|w| privacy::may_show(&w, self.asked))
    }
}
impl Source for Look {
    fn next(&mut self, most: Duration) -> Seen {
        let one = &*self.0;
        let until = Instant::now() + most;
        let mut now = one.now.lock().unwrap();
        loop {
            if now.gone {
                return Seen::Gone;
            }
            if now.n != self.1 {
                self.1 = now.n;
                return Seen::New(now.last.clone());
            }
            let left = until.saturating_duration_since(Instant::now());
            if now.busy {
                if left.is_zero() {
                    return Seen::Same;
                }
                now = one.came.wait_timeout(now, left).unwrap().0;
                continue;
            }
            now.busy = true;
            let source = now.source.take();
            drop(now);
            // Nobody else waits for this one's turn to end.
            let source = source.map_or_else(|| one.eyes.open(one.window, one.most), Ok);
            let (source, seen) = match source {
                Ok(mut source) => {
                    let seen = source.next(left);
                    (Some(source), seen)
                }
                Err(_) => (None, Seen::Gone),
            };
            let keep = !matches!(seen, Seen::New(_)) || one.may_keep();
            now = one.now.lock().unwrap();
            now.busy = false;
            // Without it the next one begins with the whole window again.
            now.source = source.filter(|_| keep);
            match seen {
                Seen::New(frame) if keep => (now.last, now.n) = (frame, now.n + 1),
                Seen::Gone => now.gone = true,
                _ => {}
            }
            one.came.notify_all();
            if now.n == self.1 && !now.gone {
                return Seen::Same;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use show::fake::{Fake, World, picture, window};

    const LONG: Duration = Duration::from_millis(50);
    fn points(seen: Seen) -> Option<Frame> {
        match seen {
            Seen::New(frame) => Some(frame),
            _ => None,
        }
    }
    #[test]
    fn what_is_taken_while_private_is_kept_for_nobody() {
        let world = World::new(vec![window(1, "Editor", "main.rs")]);
        let both = Together::new(Arc::new(Fake(world.clone())), false);
        let mut a = both.open(1, (9, 9)).unwrap();
        let mut b = both.open(1, (9, 9)).unwrap();
        for look in [&mut a, &mut b] {
            assert_eq!(points(look.next(LONG)), Some(picture(0)));
            assert!(points(look.next(LONG)).is_none(), "only once");
        }
        assert_eq!(world.opened.load(Ordering::SeqCst), 1);
        world.title(1, ".env");
        world.draw(66);
        assert!(points(a.next(LONG)).is_none());
        // As it was, before the other one looks.
        world.draw(5);
        world.title(1, "main.rs");
        assert_eq!(points(b.next(LONG)), Some(picture(5)));
        assert_eq!(points(a.next(LONG)), Some(picture(5)));
        world.close(1);
        assert!(matches!(a.next(LONG), Seen::Gone));
        assert!(matches!(b.next(LONG), Seen::Gone));
    }
}
