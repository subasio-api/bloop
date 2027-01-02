mod rooms;
mod shares;

use super::*;
use crate::lab::{Net, join};
use crate::people::{Kind, Tier};
use std::{path::Path, sync::atomic::AtomicU32};
use voice::{FRAME, Frame, How};

const CALLS: Modules = Modules {
    message: false,
    interact: true,
    reach: false,
};
/// A computer without any sound device: somebody hums into it, and what comes
/// out of its speakers is written down.
#[derive(Default)]
struct Hum {
    opened: AtomicU32,
    /// Devices that are open right now.
    open: Arc<AtomicU32>,
    broken: bool,
    /// Its microphone was pulled out.
    no_mic: Arc<AtomicBool>,
    heard: Arc<Mutex<Vec<(How, f32)>>>,
}
struct Devices(
    Arc<AtomicBool>,
    Option<std::thread::JoinHandle<()>>,
    Arc<AtomicU32>,
);
impl Drop for Devices {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
        self.1.take().unwrap().join().unwrap();
        self.2.fetch_sub(1, Ordering::Relaxed);
    }
}
/// Louder and softer like syllables. Of a sound that never changes libopus
/// thinks that it is noise, and sends nothing to repair it with.
fn hum(n: u32) -> Frame {
    // All of it comes again after a second. Worked out once, or twenty computers in one
    // would have time for little else.
    static SECOND: std::sync::OnceLock<Vec<Frame>> = std::sync::OnceLock::new();
    SECOND.get_or_init(|| (0..100).map(hum_at).collect())[n as usize % 100]
}
fn hum_at(n: u32) -> Frame {
    std::array::from_fn(|i| {
        let t = (n as usize * FRAME + i) as f32 / 48_000.;
        let turn = std::f32::consts::TAU * t;
        let loud = 0.6 + 0.4 * (3. * turn).sin();
        let buzz: f32 = (1..12)
            .map(|h| (140. * h as f32 * turn).sin() / h as f32)
            .sum();
        0.15 * loud * buzz
    })
}
impl Sound for Hum {
    fn open(&self, table: Arc<Table>) -> Result<Box<dyn Send>, String> {
        self.opened.fetch_add(1, Ordering::Relaxed);
        if self.broken {
            return Err("Broken".into());
        }
        self.open.fetch_add(1, Ordering::Relaxed);
        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, heard) = (stop.clone(), self.heard.clone());
        let no_mic = self.no_mic.clone();
        table.set_mic(!no_mic.load(Ordering::Relaxed));
        let thread = std::thread::spawn(move || {
            let start = Instant::now();
            let mut out = [0.; FRAME];
            for n in 0.. {
                // A sound card keeps its own time, whatever the rest does.
                let next = start + voice::TIME * n;
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let mic = !no_mic.load(Ordering::Relaxed);
                table.set_mic(mic);
                table.say(&if mic { hum(n) } else { [0.; FRAME] });
                let how = table.hear(&mut out);
                let power = out.iter().map(|x| x * x).sum::<f32>() / FRAME as f32;
                heard.lock().unwrap().push((how, power));
            }
        });
        Ok(Box::new(Devices(stop, Some(thread), self.open.clone())))
    }
}
struct End {
    node: Arc<Node>,
    hum: Arc<Hum>,
}
impl End {
    async fn bind(dir: &Path, modules: Modules, broken: bool) -> End {
        let flow = lab::Flow {
            alone: true,
            channels_only: true,
            ..Default::default()
        };
        let (store, out) = (dir.join("store"), dir.join("out"));
        let bound = Node::bind_lab_with(store, out, flow, modules).await;
        let hum = Arc::new(Hum {
            broken,
            ..Default::default()
        });
        let node = bound.unwrap().0;
        node.set_sound(hum.clone());
        End { node, hum }
    }
    fn trust(&self, other: &End) {
        let key = other.node.endpoint.id().to_string();
        let mut people = self.node.people.lock().unwrap();
        // Two of the same name would look like one with a new key.
        people.pair(&key, &format!("Friend {}", &key[..6]), Kind::Computer);
        people.set_tier(&key, Tier::Trusted).unwrap();
        drop(people);
        self.node.known.lock().unwrap().push(key.clone());
        self.node.trusted.lock().unwrap().push(key);
        self.node.people_loaded();
    }
    fn call(&self, other: &End) {
        let to = EndpointAddr::new(other.node.endpoint.id());
        self.node.call(to).unwrap();
    }
    async fn until(&self, want: State) -> View {
        self.sees(&format!("{want:?}"), |v| v.state == want).await
    }
    async fn sees(&self, want: &str, is: impl Fn(&View) -> bool) -> View {
        let mut changed = self.node.call_changed().unwrap();
        let reached = timeout(Duration::from_secs(20), async {
            loop {
                changed.borrow_and_update();
                if let Some(v) = self.node.call_now().filter(&is) {
                    return v;
                }
                changed.changed().await.unwrap();
            }
        });
        match reached.await {
            Ok(v) => v,
            Err(_) => panic!("{:?} is not {want}", self.node.call_now()),
        }
    }
    async fn over(&self) -> Why {
        self.until(State::Ended).await.why.unwrap()
    }
    fn heard(&self) -> Vec<(How, f32)> {
        self.hum.heard.lock().unwrap().clone()
    }
}
const GOOD: Net = Net {
    rtt: 10,
    loss: 0.,
    speed: 0.,
    queue: 50,
    jitter: 0,
};
async fn two(dir: &Path, net: Net) -> (End, End) {
    let a = End::bind(&dir.join("a"), CALLS, false).await;
    let b = End::bind(&dir.join("b"), CALLS, false).await;
    link(&a, &b, net);
    (a, b)
}
fn link(a: &End, b: &End, net: Net) {
    let (ia, ib) = (a.node.endpoint.id(), b.node.endpoint.id());
    join(a.node.lab_attach(ib), b.node.lab_attach(ia), net);
    a.trust(b);
    b.trust(a);
}
async fn talking(a: &End, b: &End) {
    a.call(b);
    let rings = b.until(State::Ringing).await;
    assert!(rings.incoming && rings.peer == a.node.endpoint.id().to_string());
    a.until(State::Ringing).await;
    assert_eq!(
        a.hum.opened.load(Ordering::Relaxed),
        0,
        "not while it rings"
    );
    assert_eq!(b.hum.opened.load(Ordering::Relaxed), 0, "nor here");
    assert!(b.node.home_move_blocked(), "the engine stays for it");
    b.node.answer_call();
    a.until(State::Talking).await;
    b.until(State::Talking).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_people_talk_and_hang_up() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = two(dir.path(), GOOD).await;
    talking(&a, &b).await;
    assert!(
        a.node
            .call(EndpointAddr::new(b.node.endpoint.id()))
            .is_err()
    );
    sleep(Duration::from_secs(2)).await;
    let mean = |heard: &[(How, f32)]| heard.iter().map(|h| h.1).sum::<f32>() / heard.len() as f32;
    for end in [&a, &b] {
        let heard = end.heard();
        assert!(mean(&heard[heard.len() - 50..]) > 1e-3, "it hums there");
    }
    // Muted here, silent there, and it says so.
    a.node.mute_call(true);
    sleep(Duration::from_secs(1)).await;
    let heard = b.heard();
    assert!(mean(&heard[heard.len() - 30..]) < 1e-5, "silence");
    assert_eq!(heard.last().unwrap().0, How::Heard, "and still there");
    assert!(b.node.call_now().unwrap().they_muted);
    a.node.mute_call(false);
    sleep(Duration::from_millis(800)).await;
    let heard = b.heard();
    assert!(mean(&heard[heard.len() - 20..]) > 1e-3);

    b.node.end_call();
    assert_eq!((a.over().await, b.over().await), (Why::Over, Why::Over));
    for end in [&a, &b] {
        assert_eq!(end.hum.open.load(Ordering::Relaxed), 0, "devices closed");
        assert!(!end.node.home_move_blocked());
        end.node.forget_call();
        assert_eq!(end.node.call_now(), None);
    }
    // And again, the other way round.
    b.call(&a);
    a.until(State::Ringing).await;
    b.node.end_call();
    assert_eq!((a.over().await, b.over().await), (Why::NoAnswer, Why::Over));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_microphone_that_goes_and_comes_back_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = two(dir.path(), GOOD).await;
    // One has none to begin with.
    b.hum.no_mic.store(true, Ordering::Relaxed);
    talking(&a, &b).await;
    let mic = |end: &End| end.node.call_now().unwrap().mic;
    assert!(mic(&a) && !mic(&b));
    b.hum.no_mic.store(false, Ordering::Relaxed);
    b.sees("with a microphone", |v| v.mic).await;
    for _ in 0..2 {
        a.hum.no_mic.store(true, Ordering::Relaxed);
        a.sees("without a microphone", |v| !v.mic).await;
        a.hum.no_mic.store(false, Ordering::Relaxed);
        a.sees("with a microphone", |v| v.mic).await;
    }
    assert!(mic(&b), "only here");
    for end in [&a, &b] {
        assert_eq!(end.node.call_now().unwrap().state, State::Talking);
    }
}

