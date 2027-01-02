use super::*;

const BOTH: Modules = Modules {
    message: true,
    interact: true,
    reach: false,
};
impl End {
    fn key(&self) -> String {
        self.node.endpoint.id().to_string()
    }
    /// Waits until the room looks like that.
    async fn room(&self, want: &str, is: impl Fn(&Option<RoomView>) -> bool) {
        let reached = timeout(Duration::from_secs(20), async {
            while !is(&self.node.room_now()) {
                sleep(Duration::from_millis(20)).await;
            }
        });
        if reached.await.is_err() {
            panic!("{want}: {:?}", self.node.room_now());
        }
    }
    async fn with(&self, others: &[&End]) {
        let mut keys: Vec<_> = others.iter().map(|o| o.key()).collect();
        keys.sort();
        self.room(&format!("with {} others", keys.len()), |r| {
            let Some(r) = r.as_ref().filter(|r| r.why.is_none() && r.open) else {
                return false;
            };
            r.seats.iter().map(|s| &s.device).eq(&keys)
        })
        .await;
    }
    /// Who is inside, as far as this device knows.
    async fn sees_inside(&self, group: &str, others: &[&End]) {
        let mut keys: Vec<_> = others.iter().map(|o| o.key()).collect();
        keys.sort();
        let reached = timeout(Duration::from_secs(20), async {
            while self.node.rooms().get(group).cloned().unwrap_or_default() != keys {
                sleep(Duration::from_millis(20)).await;
            }
        });
        assert!(reached.await.is_ok(), "{:?}", self.node.rooms());
    }
    fn loud(&self) -> f32 {
        let heard = self.heard();
        let last = &heard[heard.len().saturating_sub(50)..];
        last.iter().map(|h| h.1).sum::<f32>() / last.len().max(1) as f32
    }
}
/// The first made a group with all the others, who do not know each other.
async fn group(dir: &Path, n: usize, net: Net) -> (Vec<End>, String) {
    let mut all = vec![];
    for i in 0..n {
        all.push(End::bind(&dir.join(i.to_string()), BOTH, false).await);
    }
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            let (ia, ib) = (a.node.endpoint.id(), b.node.endpoint.id());
            join(a.node.lab_attach(ib), b.node.lab_attach(ia), net);
            if i == 0 {
                a.trust(b);
                b.trust(a);
            }
        }
        a.node.people_loaded();
    }
    let others: Vec<_> = all[1..].iter().map(End::key).collect();
    let group = all[0].node.make_group("Ada", "Trip", &others).await;
    let group = group.unwrap();
    for end in &all {
        let reached = timeout(Duration::from_secs(20), async {
            while end.node.room_devices(&group).await.is_err() {
                sleep(Duration::from_millis(50)).await;
            }
        });
        reached.await.expect("everybody is in the group");
    }
    (all, group)
}

#[tokio::test(flavor = "multi_thread")]
async fn people_go_in_and_out_of_a_room_and_nothing_rings() {
    let dir = tempfile::tempdir().unwrap();
    let (all, group) = group(dir.path(), 3, GOOD).await;
    let [a, b, c] = &all[..] else { unreachable!() };
    a.node.join_room(&group).await.unwrap();
    a.with(&[]).await;
    // The others see it, and nothing of theirs is open.
    b.sees_inside(&group, &[a]).await;
    c.sees_inside(&group, &[a]).await;
    assert_eq!(b.hum.opened.load(Ordering::Relaxed), 0);
    assert!(b.node.call_now().is_none() && b.node.room_now().is_none());

    // Two at once, who never met.
    let (x, y) = tokio::join!(b.node.join_room(&group), c.node.join_room(&group));
    x.and(y).unwrap();
    a.with(&[b, c]).await;
    b.with(&[a, c]).await;
    c.with(&[a, b]).await;
    sleep(Duration::from_secs(2)).await;
    for end in &all {
        assert!(end.loud() > 1e-3, "it hums there");
        let room = end.node.room_now().unwrap();
        assert_eq!(room.speaking.len(), 3, "all of them: {room:?}");
        assert!(end.node.home_move_blocked(), "the engine stays for it");
    }
    // One link each, however they met.
    for end in &all {
        assert_eq!(end.node.room_now().unwrap().seats.len(), 2);
    }

    // Muted and deaf is said, and somebody can be turned down for oneself.
    c.node.deafen_call(true);
    a.node.volume_of(&b.key(), 0.);
    let muted = |r: &RoomView, of: &End| r.seats.iter().any(|s| s.device == of.key() && s.muted);
    a.room("c is muted there", |r| {
        muted(r.as_ref().unwrap(), c) && r.as_ref().unwrap().seats.iter().any(|s| s.deaf)
    })
    .await;
    sleep(Duration::from_secs(1)).await;
    assert!(a.loud() < 1e-5, "one is muted and one turned down");
    assert!(b.loud() > 1e-3, "b still hears a");
    assert!(c.loud() < 1e-9);

    // One call or room at a time.
    assert!(
        a.node
            .call(EndpointAddr::new(b.node.endpoint.id()))
            .is_err()
    );

    // One goes, the others go on.
    a.node.leave_room();
    a.room("a is out", Option::is_none).await;
    b.with(&[c]).await;
    c.with(&[b]).await;
    assert_eq!(a.hum.open.load(Ordering::Relaxed), 0, "devices closed");
    assert!(!a.node.home_move_blocked());
    a.sees_inside(&group, &[b, c]).await;
    // And comes back at once.
    a.node.join_room(&group).await.unwrap();
    a.with(&[b, c]).await;
    for end in &all {
        end.node.leave_room();
        end.room("out", Option::is_none).await;
    }
    for end in &all {
        end.sees_inside(&group, &[]).await;
    }
}

