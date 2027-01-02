//! The whole screen of another computer of the person's in a window of this one, and
//! this one's for another. What may happen is decided in `transfer_core::reach::whole`;
//! what shows it is `glass`. Only Windows can do either so far.
use crate::*;
use std::{collections::HashMap, sync::Arc};
use tauri::ipc::Channel;
use tokio::sync::oneshot;
#[cfg(windows)]
use transfer_core::reach::whole;
use transfer_core::reach::whole::{Mode, Stage};

/// Whether this computer can show another one's screen.
pub(crate) const SEES: bool = cfg!(windows);

/// The computers that are seen now, by their id.
#[derive(Default)]
pub(crate) struct Seeing(Mutex<HashMap<String, oneshot::Sender<()>>>);
impl Seeing {
    /// Whoever was seen under this id before is not any more.
    fn begin(&self, id: &str) -> oneshot::Receiver<()> {
        let (end, ended) = oneshot::channel();
        self.0.lock().unwrap().insert(id.into(), end);
        ended
    }
    fn end(&self, id: &str) {
        self.0.lock().unwrap().remove(id);
    }
    /// Whether any is seen now.
    pub(crate) fn any(&self) -> bool {
        self.0.lock().unwrap().values().any(|end| !end.is_closed())
    }
    pub(crate) fn end_all(&self) {
        self.0.lock().unwrap().clear();
    }
}

/// What can show this computer's screen, if anything here can. Opens nothing.
pub(crate) fn stage() -> Option<Arc<dyn Stage>> {
    #[cfg(windows)]
    return Some(Arc::new(pc::Screens));
    #[cfg(not(windows))]
    None
}

/// See and use all of another computer, until it is over. The answer is why: `closed`
/// if the person here did it. `on` hears `open`, and what stands in the way meanwhile.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn reach_screen(
    app: AppHandle,
    d: State<'_, Desktop>,
    seeing: State<'_, Seeing>,
    id: String,
    mode: Mode,
    sound: bool,
    copies: bool,
    on: Channel<Value>,
) -> Result<&'static str, String> {
    let (n, to) = far::found(&d, &id).await?;
    let name = who(&app, &Arc::downgrade(&n), &id);
    let ended = seeing.begin(&id);
    Ok(tokio::select! {
        why = see(&n, &to, name, mode, (sound, copies), on) => why,
        // Closing the window waits for its threads, which `see` does when dropped.
        _ = ended => "closed",
    })
}
#[tauri::command]
pub(crate) fn reach_screen_end(seeing: State<'_, Seeing>, id: String) {
    seeing.end(&id);
}
/// A test build, which is one with a data folder of its own, writes down how it goes and
/// why it broke: `notes.txt` in that folder. The released Bloop never does.
pub(crate) fn notes(version: &str) {
    if option_env!("BLOOP_DATA_NAME").is_none() {
        return;
    }
    // Not for ever.
    let _ = std::fs::create_dir_all(home());
    let old = std::fs::metadata(file()).is_ok_and(|m| m.len() > 5_000_000);
    if old {
        let _ = std::fs::remove_file(file());
    }
    let _ = transfer_core::NOTES.set(write);
    write(&format!("Started, version {version}"));
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |broke| {
        write(&format!("BROKE: {broke}"));
        before(broke);
    }));
}
fn file() -> std::path::PathBuf {
    home().join("notes.txt")
}
fn write(text: &str) {
    use std::{io::Write, time::*};
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let at = SystemTime::now().duration_since(UNIX_EPOCH);
    let at = at.map_or(0., |d| d.as_secs_f64());
    let to = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file());
    if let Ok(mut to) = to {
        let _ = writeln!(to, "{at:.3} {text}");
    }
}
#[cfg(not(windows))]
async fn see(
    _: &Arc<Node>,
    _: &transfer_core::EndpointAddr,
    _: String,
    _: Mode,
    _: (bool, bool),
    _: Channel<Value>,
) -> &'static str {
    "window"
}
#[cfg(windows)]
async fn see(
    n: &Arc<Node>,
    to: &transfer_core::EndpointAddr,
    name: String,
    mode: Mode,
    (sound, copies): (bool, bool),
    on: Channel<Value>,
) -> &'static str {
    // A computer whose screen is off or gone still has a window to open.
    let screen = tokio::task::spawn_blocking(pc::screens).await;
    let screen = screen.unwrap_or_default().into_iter().next();
    let (size, refresh) = screen.map_or(((1920, 1080), 60), |s| ((s.w, s.h), s.refresh));
    let eyes = whole::Eyes {
        codecs: vec![whole::Codec::H264],
        mode,
        size,
        refresh,
        sound,
        copies,
    };
    n.screen_far(to, eyes, move |codec, there, out| {
        let mut seat = pc::Seat::open(name, codec, mode, size, (there.w, there.h), out, on)?;
        seat.beside(sound, copies);
        Ok(Arc::new(seat) as Arc<dyn whole::Seat>)
    })
    .await
}