/// The voice quality gate: a sixth of the packets lost, the others up to
/// 120 ms late and out of order, both ways.
#[tokio::test(flavor = "multi_thread")]
async fn a_bad_network_neither_ends_nor_breaks_a_call() {
    let dir = tempfile::tempdir().unwrap();
    let net = Net {
        rtt: 60,
        loss: 15.,
        jitter: 120,
        ..GOOD
    };
    let (a, b) = two(dir.path(), net).await;
    talking(&a, &b).await;
    // The first second is for learning how late packets are.
    sleep(Duration::from_secs(1)).await;
    let from = [&a, &b].map(|end| end.heard().len());
    let mut changed = 0;
    for _ in 0..200 {
        sleep(Duration::from_millis(100)).await;
        for end in [&a, &b] {
            let state = end.node.call_now().unwrap().state;
            changed += (state != State::Talking) as u32;
        }
    }
    assert_eq!(changed, 0, "the call never ended");
    for (end, from) in [&a, &b].into_iter().zip(from) {
        let t = end.node.call_tally().unwrap();
        let heard = &end.heard()[from..];
        let count = |how| heard.iter().filter(|h| h.0 == how).count();
        assert!(heard.len() > 1_800, "a frame every 10 ms: {}", heard.len());
        assert_eq!(count(How::Waiting), 0, "never stops: {t:?}");
        let holes = count(How::Guessed) + count(How::Stretched);
        assert!(holes * 100 <= heard.len() * 3, "{holes} holes: {t:?}");
        assert!(count(How::Repaired) * 100 >= heard.len() * 8, "{t:?}");
        let mut worst = 0;
        let mut row = 0;
        for h in heard {
            row = if h.0 == How::Guessed { row + 1 } else { 0 };
            worst = worst.max(row);
        }
        assert!(worst <= 6, "{worst} in a row: {t:?}");
        assert_eq!(end.hum.opened.load(Ordering::Relaxed), 1);
    }
}

