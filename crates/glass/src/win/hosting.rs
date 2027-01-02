use super::{
    pointer::{Pointed, Pointer},
    viewing::Out,
    *,
};
use crate::{Capture, Encode, Host, Mode, Us, input::Touch};
use std::{
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering::*},
    },
    thread::JoinHandle,
    time::Duration,
};

/// What the viewer has to be told beside the pictures.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// Pictures come like this from now on.
    Kind {
        codec: Codec,
        w: u32,
        h: u32,
    },
    Pointer(Shape),
    /// A program hid or locked the pointer, or gave it back.
    Hidden(bool),
    /// This can't be used from elsewhere now, or can again.
    Shut(Option<Shut>),
    /// It is over, because of this.
    Over(String),
}
#[derive(Clone, Debug)]
pub struct Wanted {
    /// Which of [`monitors`].
    pub screen: u32,
    pub codec: Codec,
    pub mode: Mode,
    /// What the viewer has use for: size, and pictures a second.
    pub most: (u32, u32),
    pub per_second: u32,
    /// The longest datagram the line takes.
    pub room: usize,
}
/// Asked before anything is done with mouse or keys, each time: whether it may be now.
/// It is told whether the pointer only moves. What is held then is let go if not.
pub type May = Arc<dyn Fn(bool) -> bool + Send + Sync>;
struct Shared {
    /// Without it the viewer only looks.
    may: Option<May>,
    host: Mutex<Host>,
    fingers: Mutex<Option<Fingers>>,
    out: Out,
    /// Chip and encoder, and how long the last picture took it.
    with: Mutex<String>,
    took: AtomicU64,
    /// Whether there is more to send than could leave at once, and who waits for that.
    more: (Mutex<bool>, Condvar),
    seen: AtomicBool,
    over: AtomicBool,
}
fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
impl Shared {
    /// What may leave now does so here, without waiting for another thread. The rest
    /// is up to [`Shared::sender`].
    fn send(&self) {
        let (packets, more) = guard(&self.host).out(now());
        if !packets.is_empty() {
            (self.out)(packets);
        }
        if more.is_some() {
            *guard(&self.more.0) = true;
            self.more.1.notify_one();
        }
    }
    fn sender(&self) {
        let _urgent = Urgent::new();
        while !self.over.load(Acquire) {
            let more = guard(&self.more.0);
            // Now and then it looks by itself whether it is over.
            let look = Duration::from_millis(200);
            let waited = self.more.1.wait_timeout_while(more, look, |more| !*more);
            *waited.unwrap_or_else(|e| e.into_inner()).0 = false;
            loop {
                let (packets, next) = guard(&self.host).out(now());
                if !packets.is_empty() {
                    (self.out)(packets);
                }
                let Some(next) = next.filter(|_| !self.over.load(Acquire)) else {
                    break;
                };
                std::thread::sleep(Duration::from_micros(next.saturating_sub(now())));
            }
        }
    }
    fn touch(&self, touches: &[Touch]) {
        let mut fingers = guard(&self.fingers);
        let (Some(f), Some(may)) = (fingers.as_mut(), &self.may) else {
            return;
        };
        if touches.is_empty() || self.over.load(Acquire) {
            return;
        }
        // Letting go needs no permission.
        let lets_go = |t: &Touch| {
            matches!(
                t,
                Touch::Button { down: false, .. } | Touch::Key { down: false, .. }
            )
        };
        let moves = |t: &Touch| matches!(t, Touch::Move { .. } | Touch::At { .. });
        if !touches.iter().all(lets_go) && !may(touches.iter().all(moves)) {
            f.let_go();
            return;
        }
        // Why it fails is told by looking at what is in front.
        let _ = f.touch(touches);
    }
}
/// This computer's screen, on its way to another one.
pub struct Hosting {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}
/// How long one waits for something new on the screen before looking at the rest.
const PAUSE: Us = 4_000;
/// How often it is looked whether Windows lets mouse and keys through.
const LOOK: Us = 500_000;