#[cfg(windows)]
mod pc {
    use super::*;
    use ::glass::{
        meter::Step,
        win::{self, Clip, Copied, Hosting, Looks, Plays, Said, Shape, Urgent, Viewing, monitors},
    };
    use std::collections::VecDeque;
    use whole::{Codec, End, Out, Playing, Say, Screen, Wanted, Way, pieces};

    thread_local! {
        /// Whichever thread brings the packets goes before those of other programs.
        static URGENT: Urgent = Urgent::new();
    }

    pub(super) fn screens() -> Vec<Screen> {
        let all = monitors().unwrap_or_default().into_iter();
        all.map(|m| Screen {
            id: m.id,
            w: m.size().0,
            h: m.size().1,
            refresh: m.refresh,
            name: m.name,
        })
        .collect()
    }
    pub(super) struct Screens;
    impl Stage for Screens {
        fn codecs(&self) -> Vec<Codec> {
            vec![Codec::H264]
        }
        fn screens(&self) -> Vec<Screen> {
            screens()
        }
        fn begin(&self, w: &Wanted, way: Way) -> Result<Box<dyn Playing>, String> {
            let wanted = win::Wanted {
                screen: w.screen,
                codec: w.codec,
                mode: w.mode,
                most: w.most,
                per_second: w.per_second,
                room: w.room,
            };
            let say = Arc::new(Mutex::new(way.say));
            let copies = say.clone();
            let out = way.out.clone();
            let hosting = Hosting::open(&wanted, way.out, way.may, move |said| {
                let say = &mut say.lock().unwrap_or_else(|e| e.into_inner());
                say(match said {
                    Said::Kind { codec, w, h } => Say::Kind { codec, w, h },
                    Said::Pointer(Shape { w, h, x, y, rgba }) => Say::Pointer { w, h, x, y, rgba },
                    Said::Hidden(hidden) => Say::PointerLocked(hidden),
                    Said::Shut(why) => Say::Shut(why),
                    Said::Over(why) => {
                        eprintln!("The screen is no longer shown: {why}");
                        Say::End(End::Broken)
                    }
                });
            })?;
            // Without either of these the screen is still worth seeing.
            let plays = (w.sound).then(|| Plays::open(out, hosting.kbps()));
            let clip = (w.copies).then(|| {
                let tell = move |copied: Copied| {
                    if let Some(all) = copied.pack() {
                        let say = &mut copies.lock().unwrap_or_else(|e| e.into_inner());
                        pieces(&all).into_iter().for_each(&mut **say);
                    }
                };
                Clip::open(false, || true, tell)
            });
            Ok(Box::new(Shown {
                _plays: plays.and_then(told),
                clip: clip.and_then(told),
                hosting,
            }))
        }
    }
    fn told<T>(made: Result<T, String>) -> Option<T> {
        made.inspect_err(|e| eprintln!("Not beside the screen: {e}"))
            .ok()
    }
    struct Shown {
        // These end first.
        _plays: Option<Plays>,
        clip: Option<Clip>,
        hosting: Hosting,
    }
    impl Playing for Shown {
        fn read(&self, datagram: &[u8]) {
            URGENT.with(|_| ());
            self.hosting.read(datagram);
        }
        fn paste(&self, copied: &[u8]) {
            paste(&self.clip, copied);
        }
        fn let_go(&self) {
            self.hosting.let_go();
        }
        fn changed(&self, narrow: bool) {
            self.hosting.changed(narrow);
        }
        fn tells(&self) -> String {
            self.hosting.tells()
        }
    }

