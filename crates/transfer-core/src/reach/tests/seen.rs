//! Reach Glass, from the phone's side.
use super::*;
use crate::show::{
    PERSON,
    fake::{Fake, Screen, World, picture, window},
    watch_window,
};
use protocol::screen::{Down, Touch, Up};
use std::sync::atomic::Ordering::SeqCst;
use tokio::time::sleep;

const CODE: u32 = 1;
struct Seen {
    t: Two,
    c: Connection,
    world: Arc<World>,
    lease: String,
}
/// A window that is being watched.
struct Watched {
    screen: Screen,
    ups: mpsc::Sender<Up>,
    _packets: mpsc::Sender<Vec<u8>>,
}
impl Watched {
    async fn touch(&self, touch: Touch) {
        self.ups.send(Up::Touch { touch }).await.unwrap();
    }
    async fn over(&self, why: &str) {
        self.screen.hears(&Down::Over { why: why.into() }).await;
    }
}
const HERE: Touch = Touch::Press {
    x: 5,
    y: 6,
    down: true,
    right: false,
};
impl Seen {
    async fn new() -> Seen {
        let t = Two::new().await;
        let world = World::new(vec![
            window(CODE, "Editor", "main.rs"),
            window(2, "com.apple.Safari", "Bank"),
            window(3, "KeePassXC", "Everything"),
            window(4, "Editor", ".env.production"),
        ]);
        let fake = Arc::new(Fake(world.clone()));
        t.reach.set_glass(fake.clone(), fake);
        t.allow(May::Glass, Duration::from_secs(20 * 60))
            .await
            .unwrap();
        let c = t.call().await;
        let lease = leases(&c).await.remove(0);
        assert_eq!(lease.may, "glass");
        let lease = lease.id;
        Seen { t, c, world, lease }
    }
    async fn ask_for(&self, window: u32) -> (Answer, SendStream, RecvStream) {
        let lease = self.lease.clone();
        let (s, mut r) = open(&self.c, &Ask::Glass { lease, window }).await;
        (next(&mut r).await, s, r)
    }
    async fn watch(&self) -> Watched {
        let (first, s, r) = self.ask_for(CODE).await;
        assert_eq!(first, Answer::Done);
        let (screen, (packets, arrived), (ups, says)) =
            (Screen::default(), mpsc::channel(512), mpsc::channel(64));
        let page = screen.page();
        tokio::spawn(watch_window(s, r, arrived, says, move |m| page(m)));
        let (c, to) = (self.c.clone(), packets.clone());
        tokio::spawn(async move {
            while let Ok(p) = c.read_datagram().await {
                let _ = to.try_send(p.to_vec());
            }
        });
        screen.exact(&picture(0)).await;
        Watched {
            screen,
            ups,
            _packets: packets,
        }
    }
    async fn touched(&self, n: usize) {
        for _ in 0..200 {
            if self.world.touched.lock().unwrap().len() == n {
                return;
            }
            sleep(Duration::from_millis(10)).await;
        }
        panic!("{:?}", self.world.touched.lock().unwrap());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_window_is_seen_and_used_and_private_ones_are_not_even_named() {
    let seen = Seen::new().await;
    let ask = async |a| super::ask(&seen.c, a).await;
    let lease = seen.lease.clone();
    let Answer::Windows { windows } = ask(Ask::Windows { lease }).await else {
        panic!()
    };
    let titles: Vec<_> = windows.iter().map(|w| w.title.as_str()).collect();
    assert_eq!(titles, ["main.rs"]);
    for (id, why) in [(2, "private"), (3, "private"), (4, "private"), (9, "gone")] {
        assert_eq!(seen.ask_for(id).await.0, no(why));
    }
    assert_eq!(seen.world.opened.load(SeqCst), 0);

    let w = seen.watch().await;
    assert_eq!(
        seen.t.reach.overview().devices[0].sees.as_deref(),
        Some("Editor")
    );
    assert_eq!(seen.ask_for(CODE).await.0, no("busy"), "one at a time");
    w.touch(HERE).await;
    seen.touched(1).await;
    // Typed text is what it looks like.
    for text in ["ls\u{202e}", "", "a\nb"] {
        w.touch(Touch::Text { text: text.into() }).await;
    }
    w.touch(Touch::Text { text: "ls".into() }).await;
    seen.touched(2).await;
    seen.world.behind.store(true, SeqCst);
    w.touch(HERE).await;
    let held = |why: &str| Down::Held { why: why.into() };
    w.screen.hears(&held("behind")).await;
    // It turns to something private under the finger.
    seen.world.behind.store(false, SeqCst);
    seen.world.title(CODE, "id_ed25519");
    w.touch(HERE).await;
    w.screen.hears(&held("private")).await;
    seen.touched(2).await;
    drop(w.ups);
    seen.world.closed().await;
    for _ in 0..100 {
        if seen.t.reach.overview().devices[0].sees.is_none() {
            break;
        }
        sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(seen.t.reach.overview().devices[0].sees, None);
    assert_eq!(seen.world.gripped.load(SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_person_at_the_computer_takes_over_at_once() {
    let seen = Seen::new().await;
    let w = seen.watch().await;
    w.touch(HERE).await;
    seen.touched(1).await;
    seen.world.person();
    w.touch(HERE).await;
    w.screen
        .hears(&Down::Held {
            why: "person".into(),
        })
        .await;
    seen.touched(1).await;
    assert!(seen.world.let_go.load(SeqCst) > 0, "the button is up again");
    sleep(PERSON).await;
    w.touch(HERE).await;
    seen.touched(2).await;
    w.screen.hears(&Down::Held { why: "".into() }).await;
}

/// A button held from afar while the person takes the mouse would drag what
/// they point at, for as long as nothing else comes from afar.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_held_goes_up_without_another_touch() {
    let seen = Seen::new().await;
    let w = seen.watch().await;
    w.touch(HERE).await;
    seen.touched(1).await;
    assert_eq!(seen.world.let_go.load(SeqCst), 0, "a drag may take long");
    seen.world.person();
    let took = Instant::now();
    while seen.world.let_go.load(SeqCst) == 0 {
        assert!(took.elapsed() < Duration::from_millis(500), "still held");
        sleep(Duration::from_millis(5)).await;
    }
    assert!(seen.world.open.load(SeqCst) > 0, "it is still seen");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_stop_button_and_taking_it_back_end_the_picture() {
    let seen = Seen::new().await;
    let w = seen.watch().await;
    seen.t.reach.end(&seen.t.me).unwrap();
    w.over("revoked").await;
    seen.world.closed().await;
    assert_eq!(seen.world.gripped.load(SeqCst), 0);
    assert_eq!(seen.ask_for(CODE).await.0, no("revoked"));

    let seen = Seen::new().await;
    let w = seen.watch().await;
    let pressed = Instant::now();
    seen.t.reach.stop();
    w.over("killed").await;
    assert!(pressed.elapsed() < Duration::from_secs(1));
    seen.world.closed().await;
    assert_eq!(seen.world.gripped.load(SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_ends_when_nobody_touches_it() {
    let t = Two::new().await;
    let long = Duration::from_secs(21 * 60);
    assert!(t.allow(May::Glass, long).await.is_err(), "never longer");
    let seen = Seen::new().await;
    seen.t.reach.end(&seen.t.me).unwrap();
    // The same with three seconds instead of twenty minutes.
    seen.t
        .allow(May::Glass, Duration::from_secs(3))
        .await
        .unwrap();
    let lease = leases(&seen.c).await.remove(0).id;
    let seen = Seen { lease, ..seen };
    let w = seen.watch().await;
    for n in 1..=3 {
        sleep(Duration::from_secs(1)).await;
        w.touch(HERE).await;
        seen.touched(n).await;
    }
    sleep(Duration::from_secs(1)).await;
    assert!(seen.world.open.load(SeqCst) > 0, "touching keeps it");
    w.over("expired").await;
    // Said before anything about another one being shown. Within a second what
    // ended is cleared away, and then there is no such permission any more.
    let again = seen.ask_for(CODE).await.0;
    let refused = [no("expired"), no("no-lease")];
    assert!(refused.contains(&again), "{again:?}");
    seen.world.closed().await;
}

#[tokio::test]
async fn another_level_opens_no_glass() {
    let seen = Seen::new().await;
    seen.t.allow(May::Look, HOUR).await.unwrap();
    let all = leases(&seen.c).await;
    let look = all.iter().find(|l| l.may == "look").unwrap().id.clone();
    let asked = Ask::Windows {
        lease: look.clone(),
    };
    assert_eq!(ask(&seen.c, asked).await, no("wrong-level"));
    let asked = Ask::Glass {
        lease: look,
        window: CODE,
    };
    assert_eq!(ask(&seen.c, asked).await, no("wrong-level"));
    assert_eq!(seen.world.opened.load(SeqCst), 0);
}
