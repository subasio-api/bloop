//! Windows shown in a call.
use super::*;
use protocol::screen::{Down, Mark};
use show::fake::{Fake, Screen, World, picture, window};

const CODE: u32 = 1;
const WEB: u32 = 2;
const VAULT: u32 = 3;
fn world() -> Arc<World> {
    World::new(vec![
        window(CODE, "Editor", "main.rs"),
        window(WEB, "com.apple.Safari", "Mail"),
        window(VAULT, "com.1password.1password", "Everything"),
    ])
}
/// Two in a call; the first can show windows and the second looks.
async fn shown(dir: &Path, net: Net) -> (End, End, Arc<World>, Screen) {
    let (a, b) = two(dir, net).await;
    let (world, screen) = (world(), Screen::default());
    a.node.set_eyes(Arc::new(Fake(world.clone())));
    b.node.set_page(Some(screen.page()));
    talking(&a, &b).await;
    assert_eq!(world.opened.load(Ordering::SeqCst), 0, "nothing looks yet");
    (a, b, world, screen)
}

#[tokio::test(flavor = "multi_thread")]
async fn what_stands_still_is_exact_within_200_ms() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, world, screen) = shown(dir.path(), GOOD).await;
    a.node.share_window(CODE, false).unwrap();
    screen.exact(&picture(0)).await;
    a.sees("sharing", |v| v.shares.as_deref() == Some("Editor"))
        .await;
    b.sees("watching", |v| v.watches).await;
    let mut took = vec![];
    for round in 1..=5 {
        for n in 0..20 {
            world.draw(round * 100 + n);
            sleep(Duration::from_millis(16)).await;
        }
        world.draw(round * 100 + 50);
        took.push(screen.exact(&picture(round * 100 + 50)).await);
    }
    took.sort();
    assert!(took[0] >= Duration::from_millis(140), "{took:?}");
    // The middle one: another test may hold up this computer for a moment.
    assert!(took[2] <= Duration::from_millis(200), "{took:?}");
    assert!(screen.0.lock().unwrap().pictures.len() > 60, "it moved");

    // Pointing goes back, and nobody can touch anything in a call.
    let own = Screen::default();
    a.node.set_page(Some(own.page()));
    // Opened late, and it shows what they see all the same.
    own.exact(&picture(550)).await;
    let mark = Mark {
        x: 9,
        y: 8,
        ink: true,
        begins: true,
    };
    b.node.on_window(Up::Mark(mark.clone()));
    own.hears(&Down::Mark(mark)).await;
    let touch = protocol::screen::Touch::Move { x: 1, y: 1 };
    b.node.on_window(Up::Touch { touch });
    let why = "not-allowed".to_string();
    screen.hears(&Down::Held { why }).await;
    assert!(world.touched.lock().unwrap().is_empty());

    a.node.stop_sharing();
    screen.hears(&Down::Over { why: "over".into() }).await;
    world.closed().await;
    b.sees("not watching", |v| !v.watches).await;
    assert_eq!(a.node.call_now().unwrap().shares, None);
    assert_eq!(a.node.call_now().unwrap().state, State::Talking);
}

