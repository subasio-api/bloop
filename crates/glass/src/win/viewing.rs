use super::{
    show::{Bell, Shower, gpu_of},
    window::{Did, Looks, Window},
    *,
};
use crate::{Decode, Mode, Us, View, meter::Step, meter::Took, newest::Whole, wire::Datagram};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering::*},
    },
    thread::JoinHandle,
};

/// Sends datagrams, all of them at once.
pub type Out = Arc<dyn Fn(Vec<Vec<u8>>) + Send + Sync>;

struct Shared {
    view: Mutex<View>,
    out: Out,
    bell: Bell,
    over: AtomicBool,
    /// The codec, the size, and how often it changed.
    kind: Mutex<(Codec, (u32, u32), u32)>,
    mode: Mutex<Mode>,
    why: Mutex<Option<String>>,
    shown: AtomicU64,
}
fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
impl Shared {
    /// What has to go out now. Never while something is held, as sending may take
    /// a moment.
    fn send(&self) {
        let all = guard(&self.view).due(now());
        if !all.is_empty() {
            (self.out)(all);
        }
    }
    fn end(&self, why: Option<String>) {
        if !self.over.swap(true, AcqRel) {
            *guard(&self.why) = why;
        }
        self.bell.ring();
    }
}
/// The other computer in a window of this one. Whoever has the line gives it what
/// arrives ([`Viewing::read`]) and sends what it wants to say.
pub struct Viewing {
    shared: Arc<Shared>,
    window: Arc<Window>,
    drawing: Option<JoinHandle<()>>,
    hears: Option<Hears>,
}
impl Viewing {
    pub fn open(looks: &Looks, codec: Codec, mode: Mode, out: Out) -> crate::Result<Self> {
        let shared = Arc::new(Shared {
            view: Mutex::default(),
            out,
            bell: Bell::new()?,
            over: AtomicBool::new(false),
            kind: Mutex::new((codec, looks.picture, 0)),
            mode: Mutex::new(mode),
            why: Mutex::default(),
            shown: AtomicU64::new(0),
        });
        let hears = shared.clone();
        let window = Arc::new(Window::open(looks, move |did| {
            let mut view = guard(&hears.view);
            let (hand, now) = (&mut view.hand, now());
            match did {
                Did::Moved { x, y } => hand.moved(now, x, y),
                Did::At { x, y } => hand.at(now, x, y),
                Did::Wheel { x, y } => hand.wheel(now, x, y),
                Did::Button { button, down } => hand.button(now, button, down),
                Did::Key { key, down } => hand.key(now, key, down),
                Did::Left => hand.let_go(now),
                Did::Rest => {
                    drop(view);
                    hears.send();
                }
                Did::Ended => {
                    drop(view);
                    hears.end(None);
                }
            }
        })?);
        let gpu = Arc::new(gpu_of(&window)?);
        let shower = Shower::new(gpu.clone(), window.clone(), mode)?;
        let inner = shared.clone();
        let drawing = std::thread::Builder::new()
            .name("glass viewer".into())
            .spawn(move || {
                let _awake = Awake::new();
                let _urgent = Urgent::new();
                let done = draw(&inner, &gpu, shower);
                inner.end(done.err());
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            shared,
            window,
            drawing: Some(drawing),
            hears: None,
        })
    }
    /// Plays what the other computer plays. Without speakers it stays silent.
    pub fn listen(&mut self) -> crate::Result<()> {
        self.hears = Some(Hears::open()?);
        Ok(())
    }
    /// A datagram arrived. Quick, so it can be called where they are received.
    pub fn read(&self, datagram: &[u8]) {
        // Sound waits for no picture.
        if let Some(Datagram::Sound(sound)) = Datagram::read(datagram) {
            if let Some(hears) = &self.hears {
                hears.read(&sound);
            }
            return;
        }
        guard(&self.shared.view).read(now(), datagram);
        self.shared.bell.ring();
    }
    /// The line takes another way.
    pub fn changed(&self) {
        guard(&self.shared.view).changed();
    }
    /// The host sends in another codec or size from now on.
    pub fn kind(&self, codec: Codec, w: u32, h: u32) {
        let mut kind = guard(&self.shared.kind);
        *kind = (codec, (w, h), kind.2 + 1);
        self.window.picture(w, h);
    }
    pub fn mode(&self, mode: Mode) {
        *guard(&self.shared.mode) = mode;
    }
    pub fn window(&self) -> &Window {
        &self.window
    }
    /// Over, and why if not because the person wanted it.
    pub fn over(&self) -> Option<Option<String>> {
        (self.shared.over.load(Acquire)).then(|| guard(&self.shared.why).clone())
    }
    /// How long each step took lately.
    pub fn took(&self, step: Step) -> Option<Took> {
        guard(&self.shared.view).meter.took(step)
    }
    /// How it goes, for whoever looks for what is wrong.
    pub fn tells(&self) -> String {
        use Step::*;
        let view = guard(&self.shared.view);
        let mut all = format!("shown {}, {}", self.shown(), view.tells());
        for step in [Encode, Line, Decode, Show, All, Hand] {
            if let Some(t) = view.meter.took(step) {
                all += &format!(", {step:?} {}/{} us", t.middle, t.most);
            }
        }
        if let Some(hears) = &self.hears {
            all += &format!(", {}", hears.tells());
        }
        all
    }
    /// How many pictures were shown so far.
    pub fn shown(&self) -> u64 {
        self.shared.shown.load(Relaxed)
    }
    pub fn trip(&self) -> Option<Us> {
        guard(&self.shared.view).trip()
    }
}
impl Drop for Viewing {
    fn drop(&mut self) {
        self.shared.end(None);
        if let Some(t) = self.drawing.take() {
            let _ = t.join();
        }
    }
}
/// A picture that was given to Windows but not seen yet.
struct OnWay {
    number: u32,
    whole: Whole,
    /// Since when it is decoded, or rather since the chip was told to: it does the
    /// rest while we go on, so what is left of that counts as showing.
    since: Us,
    drawn: Us,
}
/// Decodes what is whole and shows the newest, until it is over.
fn draw(shared: &Shared, gpu: &Gpu, mut shower: Shower) -> crate::Result<()> {
    let (mut codec, mut size, mut version) = *guard(&shared.kind);
    let mut decoder = Decoder::new(gpu, codec, size.0, size.1)?;
    let mut bad = 0;
    // Decoded, but not on the screen yet.
    let mut ready: Option<(Surface, Whole, Us)> = None;
    // Given to Windows, but not seen yet.
    let mut on_way: VecDeque<OnWay> = VecDeque::new();
    while !shared.over.load(Acquire) {
        shower.mode(*guard(&shared.mode));
        // When the screen took it. With tearing it didn't wait for the screen, and is
        // there as soon as it is drawn.
        if !on_way.is_empty()
            && let Some((number, at)) = shower.on_screen()
        {
            on_way.retain(|w| w.number >= number);
            if let Some(w) = on_way.pop_front_if(|w| w.number == number && w.drawn > 0) {
                let at = if at < w.since { w.drawn } else { at };
                guard(&shared.view).shown(at, w.since, &w.whole);
            }
        }
        shared.send();
        let next = guard(&shared.view).take();
        if let Some(whole) = next {
            let kind = *guard(&shared.kind);
            if kind.2 != version {
                (codec, size, version) = kind;
                // Nothing of the old one may be held any more.
                ready = None;
                decoder = Decoder::new(gpu, codec, size.0, size.1)?;
            }
            let began = now();
            match decoder.decode(&whole.bytes) {
                Ok(picture) => {
                    bad = 0;
                    guard(&shared.view).decoded(now(), began, &whole);
                    ready = Some((picture, whole, now()));
                }
                Err(e) => {
                    // The host is told and sends one that can be read. If that goes on,
                    // it never will be.
                    guard(&shared.view).failed(&whole);
                    bad += 1;
                    if bad > 200 {
                        return Err(e);
                    }
                }
            }
            // An older one is never shown when a newer one is already here.
            continue;
        }
        if let Some((picture, whole, since)) = ready.take() {
            shower.draw(&picture, size)?;
            shared.shown.fetch_add(1, Relaxed);
            on_way.push_back(OnWay {
                number: shower.number().unwrap_or(0),
                whole,
                since,
                drawn: 0,
            });
            while on_way.len() > 16 {
                on_way.pop_front();
            }
            continue;
        }
        let wake = guard(&shared.view).wake(now()).saturating_sub(now());
        if shared.bell.wait(shower.drawn(), wake.max(1000)) {
            let at = now();
            (on_way.iter_mut().filter(|w| w.drawn == 0)).for_each(|w| w.drawn = at);
        }
    }
    Ok(())
}