impl Hosting {
    /// Asks nobody for permission: whoever calls it has done that.
    pub fn open(
        wanted: &Wanted,
        out: Out,
        may: Option<May>,
        say: impl FnMut(Said) + Send + 'static,
    ) -> crate::Result<Self> {
        let eye = Eye::new(wanted.screen, wanted.most)?;
        let (w, h) = eye.size();
        let per_second = wanted.per_second.clamp(10, 240);
        let kbps = 20_000;
        let encoder = Encoder::new(eye.gpu(), wanted.codec, w, h, per_second, kbps)?;
        let slots = encoder.slots();
        let host = Host::new(wanted.mode, (w, h), per_second, slots, wanted.room);
        let fingers = may.is_some().then(|| Fingers::new(eye.monitor()));
        let shared = Arc::new(Shared {
            host: Mutex::new(host),
            fingers: Mutex::new(fingers),
            may,
            out,
            with: Mutex::new(format!("{} {:?} {w}x{h}", eye.gpu().name, encoder.through)),
            took: AtomicU64::new(0),
            more: Default::default(),
            seen: AtomicBool::new(false),
            over: AtomicBool::new(false),
        });
        let mut this = Self {
            shared: shared.clone(),
            threads: vec![],
        };
        let sends = shared.clone();
        let sender = std::thread::Builder::new()
            .name("glass sender".into())
            .spawn(move || sends.sender())
            .map_err(|e| e.to_string())?;
        this.threads.push(sender);
        let (inner, wanted) = (shared, wanted.clone());
        let seeing = std::thread::Builder::new()
            .name("glass host".into())
            .spawn(move || {
                let _awake = Awake::new();
                let _urgent = Urgent::new();
                let mut see = See {
                    shared: &inner,
                    wanted: Wanted {
                        per_second,
                        ..wanted
                    },
                    eye,
                    encoder,
                    say: Box::new(say),
                    last: None,
                    failed: 0,
                };
                if let Err(why) = see.run() {
                    (see.say)(Said::Over(why));
                }
                inner.over.store(true, Release);
                // Lets go of whatever is held.
                *guard(&inner.fingers) = None;
            })
            .map_err(|e| e.to_string())?;
        this.threads.push(seeing);
        Ok(this)
    }
    /// A datagram arrived. What the hand did is done here and now, on the thread
    /// that brings it.
    pub fn read(&self, datagram: &[u8]) {
        let (answer, touches) = guard(&self.shared.host).read(now(), datagram);
        if !touches.is_empty() {
            self.shared.touch(&touches);
        }
        if let Some(answer) = answer {
            (self.shared.out)(vec![answer]);
        }
    }
    /// The line takes another way. `narrow`: through a relay of somebody else.
    pub fn changed(&self, narrow: bool) {
        guard(&self.shared.host).changed(narrow);
    }
    /// Lets go of all that is held from afar, because somebody is at this computer.
    pub fn let_go(&self) {
        if let Some(f) = guard(&self.shared.fingers).as_mut() {
            f.let_go();
        }
    }
    /// Whether there was a picture of the screen so far.
    pub fn sees(&self) -> bool {
        self.shared.seen.load(Relaxed)
    }
    /// How it goes, for whoever looks for what is wrong.
    pub fn tells(&self) -> String {
        let host = guard(&self.shared.host).tells(now());
        let took = self.shared.took.load(Relaxed);
        format!("{host}, encoding {took} us, {}", guard(&self.shared.with))
    }
    /// What the line takes now. Can be asked anywhere, and is 0 when this is over.
    pub fn kbps(&self) -> impl Fn() -> u32 + Send + 'static {
        let shared = Arc::downgrade(&self.shared);
        move || (shared.upgrade()).map_or(0, |s| guard(&s.host).rate().kbps())
    }
}
impl Drop for Hosting {
    fn drop(&mut self) {
        self.shared.over.store(true, Release);
        self.shared.more.1.notify_all();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}
struct See<'a> {
    shared: &'a Shared,
    wanted: Wanted,
    eye: Eye,
    encoder: Encoder,
    say: Box<dyn FnMut(Said) + Send>,
    last: Option<Surface>,
    failed: u32,
}
impl See<'_> {
    fn kind(&mut self) {
        let (w, h) = self.eye.size();
        let codec = self.wanted.codec;
        (self.say)(Said::Kind { codec, w, h });
    }
    /// The screen has another size, or the encoder gave up.
    fn again(&mut self) -> crate::Result<()> {
        let size = self.eye.size();
        let (codec, rate) = (self.wanted.codec, self.wanted.per_second);
        // The old one's pictures first.
        self.last = None;
        self.encoder = Encoder::new(self.eye.gpu(), codec, size.0, size.1, rate, 20_000)?;
        guard(&self.shared.host).shape(self.wanted.mode, size, rate);
        if let Some(f) = guard(&self.shared.fingers).as_mut() {
            f.over(self.eye.monitor());
        }
        self.kind();
        Ok(())
    }
    fn run(&mut self) -> crate::Result<()> {
        self.kind();
        let mut size = self.eye.size();
        let (mut pointer, mut looked, mut is_shut) = (Pointer::default(), 0, None);
        let mut soonest = 0;
        while !self.shared.over.load(Acquire) {
            let at = now();
            let touches = guard(&self.shared.host).due(at);
            self.shared.send();
            self.shared.touch(&touches);
            for p in pointer.look() {
                (self.say)(match p {
                    Pointed::Shape(s) => Said::Pointer(s),
                    Pointed::Hidden(h) => Said::Hidden(h),
                });
            }
            if at >= looked + LOOK {
                looked = at;
                let shut = if self.eye.sees() {
                    shut()
                } else {
                    Some(Shut::Windows)
                };
                if shut != is_shut {
                    is_shut = shut;
                    (self.say)(Said::Shut(shut));
                }
            }
            // Not more often than the viewer's screen can show, and not behind others
            // that are stuck. What is taken then is the newest.
            let (ready, needs) = {
                let host = guard(&self.shared.host);
                (host.ready(at), host.needs_picture())
            };
            if !ready || (at < soonest && !needs) {
                let left = soonest.saturating_sub(at).clamp(500, 2_000);
                std::thread::sleep(Duration::from_micros(left));
                continue;
            }
            let wait = if needs && self.last.is_some() {
                0
            } else {
                PAUSE
            };
            let (made, new) = match self.eye.newest(wait)? {
                Some((picture, made)) => {
                    self.last = Some(picture);
                    self.shared.seen.store(true, Relaxed);
                    (made, true)
                }
                None => (now(), false),
            };
            if self.eye.size() != size {
                // The picture just taken has the new size already.
                let taken = self.last.take();
                self.again()?;
                (size, self.last) = (self.eye.size(), taken);
            }
            // Again only if the viewer has none it could show.
            if (new || needs)
                && let Some(picture) = &self.last
            {
                let how = guard(&self.shared.host).how();
                // A tenth earlier, as neither screen is quite even. On a narrow line fewer
                // but better ones, as the encoder is told.
                let most = self.wanted.per_second.min(how.per_second).max(1);
                soonest = now() + 900_000 / u64::from(most);
                let began = now();
                match self.encoder.encode(picture, how) {
                    Ok(encoded) => {
                        self.shared.took.store(now() - began, Relaxed);
                        self.failed = 0;
                        guard(&self.shared.host).send(now(), made, how, &encoded);
                        self.shared.send();
                    }
                    // The driver was changed, or another program took the chip.
                    Err(why) => {
                        self.failed += 1;
                        if self.failed > 5 {
                            return Err(why);
                        }
                        std::thread::sleep(Duration::from_millis(200));
                        self.again()?;
                    }
                }
            }
        }
        Ok(())
    }
}
