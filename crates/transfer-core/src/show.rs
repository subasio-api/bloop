//! Showing a window of this computer to another device, and watching one. Calls
//! and Reach both come here, and nothing else in Bloop looks at the screen.
//!
//! One thread, `bloop-screen`, has the window while it is shown: it takes the
//! pictures, asks before each whether the window may still be seen, and encodes
//! them. It opens when showing begins and ends with it. Everything that waits
//! for the network is a task and never holds up that thread.
#[cfg(test)]
pub(crate) mod fake;

use super::*;
use iroh::endpoint::{RecvStream, SendStream};
pub use protocol::screen::Up;
use protocol::{
    call::{put as put_up, take as take_up},
    screen::{Down, EXACT, Mark, Mode, OWN, PICTURE, SAID, TEXT, Touch, Viewer},
    screen::{put_down, put_exact, take_down},
};
pub use screen::{Blind, Eyes, Grip, Hands, Window, privacy};
use screen::{
    Done, Seen,
    pace::{Feel, Pace},
    packet::{self, Cutter},
    sharpen::Sharpener,
};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst};
use tokio::task::{JoinSet, spawn_blocking};

/// The largest picture. Every phone that can decode H.264 in a page can do this.
const MOST: (usize, usize) = (2560, 2560);
const TICK: Duration = Duration::from_millis(250);
const JOIN: Duration = Duration::from_millis(5);
const ANSWER: Duration = Duration::from_secs(10);
/// Said by the watching end every second, so silence means that it is gone.
const SILENT: Duration = Duration::from_secs(20);
/// Bytes of pictures in a connection that wait to be sent. More would only make
/// them, and a voice beside them, late.
const QUEUE: usize = 6 << 10;
/// Pictures and patches on their way out of the thread at once.
const PICTURES: usize = 2;
const PATCHES: usize = 3;
/// How long nothing is touched from afar after the person here did something.
pub const PERSON: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 3 });

/// Gets each message for the page, see `protocol::screen`.
pub type Page = Arc<dyn Fn(Vec<u8>) + Send + Sync>;

/// What the two who show a window do differently.
pub(crate) trait Host: Send + Sync + 'static {
    /// Whether it may still be shown, or the reason why not. Asked for every
    /// picture, so it must be quick.
    fn holds(&self) -> Result<(), String>;
    /// How much of a voice beside it is lost, in percent.
    fn voice_lost(&self) -> u8 {
        0
    }
    /// Somebody points at something.
    fn mark(&self, _mark: Mark) {}
    /// Its own page, which shows what others see.
    fn page(&self) -> Option<Page> {
        None
    }
    /// Somebody touches the window. The reason if nothing came of it.
    fn touch(&self, _window: &Window, _touch: Touch) -> Result<(), &'static str> {
        Err("not-allowed")
    }
    fn mode(&self, _mode: Mode) {}
    /// It ended. What was held down is let go now, not after the goodbye.
    fn over(&self) {}
}

/// What is said about a window, for the page of who shows it.
pub(crate) fn said_here(down: &Down) -> Vec<u8> {
    let said = serde_json::to_vec(down).unwrap_or_default();
    [&[SAID + OWN][..], &said].concat()
}

/// What is shown.
#[derive(Clone)]
pub(crate) struct Shown {
    pub window: Window,
    /// The person at this computer chose it although it is private at first.
    pub asked: bool,
}

/// Between the thread and the tasks.
struct Desk {
    stop: AtomicBool,
    kbps: AtomicU32,
    mode: Mutex<Mode>,
    /// The next picture needs none before it.
    anew: AtomicBool,
    /// Nothing is there at the other end.
    all: AtomicBool,
    pictures: AtomicUsize,
    patches: AtomicUsize,
}
enum Out {
    Picture(u32, Vec<u8>),
    Patch(Vec<u8>),
    Say(Down),
    /// It ended, and why.
    Over(String),
}
fn blind(why: Blind) -> &'static str {
    match why {
        Blind::NotAllowed => "screen-not-allowed",
        Blind::Gone => "gone",
        Blind::Private => "private",
        Blind::Failed => "failed",
    }
}

