//! All of a computer on another one, over a real connection. What shows and touches a
//! screen is made up here: it holds a key down as soon as it may.
use super::{far::Pair, *};
use crate::reach::whole::{
    Codec, Eyes, MayTouch, Mode, Out, Playing, Say, Screen, Seat, Stage, Wanted, Way, pieces,
};
use crate::show::fake::{Fake, World};
use serde_json::json;
use std::sync::atomic::AtomicUsize;
use tokio::{task::JoinHandle, time::sleep};

#[derive(Default)]
struct Acts {
    /// Screens that are being shown.
    open: AtomicUsize,
    opened: AtomicUsize,
    /// What was done with mouse and keys.
    done: Mutex<Vec<Vec<u8>>>,
    held: AtomicBool,
    wanted: Mutex<Vec<Wanted>>,
    /// Letting go takes a moment.
    slow: AtomicBool,
    /// It has a second screen.
    two: AtomicBool,
    /// What is copied goes both ways.
    copies: AtomicBool,
    pasted: Mutex<Vec<Vec<u8>>>,
}
struct Screens(Arc<Acts>);
struct Plays {
    acts: Arc<Acts>,
    may: Option<MayTouch>,
    over: Arc<AtomicBool>,
}
impl Stage for Screens {
    fn codecs(&self) -> Vec<Codec> {
        vec![Codec::H264]
    }
    fn screens(&self) -> Vec<Screen> {
        vec![Screen {
            id: 7,
            name: "One".into(),
            w: 1920,
            h: 1080,
            refresh: 60,
        }]
        .into_iter()
        .chain((self.0.two.load(SeqCst)).then(|| Screen {
            id: 9,
            name: "Two".into(),
            w: 1280,
            h: 720,
            refresh: 60,
        }))
        .collect()
    }
    fn begin(&self, wanted: &Wanted, way: Way) -> Result<Box<dyn Playing>, String> {
        self.0.wanted.lock().unwrap().push(wanted.clone());
        self.0.open.fetch_add(1, SeqCst);
        self.0.opened.fetch_add(1, SeqCst);
        let over = Arc::new(AtomicBool::new(false));
        let (out, ends) = (way.out.clone(), over.clone());
        std::thread::spawn(move || {
            while !ends.load(SeqCst) {
                out(vec![b"picture".to_vec()]);
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        if wanted.copies {
            let mut say = way.say;
            pieces(&vec![5; 300_000]).into_iter().for_each(&mut say);
        }
        Ok(Box::new(Plays {
            acts: self.0.clone(),
            may: way.may,
            over,
        }))
    }
}
impl Playing for Plays {
    fn read(&self, datagram: &[u8]) {
        if (self.may.as_ref()).is_some_and(|may| may(datagram == b"move")) {
            self.acts.done.lock().unwrap().push(datagram.to_vec());
            self.acts.held.store(true, SeqCst);
        } else {
            self.let_go();
        }
    }
    fn let_go(&self) {
        self.acts.held.store(false, SeqCst);
    }
    fn paste(&self, copied: &[u8]) {
        self.acts.pasted.lock().unwrap().push(copied.to_vec());
    }
}
impl Drop for Plays {
    fn drop(&mut self) {
        self.over.store(true, SeqCst);
        if self.acts.slow.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(400));
        }
        self.let_go();
        self.acts.open.fetch_sub(1, SeqCst);
    }
}

#[derive(Default)]
struct Window {
    pictures: AtomicUsize,
    pasted: Mutex<Vec<Vec<u8>>>,
    copies: Mutex<std::collections::VecDeque<Say>>,
    other: AtomicBool,
    dropped: Mutex<Vec<PathBuf>>,
    heard: Mutex<Vec<Say>>,
    out: Mutex<Option<Out>>,
    closed: AtomicBool,
    ways: AtomicUsize,
    apart: AtomicBool,
}
impl Seat for Window {
    fn paste(&self, copied: &[u8]) {
        self.pasted.lock().unwrap().push(copied.to_vec());
    }
    fn copied(&self) -> Option<Say> {
        self.copies.lock().unwrap().pop_front()
    }
    fn next_screen(&self) -> bool {
        self.other.swap(false, SeqCst)
    }
    fn dropped(&self) -> Vec<PathBuf> {
        std::mem::take(&mut self.dropped.lock().unwrap())
    }
    fn changed(&self) {
        self.ways.fetch_add(1, SeqCst);
    }
    fn apart(&self, is: bool) {
        self.apart.store(is, SeqCst);
    }
    fn read(&self, datagram: &[u8]) {
        assert_eq!(datagram, b"picture");
        self.pictures.fetch_add(1, SeqCst);
    }
    fn hear(&self, say: Say) {
        self.heard.lock().unwrap().push(say);
    }
    fn over(&self) -> Option<Option<String>> {
        self.closed.load(SeqCst).then_some(None)
    }
}
struct There {
    p: Pair,
    acts: Arc<Acts>,
    world: Arc<World>,
}
struct Looks {
    window: Arc<Window>,
    ends: JoinHandle<&'static str>,
}
impl Looks {
    async fn sees(&self) {
        soon("a picture", || self.window.pictures.load(SeqCst) > 0).await;
    }
    fn send(&self, what: &[u8]) {
        let out = self.window.out.lock().unwrap().clone().unwrap();
        out(vec![what.to_vec()]);
    }
    async fn why(self) -> &'static str {
        (timeout(Duration::from_secs(20), self.ends).await)
            .expect("an end")
            .unwrap()
    }
}
async fn soon(what: &str, is: impl Fn() -> bool) {
    let from = Instant::now();
    while !is() {
        assert!(from.elapsed() < Duration::from_secs(12), "{what}");
        sleep(Duration::from_millis(5)).await;
    }
}
impl There {
    async fn new() -> There {
        There::with(Pair::new(ON).await).await
    }
    /// Two computers whose networks keep them apart, so that only a slow line through
    /// somebody else is left.
    async fn apart() -> (There, Arc<lab::Dropped>) {
        let p = Pair::behind(true, ON).await;
        let (host, pc) = (&p.t.host, &p.pc);
        let (h, v) = (host.endpoint.id(), pc.endpoint.id());
        let net = lab::Net {
            rtt: 60,
            loss: 0.,
            speed: 0.4,
            queue: 3000,
            jitter: 0,
        };
        let slow = lab::join(host.lab_attach(v), pc.lab_attach(h), net);
        let to = EndpointAddr::new(h);
        let t = There::with(Pair { to, ..p }).await;
        t.p.unlock().await;
        t.yes(true).unwrap();
        (t, slow)
    }
    async fn with(p: Pair) -> There {
        let (acts, world) = (Arc::<Acts>::default(), World::new(vec![]));
        let fake = Arc::new(Fake(world.clone()));
        p.t.reach.set_glass(fake.clone(), fake);
        p.t.reach.set_stage(Arc::new(Screens(acts.clone())));
        There { p, acts, world }
    }
    /// Unlocked, and with the yes of the person there.
    async fn ready() -> There {
        let t = There::new().await;
        t.p.unlock().await;
        t.yes(true).unwrap();
        t
    }
    fn me(&self) -> String {
        self.p.pc.endpoint.id().to_string()
    }
    fn yes(&self, yes: bool) -> Result<()> {
        self.p.t.reach.allow_screen(&self.me(), yes)
    }
    fn look_from(&self, from: &Arc<Node>) -> Looks {
        let window = Arc::<Window>::default();
        let (from, to, seat) = (from.clone(), self.p.to.clone(), window.clone());
        let eyes = Eyes {
            codecs: vec![Codec::Hevc, Codec::H264],
            mode: Mode::Game,
            size: (2560, 1440),
            refresh: 120,
            sound: true,
            copies: self.acts.copies.load(SeqCst),
        };
        let ends = tokio::spawn(async move {
            let open = move |codec, screen: &Screen, out| {
                assert_eq!((codec, screen.id), (Codec::H264, 7));
                *seat.out.lock().unwrap() = Some(out);
                Ok(seat as Arc<dyn Seat>)
            };
            from.screen_far(&to, eyes, open).await
        });
        Looks { window, ends }
    }
    fn look(&self) -> Looks {
        self.look_from(&self.p.pc)
    }
    fn uses(&self) -> bool {
        self.p.t.reach.overview().devices.iter().any(|d| d.uses)
    }
    async fn nothing_left(&self) {
        soon("nobody sees it", || !self.p.t.reach.shows()).await;
        soon("nothing left", || {
            let acts = &self.acts;
            acts.open.load(SeqCst) == 0 && !acts.held.load(SeqCst) && !self.uses()
        })
        .await;
        self.world.closed().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn all_of_the_screen_needs_an_unlock_and_a_yes_of_its_own() {
    let t = There::new().await;
    assert_eq!(t.look().why().await, "locked");
    t.p.unlock().await;
    // Everything else is allowed by now.
    assert_eq!(t.p.ask(json!({"ask": "hello"})).await["screen"], false);
    assert_eq!(t.look().why().await, "ask-screen");
    assert_eq!(t.acts.opened.load(SeqCst), 0);

    t.yes(true).unwrap();
    assert_eq!(t.p.ask(json!({"ask": "hello"})).await["screen"], true);
    let l = t.look();
    l.sees().await;
    assert!(t.p.t.reach.shows(), "its screen has to stay on");
    let of = t.p.t.reach.overview();
    assert!(of.screen && of.devices[0].screen && of.devices[0].uses);
    let wanted = t.acts.wanted.lock().unwrap()[0].clone();
    assert_eq!((wanted.most, wanted.per_second), ((2560, 1440), 60));
    assert_eq!((wanted.mode, wanted.room), (Mode::Game, 1150));
    // Files make room on both of them, and have it back afterwards.
    let room = |n: &Arc<Node>| n.lane.as_ref().unwrap().window(1 << 40) < 1 << 40;
    assert!(room(&t.p.pc) && room(&t.p.t.host));
    l.send(b"key");
    soon("a key", || t.acts.held.load(SeqCst)).await;
    assert_eq!(t.look().why().await, "screen-busy", "one at a time");
    l.window.closed.store(true, SeqCst);
    assert_eq!(l.why().await, "closed");
    t.nothing_left().await;
    soon("room again", || !room(&t.p.pc) && !room(&t.p.t.host)).await;
    // It is written down.
    let log = fs::read_to_string(t.p.t.host.store.join(RECORD).join("reach.log")).unwrap();
    assert!(log.contains("the whole screen, private windows too"));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_copied_goes_both_ways_but_not_past_whoever_sits_there() {
    let t = There::ready().await;
    // Not without being asked for.
    let l = t.look();
    l.sees().await;
    let copy = |l: &Looks, what: &[u8]| l.window.copies.lock().unwrap().extend(pieces(what));
    copy(&l, b"not wanted");
    sleep(Duration::from_millis(300)).await;
    assert!(t.acts.pasted.lock().unwrap().is_empty());
    assert!(l.window.pasted.lock().unwrap().is_empty());
    let wanted = t.acts.wanted.lock().unwrap()[0].clone();
    assert_eq!((wanted.sound, wanted.copies), (true, false));
    l.window.closed.store(true, SeqCst);
    l.why().await;
    t.nothing_left().await;

    t.acts.copies.store(true, SeqCst);
    let l = t.look();
    l.sees().await;
    soon("from there", || !l.window.pasted.lock().unwrap().is_empty()).await;
    assert_eq!(l.window.pasted.lock().unwrap()[0], [5; 300_000]);
    copy(&l, &[3; 400_000]);
    soon("from here", || !t.acts.pasted.lock().unwrap().is_empty()).await;
    assert_eq!(t.acts.pasted.lock().unwrap()[0], [3; 400_000]);
    t.world.person();
    copy(&l, b"now somebody is there");
    sleep(Duration::from_millis(300)).await;
    assert_eq!(t.acts.pasted.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_next_screen_is_shown_and_dropped_files_are_sent() {
    let t = There::with(Pair::new(ON).await).await;
    t.acts.two.store(true, SeqCst);
    t.p.unlock().await;
    t.yes(true).unwrap();
    let l = t.look();
    l.sees().await;
    for id in [9, 7] {
        l.window.other.store(true, SeqCst);
        let last = || t.acts.wanted.lock().unwrap().last().unwrap().screen;
        soon("the other one", || last() == id).await;
    }
    assert_eq!(t.acts.open.load(SeqCst), 1);
    let file = t.p.pc.store.join("dropped.txt");
    fs::write(&file, b"hello").unwrap();
    l.window.dropped.lock().unwrap().push(file);
    let jobs = || t.p.t.host.jobs.lock().unwrap().len();
    soon("a transfer", || jobs() == 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn it_ends_at_once_whichever_way_it_is_taken_back() {
    for (how, why) in [
        ("yes", "no-lease"),
        ("lock", "locked"),
        ("end", "no-lease"),
        ("tier", "not-yours"),
        ("stop", "no-lease"),
    ] {
        let t = There::ready().await;
        let l = t.look();
        l.sees().await;
        l.send(b"key");
        soon("a key", || t.acts.held.load(SeqCst)).await;
        let (reach, me) = (t.p.t.reach.clone(), t.me());
        match how {
            "yes" => t.yes(false).unwrap(),
            "lock" => {
                let hello = t.p.ask(json!({"ask": "hello"})).await;
                let lease = &hello["leases"][0]["id"];
                t.p.ask(json!({"ask": "lock", "lease": lease})).await;
            }
            "end" => spawn_blocking(move || reach.end(&me).unwrap())
                .await
                .unwrap(),
            "tier" => {
                let mut people = t.p.t.host.people.lock().unwrap();
                people.set_tier(&me, Tier::Trusted).unwrap();
            }
            _ => spawn_blocking(move || reach.stop()).await.unwrap(),
        }
        let from = Instant::now();
        soon("let go", || !t.acts.held.load(SeqCst)).await;
        assert!(from.elapsed() < Duration::from_millis(600), "{how}");
        assert_eq!(l.why().await, why, "{how}");
        t.nothing_left().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_sits_there_comes_first() {
    let t = There::ready().await;
    let l = t.look();
    l.sees().await;
    l.send(b"key");
    soon("a key", || t.acts.held.load(SeqCst)).await;
    // Nothing more comes from afar, and still what is held goes up.
    t.world.person();
    let from = Instant::now();
    soon("let go", || !t.acts.held.load(SeqCst)).await;
    assert!(from.elapsed() < Duration::from_millis(400));
    let before = t.acts.done.lock().unwrap().len();
    l.send(b"key");
    l.send(b"move");
    sleep(Duration::from_millis(200)).await;
    assert_eq!(t.acts.done.lock().unwrap().len(), before);
    let heard = |what: Say| l.window.heard.lock().unwrap().contains(&what);
    soon("told", || heard(Say::Person(true))).await;
    // Once they have been still for a moment it goes on by itself.
    soon("told again", || heard(Say::Person(false))).await;
    l.send(b"key");
    soon("a key again", || t.acts.held.load(SeqCst)).await;
    let pictures = l.window.pictures.load(SeqCst);
    soon("more", || l.window.pictures.load(SeqCst) > pictures).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_computers_of_the_persons_own_on_both_sides() {
    let t = There::ready().await;
    let kind = |of: &Node, id: &str, kind| {
        let mut people = of.people.lock().unwrap();
        people.pair(id, "Other", kind);
        people.set_tier(id, Tier::Own).unwrap();
    };
    // A phone, which may use this computer in every other way.
    let phone = bind(&t.p.t.host.store.join("../../third"), ON).await;
    let id = phone.endpoint.id().to_string();
    kind(&phone, &t.p.to.id.to_string(), Kind::Computer);
    kind(&t.p.t.host, &id, Kind::Phone);
    let (reach, of) = (t.p.t.reach.clone(), id.clone());
    let allow = move || reach.allow(&of, May::All, Duration::ZERO);
    spawn_blocking(allow).await.unwrap().unwrap();
    t.p.t.reach.allow_screen(&id, true).unwrap();
    assert_eq!(t.look_from(&phone).why().await, "not-yours");
    let hello = json!({"ask": "hello"});
    let there = phone.ask_far(&t.p.to, &hello, |a| {
        assert!(a["screen"].is_null());
        false
    });
    assert_eq!(there.await, How::Done);
    // The viewer doesn't look at somebody else's computer either.
    let host = t.p.to.id.to_string();
    let mine = || t.p.pc.people.lock().unwrap();
    mine().set_tier(&host, Tier::Trusted).unwrap();
    assert_eq!(t.look().why().await, "not-yours");
    assert_eq!(t.acts.opened.load(SeqCst), 0);
    // Nobody can say yes for a device that may do nothing here.
    assert!(t.p.t.reach.allow_screen(&host, true).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_was_allowed_before_is_asked_once_more_and_a_yes_lasts() {
    let t = There::new().await;
    let (me, store) = (t.me(), t.p.t.host.store.clone());
    let file = store.join(RECORD).join("allowed.json");
    let begin_again = async || {
        spawn_blocking({
            let reach = t.p.t.reach.clone();
            move || reach.stop_and_wait(Duration::from_secs(5))
        })
        .await
        .unwrap();
        let reach = Reach::new(&t.p.t.host.endpoint.id(), store.clone(), None);
        let again = reach.clone();
        spawn_blocking(move || again.restore(|_| true))
            .await
            .unwrap();
        reach
    };
    // As 1.1.0 wrote it.
    let mut saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    saved[0].as_object_mut().unwrap().remove("screen");
    fs::write(&file, saved.to_string()).unwrap();
    let reach = begin_again().await;
    let first = |r: &Reach| r.overview().devices[0].clone();
    assert!(first(&reach).leases[0].may == "all" && !first(&reach).screen);

    reach.allow_screen(&me, true).unwrap();
    // Allowed once more, and a new key: neither takes it back.
    let (again, id) = (reach.clone(), me.clone());
    let allow = move || again.allow(&id, May::All, Duration::ZERO);
    spawn_blocking(allow).await.unwrap().unwrap();
    let ended = reach.clone();
    let end = move || ended.stop_and_wait(Duration::from_secs(5));
    spawn_blocking(end).await.unwrap();
    let reach = begin_again().await;
    assert!(first(&reach).screen);
    // Taken back with everything else, and not there when that is allowed again.
    let (again, id) = (reach.clone(), me.clone());
    let new = move || {
        again.end(&id)?;
        again.allow(&id, May::All, Duration::ZERO)
    };
    spawn_blocking(new).await.unwrap().unwrap();
    assert!(!first(&reach).screen);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_line_that_breaks_and_a_bloop_that_ends_leave_nothing_held() {
    let t = There::ready().await;
    let l = t.look();
    l.sees().await;
    l.send(b"key");
    soon("a key", || t.acts.held.load(SeqCst)).await;
    // Nobody says goodbye.
    l.ends.abort();
    t.nothing_left().await;

    let l = t.look();
    l.sees().await;
    l.send(b"key");
    soon("a key", || t.acts.held.load(SeqCst)).await;
    t.acts.slow.store(true, SeqCst);
    let reach = t.p.t.reach.clone();
    let done = spawn_blocking(move || reach.stop_and_wait(Duration::from_secs(5)));
    assert!(done.await.unwrap());
    assert!(!t.acts.held.load(SeqCst), "Bloop would end with a key held");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_without_it_says_so() {
    let p = Pair::new(ON).await;
    p.unlock().await;
    assert!(p.ask(json!({"ask": "hello"})).await["screen"].is_null());
    let me = p.pc.endpoint.id().to_string();
    p.t.reach.allow_screen(&me, true).unwrap();
    let t = There {
        p,
        acts: Arc::default(),
        world: World::new(vec![]),
    };
    assert_eq!(t.look().why().await, "no-whole-screen");
}

#[tokio::test(flavor = "multi_thread")]
async fn while_reach_is_off_nothing_answers_for_the_screen_either() {
    let t = There::ready().await;
    let away = bind(&t.p.t.host.store.join("../../off"), Modules::NONE).await;
    let id = away.endpoint.id().to_string();
    {
        let mut people = t.p.pc.people.lock().unwrap();
        people.pair(&id, "Off", Kind::Computer);
        people.set_tier(&id, Tier::Own).unwrap();
    }
    let sockets = away.endpoint.bound_sockets();
    let port = sockets.iter().find(|a| a.is_ipv4()).unwrap().port();
    let at = EndpointAddr::new(away.endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into());
    let p = Pair { to: at, ..t.p };
    let t = There { p, ..t };
    assert_eq!(t.look().why().await, "off");
}

/// Its pictures come on a line of their own, which it opens. A request of the same
/// computer that comes meanwhile is still a request.
#[tokio::test(flavor = "multi_thread")]
async fn two_computers_may_ask_each_other_at_once() {
    let t = There::ready().await;
    let pc = &t.p.pc;
    let reach = Reach::new(&pc.endpoint.id(), t.p.t.dir.path().join("pc"), None);
    reach.set_stage(Arc::new(Screens(Arc::default())));
    pc.set_reach(reach);
    let l = t.look();
    l.sees().await;
    let port = (pc.endpoint.bound_sockets().iter())
        .find(|a| a.is_ipv4())
        .unwrap()
        .port();
    let back = EndpointAddr::new(pc.endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into());
    let eyes = Eyes {
        codecs: vec![Codec::H264],
        mode: Mode::Game,
        size: (1920, 1080),
        refresh: 60,
        sound: false,
        copies: false,
    };
    let open = |_, _: &Screen, _| Err("It was never allowed".into());
    let why = t.p.t.host.screen_far(&back, eyes, open).await;
    assert_eq!(why, "no-lease");
    let before = l.window.pictures.load(SeqCst);
    soon("more pictures", || {
        l.window.pictures.load(SeqCst) > before + 5
    })
    .await;
    l.window.closed.store(true, SeqCst);
    assert_eq!(l.why().await, "closed");
    t.nothing_left().await;
}

/// What stands for the public relay is cut once the lane is there, so whatever still
/// comes and goes takes the lane. `host` and `viewer`: a server that each has a key for,
/// and whether the other one's network lets it send there.
async fn a_lane_carries_it(host: Option<bool>, viewer: Option<bool>) {
    let (t, slow) = There::apart().await;
    let mut servers = vec![];
    for (node, has) in [(&t.p.t.host, host), (&t.p.pc, viewer)] {
        if let Some(reached) = has {
            let (server, pass) = crate::lane::tests::Pretend::for_walls(reached).await;
            node.lanes.have(pass);
            servers.push(server);
        }
    }
    let begun = Instant::now();
    let l = t.look();
    l.sees().await;
    println!("the first picture after {:?}", begun.elapsed());
    soon("the lane", || l.window.ways.load(SeqCst) >= 2).await;
    println!("the lane after {:?}", begun.elapsed());
    sleep(Duration::from_millis(300)).await;
    slow.cut.store(true, SeqCst);
    let before = l.window.pictures.load(SeqCst);
    sleep(Duration::from_secs(1)).await;
    let more = l.window.pictures.load(SeqCst) - before;
    assert!(more > 40, "only {more} pictures in a second");
    l.send(b"key");
    soon("the key", || {
        t.acts.done.lock().unwrap().contains(&b"key".to_vec())
    })
    .await;
    assert!(!l.window.apart.load(SeqCst));
    l.window.closed.store(true, SeqCst);
    assert_eq!(l.why().await, "closed");
    t.nothing_left().await;
}
#[tokio::test(flavor = "multi_thread")]
async fn a_lane_of_the_one_that_is_seen_carries_it() {
    a_lane_carries_it(Some(true), None).await;
}
/// Its key serves both, so one computer has to have it.
#[tokio::test(flavor = "multi_thread")]
async fn a_lane_of_the_one_that_sees_carries_it() {
    a_lane_carries_it(None, Some(true)).await;
}
/// As where only web pages are let through.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_reaches_nothing_opens_a_lane_too() {
    a_lane_carries_it(Some(false), Some(true)).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn two_that_reach_nothing_meet_between_their_servers() {
    a_lane_carries_it(Some(false), Some(false)).await;
}
/// The first try for a direct way can fail although there is one, and then nothing tried
/// again for up to a minute.
#[tokio::test(flavor = "multi_thread")]
async fn while_it_is_slow_a_direct_way_is_looked_for_again_and_again() {
    let (t, _slow) = There::apart().await;
    let l = t.look();
    l.sees().await;
    let tries = |node: &Node| node.endpoint.metrics().socket.holepunch_attempts.get();
    tokio::time::sleep(Duration::from_secs(5)).await;
    let before = [tries(&t.p.pc), tries(&t.p.t.host)];
    tokio::time::sleep(Duration::from_secs(9)).await;
    let after = [tries(&t.p.pc), tries(&t.p.t.host)];
    assert!(
        after[0] > before[0] && after[1] > before[1],
        "{before:?} {after:?}"
    );
    l.window.closed.store(true, SeqCst);
    assert_eq!(l.why().await, "closed");
    t.nothing_left().await;
}
#[tokio::test(flavor = "multi_thread")]
async fn without_a_lane_it_goes_on_slowly_and_says_so() {
    let (t, _slow) = There::apart().await;
    let l = t.look();
    l.sees().await;
    soon("that it is slow", || l.window.apart.load(SeqCst)).await;
    let before = l.window.pictures.load(SeqCst);
    soon("more", || l.window.pictures.load(SeqCst) > before + 5).await;
    assert_eq!(l.window.ways.load(SeqCst), 1);
    l.window.closed.store(true, SeqCst);
    assert_eq!(l.why().await, "closed");
    t.nothing_left().await;
}