    fn paste(clip: &Option<Clip>, copied: &[u8]) {
        if let (Some(clip), Some(copied)) = (clip, Copied::unpack(copied)) {
            clip.put(copied);
        }
    }
    /// What should be said about the delay, in ms: all of it, and how uneven the line is
    /// if that is worth a word.
    pub(super) fn delay(all: u32, line: (u32, u32)) -> (u32, Option<u32>) {
        let uneven = line.1.saturating_sub(line.0) / 1000;
        (all / 1000, (uneven >= 15).then_some(uneven))
    }

    /// The window another computer is seen in.
    pub(super) struct Seat {
        // Ends first.
        clip: Option<Clip>,
        copied: Arc<Mutex<VecDeque<Say>>>,
        viewing: Viewing,
        name: String,
        on: Channel<Value>,
        /// Somebody is there, and what else stands in the way.
        now: Mutex<(bool, Option<&'static str>, bool)>,
    }
    impl Seat {
        pub(super) fn open(
            name: String,
            codec: Codec,
            mode: Mode,
            mine: (u32, u32),
            there: (u32, u32),
            out: Out,
            on: Channel<Value>,
        ) -> Result<Self, String> {
            Self::look(name, codec, mode, mine, there, out, on, false)
        }
        #[allow(clippy::too_many_arguments)]
        fn look(
            name: String,
            codec: Codec,
            mode: Mode,
            mine: (u32, u32),
            there: (u32, u32),
            out: Out,
            on: Channel<Value>,
            // For a test on one computer, which would see itself in itself without end.
            unseen: bool,
        ) -> Result<Self, String> {
            let looks = Looks {
                title: &name,
                picture: there,
                // The whole screen is the quickest way there is to show something.
                // In an ordinary window Windows takes one or two turns of the screen more,
                // most of the delay there is on a good line.
                size: (mode == Mode::Sharp).then_some(inside(there, mine)),
                unseen,
                // Nor may what is typed go round in a circle.
                front: !unseen,
            };
            let viewing = Viewing::open(&looks, codec, mode, out)?;
            let _ = on.send(json!({"open": true}));
            Ok(Self {
                clip: None,
                copied: Arc::default(),
                viewing,
                name,
                on,
                now: Mutex::default(),
            })
        }
        /// What goes along with the picture. Without it that is still worth seeing.
        pub(super) fn beside(&mut self, sound: bool, copies: bool) {
            if sound {
                told(self.viewing.listen());
            }
            if copies {
                let to = self.copied.clone();
                let tell = move |copied: Copied| {
                    if let Some(all) = copied.pack() {
                        to.lock().unwrap().extend(pieces(&all));
                    }
                };
                // Only while this window is used: what is copied for something else here
                // is none of the other computer's business.
                let front = self.viewing.window().is_front();
                self.clip = told(Clip::open(true, front, tell));
            }
        }
        fn tell(&self, change: impl FnOnce(&mut (bool, Option<&'static str>, bool))) {
            let mut now = self.now.lock().unwrap();
            change(&mut now);
            let title = match *now {
                (true, _, _) => format!("{} – somebody is using it right now", self.name),
                (_, Some(why), _) => format!("{} – {why}", self.name),
                (_, _, true) => format!("{} – slow, the networks keep them apart", self.name),
                _ => self.name.clone(),
            };
            self.viewing.window().title(&title);
            let _ = (self.on)
                .send(json!({"open": true, "person": now.0, "shut": now.1, "slow": now.2}));
        }
    }
    impl whole::Seat for Seat {
        fn read(&self, datagram: &[u8]) {
            URGENT.with(|_| ());
            self.viewing.read(datagram);
        }
        fn changed(&self) {
            self.viewing.changed();
        }
        fn apart(&self, is: bool) {
            self.tell(|now| now.2 = is);
        }
        fn paste(&self, copied: &[u8]) {
            paste(&self.clip, copied);
        }
        fn copied(&self) -> Option<Say> {
            self.copied.lock().unwrap().pop_front()
        }
        fn next_screen(&self) -> bool {
            self.viewing.window().next_screen()
        }
        fn dropped(&self) -> Vec<std::path::PathBuf> {
            self.viewing.window().dropped()
        }
        fn look(&self) {
            let took = |step| self.viewing.took(step).map(|t| (t.middle, t.most));
            if let (Some(all), Some(line)) = (took(Step::All), took(Step::Line)) {
                let (delay, uneven) = delay(all.0, line);
                let _ = (self.on).send(json!({"delay": delay, "uneven": uneven}));
            }
        }
        fn hear(&self, say: Say) {
            let window = self.viewing.window();
            match say {
                Say::Kind { codec, w, h } => self.viewing.kind(codec, w, h),
                Say::Pointer { w, h, x, y, rgba } => window.pointer(Shape { w, h, x, y, rgba }),
                Say::PointerLocked(hidden) => window.hidden(hidden),
                Say::Shut(why) => self.tell(|now| now.1 = why.map(whole::Shut::words)),
                Say::Person(there) => self.tell(|now| now.0 = there),
                _ => {}
            }
        }
        fn over(&self) -> Option<Option<String>> {
            self.viewing.over()
        }
        fn tells(&self) -> String {
            self.viewing.tells()
        }
    }
    /// The picture in four fifths of this screen at most, and never enlarged.
    pub(super) fn inside(picture: (u32, u32), screen: (u32, u32)) -> (u32, u32) {
        let share = |of: u32, all: u32| f64::from(all) * 0.8 / f64::from(of.max(1));
        let by = share(picture.0, screen.0)
            .min(share(picture.1, screen.1))
            .min(1.);
        let of = |x: u32| ((f64::from(x) * by) as u32).max(200);
        (of(picture.0), of(picture.1))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_window_fits_on_the_screen_and_is_never_larger_than_the_picture() {
            assert_eq!(inside((3840, 2160), (1920, 1080)), (1536, 864));
            assert_eq!(inside((800, 600), (1920, 1080)), (800, 600));
            assert_eq!(inside((1080, 1920), (1920, 1080)), (486, 864));
            assert_eq!(inside((0, 0), (0, 0)), (200, 200));
        }
        #[test]
        fn the_line_is_only_blamed_when_it_is_uneven() {
            assert_eq!(delay(31_400, (20_000, 32_000)), (31, None));
            assert_eq!(delay(45_000, (20_000, 60_000)), (45, Some(40)));
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetCursorPos(at: *mut [i32; 2]) -> i32;
            fn SetCursorPos(x: i32, y: i32) -> i32;
            fn GetAsyncKeyState(key: i32) -> i16;
        }
        const SHIFT: u8 = 0xE1;
        fn pointer() -> (i32, i32) {
            let mut at = [0; 2];
            // SAFETY: writes the two numbers of a point.
            let told = unsafe { GetCursorPos(&mut at) };
            assert!(told != 0, "Windows doesn't say where the pointer is");
            at.into()
        }
        /// How long nobody touched the mouse or keyboard, in ms.
        fn still() -> u128 {
            idle_for().map_or(0, |s| s.as_millis())
        }
        fn shift() -> bool {
            // SAFETY: only asks, about VK_SHIFT.
            unsafe { GetAsyncKeyState(0x10) < 0 }
        }
        /// One computer as both: its real screen over a real connection, with a real
        /// permission, in a real window. `cargo test -p bloop-desktop -- --ignored
        /// --nocapture this_computer_sees_itself`. LONG says how long, MODE how.
        #[test]
        #[ignore = "opens a window and shows this screen in it for some seconds"]
        fn this_computer_sees_itself() {
            use ::glass::{
                meter::Step,
                wire::{Act, Datagram, Held, Input},
            };
            use std::time::{Duration, Instant};
            use transfer_core::{
                Modules,
                people::{Kind, Tier},
                reach::{May, Reach},
            };
            let set = |name: &str| std::env::var(name).ok();
            let long = set("LONG").and_then(|s| s.parse().ok()).unwrap_or(4.);
            let mode = match set("MODE").as_deref() {
                Some("game") => Mode::Game,
                Some("sharp") => Mode::Sharp,
                _ => Mode::Automatic,
            };
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(async move {
                let dir = tempfile::tempdir().unwrap();
                let bind = async |name: &str| {
                    let on = Modules {
                        reach: true,
                        ..Modules::NONE
                    };
                    let (store, out) = (dir.path().join(name), dir.path().join("out"));
                    let flow = transfer_core::lab::Flow {
                        alone: true,
                        ..Default::default()
                    };
                    (Node::bind_lab_with(store, out, flow, on).await).unwrap().0
                };
                let (host, viewer) = (bind("host").await, bind("viewer").await);
                let [there, here] = [&host, &viewer].map(|n| n.endpoint.id());
                for (n, other) in [(&host, here), (&viewer, there)] {
                    let mut people = n.people.lock().unwrap();
                    people.pair(&other.to_string(), "Computer", Kind::Computer);
                    people.set_tier(&other.to_string(), Tier::Own).unwrap();
                }
                let reach = Reach::new(&there, dir.path().join("host"), None);
                if let (Some(eyes), Some(hands)) = (screen::eyes(), screen::hands()) {
                    reach.set_glass(eyes, hands);
                }
                reach.set_stage(stage().unwrap());
                host.set_reach(reach.clone());
                let (allows, me) = (reach.clone(), here.to_string());
                let allow = move || {
                    allows.allow(&me, May::All, Duration::ZERO)?;
                    allows.allow_screen(&me, true)
                };
                (tokio::task::spawn_blocking(allow).await.unwrap()).unwrap();
                let sockets = host.endpoint.bound_sockets();
                let port = sockets.iter().find(|a| a.is_ipv4()).unwrap().port();
                let to = transfer_core::EndpointAddr::new(there)
                    .with_ip_addr(([127, 0, 0, 1], port).into());
                let ask = async |ask: Value| {
                    let mut got = Value::Null;
                    let on = |a| {
                        got = a;
                        false
                    };
                    viewer.ask_far(&to, &ask, on).await;
                    got
                };
                let hello = ask(json!({"ask": "hello"})).await;
                assert_eq!(hello["screen"], true);
                let lease = &hello["leases"][0]["id"];
                ask(json!({"ask": "offer", "key": viewer.far_key().unwrap()})).await;
                let card = ask(json!({"ask": "unlock-card", "lease": lease})).await;
                let card = &card["card"];
                let approval = viewer.sign_far(&there, card).unwrap();
                let unlock =
                    json!({"ask": "unlock", "lease": lease, "card": card, "approval": approval});
                assert_eq!(ask(unlock).await["say"], "done");

                let mine = screens().remove(0);
                let eyes = whole::Eyes {
                    codecs: vec![Codec::H264],
                    mode,
                    size: (mine.w, mine.h),
                    refresh: mine.refresh,
                    sound: false,
                    copies: false,
                };
                let seat = Arc::new(Mutex::new(None));
                let (put, began) = (seat.clone(), Instant::now());
                let line = Arc::new(Mutex::new(None::<Out>));
                let sends = line.clone();
                // How far the window's own mouse went. What is sent here goes on from it.
                let moved = Arc::new(Mutex::new((0, 0)));
                let counts = moved.clone();
                let heard = Arc::new(Mutex::new(vec![]));
                let hears = heard.clone();
                let on = Channel::new(move |b| {
                    hears.lock().unwrap().push(format!("{b:?}"));
                    Ok(())
                });
                let open = move |codec, there: &Screen, out| {
                    let size = (there.w, there.h);
                    *sends.lock().unwrap() = Some(out);
                    let (out, counts) = (sends.lock().unwrap().clone().unwrap(), counts.clone());
                    let out: Out = Arc::new(move |all| {
                        for d in &all {
                            if let Some(Datagram::Input(i)) = Datagram::read(d) {
                                *counts.lock().unwrap() = i.held.moved;
                            }
                        }
                        out(all);
                    });
                    let new = Seat::look(
                        "Bloop test".into(),
                        codec,
                        mode,
                        (400, 300),
                        size,
                        out,
                        on,
                        true,
                    )?;
                    let new = Arc::new(new);
                    *put.lock().unwrap() = Some(new.clone());
                    Ok(new as Arc<dyn whole::Seat>)
                };
                let sees = viewer.screen_far(&to, eyes, open);
                let ends = async {
                    tokio::time::sleep(Duration::from_secs_f64(long)).await;
                    // Whoever sits here comes first, so it needs a moment without them.
                    let from = Instant::now();
                    while still() < 4000 {
                        let long = from.elapsed() < Duration::from_secs(45);
                        assert!(long, "somebody uses this computer: try again later");
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    println!("nobody here for {} ms", still());
                    let before = pointer();
                    let out = line.lock().unwrap().clone().unwrap();
                    let held = Held {
                        keys: vec![SHIFT],
                        moved: *moved.lock().unwrap(),
                        ..Default::default()
                    };
                    let (x, y) = (32_768, 32_768);
                    // After whatever the window itself says, should the pointer cross it.
                    let last = 1_000_002;
                    let acts = vec![
                        (last - 1, Act::At { x, y }),
                        (
                            last,
                            Act::Key {
                                key: SHIFT,
                                down: true,
                            },
                        ),
                    ];
                    // Said again and again, as a viewer does.
                    for _ in 0..10 {
                        let all = Input {
                            last,
                            held: held.clone(),
                            acts: acts.clone(),
                        };
                        out(vec![Datagram::Input(all).write()]);
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    println!("last touch {} ms ago", still());
                    println!("pointer {before:?} to {:?}, shift {}", pointer(), shift());
                    println!("{:?}", heard.lock().unwrap());
                    let moved = (pointer(), shift());
                    // SAFETY: puts the pointer back.
                    unsafe { SetCursorPos(before.0, before.1) };
                    let middle = (mine.w as i32 / 2, mine.h as i32 / 2);
                    assert!((moved.0.0 - middle.0).abs() < 2 && (moved.0.1 - middle.1).abs() < 2);
                    assert!(moved.1, "Shift is held");
                    let used = reach.overview().devices[0].uses;
                    let seat = seat.lock().unwrap().clone().expect("a window");
                    println!("{} shown in {:.1?}", seat.viewing.shown(), began.elapsed());
                    println!("trip {:?} µs", seat.viewing.trip());
                    for step in [
                        Step::Encode,
                        Step::Line,
                        Step::Decode,
                        Step::Show,
                        Step::All,
                    ] {
                        println!("{step:?}: {:?}", seat.viewing.took(step));
                    }
                    println!("{:?}", heard.lock().unwrap());
                    let shown = seat.viewing.shown();
                    drop(seat);
                    // Taken back while it goes on.
                    let (reach, me) = (reach.clone(), here.to_string());
                    let back = move || reach.allow_screen(&me, false).unwrap();
                    tokio::task::spawn_blocking(back).await.unwrap();
                    let from = Instant::now();
                    (used, shown, from)
                };
                let (why, (used, shown, from)) = tokio::join!(sees, ends);
                println!("{why} after {:?}", from.elapsed());
                assert!(!shift(), "Shift is still held");
                assert!(used);
                assert_eq!(why, "no-lease");
                assert!(from.elapsed() < Duration::from_secs(1));
                assert!(shown > 0, "is the screen on?");
            });
        }
        #[test]
        fn a_window_that_closes_ends_only_its_own_computer() {
            let seeing = Seeing::default();
            assert!(!seeing.any());
            let (mut a, mut b) = (seeing.begin("a"), seeing.begin("b"));
            assert!(seeing.any());
            seeing.end("a");
            assert!(a.try_recv() == Err(oneshot::error::TryRecvError::Closed));
            assert!(b.try_recv() == Err(oneshot::error::TryRecvError::Empty));
            // Connecting once more ends what was there.
            let _new = seeing.begin("b");
            assert!(b.try_recv() == Err(oneshot::error::TryRecvError::Closed));
            // It ended by itself.
            drop(_new);
            assert!(!seeing.any());
        }
    }
}