/// Calls can be turned off while somebody is in one, and in a room as well: the network
/// starts anew for it, which nothing may hold up any more.
#[tokio::test(flavor = "multi_thread")]
async fn hanging_up_leaves_a_call_and_a_room() {
    let dir = tempfile::tempdir().unwrap();
    let (all, group) = group(dir.path(), 2, GOOD).await;
    let [a, b] = &all[..] else { unreachable!() };
    a.node.join_room(&group).await.unwrap();
    a.with(&[]).await;
    a.node.hang_up().await;
    assert!(!a.node.home_move_blocked(), "out of the room");
    b.node
        .call(EndpointAddr::new(a.node.endpoint.id()))
        .unwrap();
    a.until(State::Ringing).await;
    b.node.hang_up().await;
    assert!(!b.node.home_move_blocked(), "out of the call");
}
#[tokio::test(flavor = "multi_thread")]
async fn only_the_people_of_a_group_get_into_its_room() {
    let dir = tempfile::tempdir().unwrap();
    let (all, group) = group(dir.path(), 3, GOOD).await;
    let [a, b, c] = &all[..] else { unreachable!() };
    // Somebody `a` knows and may talk with, but who is not in the group.
    let other = End::bind(&dir.path().join("other"), BOTH, false).await;
    link(a, &other, GOOD);
    a.node.join_room(&group).await.unwrap();
    a.with(&[]).await;
    assert!(other.node.join_room(&group).await.is_err());
    for say in [
        Say::Look {
            group: group[2..].into(),
        },
        Say::Join {
            group: group[2..].into(),
            media: Media::Quic,
            stay: 1,
        },
    ] {
        let (_, _, answer) = other.node.knock(&a.key(), say).await.unwrap();
        assert_eq!(answer, Say::Refused);
    }
    // Being in a group together is no leave to call.
    assert!(
        b.node
            .call(EndpointAddr::new(c.node.endpoint.id()))
            .is_err()
    );

    // Taken out of the group while talking.
    b.node.join_room(&group).await.unwrap();
    c.node.join_room(&group).await.unwrap();
    a.with(&[b, c]).await;
    c.with(&[a, b]).await;
    let out = [b.key()];
    a.node.change_group(&group, None, &[], &out).await.unwrap();
    a.with(&[c]).await;
    c.with(&[a]).await;
    b.room("b is out", Option::is_none).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_room_without_sound_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let (all, group) = group(dir.path(), 2, GOOD).await;
    let broken = Arc::new(Hum {
        broken: true,
        ..Default::default()
    });
    all[0].node.set_sound(broken);
    all[0].node.join_room(&group).await.unwrap();
    all[0]
        .room("it says why", |r| {
            r.as_ref().is_some_and(|r| r.why == Some(Why::NoSound))
        })
        .await;
    assert!(!all[0].node.home_move_blocked());
    all[0].node.forget_call();
    assert!(all[0].node.room_now().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn going_in_at_another_own_device_moves_there() {
    let dir = tempfile::tempdir().unwrap();
    let (all, group) = group(dir.path(), 3, GOOD).await;
    let [a, b, c] = &all[..] else { unreachable!() };
    for (x, y) in [(a, b), (b, a)] {
        let mut people = x.node.people.lock().unwrap();
        people.set_tier(&y.key(), Tier::Own).unwrap();
    }
    a.node.join_room(&group).await.unwrap();
    c.node.join_room(&group).await.unwrap();
    a.with(&[c]).await;
    sleep(Duration::from_secs(2)).await;
    b.node.join_room(&group).await.unwrap();
    a.room("a is told", |r| {
        r.as_ref().is_some_and(|r| r.why == Some(Why::Moved))
    })
    .await;
    b.with(&[c]).await;
    c.with(&[b]).await;
}

/// Eight people on a network that loses some of what they say.
#[tokio::test(flavor = "multi_thread")]
async fn eight_people_talk_on_a_bad_network() {
    let dir = tempfile::tempdir().unwrap();
    let net = Net {
        rtt: 60,
        loss: 5.,
        jitter: 20,
        ..GOOD
    };
    let (all, group) = group(dir.path(), 8, net).await;
    for end in &all {
        end.node.join_room(&group).await.unwrap();
    }
    for (i, end) in all.iter().enumerate() {
        let others: Vec<_> = (all.iter().enumerate())
            .filter(|(j, _)| *j != i)
            .map(|(_, e)| e)
            .collect();
        end.with(&others).await;
    }
    sleep(Duration::from_secs(5)).await;
    for end in &all {
        // A line that loses one packet in twenty has a bad moment now and then. It passes.
        let well = |r: &Option<RoomView>| {
            (r.as_ref()).is_some_and(|r| r.speaking.len() == 8 && r.seats.iter().all(|s| !s.weak))
        };
        end.room("hears all seven well", well).await;
        assert_eq!(end.node.room_now().unwrap().seats.len(), 7);
        assert!(end.loud() > 1e-3);
    }
}

/// A window in a room goes to everybody, also to who comes later, and is captured once.
#[tokio::test(flavor = "multi_thread")]
async fn a_window_in_a_room_is_seen_by_everybody() {
    use protocol::screen::{Down, Mark};
    use show::fake::{Fake, Screen, World, picture, window};
    const CODE: u32 = 1;
    let dir = tempfile::tempdir().unwrap();
    let (all, group) = group(dir.path(), 4, GOOD).await;
    let [a, b, c, d] = &all[..] else {
        unreachable!()
    };
    let screens: Vec<_> = all.iter().map(|_| Screen::default()).collect();
    let worlds: Vec<_> = (all.iter().zip(&screens))
        .map(|(end, screen)| {
            let world = World::new(vec![window(CODE, "Editor", "main.rs")]);
            end.node.set_eyes(Arc::new(Fake(world.clone())));
            end.node.set_page(Some(screen.page()));
            world
        })
        .collect();
    assert_eq!(a.node.share_window(CODE, false), Err(Blind::Failed));
    for end in [a, b, c] {
        end.node.join_room(&group).await.unwrap();
    }
    a.with(&[b, c]).await;
    b.with(&[a, c]).await;
    c.with(&[a, b]).await;

    a.node.share_window(CODE, false).unwrap();
    for screen in &screens[..3] {
        screen.exact(&picture(0)).await;
    }
    let watches = |r: &Option<RoomView>, of: &End| {
        r.as_ref().and_then(|r| r.stage.watches.clone()) == Some(of.key())
    };
    b.room("b sees a's", |r| watches(r, a)).await;
    c.room("c sees a's", |r| watches(r, a)).await;
    d.node.join_room(&group).await.unwrap();
    screens[3].exact(&picture(0)).await;
    worlds[0].draw(5);
    for screen in &screens {
        screen.exact(&picture(5)).await;
    }
    // One capture for all three, also if a line to one of them had to begin again.
    assert_eq!(worlds[0].captured.load(Ordering::SeqCst), 1);

    // Everybody's pointing is on the page of who shows it.
    for (x, end) in [(1, b), (2, c), (3, d)] {
        let mark = Mark {
            x,
            y: 8,
            ink: true,
            begins: true,
        };
        end.node.on_window(Up::Mark(mark.clone()));
        screens[0].hears(&Down::Mark(mark)).await;
    }

    // One of them goes, which ends it for nobody else.
    c.node.leave_room();
    c.room("c is out", Option::is_none).await;
    worlds[0].draw(6);
    for i in [0, 1, 3] {
        screens[i].exact(&picture(6)).await;
    }

    // Somebody else shows one: there is one window at a time.
    worlds[1].draw(7);
    b.node.share_window(CODE, false).unwrap();
    a.room("a sees b's", |r| {
        watches(r, b) && r.as_ref().unwrap().stage.shares.is_none()
    })
    .await;
    worlds[0].closed().await;
    for i in [0, 1, 3] {
        screens[i].exact(&picture(7)).await;
    }

    // The window closes, and the talking goes on.
    worlds[1].close(CODE);
    for end in [a, b, d] {
        end.room("nothing is shown", |r| {
            let stage = &r.as_ref().unwrap().stage;
            stage.shares.is_none() && stage.watches.is_none()
        })
        .await;
    }
    worlds[1].closed().await;
    a.with(&[b, d]).await;

    // Leaving closes it first of all.
    a.node.share_window(CODE, false).unwrap();
    screens[1].exact(&picture(6)).await;
    a.node.leave_room();
    worlds[0].closed().await;
    b.room("nothing is shown", |r| {
        r.as_ref().unwrap().stage.watches.is_none()
    })
    .await;
    assert_eq!(a.node.share_window(CODE, false), Err(Blind::Failed));
}