/// How long a voice waits, in ms, while a file fills a slow link, and how much
/// of the file got through meanwhile.
async fn with_a_file(priority: bool) -> (u32, u64) {
    let dir = tempfile::tempdir().unwrap();
    let net = Net {
        rtt: 30,
        speed: 10.,
        queue: 400,
        ..GOOD
    };
    let (a, b) = two(dir.path(), net).await;
    let big = dir.path().join("big.bin");
    lab::fill(&big, 200 << 20, 3, false).unwrap();
    let to = EndpointAddr::new(b.node.endpoint.id());
    let sending = a.node.push(to, prepare(vec![big]).unwrap()).unwrap();
    // The file has the link for itself first.
    timeout(Duration::from_secs(20), async {
        while sending.snapshot().done < 2 << 20 {
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the file moves");
    talking(&a, &b).await;
    if !priority {
        a.node.calls().unwrap().lane.end();
        b.node.calls().unwrap().lane.end();
    }
    sleep(Duration::from_secs(4)).await;
    // The trip of the voice itself, over the next seconds.
    let before = sending.snapshot().done;
    let mut worst = 0;
    for _ in 0..60 {
        sleep(Duration::from_millis(100)).await;
        let lane = &a.node.calls().unwrap().lane;
        worst = worst.max(lane.trip_ms());
        assert_eq!(b.node.call_now().unwrap().state, State::Talking);
    }
    let moved = sending.snapshot().done - before;
    let state = sending.snapshot().state;
    assert_eq!(state, "Transferring");
    sending.action.send_replace(Action::Cancel);
    (worst, moved)
}
#[tokio::test(flavor = "multi_thread")]
async fn a_file_makes_room_for_a_voice_and_still_moves() {
    let (with, without) = tokio::join!(with_a_file(true), with_a_file(false));
    // The same link without priority shows that there is something to win.
    assert!(without.0 > 150, "no queue to begin with: {without:?}");
    assert!(with.0 < 100, "the voice waits: {with:?}, else {without:?}");
    assert!(with.1 > 1 << 20, "the file stands still: {with:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn only_who_may_call_makes_it_ring() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = two(dir.path(), GOOD).await;
    let key = |end: &End| end.node.endpoint.id().to_string();
    // Not allowed there.
    let tier = |tier| {
        let mut people = b.node.people.lock().unwrap();
        people.set_tier(&key(&a), tier).unwrap();
    };
    tier(Tier::Guest);
    a.call(&b);
    assert_eq!(a.over().await, Why::NotAllowed);
    assert_eq!(b.node.call_now(), None, "nobody hears of it");
    // Not allowed here.
    assert!(
        b.node
            .call(EndpointAddr::new(a.node.endpoint.id()))
            .is_err()
    );

    // Declined.
    tier(Tier::Trusted);
    a.call(&b);
    b.until(State::Ringing).await;
    b.node.end_call();
    assert_eq!(
        (a.over().await, b.over().await),
        (Why::Declined, Why::Declined)
    );

    // Busy: a third one calls while the two talk.
    let c = End::bind(&dir.path().join("c"), CALLS, false).await;
    link(&c, &b, GOOD);
    talking(&a, &b).await;
    c.call(&b);
    assert_eq!(c.over().await, Why::Busy);
    assert_eq!(b.node.call_now().unwrap().state, State::Talking);

    // No longer allowed, in the middle of it.
    tier(Tier::Guest);
    assert_eq!(b.over().await, Why::NotAllowed);
    a.over().await;
    assert_eq!(c.hum.opened.load(Ordering::Relaxed), 0);

    // Nobody answers.
    tier(Tier::Trusted);
    a.call(&b);
    b.until(State::Ringing).await;
    assert_eq!(
        (b.over().await, a.over().await),
        (Why::NoAnswer, Why::NoAnswer)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_module_or_sound_there_is_no_call() {
    let dir = tempfile::tempdir().unwrap();
    let a = End::bind(&dir.path().join("a"), CALLS, false).await;
    let off = End::bind(&dir.path().join("off"), Modules::NONE, false).await;
    link(&a, &off, GOOD);
    assert!(off.node.calls.is_none() && off.node.call_changed().is_none());
    assert!(
        off.node
            .call(EndpointAddr::new(a.node.endpoint.id()))
            .is_err()
    );
    off.node.answer_call();
    off.node.mute_call(true);
    a.call(&off);
    assert_eq!(a.over().await, Why::Off);
    assert_eq!(off.hum.opened.load(Ordering::Relaxed), 0, "never opened");
    assert_eq!(Arc::strong_count(&off.hum), 1, "not even kept");

    let mute = End::bind(&dir.path().join("mute"), CALLS, true).await;
    link(&a, &mute, GOOD);
    a.call(&mute);
    mute.until(State::Ringing).await;
    mute.node.answer_call();
    assert_eq!(mute.over().await, Why::NoSound);
    a.over().await;
    assert_eq!(a.hum.open.load(Ordering::Relaxed), 0);
}