#[tokio::test(flavor = "multi_thread")]
async fn five_percent_loss_never_stalls_the_picture() {
    let dir = tempfile::tempdir().unwrap();
    let net = Net {
        rtt: 40,
        loss: 5.,
        ..GOOD
    };
    let (a, b, world, screen) = shown(dir.path(), net).await;
    a.node.share_window(CODE, false).unwrap();
    screen.exact(&picture(0)).await;
    screen.0.lock().unwrap().pictures.clear();
    for n in 1..=300 {
        world.draw(n);
        sleep(Duration::from_millis(16)).await;
    }
    let came = screen.0.lock().unwrap().pictures.clone();
    let mut gaps: Vec<_> = came.windows(2).map(|w| w[1] - w[0]).collect();
    gaps.sort();
    // What the packets do alone is measured in the crate `screen`.
    // How many depends on the computer: Windows sleeps in steps of 16 ms, and
    // one of its CI machines managed 130. The gaps say whether it ever stalled.
    assert!(came.len() > 100, "{} pictures", came.len());
    assert!(
        gaps[gaps.len() - 1] < Duration::from_millis(500),
        "{gaps:?}"
    );
    assert!(
        gaps[gaps.len() * 99 / 100] < Duration::from_millis(250),
        "{gaps:?}"
    );
    // And in the end it is exact all the same.
    let took = screen.exact(&picture(300)).await;
    assert!(took < Duration::from_secs(1), "{took:?}");
    for end in [&a, &b] {
        assert_eq!(end.node.call_now().unwrap().state, State::Talking);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn private_windows_are_not_shown_and_one_that_turns_private_is_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _b, world, screen) = shown(dir.path(), GOOD).await;
    let list = a.node.windows_to_share().unwrap();
    let list: Vec<_> = list.iter().map(|(w, private)| (w.id, *private)).collect();
    assert_eq!(
        list,
        [(CODE, false), (WEB, true)],
        "the vault is not even named"
    );
    assert_eq!(a.node.share_window(WEB, false), Err(Blind::Private));
    assert_eq!(a.node.share_window(VAULT, false), Err(Blind::Private));
    assert_eq!(a.node.share_window(VAULT, true), Err(Blind::Private));
    assert_eq!(a.node.share_window(99, true), Err(Blind::Gone));
    assert_eq!(world.opened.load(Ordering::SeqCst), 0);

    a.node.share_window(CODE, false).unwrap();
    screen.exact(&picture(0)).await;
    world.title(CODE, ".env");
    world.draw(66);
    screen.hears(&Down::Hidden { on: true }).await;
    sleep(Duration::from_millis(500)).await;
    {
        let mut glass = screen.0.lock().unwrap();
        assert!(!glass.shows(&picture(66)), "nothing of it came");
        glass.pictures.clear();
    }
    sleep(Duration::from_millis(300)).await;
    assert!(screen.0.lock().unwrap().pictures.is_empty());
    world.title(CODE, "main.rs");
    world.draw(67);
    screen.hears(&Down::Hidden { on: false }).await;
    screen.exact(&picture(67)).await;
    // The person may show a browser if they say so.
    a.node.share_window(WEB, true).unwrap();
    a.sees("the browser", |v| {
        v.shares.as_deref() == Some("com.apple.Safari")
    })
    .await;
    world.close(WEB);
    screen.hears(&Down::Over { why: "gone".into() }).await;
    a.sees("nothing shared", |v| v.shares.is_none()).await;
    world.closed().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sharing_ends_with_the_call() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, world, screen) = shown(dir.path(), GOOD).await;
    a.node.share_window(CODE, false).unwrap();
    screen.exact(&picture(0)).await;
    assert!(world.open.load(Ordering::SeqCst) > 0);
    b.node.end_call();
    let end = a.until(State::Ended).await;
    assert_eq!(end.shares, None);
    world.closed().await;
    assert_eq!(a.node.share_window(CODE, false), Err(Blind::Failed));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_calls_there_is_nothing_that_could_look() {
    let dir = tempfile::tempdir().unwrap();
    let off = End::bind(dir.path(), Modules::NONE, false).await;
    let world = world();
    off.node.set_eyes(Arc::new(Fake(world.clone())));
    off.node.set_page(Some(Screen::default().page()));
    assert!(off.node.calls.is_none());
    assert_eq!(Arc::strong_count(&world), 1, "not even kept");
    assert_eq!(off.node.share_window(CODE, true), Err(Blind::Failed));
    assert!(off.node.windows_to_share().is_err());
}

/// A phone and a computer agree on a way for the voice first, which can take
/// seconds. Who hangs up meanwhile is not listened to afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn hanging_up_while_agreeing_with_a_phone_opens_no_microphone() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = two(dir.path(), GOOD).await;
    let id = a.node.endpoint.id();
    // The phone's channel, whose side answers late.
    let mut orders = b.node.calls.as_ref().unwrap().channel(id);
    let to = EndpointAddr::new(b.node.endpoint.id());
    let phone = a.node.clone();
    let c = phone.dial(to, |t| async {
        Ok(phone.endpoint.connect(t, INTERACT_ALPN).await?)
    });
    let c = c.await.unwrap();
    let (mut s, _r) = c.open_bi().await.unwrap();
    put(
        &mut s,
        &Say::Call {
            media: Media::Rtc,
            quick: false,
        },
    )
    .await
    .unwrap();
    b.until(State::Ringing).await;
    b.node.answer_call();
    put(&mut s, &Say::Offer { sdp: "v=0".into() })
        .await
        .unwrap();
    let Some(Order::Voice(_, _, answer)) = orders.recv().await else {
        panic!()
    };
    b.node.end_call();
    sleep(Duration::from_millis(200)).await;
    let _ = answer.send(Ok("v=0".into()));
    assert_eq!(b.over().await, Why::Over);
    sleep(Duration::from_millis(300)).await;
    assert_eq!(b.hum.opened.load(Ordering::Relaxed), 0);
}