/// The thread. It ends when told to, when the window is gone, or when nobody
/// listens any more, and with it everything it opened.
fn work(
    eyes: &dyn Eyes,
    shown: &Shown,
    host: &dyn Host,
    desk: &Desk,
    out: &mpsc::UnboundedSender<Out>,
) -> String {
    let id = shown.window.id;
    let (mut sharp, mut encoder) = (Sharpener::default(), None);
    let mut source = None;
    let (mut n, mut fresh, mut hidden) = (0u32, false, false);
    let mut size = (0, 0);
    let mut before = Mode::Moving;
    loop {
        if desk.stop.load(SeqCst) || out.is_closed() {
            return "over".into();
        }
        // Before the window is even looked at, and again below.
        let allowed = || match eyes.window(id) {
            None => Err("gone"),
            Some(now) => Ok(privacy::may_show(&now, shown.asked)),
        };
        if source.is_none() {
            match allowed() {
                Err(why) => return why.into(),
                Ok(false) => {
                    if !hidden {
                        hidden = true;
                        let _ = out.send(Out::Say(Down::Hidden { on: true }));
                    }
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                Ok(true) => match eyes.open(id, MOST) {
                    Ok(new) => source = Some(new),
                    Err(why) => return blind(why).into(),
                },
            }
            if std::mem::take(&mut hidden) {
                let _ = out.send(Out::Say(Down::Hidden { on: false }));
            }
        }
        let Some(from) = &mut source else { continue };
        let now = Instant::now();
        let soon = (sharp.next()).map_or(TICK, |t| t.saturating_duration_since(now));
        // While patches wait for the line there is no hurry.
        let least = Duration::from_millis(if fresh { 8 } else { 2 });
        let seen = from.next(soon.clamp(least, Duration::from_millis(100)));
        if matches!(seen, Seen::Gone) {
            return "gone".into();
        }
        // Asked after the picture was taken: what it shows is not newer than
        // what the window is called now.
        match allowed() {
            Err(why) => return why.into(),
            Ok(true) => {}
            Ok(false) => {
                // Closed as well, so that nothing of it is even captured.
                source = None;
                hidden = true;
                // What was seen just before it is not sent any more either.
                sharp = Sharpener::default();
                fresh = false;
                let _ = out.send(Out::Say(Down::Hidden { on: true }));
                continue;
            }
        }
        if let Err(why) = host.holds() {
            return why;
        }
        let now = Instant::now();
        if let Seen::New(frame) = seen {
            fresh |= sharp.look(frame, now);
        }
        if desk.all.swap(false, SeqCst) {
            sharp.anew(now);
            desk.anew.store(true, SeqCst);
            fresh = true;
        }
        let mode = *desk.mode.lock().unwrap();
        if mode != before {
            before = mode;
            fresh = !sharp.is_exact();
        }
        let frame = sharp.frame();
        if fresh && mode == Mode::Moving && frame.w > 0 && desk.pictures.load(SeqCst) < PICTURES {
            fresh = false;
            if size != (frame.w, frame.h) {
                size = (frame.w, frame.h);
                // Without an encoder the exact pixels still come.
                encoder = eyes.encoder(frame.w, frame.h).ok();
                desk.anew.store(true, SeqCst);
            }
            if let Some(e) = &mut encoder {
                let anew = desk.anew.swap(false, SeqCst);
                match e.encode(frame, anew, desk.kbps.load(SeqCst)) {
                    Some(unit) => {
                        n += 1;
                        let all = packet::seal(
                            unit.anew,
                            frame.w,
                            frame.h,
                            &sharp.not_exact(),
                            &unit.bytes,
                        );
                        desk.pictures.fetch_add(1, SeqCst);
                        let _ = out.send(Out::Picture(n, all));
                    }
                    None => desk.anew.store(true, SeqCst),
                }
            }
        }
        let most = match mode {
            Mode::Moving => PATCHES,
            Mode::Still => 1,
            Mode::VoiceOnly => 0,
        };
        while desk.patches.load(SeqCst) < most
            && let Some(patch) = sharp.patch(Instant::now(), n)
        {
            desk.patches.fetch_add(1, SeqCst);
            let _ = out.send(Out::Patch(patch));
        }
        if desk.patches.load(SeqCst) >= most && sharp.next().is_some_and(|t| t <= Instant::now()) {
            std::thread::sleep(Duration::from_millis(4));
        }
    }
}

/// Ends the thread, whatever happens to the task that waits for it.
struct Stop(Arc<Desk>);
impl Drop for Stop {
    fn drop(&mut self) {
        self.0.stop.store(true, SeqCst);
    }
}

/// Shows a window until somebody ends it. Gives the reason, which the other
/// device was told as well.
pub(crate) async fn show(
    c: &Connection,
    mut s: SendStream,
    r: RecvStream,
    eyes: Arc<dyn Eyes>,
    shown: Shown,
    host: Arc<dyn Host>,
    mut end: watch::Receiver<bool>,
) -> String {
    let open = Down::Open {
        app: shown.window.app.clone(),
        title: shown.window.title.clone(),
    };
    if !matches!(timeout(ANSWER, put_down(&mut s, &open)).await, Ok(Ok(()))) {
        return "lost".into();
    }
    let desk = Arc::new(Desk {
        stop: AtomicBool::new(false),
        kbps: AtomicU32::new(Pace::default().kbps),
        mode: Mutex::new(Mode::Moving),
        anew: AtomicBool::new(true),
        all: AtomicBool::new(false),
        pictures: AtomicUsize::new(0),
        patches: AtomicUsize::new(0),
    });
    let stop = Stop(desk.clone());
    let (out, mut outs) = mpsc::unbounded_channel();
    let thread = {
        let (shown, host, desk, tell) = (shown.clone(), host.clone(), desk.clone(), out.clone());
        std::thread::Builder::new()
            .name("bloop-screen".into())
            .spawn(move || {
                let why = work(&*eyes, &shown, &*host, &desk, &tell);
                let _ = tell.send(Out::Over(why));
            })
    };
    let Ok(thread) = thread else {
        return "failed".into();
    };
    // The packets of a picture follow each other within a millisecond or two.
    let _quick = Quick::new();
    let cutter = Arc::new(Mutex::new(Cutter::default()));
    let mut tasks = JoinSet::new();
    // Pictures, packet by packet. A newer one waits for the older.
    let (picture, mut pictures) = mpsc::unbounded_channel::<Vec<Vec<u8>>>();
    tasks.spawn({
        let (c, desk) = (c.clone(), desk.clone());
        async move {
            let empty = c.datagram_send_buffer_space();
            while let Some(packets) = pictures.recv().await {
                for p in packets {
                    while empty.saturating_sub(c.datagram_send_buffer_space())
                        > QUEUE.min(empty / 2)
                    {
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                    // Waits for room, so that nothing of a voice is pushed out.
                    if c.send_datagram_wait(p.into()).await.is_err() {
                        break;
                    }
                }
                let _ = desk
                    .pictures
                    .try_update(SeqCst, SeqCst, |n| n.checked_sub(1));
            }
        }
    });
    // What must not get lost.
    let (sure, mut sures) = mpsc::unbounded_channel::<Out>();
    let writer = {
        let desk = desk.clone();
        tokio::spawn(async move {
            while let Some(next) = sures.recv().await {
                let done = match &next {
                    Out::Patch(p) => {
                        let done = put_exact(&mut s, p).await;
                        desk.patches.fetch_sub(1, SeqCst);
                        done
                    }
                    Out::Say(d) => put_down(&mut s, d).await,
                    _ => Ok(()),
                };
                if done.is_err() {
                    return;
                }
            }
            if s.finish().is_ok() {
                let _ = timeout(Duration::from_secs(1), s.stopped()).await;
            }
        })
    };
    // What the other device says. Touches happen in order, one at a time.
    let (heard, mut hears) = mpsc::channel::<Up>(64);
    tasks.spawn(async move {
        let mut r = r;
        while let Ok(up) = take_up::<Up>(&mut r).await {
            if let Some(up) = up
                && heard.send(up).await.is_err()
            {
                return;
            }
        }
    });
    let (touch, mut touches) = mpsc::channel::<Touch>(256);
    tasks.spawn({
        let (host, shown, say) = (host.clone(), shown.clone(), sure.clone());
        async move {
            let mut told = "";
            while let Some(touch) = touches.recv().await {
                let (host, window) = (host.clone(), shown.window.clone());
                let done = spawn_blocking(move || host.touch(&window, touch)).await;
                let why = done.unwrap_or(Err("failed")).err().unwrap_or("");
                if why != told {
                    told = why;
                    let _ = say.send(Out::Say(Down::Held { why: why.into() }));
                }
            }
        }
    });

    let viewer = Viewer::default();
    let own = |kind: u8, rest: &[&[u8]]| {
        if let Some(page) = host.page() {
            page([&[kind + OWN][..], &rest.concat()].concat());
        }
    };
    let mut pace = Pace::default();
    let (mut best, mut lost, mut last) = (Duration::MAX, 0, Instant::now());
    let mut tick = tokio::time::interval(TICK);
    let mut ticks = 0u32;
    let mut drawn: Option<Page> = None;
    let why: String = loop {
        tokio::select! {
            next = outs.recv() => match next {
                Some(Out::Picture(n, all)) => {
                    own(PICTURE, &[&n.to_be_bytes(), &all]);
                    let room = c.max_datagram_size().unwrap_or(0);
                    if room > 0 {
                        let packets = cutter.lock().unwrap().cut(n, &all, room);
                        let _ = picture.send(packets);
                    } else {
                        let _ = desk.pictures.try_update(SeqCst, SeqCst, |n| n.checked_sub(1));
                    }
                }
                Some(Out::Patch(p)) => {
                    if host.page().is_some() {
                        let piece = [&[EXACT][..], &p].concat();
                        if let Ok(Some(open)) = viewer.piece(&piece) {
                            own(EXACT, &[&open[1..]]);
                        }
                    }
                    let _ = sure.send(Out::Patch(p));
                }
                Some(Out::Say(d)) => {
                    own(SAID, &[&serde_json::to_vec(&d).unwrap_or_default()]);
                    let _ = sure.send(Out::Say(d));
                }
                Some(Out::Over(why)) => break why,
                None => break "failed".into(),
            },
            up = hears.recv() => {
                last = Instant::now();
                match up {
                    Some(Up::Again { n, parts }) => {
                        // Beside the others: what is asked for again is urgent.
                        let packets = cutter.lock().unwrap().again(n, &parts);
                        let c = c.clone();
                        if tasks.len() < 32 {
                            tasks.spawn(async move {
                                for p in packets {
                                    if c.send_datagram_wait(p.into()).await.is_err() {
                                        return;
                                    }
                                }
                            });
                        }
                    }
                    Some(Up::Anew { all: true }) => desk.all.store(true, SeqCst),
                    Some(Up::Anew { all: false }) => {
                        desk.anew.store(true, SeqCst);
                    }
                    Some(Up::Seen { lost: now }) => lost = now.min(100),
                    Some(Up::Mark(m)) => {
                        let said = serde_json::to_vec(&Down::Mark(m.clone())).unwrap_or_default();
                        own(SAID, &[&said]);
                        host.mark(m);
                    }
                    Some(Up::Touch { touch: t }) => {
                        // More than can be done is dropped, but never the end of one.
                        if short(&t) {
                            let ends = matches!(t, Touch::Press { down: false, .. } | Touch::Key { down: false, .. });
                            if ends {
                                let _ = touch.send(t).await;
                            } else {
                                let _ = touch.try_send(t);
                            }
                        }
                    }
                    Some(Up::Bye) => break "over".into(),
                    None => break "lost".into(),
                }
            }
            _ = tick.tick() => {
                if let Err(why) = host.holds() {
                    break why;
                }
                if last.elapsed() > SILENT {
                    break "lost".into();
                }
                // A page of its own that was opened only now needs it all.
                let page = host.page();
                let new = match (&page, &drawn) {
                    (Some(now), Some(old)) => !Arc::ptr_eq(now, old),
                    (now, _) => now.is_some(),
                };
                if new {
                    own(SAID, &[&serde_json::to_vec(&open).unwrap_or_default()]);
                    desk.all.store(true, SeqCst);
                }
                drawn = page;
                ticks += 1;
                if ticks.is_multiple_of(4) {
                    let trip = call::trip(c).unwrap_or_default();
                    // The way itself may have become longer.
                    best = trip.min(best.saturating_add(Duration::from_millis(1)));
                    let feel = Feel { lost, voice_lost: host.voice_lost(), queue: trip - best };
                    pace.feel(Instant::now(), feel);
                    desk.kbps.store(pace.kbps, SeqCst);
                    let mode = std::mem::replace(&mut *desk.mode.lock().unwrap(), pace.mode);
                    if mode != pace.mode {
                        host.mode(pace.mode);
                        let _ = out.send(Out::Say(Down::Mode { mode: pace.mode }));
                    }
                }
            }
            () = async { let _ = end.wait_for(|end| *end).await; } => break "over".into(),
            _ = c.closed() => break "lost".into(),
            Some(_) = tasks.join_next() => {}
        }
    };
    // First of all the window, mouse and keyboard are let go.
    drop(stop);
    host.over();
    let _ = sure.send(Out::Say(Down::Over { why: why.clone() }));
    own(
        SAID,
        &[&serde_json::to_vec(&Down::Over { why: why.clone() }).unwrap_or_default()],
    );
    drop((sure, outs, touch));
    // The tasks hold what the writer waits for.
    tasks.shutdown().await;
    let _ = spawn_blocking(move || thread.join()).await;
    let _ = timeout(Duration::from_secs(2), writer).await;
    why
}
/// Whether a touch is one a person could have made.
fn short(t: &Touch) -> bool {
    match t {
        Touch::Text { text } => {
            !text.is_empty()
                && text.chars().count() <= TEXT
                && !text
                    .chars()
                    .any(|c| c.is_control() || reach_policy::hidden(c))
        }
        _ => true,
    }
}

/// Watching a window of another device: packets from the connection, pieces from
/// the stream, and everything to the page. Ends when the stream does.
pub(crate) async fn watch_window(
    mut s: SendStream,
    r: RecvStream,
    mut packets: mpsc::Receiver<Vec<u8>>,
    mut ups: mpsc::Receiver<Up>,
    page: impl Fn(Vec<u8>),
) {
    let start = Instant::now();
    let _quick = Quick::new();
    let mut viewer = Viewer::default();
    let (tell, mut pieces) = mpsc::channel(4);
    let mut reader = JoinSet::new();
    reader.spawn(async move {
        let mut r = r;
        while let Ok(piece) = take_down(&mut r).await {
            if tell.send(piece).await.is_err() {
                return;
            }
        }
    });
    let mut join = tokio::time::interval(JOIN);
    join.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut over = false;
    loop {
        let mut say = vec![];
        tokio::select! {
            piece = pieces.recv() => {
                let Some(piece) = piece else { break };
                match viewer.piece(&piece) {
                    Ok(Some(message)) => {
                        over |= message[0] == SAID && message.windows(12).any(|w| w == br#""say":"over""#);
                        page(message);
                    }
                    Ok(None) => {}
                    Err(_) => break,
                }
            }
            Some(p) = packets.recv() => viewer.packet(&p, start.elapsed()),
            up = ups.recv() => match up {
                Some(up) => say.push(up),
                None => break,
            },
            _ = join.tick() => {}
        }
        let (pictures, asks) = viewer.poll(start.elapsed());
        pictures.into_iter().for_each(&page);
        for up in say.into_iter().chain(asks) {
            if !matches!(timeout(ANSWER, put_up(&mut s, &up)).await, Ok(Ok(()))) {
                break;
            }
        }
    }
    let _ = put_up(&mut s, &Up::Bye).await;
    let _ = s.finish();
    if !over {
        let said = serde_json::to_vec(&Down::Over { why: "over".into() }).unwrap_or_default();
        page([&[SAID][..], &said].concat());
    }
}

/// Somebody touches a window through [`Grip`]. The person at this computer
/// always comes first: whatever they do, nothing happens from afar for a moment,
/// and what was held down is let go.
pub(crate) fn touch(
    grip: &mut dyn Grip,
    eyes: &dyn Eyes,
    window: &Window,
    touch: &Touch,
) -> Result<(), &'static str> {
    // Where it is now, and whether it may be seen: what cannot be seen cannot be
    // touched.
    let now = eyes.window(window.id).ok_or("gone")?;
    if !privacy::may_show(&now, false) {
        grip.let_go();
        return Err("private");
    }
    match grip.touch(&now, touch) {
        Done::Yes => Ok(()),
        Done::NotInFront => Err("behind"),
        Done::Failed => Err("failed"),
    }
}
/// Whether the person here did something just now.
pub(crate) fn person_first(grip: &mut dyn Grip) -> Result<(), &'static str> {
    if grip.person().is_some_and(|t| t.elapsed() < PERSON) {
        grip.let_go();
        return Err("person");
    }
    Ok(())
}
