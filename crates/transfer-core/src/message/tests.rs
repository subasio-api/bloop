//! Delivery between whole nodes, and what is left when either is killed.
use super::{
    store::{State, Why},
    *,
};
use crate::people::{Kind, Tier};
use protocol::Note;
use std::{
    path::Path,
    process::{Command, Stdio},
    sync::atomic::AtomicUsize,
};

/// The step at which this process is to be killed, counted from 1.
const DIE: &str = "BLOOP_TEST_DIE_AT";
pub(super) fn step() {
    static AT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    static NOW: AtomicUsize = AtomicUsize::new(0);
    let at = *AT.get_or_init(|| {
        let asked = std::env::var(DIE).ok();
        asked.and_then(|v| v.parse().ok()).unwrap_or(0)
    });
    if at > 0 && NOW.fetch_add(1, Ordering::SeqCst) + 1 == at {
        // Nothing runs after this: no destructor, no goodbye to the network.
        #[cfg(unix)]
        unsafe {
            libc::kill(libc::getpid(), libc::SIGKILL);
        }
        #[cfg(windows)]
        std::process::exit(9);
        #[cfg(unix)]
        loop {
            std::thread::park();
        }
    }
}

/// Devices the next try for which panics, once.
static TRIPS: Mutex<Vec<String>> = Mutex::new(vec![]);
pub(super) fn trip(device: &str) {
    let mut trips = TRIPS.lock().unwrap();
    if let Some(i) = trips.iter().position(|d| d == device) {
        trips.remove(i);
        drop(trips);
        panic!("asked to by a test");
    }
}

const ON: Modules = Modules {
    message: true,
    ..Modules::NONE
};
async fn bind(dir: &Path, modules: Modules) -> Arc<Node> {
    bind_on(dir, modules, false).await
}
/// These tests run many devices in one process. A Mac's shell allows 256 files.
fn more_files() {
    #[cfg(unix)]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| unsafe {
            let mut l: libc::rlimit = std::mem::zeroed();
            assert_eq!(libc::getrlimit(libc::RLIMIT_NOFILE, &mut l), 0);
            let want = l.rlim_max.min(10_240);
            if l.rlim_cur < want {
                l.rlim_cur = want;
                assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &l), 0);
            }
        });
    }
}
async fn bind_on(dir: &Path, modules: Modules, channels_only: bool) -> Arc<Node> {
    more_files();
    let flow = lab::Flow {
        alone: true,
        channels_only,
        ..Default::default()
    };
    let (store, out) = (dir.join("store"), dir.join("out"));
    Node::bind_flow(store, out, true, "Test".into(), false, flow, modules)
        .await
        .unwrap()
        .0
}
/// Where `node` is, as text for another process: its key and its port.
fn route(node: &Node) -> String {
    let sockets = node.endpoint.bound_sockets();
    let port = sockets.iter().find(|a| a.is_ipv4()).unwrap().port();
    format!("{} {port}", node.endpoint.id())
}
/// Keep the port of a device that is gone, with nobody answering there. These
/// tests open so many ports that the system soon gives a free one to another
/// device, and its refusal ends tries that also reach the right one.
fn vacate(route: &str) -> Option<std::net::UdpSocket> {
    let port = route.split_once(' ')?.1.parse().ok()?;
    // Taken already in the rare case that somebody was faster.
    std::net::UdpSocket::bind(("0.0.0.0", port)).ok()
}
/// `node` trusts the device at `route` and just found it there. Its person's
/// id is its key.
fn knows(node: &Node, route: &str) -> String {
    let (key, port) = route.split_once(' ').unwrap();
    let mut people = node.people.lock().unwrap();
    if people.device(key).is_none() {
        // Two computers of the same name would look like one with a new key.
        people.pair(key, &format!("Friend {}", &key[..6]), Kind::Computer);
        people.set_tier(key, Tier::Trusted).unwrap();
        node.known.lock().unwrap().push(key.into());
    }
    drop(people);
    node.people_loaded();
    let at = ([127, 0, 0, 1], port.parse().unwrap()).into();
    node.found_at(EndpointAddr::new(key.parse().unwrap()).with_ip_addr(at));
    key.into()
}
/// Two nodes that trust each other, with the names each gives the other.
async fn pair(dir: &Path, a: Modules, b: Modules) -> (Arc<Node>, Arc<Node>, String, String) {
    let (a, b) = (bind(&dir.join("a"), a).await, bind(&dir.join("b"), b).await);
    let (to_b, to_a) = (knows(&a, &route(&b)), knows(&b, &route(&a)));
    (a, b, to_b, to_a)
}
async fn texts(node: &Node, person: &str) -> Vec<String> {
    let all = node.message_thread(person, None, 999).await.unwrap();
    all.into_iter().map(|m| m.text).collect()
}
async fn states(node: &Node, person: &str) -> Vec<(State, Why)> {
    let all = node.message_thread(person, None, 999).await.unwrap();
    (all.iter().flat_map(|m| &m.to))
        .map(|d| (d.state, d.why))
        .collect()
}
/// Wait until every message of `node` to `person` stands as `want`.
async fn until(node: &Node, person: &str, want: &[(State, Why)]) {
    let done = timeout(Duration::from_secs(20), async {
        while states(node, person).await != want {
            sleep(Duration::from_millis(20)).await;
        }
    });
    if done.await.is_err() {
        panic!("{:?} is not {want:?}", states(node, person).await);
    }
}
/// How often a device that is there shows itself in the tests that kill one.
/// The app's own checks do the same, about every 18 seconds.
const SHOWN: Duration = Duration::from_secs(2);
const DELIVERED: (State, Why) = (State::Delivered, Why::Away);
const NOTED: (State, Why) = (State::Noted, Why::Away);

#[tokio::test(flavor = "multi_thread")]
async fn messages_go_both_ways_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, to_a) = pair(dir.path(), ON, ON).await;
    let mut changed = b.messages_changed().unwrap();
    let id = a.write_message(&to_b, "one", None).await.unwrap();
    until(&a, &to_b, &[DELIVERED]).await;
    assert!(changed.has_changed().unwrap());
    changed.borrow_and_update();
    b.write_message(&to_a, "two", Some(id)).await.unwrap();
    until(&b, &to_a, &[DELIVERED]).await;
    for n in 0..20 {
        a.write_message(&to_b, &format!("a{n}"), None)
            .await
            .unwrap();
        b.write_message(&to_a, &format!("b{n}"), None)
            .await
            .unwrap();
    }
    until(&a, &to_b, &[DELIVERED; 21]).await;
    until(&b, &to_a, &[DELIVERED; 21]).await;
    for (node, person) in [(&a, &to_b), (&b, &to_a)] {
        let all = texts(node, person).await;
        assert_eq!(all.len(), 42);
        for side in ["a", "b"] {
            let got: Vec<_> = all.iter().filter(|t| t.starts_with(side)).collect();
            let want: Vec<_> = (0..20).map(|n| format!("{side}{n}")).collect();
            assert_eq!(got, want.iter().collect::<Vec<_>>());
        }
    }
    let two = &b.message_thread(&to_a, None, 99).await.unwrap()[1];
    assert_eq!((two.re, two.author.as_str()), (Some(id), ""));
    assert_eq!(
        a.search_messages(&to_b, "tw", 9).await.unwrap()[0].author,
        to_b
    );
}

/// What `node` shows of the talk: words, whether edited, deleted, and signs.
async fn shown(node: &Node, person: &str) -> Vec<(String, bool, bool, usize)> {
    let all = node.message_thread(person, None, 99).await.unwrap();
    all.into_iter()
        .map(|m| (m.text, m.edited, m.gone, m.reactions.len()))
        .collect()
}
#[tokio::test(flavor = "multi_thread")]
async fn a_change_reaches_the_other_device() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, to_a) = pair(dir.path(), ON, ON).await;
    let line = |text: &str, edited, gone, signs| (text.to_owned(), edited, gone, signs);
    for text in ["helo", "wrong place"] {
        a.write_message(&to_b, text, None).await.unwrap();
    }
    soon("both arrive", async || texts(&b, &to_a).await.len() == 2).await;
    let there = b.message_thread(&to_a, None, 99).await.unwrap();
    let here = a.message_thread(&to_b, None, 99).await.unwrap();
    let react = Change::React {
        emoji: "👍".into(),
        on: true,
    };
    b.alter_message(there[0].seq, react).await.unwrap();
    let edit = Change::Edit {
        text: "hello".into(),
    };
    a.alter_message(here[0].seq, edit).await.unwrap();
    a.alter_message(here[1].seq, Change::Delete).await.unwrap();
    let want = [line("hello", true, false, 1), line("", false, true, 0)];
    soon("both show the same", async || {
        shown(&a, &to_b).await == want && shown(&b, &to_a).await == want
    })
    .await;
    // What b wrote about is a's: b may not change its words.
    let not_mine = b.alter_message(there[0].seq, Change::Delete).await;
    assert!(not_mine.is_err());
    // Nobody is asked to look at a change as if it were a message.
    assert_eq!(texts(&b, &to_a).await.len(), 2);
}
/// `node` finds the device at `route` there, without knowing whose it is.
fn finds(node: &Node, route: &str) {
    let (key, port) = route.split_once(' ').unwrap();
    let at = ([127, 0, 0, 1], port.parse().unwrap()).into();
    node.found_at(EndpointAddr::new(key.parse().unwrap()).with_ip_addr(at));
}
/// A made a group with B and C, who know her and not each other.
struct Three {
    a: Arc<Node>,
    b: Arc<Node>,
    c: Arc<Node>,
    /// What A calls them, which is also their key.
    to_b: String,
    to_c: String,
    group: String,
}
async fn three(dir: &Path) -> Three {
    let a = bind(&dir.join("a"), ON).await;
    let b = bind(&dir.join("b"), ON).await;
    let c = bind(&dir.join("c"), ON).await;
    let (to_b, to_c) = (knows(&a, &route(&b)), knows(&a, &route(&c)));
    knows(&b, &route(&a));
    knows(&c, &route(&a));
    let all = [to_b.clone(), to_c.clone()];
    let group = a.make_group("Ada", "Trip", &all).await.unwrap();
    soon("both are in it", async || {
        here(&b, &group).await && here(&c, &group).await
    })
    .await;
    finds(&b, &route(&c));
    finds(&c, &route(&b));
    Three {
        a,
        b,
        c,
        to_b,
        to_c,
        group,
    }
}
async fn here(node: &Node, group: &str) -> bool {
    let all = node.groups().await.unwrap();
    (all.iter()).any(|g| super::group::key(&g.id) == group && g.here)
}
/// What people said there, without what this device noted by itself.
async fn said(node: &Node, group: &str) -> Vec<String> {
    let all = node.message_thread(group, None, 999).await.unwrap();
    let said = all.into_iter().filter(|m| m.kind == Content::TEXT);
    said.map(|m| m.text).collect()
}
async fn noted(node: &Node, group: &str) -> Vec<String> {
    let all = node.message_thread(group, None, 999).await.unwrap();
    let news = all.into_iter().filter(|m| m.kind == store::NEWS);
    news.map(|m| m.text).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn people_who_never_met_talk_in_a_group_and_nowhere_else() {
    let dir = tempfile::tempdir().unwrap();
    let t = three(dir.path()).await;
    let key = |n: &Node| n.endpoint.id().to_string();
    let hello = t.b.write_message(&t.group, "hello", None).await.unwrap();
    soon("it is with the other two", async || {
        said(&t.a, &t.group).await == ["hello"] && said(&t.c, &t.group).await == ["hello"]
    })
    .await;
    // An answer, a sign from somebody who did not write it, and a change.
    t.c.write_message(&t.group, "hi", Some(hello))
        .await
        .unwrap();
    let there = t.c.message_thread(&t.group, None, 9).await.unwrap();
    let seq = there.iter().find(|m| m.id == hello).unwrap().seq;
    let react = Change::React {
        emoji: "👍".into(),
        on: true,
    };
    t.c.alter_message(seq, react).await.unwrap();
    let mine = t.b.message_thread(&t.group, None, 9).await.unwrap();
    let seq = mine.iter().find(|m| m.id == hello).unwrap().seq;
    let text = "hello all".to_owned();
    t.b.alter_message(seq, Change::Edit { text }).await.unwrap();
    for node in [&t.a, &t.b, &t.c] {
        soon("all show the same", async || {
            let all = node.message_thread(&t.group, None, 9).await.unwrap();
            let first = all.iter().find(|m| m.id == hello);
            said(node, &t.group).await == ["hello all", "hi"]
                && first.is_some_and(|m| m.reactions.len() == 1 && m.edited)
        })
        .await;
    }
    // Nothing of it is in the talk with one person.
    assert!(texts(&t.a, &t.to_b).await.is_empty());
    let seen = &t.a.messages_overview().await.unwrap().unwrap();
    assert!(seen.unread.is_empty() && seen.groups[0].group.unread == 2);
    // That it was added and the answer. What somebody wrote is not new to them.
    let writer = &t.b.messages_overview().await.unwrap().unwrap();
    assert_eq!(writer.groups[0].group.unread, 2);
    assert_eq!(noted(&t.a, &t.group).await, ["made this group"]);
    assert_eq!(noted(&t.b, &t.group).await, ["added you to this group"]);
    // B and C still may do nothing else with each other.
    let (b, c) = (key(&t.b), key(&t.c));
    assert!(t.b.write_message(&c, "psst", None).await.is_err());
    assert!(!t.c.may(&b, people::What::Message) && !t.c.may(&b, people::What::Call));
    let at = at(&route(&t.c));
    let line = t.b.reach(at, vec![]).await.unwrap();
    assert_eq!(
        outbox::ask(&line, &Ask::Typing).await.unwrap(),
        Answer::Refused
    );
    // Also not when B's Bloop would simply send it.
    let plain = Content {
        id: [5; 16],
        text: "psst".into(),
        ..Default::default()
    };
    let to = c.clone();
    let messages = t.b.messages().unwrap();
    let sealed = messages.with(move |s| {
        let seq = s.write(std::slice::from_ref(&to), &plain, 1)?;
        s.next(&to, seq - 1, true, store::Which::All)
    });
    let sealed = sealed.await.unwrap().unwrap().sealed.unwrap();
    let id = [5; 16];
    let take = Ask::Take { id, sealed };
    assert_eq!(outbox::ask(&line, &take).await.unwrap(), Answer::Out);
    assert!(t.c.message_thread(&b, None, 9).await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn who_is_taken_out_gets_nothing_new_and_can_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let t = three(dir.path()).await;
    let out = [t.to_c.clone()];
    // Only she who made it can.
    assert!(t.b.change_group(&t.group, None, &[], &out).await.is_err());
    let change = t.a.change_group(&t.group, Some("Trip 2"), &[], &out);
    change.await.unwrap();
    soon("C hears it", async || !here(&t.c, &t.group).await).await;
    assert!(t.c.write_message(&t.group, "?", None).await.is_err());
    t.b.write_message(&t.group, "without C", None)
        .await
        .unwrap();
    t.a.write_message(&t.group, "me too", None).await.unwrap();
    soon("A and B go on", async || {
        said(&t.a, &t.group).await.len() == 2 && said(&t.b, &t.group).await.len() == 2
    })
    .await;
    let name = async |n: &Node| n.groups().await.unwrap()[0].name.clone();
    assert_eq!(name(&t.c).await, "Trip 2");
    // The new name goes its own way, so a message can come before it.
    soon("B knows the name", async || name(&t.b).await == "Trip 2").await;
    assert!(noted(&t.c, &t.group).await.contains(&"removed you".into()));
    assert!(said(&t.c, &t.group).await.is_empty());
    t.a.change_group(&t.group, None, &out, &[]).await.unwrap();
    soon("C is back", async || here(&t.c, &t.group).await).await;
    t.c.write_message(&t.group, "back", None).await.unwrap();
    soon("and is heard", async || {
        said(&t.b, &t.group).await.contains(&"back".into())
    })
    .await;
    assert_eq!(said(&t.c, &t.group).await, ["back"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_leaves_is_gone_for_all_until_asked_again() {
    let dir = tempfile::tempdir().unwrap();
    let t = three(dir.path()).await;
    t.b.write_message(&t.group, "bye", None).await.unwrap();
    t.b.leave_group(&t.group).await.unwrap();
    assert!(!here(&t.b, &t.group).await);
    assert!(t.b.write_message(&t.group, "?", None).await.is_err());
    let left = async |n: &Node| {
        let all = n.groups().await.unwrap();
        all[0].people.iter().filter(|p| p.left).count() == 1 && all[0].here
    };
    soon("the others know", async || {
        left(&t.a).await && left(&t.c).await
    })
    .await;
    // What was written before still came.
    assert_eq!(said(&t.c, &t.group).await, ["bye"]);
    t.c.write_message(&t.group, "gone?", None).await.unwrap();
    soon("A has it", async || said(&t.a, &t.group).await.len() == 2).await;
    assert_eq!(said(&t.b, &t.group).await, ["bye"]);
    // A new name does not bring anybody back, and B can clear it away.
    t.a.change_group(&t.group, Some("Two"), &[], &[])
        .await
        .unwrap();
    soon("C has it", async || {
        t.c.groups().await.unwrap()[0].name == "Two"
    })
    .await;
    assert!(!here(&t.b, &t.group).await);
    assert!(t.c.forget_group(&t.group).await.is_err());
    t.b.forget_group(&t.group).await.unwrap();
    assert!(t.b.groups().await.unwrap().is_empty());
    assert!(said(&t.b, &t.group).await.is_empty());
    let again = [t.to_b.clone()];
    t.a.change_group(&t.group, None, &again, &[]).await.unwrap();
    soon("B is back", async || here(&t.b, &t.group).await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_group_reaches_who_was_off_through_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let t = three(dir.path()).await;
    // B and C have a line, so that what others carry can be believed.
    t.b.write_message(&t.group, "one", None).await.unwrap();
    soon("C has it", async || said(&t.c, &t.group).await == ["one"]).await;
    t.c.endpoint.close().await;
    let (c, b) = (t.to_c.clone(), t.to_b.clone());
    drop(t.c);
    t.b.write_message(&t.group, "two", None).await.unwrap();
    // It is with A, who cannot read it for C but has her own copy.
    let messages = t.a.messages().unwrap();
    // Only once a call to C has ended without an answer, as in the test below.
    let kept = async {
        loop {
            let c = c.clone();
            if messages.with(move |s| s.held_count(&c)).await.unwrap() == 1 {
                return;
            }
            sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(Duration::from_secs(40), kept).await.unwrap();
    t.b.endpoint.close().await;
    drop(t.b);
    let back = bind(&dir.path().join("c"), ON).await;
    knows(&back, &route(&t.a));
    knows(&t.a, &route(&back));
    soon("C has both, without B", async || {
        said(&back, &t.group).await == ["one", "two"]
    })
    .await;
    let two = &back.message_thread(&t.group, None, 1).await.unwrap()[0];
    assert_eq!(two.author, b);
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_is_put_in_a_group_by_somebody_they_do_not_know() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, to_a) = pair(dir.path(), ON, ON).await;
    b.people
        .lock()
        .unwrap()
        .set_tier(&to_a, Tier::Guest)
        .unwrap();
    let group = a
        .make_group("Ada", "Spam", std::slice::from_ref(&to_b))
        .await
        .unwrap();
    a.write_message(&group, "hey", None).await.unwrap();
    until(&a, &group, &[(State::Waiting, Why::Refused)]).await;
    assert!(b.groups().await.unwrap().is_empty());
    // Once B wants to hear from A, it comes.
    b.people
        .lock()
        .unwrap()
        .set_tier(&to_a, Tier::Trusted)
        .unwrap();
    a.write_message(&to_b, "please", None).await.unwrap();
    soon("B is in it", async || said(&b, &group).await == ["hey"]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_waits_for_a_device_that_is_away() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, _) = pair(dir.path(), ON, ON).await;
    b.endpoint.close().await;
    drop(b);
    a.write_message(&to_b, "while away", None).await.unwrap();
    sleep(Duration::from_millis(500)).await;
    until(&a, &to_b, &[(State::Waiting, Why::Away)]).await;
    // `a` restarts too, and only then `b` comes back.
    a.endpoint.close().await;
    drop(a);
    let a = bind(&dir.path().join("a"), ON).await;
    let b = bind(&dir.path().join("b"), ON).await;
    knows(&a, &route(&b));
    let to_a = knows(&b, &route(&a));
    until(&a, &to_b, &[DELIVERED]).await;
    assert_eq!(texts(&b, &to_a).await, ["while away"]);
}

/// Bloop takes connections a moment before it knows who is trusted. Refusing
/// a friend then would show the wrong reason and cost a long wait.
#[tokio::test(flavor = "multi_thread")]
async fn a_computer_that_is_still_starting_refuses_nobody() {
    let dir = tempfile::tempdir().unwrap();
    let a = bind(&dir.path().join("a"), ON).await;
    let b = bind(&dir.path().join("b"), ON).await;
    let to_b = knows(&a, &route(&b));
    a.write_message(&to_b, "early", None).await.unwrap();
    sleep(Duration::from_millis(500)).await;
    assert_eq!(states(&a, &to_b).await, [(State::Waiting, Why::Away)]);
    let to_a = knows(&b, &route(&a));
    until(&a, &to_b, &[DELIVERED]).await;
    assert_eq!(texts(&b, &to_a).await, ["early"]);
}

/// Its old address may take long to give up on. Nothing waits for that.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_comes_back_elsewhere_is_reached_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, _) = pair(dir.path(), ON, ON).await;
    b.endpoint.close().await;
    drop(b);
    a.write_message(&to_b, "hello again", None).await.unwrap();
    // The try is on its way to where the device was.
    sleep(Duration::from_millis(300)).await;
    let b = bind(&dir.path().join("b"), ON).await;
    knows(&b, &route(&a));
    let back = Instant::now();
    knows(&a, &route(&b));
    until(&a, &to_b, &[DELIVERED]).await;
    assert!(back.elapsed() < Duration::from_secs(5));
}

/// Another Bloop was given the address a friend had before. It says no to what
/// is meant for the friend, which must not end the way to the friend as well.
#[tokio::test(flavor = "multi_thread")]
async fn a_stranger_at_an_old_address_does_not_stop_delivery() {
    let all = tempfile::tempdir().unwrap();
    // Which of the two answers first is chance, so several friends at once.
    let mut friends = tokio::task::JoinSet::new();
    for n in 0..8 {
        let dir = all.path().join(n.to_string());
        friends.spawn(async move {
            let (a, b, to_b, _) = pair(&dir, ON, ON).await;
            a.write_message(&to_b, "one", None).await.unwrap();
            until(&a, &to_b, &[DELIVERED]).await;
            let old = route(&b).split_once(' ').unwrap().1.parse().unwrap();
            b.endpoint.close().await;
            drop(b);
            let at = std::net::SocketAddr::from(([127, 0, 0, 1], old));
            let stranger = Endpoint::builder(iroh::endpoint::presets::Minimal)
                .alpns(vec![protocol::MSG_ALPN.to_vec()])
                .clear_ip_transports()
                .bind_addr(at)
                .unwrap()
                .bind()
                .await;
            // Another test's device was faster. It says no just the same.
            let Ok(stranger) = stranger else {
                return false;
            };
            let taking = stranger.clone();
            tokio::spawn(async move {
                while let Some(incoming) = taking.accept().await {
                    tokio::spawn(async move {
                        let _ = incoming.await;
                    });
                }
            });
            let b = bind(&dir.join("b"), ON).await;
            knows(&b, &route(&a));
            knows(&a, &route(&b));
            a.write_message(&to_b, "two", None).await.unwrap();
            let begun = Instant::now();
            until(&a, &to_b, &[DELIVERED; 2]).await;
            assert!(begun.elapsed() < Duration::from_secs(10), "{n}");
            stranger.close().await;
            true
        });
    }
    let mut tried = 0;
    while let Some(friend) = friends.join_next().await {
        tried += usize::from(friend.unwrap());
    }
    assert!(tried >= 4, "only {tried} old addresses were taken");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_without_messages_gets_notes() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, _) = pair(dir.path(), ON, Modules::NONE).await;
    a.write_message(&to_b, "short", None).await.unwrap();
    let long = "x".repeat(Note::TEXT + 1);
    a.write_message(&to_b, &long, None).await.unwrap();
    a.write_message(&to_b, "after it", None).await.unwrap();
    let long = (State::Waiting, Why::TooLong);
    until(&a, &to_b, &[NOTED, long, NOTED]).await;
    let notes: Vec<_> = (b.history.lock().unwrap().iter())
        .map(|p| p.message.clone())
        .collect();
    assert_eq!(notes, ["short", "after it"]);
    // The long one is still sent when messages are turned on there.
    let (dir_b, at_b) = (dir.path().join("b"), b.history.lock().unwrap().len());
    assert_eq!(at_b, 2);
    b.endpoint.close().await;
    drop(b);
    let b = bind(&dir_b, ON).await;
    knows(&a, &route(&b));
    let to_a = knows(&b, &route(&a));
    a.write_message(&to_b, "last", None).await.unwrap();
    until(
        &a,
        &to_b,
        &[NOTED, (State::Delivered, Why::Away), NOTED, DELIVERED],
    )
    .await;
    assert_eq!(texts(&b, &to_a).await.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_too_old_or_not_trusting_keeps_it_waiting_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, to_a) = pair(dir.path(), ON, ON).await;
    // As 0.4.2 answers: neither messages nor notes.
    b.endpoint
        .set_alpns(vec![PRESENCE_ALPN.to_vec(), ALPN.to_vec()]);
    a.write_message(&to_b, "hello", None).await.unwrap();
    until(&a, &to_b, &[(State::Waiting, Why::TooOld)]).await;
    b.endpoint
        .set_alpns(vec![protocol::MSG_ALPN.to_vec(), NOTE_ALPN.to_vec()]);
    b.people
        .lock()
        .unwrap()
        .set_tier(&to_a, Tier::Known)
        .unwrap();
    a.write_message(&to_b, "again", None).await.unwrap();
    let refused = (State::Waiting, Why::Refused);
    until(&a, &to_b, &[refused, refused]).await;
    assert!(b.write_message(&to_a, "no", None).await.is_err());
    assert!(texts(&b, &to_a).await.is_empty());
    b.people
        .lock()
        .unwrap()
        .set_tier(&to_a, Tier::Trusted)
        .unwrap();
    a.write_message(&to_b, "third", None).await.unwrap();
    until(&a, &to_b, &[DELIVERED; 3]).await;
    assert_eq!(texts(&b, &to_a).await, ["hello", "again", "third"]);
}

/// What was sent as a message may have arrived with only the answer lost, so
/// it never goes as a note as well.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_already_on_its_way_never_goes_twice_as_a_note() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, to_a) = pair(dir.path(), ON, ON).await;
    a.write_message(&to_b, "first", None).await.unwrap();
    until(&a, &to_b, &[DELIVERED]).await;
    // Sealed and taken there, but nobody here heard so. This one restarts, so
    // that the first try is over, and tries nothing until it knows the other.
    a.endpoint.close().await;
    drop(a);
    let a = bind(&dir.path().join("a"), ON).await;
    b.endpoint.set_alpns(vec![NOTE_ALPN.to_vec()]);
    let id: MessageId = [3; 16];
    let content = Content {
        kind: Content::TEXT,
        id,
        at: 1,
        re: None,
        text: "second".into(),
        files: None,
        ..Default::default()
    };
    let (to, m) = (vec![to_b.clone()], a.messages().unwrap());
    m.with(move |s| s.write(&to, &content, now_ms()))
        .await
        .unwrap();
    let d = to_b.clone();
    let next = m
        .with(move |s| s.next(&d, 0, true, store::Which::All))
        .await
        .unwrap()
        .unwrap();
    let from = to_a.clone();
    let sealed = next.sealed.unwrap();
    (b.messages().unwrap())
        .with(move |s| s.take(&from, id, &sealed, false, false, 1))
        .await
        .unwrap();
    knows(&a, &route(&b));
    until(&a, &to_b, &[DELIVERED, (State::Waiting, Why::Off)]).await;
    assert!(b.history.lock().unwrap().is_empty());
    b.endpoint.set_alpns(vec![protocol::MSG_ALPN.to_vec()]);
    m.nudge(&to_b, true);
    until(&a, &to_b, &[DELIVERED, DELIVERED]).await;
    assert_eq!(texts(&b, &to_a).await, ["first", "second"]);
}

/// The other device lost its messages, or this one restored an old copy.
#[tokio::test(flavor = "multi_thread")]
async fn a_broken_line_is_replaced_without_losing_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, to_a) = pair(dir.path(), ON, ON).await;
    a.write_message(&to_b, "one", None).await.unwrap();
    until(&a, &to_b, &[DELIVERED]).await;
    b.write_message(&to_a, "two", None).await.unwrap();
    until(&b, &to_a, &[DELIVERED]).await;
    b.endpoint.close().await;
    drop(b);
    let store = dir.path().join("b/store");
    for f in std::fs::read_dir(&store).unwrap() {
        let f = f.unwrap();
        if f.file_name().to_string_lossy().starts_with("messages.db") {
            std::fs::remove_file(f.path()).unwrap();
        }
    }
    let b = bind(&dir.path().join("b"), ON).await;
    knows(&a, &route(&b));
    knows(&b, &route(&a));
    // Both write at once, each on a line the other may not know.
    a.write_message(&to_b, "three", None).await.unwrap();
    b.write_message(&to_a, "four", None).await.unwrap();
    until(&a, &to_b, &[DELIVERED; 2]).await;
    until(&b, &to_a, &[DELIVERED]).await;
    let mut got = texts(&b, &to_a).await;
    got.sort();
    assert_eq!(got, ["four", "three"]);
    assert_eq!(texts(&a, &to_b).await.len(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_that_do_not_open_are_said_and_the_rest_works() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("a/store");
    std::fs::create_dir_all(&store).unwrap();
    std::fs::write(store.join("messages.db"), [7; 8192]).unwrap();
    let (a, b, to_b, to_a) = pair(dir.path(), ON, ON).await;
    assert!(!a.modules().on(Module::Message));
    assert!(a.restore_warnings.lock().unwrap()[0].starts_with("Messages are unavailable"));
    assert!(a.write_message(&to_b, "x", None).await.is_err());
    // To others it is a device without messages.
    b.write_message(&to_a, "hi", None).await.unwrap();
    until(&b, &to_a, &[NOTED]).await;
    let kept = std::fs::read(store.join("messages.db")).unwrap();
    assert_eq!(kept, [7; 8192]);
}

/// One try that panics costs neither the other tries nor the message.
#[tokio::test(flavor = "multi_thread")]
async fn a_try_that_panics_is_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, to_a) = pair(dir.path(), ON, ON).await;
    // A second device is being tried all along, at an address nobody answers.
    let gone = bind(&dir.path().join("c"), ON).await;
    let to_gone = knows(&a, &route(&gone));
    gone.endpoint.close().await;
    a.write_message(&to_gone, "for later", None).await.unwrap();
    sleep(Duration::from_millis(200)).await;
    TRIPS.lock().unwrap().push(to_b.clone());
    a.write_message(&to_b, "still here", None).await.unwrap();
    sleep(Duration::from_millis(300)).await;
    knows(&a, &route(&b));
    until(&a, &to_b, &[DELIVERED]).await;
    assert_eq!(texts(&b, &to_a).await, ["still here"]);
    until(&a, &to_gone, &[(State::Waiting, Why::Away)]).await;
}

#[tokio::test]
async fn a_panic_while_using_the_store_does_not_lock_it_for_good() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("identity"), "a").unwrap();
    let m = Messages::open(dir.path()).unwrap();
    assert!(
        m.with(|_| -> Result<()> { panic!("on purpose") })
            .await
            .is_err()
    );
    assert!(m.with(|s| s.waiting(9)).await.unwrap().is_empty());
}

/// `a` and `m` are two computers of one person, and `b` is a friend's. `m`
/// holds messages when `holds`.
async fn trio(dir: &Path, holds: bool) -> ([Arc<Node>; 3], [String; 3]) {
    let (a, b) = (
        bind(&dir.join("a"), ON).await,
        bind(&dir.join("b"), ON).await,
    );
    let m = bind(&dir.join("m"), ON).await;
    let at = [route(&a), route(&b), route(&m)];
    let ids = at.clone().map(|r| r.split_once(' ').unwrap().0.to_owned());
    meet_a(&a, &at);
    meet_b(&b, &at);
    meet_m(&m, &at);
    assert!(!m.holds_messages().await.unwrap(), "off at first");
    m.set_holds_messages(holds).await.unwrap();
    ([a, b, m], ids)
}
/// What each of the three knows of the others, at `[a, b, m]`. Test nodes
/// forget it when they restart.
fn meet_a(a: &Node, at: &[String; 3]) {
    let m = knows(a, &at[2]);
    a.people.lock().unwrap().set_tier(&m, Tier::Own).unwrap();
    knows(a, &at[1]);
}
fn meet_b(b: &Node, at: &[String; 3]) {
    let (a, m) = (knows(b, &at[0]), knows(b, &at[2]));
    b.people.lock().unwrap().link(&m, &a).unwrap();
}
fn meet_m(m: &Node, at: &[String; 3]) {
    let a = knows(m, &at[0]);
    m.people.lock().unwrap().set_tier(&a, Tier::Own).unwrap();
    knows(m, &at[1]);
}
async fn held(m: &Node, device: &str) -> bool {
    let d = device.to_owned();
    let m = m.messages().unwrap();
    m.with(move |s| s.parcel(&d)).await.unwrap().is_some()
}

#[tokio::test(flavor = "multi_thread")]
async fn my_other_computer_delivers_while_this_one_is_off() {
    let dir = tempfile::tempdir().unwrap();
    let ([a, b, m], [to_a, to_b, _]) = trio(dir.path(), true).await;
    let gone = route(&a);
    a.write_message(&to_b, "one", None).await.unwrap();
    until(&a, &to_b, &[DELIVERED]).await;
    b.endpoint.close().await;
    drop(b);
    a.write_message(&to_b, "two", None).await.unwrap();
    a.write_message(&to_b, "three", None).await.unwrap();
    let both = async {
        loop {
            let d = to_b.clone();
            let s = m.messages().unwrap();
            let count = s.with(move |s| s.held_count(&d)).await.unwrap();
            if count == 2 {
                return;
            }
            sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(Duration::from_secs(40), both).await.unwrap();
    // Being held is not being delivered, and the holder cannot read it.
    let waits = (State::Waiting, Why::Away);
    assert_eq!(states(&a, &to_b).await, [DELIVERED, waits, waits]);
    assert!(m.search_messages(&to_b, "t", 9).await.unwrap().is_empty());
    // This one goes off, the holder restarts, and only then the friend is back.
    a.endpoint.close().await;
    drop(a);
    m.endpoint.close().await;
    drop(m);
    let m = bind(&dir.path().join("m"), ON).await;
    let b = bind(&dir.path().join("b"), ON).await;
    let at = [gone, route(&b), route(&m)];
    meet_b(&b, &at);
    meet_m(&m, &at);
    let arrived = async {
        while texts(&b, &to_a).await != ["one", "two", "three"] {
            sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(Duration::from_secs(20), arrived).await.unwrap();
    timeout(Duration::from_secs(5), async {
        while held(&m, &to_b).await {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    // The friend goes off again. The author hears from the holder that all is well.
    b.endpoint.close().await;
    drop(b);
    let a = bind(&dir.path().join("a"), ON).await;
    meet_a(&a, &at);
    a.leave_with_own(&to_b).await.unwrap();
    until(&a, &to_b, &[DELIVERED; 3]).await;
}

/// Neither a friend, nor a computer nobody told to, nor one that only says so.
#[tokio::test(flavor = "multi_thread")]
async fn only_my_own_computer_that_agreed_holds_or_carries() {
    let dir = tempfile::tempdir().unwrap();
    let ([a, b, m], [to_a, to_b, to_m]) = trio(dir.path(), false).await;
    let key = |d: &String| *d.parse::<EndpointId>().unwrap().as_bytes();
    let holds = || Some(Ask::Holds { to: key(&to_b) });
    assert_eq!(m.answer(&to_a, holds()).await.unwrap(), Answer::Refused);
    m.set_holds_messages(true).await.unwrap();
    assert_eq!(m.answer(&to_a, holds()).await.unwrap(), Answer::Held);
    let to_self = Some(Ask::Holds { to: key(&to_a) });
    assert_eq!(m.answer(&to_a, to_self).await.unwrap(), Answer::Refused);
    // A trusted friend is not one of my own computers.
    let friend = Some(Ask::Holds { to: key(&to_a) });
    assert_eq!(m.answer(&to_b, friend).await.unwrap(), Answer::Refused);

    a.write_message(&to_b, "one", None).await.unwrap();
    until(&a, &to_b, &[DELIVERED]).await;
    let sealed = |text: &str| {
        let content = Content {
            kind: Content::TEXT,
            id: rand::random(),
            at: 1,
            re: None,
            text: text.into(),
            files: None,
            ..Default::default()
        };
        let (to, s) = (to_b.clone(), a.messages().unwrap());
        async move {
            let next = s.with(move |s| {
                let seq = s.write(std::slice::from_ref(&to), &content, now_ms())?;
                s.next(&to, seq - 1, true, store::Which::All)
            });
            let next = next.await.unwrap().unwrap();
            (next.id, next.sealed.unwrap())
        }
    };
    let (id, first) = sealed("two").await;
    let carry = || {
        Some(Ask::Carry {
            from: key(&to_a),
            id,
            sealed: first.clone(),
        })
    };
    // Someone else's computer cannot bring it, nor can one no longer linked.
    let other = "e".repeat(64);
    assert_eq!(b.answer(&other, carry()).await.unwrap(), Answer::Refused);
    b.people.lock().unwrap().split(&to_m).unwrap();
    let alone = b.people.lock().unwrap().device(&to_m).unwrap().0.id.clone();
    let trust = |who: &str| b.people.lock().unwrap().set_tier(who, Tier::Trusted);
    trust(&alone).unwrap();
    assert_eq!(b.answer(&to_m, carry()).await.unwrap(), Answer::Refused);
    b.people.lock().unwrap().link(&to_m, &to_a).unwrap();
    assert_eq!(b.answer(&to_m, carry()).await.unwrap(), Answer::Kept);
    assert_eq!(b.answer(&to_m, carry()).await.unwrap(), Answer::Kept);
    assert_eq!(texts(&b, &to_a).await, ["one", "two"]);
}

/// Every packet between two devices, as a relay would see it.
#[tokio::test(flavor = "multi_thread")]
async fn a_relay_sees_no_text_and_no_names() {
    let dir = tempfile::tempdir().unwrap();
    // Without a network of its own, each can only use the watched channel.
    let a = bind_on(&dir.path().join("a"), ON, true).await;
    let b = bind_on(&dir.path().join("b"), ON, true).await;
    let seen: Arc<Mutex<Vec<u8>>> = Default::default();
    let mut one = a.lab_attach(b.endpoint.id());
    let mut two = b.lab_attach(a.endpoint.id());
    let (into_a, into_b) = (one.inlet(), two.inlet());
    let (s1, s2) = (seen.clone(), seen.clone());
    tokio::spawn(async move {
        while let Some(bundle) = one.next().await {
            s1.lock().unwrap().extend_from_slice(&bundle);
            into_b.received(bundle);
        }
    });
    tokio::spawn(async move {
        while let Some(bundle) = two.next().await {
            s2.lock().unwrap().extend_from_slice(&bundle);
            into_a.received(bundle);
        }
    });
    let at = |n: &Node| format!("{} 9", n.endpoint.id());
    let (to_b, to_a) = (knows(&a, &at(&b)), knows(&b, &at(&a)));
    let text = "xylophone ".repeat(300);
    a.write_message(&to_b, &text, None).await.unwrap();
    until(&a, &to_b, &[DELIVERED]).await;
    b.write_message(&to_a, "quicksilver", None).await.unwrap();
    until(&b, &to_a, &[DELIVERED]).await;
    // A note, and a file with its name, cross the same way.
    b.endpoint
        .set_alpns(vec![NOTE_ALPN.to_vec(), ALPN2.to_vec()]);
    a.write_message(&to_b, "marmalade", None).await.unwrap();
    until(&a, &to_b, &[DELIVERED, NOTED]).await;
    let file = dir.path().join("tambourine.txt");
    std::fs::write(&file, "chrysanthemum ".repeat(300)).unwrap();
    b.trusted.lock().unwrap().push(to_a.clone());
    let share = spawn_blocking(move || list(vec![file]))
        .await
        .unwrap()
        .unwrap();
    let job = a.push(EndpointAddr::new(b.endpoint.id()), share).unwrap();
    let landed = dir.path().join("b/out/tambourine.txt");
    timeout(Duration::from_secs(20), async {
        while !landed.exists() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{:?}", job.snapshot().done));
    let seen = seen.lock().unwrap();
    assert!(
        seen.len() > text.len() + 4000,
        "the packets went another way"
    );
    let lower = seen.to_ascii_lowercase();
    for word in [
        "xylophone",
        "quicksilver",
        "marmalade",
        "tambourine",
        "chrysanthemum",
        "friend",
    ] {
        let found = lower.windows(word.len()).any(|w| w == word.as_bytes());
        assert!(!found, "{word}");
    }
}

/// Off again after it was used: nothing is offered, opened or done, and what
/// was written is still there for the next time.
#[tokio::test(flavor = "multi_thread")]
async fn turned_off_again_it_does_nothing_and_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, to_a) = pair(dir.path(), ON, ON).await;
    b.endpoint.close().await;
    a.write_message(&to_b, "kept", None).await.unwrap();
    a.endpoint.close().await;
    drop((a, b));
    sleep(Duration::from_millis(300)).await;
    let store = dir.path().join("a/store");
    let files = || {
        let mut all: Vec<_> = (std::fs::read_dir(&store).unwrap())
            .map(|f| f.unwrap())
            .filter(|f| f.file_name().to_string_lossy().starts_with("message"))
            .map(|f| (f.file_name(), std::fs::read(f.path()).unwrap()))
            .collect();
        all.sort();
        all
    };
    let before = files();
    let a = bind(&dir.path().join("a"), Modules::NONE).await;
    let b = bind(&dir.path().join("b"), ON).await;
    knows(&a, &route(&b));
    knows(&b, &route(&a));
    assert!(a.messages.is_none() && a.messages_changed().is_none());
    assert!(!a.may(&to_b, people::What::Message));
    assert!(a.write_message(&to_b, "no", None).await.is_err());
    b.write_message(&to_a, "hi", None).await.unwrap();
    until(&b, &to_a, &[NOTED]).await;
    assert!(texts(&b, &to_a).await.len() == 1, "nothing was sent");
    assert!(files() == before, "the messages were touched");
    a.endpoint.close().await;
    drop(a);
    let a = bind(&dir.path().join("a"), ON).await;
    knows(&a, &route(&b));
    until(&a, &to_b, &[DELIVERED]).await;
}

/// `route` as the window knows where a device is.
fn at(route: &str) -> EndpointAddr {
    let (key, port) = route.split_once(' ').unwrap();
    let at = ([127, 0, 0, 1], port.parse().unwrap()).into();
    EndpointAddr::new(key.parse().unwrap()).with_ip_addr(at)
}
async fn soon(what: &str, mut done: impl AsyncFnMut() -> bool) {
    let wait = timeout(Duration::from_secs(20), async {
        while !done().await {
            sleep(Duration::from_millis(10)).await;
        }
    });
    assert!(wait.await.is_ok(), "{what}");
}
const JPEG: [u8; 6] = [0xff, 0xd8, 0xff, 0xe0, 1, 2];

/// Files in a thread are an ordinary transfer: nothing lands before a yes, it
/// is the same bytes, and the message only says which transfer it is.
#[tokio::test(flavor = "multi_thread")]
async fn files_come_with_a_message_and_only_after_a_yes() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, to_a) = pair(dir.path(), ON, ON).await;
    let file = dir.path().join("plan.txt");
    std::fs::write(&file, "the plan ".repeat(50_000)).unwrap();
    let send = async |text: &str| {
        let share = list(vec![file.clone()]).unwrap();
        a.write_files(&to_b, vec![at(&route(&b))], share, text, None, JPEG.into())
            .await
    };
    assert!(send(&"x".repeat(Extra::MESSAGE + 1)).await.is_err());
    assert!(a.jobs.lock().unwrap().is_empty(), "refused before anything");
    send("have a look").await.unwrap();
    until(&a, &to_b, &[DELIVERED]).await;
    let got = b.message_thread(&to_a, None, 9).await.unwrap().remove(0);
    let files = got.files.unwrap();
    assert_eq!(
        (got.text.as_str(), got.kind),
        ("have a look", Content::FILES)
    );
    assert_eq!((files.name.as_str(), files.count), ("plan.txt", 1));
    assert_eq!(files.preview, JPEG);
    assert_eq!(files.to, *b.endpoint.id().as_bytes());
    let id = format!("in-{to_a}-{}", blake3::Hash::from(files.transfer));
    let state = |n: &Node, id: &str| {
        let jobs = n.jobs.lock().unwrap();
        jobs.get(id).map(|j| j.snapshot().state).unwrap_or_default()
    };
    soon("asks first", async || state(&b, &id) == "Request").await;
    let landed = dir.path().join("b/out/plan.txt");
    assert!(!landed.exists());
    b.jobs.lock().unwrap()[&id].accept(None);
    soon("arrives", async || state(&b, &id) == "Complete").await;
    assert_eq!(hash(&landed).unwrap(), hash(&file).unwrap());
    // Both sides find it in their history under the id in the message.
    let transfer = blake3::Hash::from(files.transfer).to_string();
    soon("ends on both", async || {
        [&a, &b]
            .iter()
            .all(|n| n.history().iter().any(|p| p.transfer == transfer))
    })
    .await;
    // Only for people who may be written to.
    a.people
        .lock()
        .unwrap()
        .set_tier(&to_b, Tier::Known)
        .unwrap();
    assert!(send("no").await.is_err() && a.files_device(&to_b).is_err());
}

/// The offer carries the words too, so a device without messages gets the
/// files once and no note beside them.
#[tokio::test(flavor = "multi_thread")]
async fn files_to_a_device_without_messages_are_an_ordinary_offer() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, _) = pair(dir.path(), ON, Modules::NONE).await;
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "a").unwrap();
    let share = list(vec![file]).unwrap();
    a.write_files(&to_b, vec![at(&route(&b))], share, "see this", None, vec![])
        .await
        .unwrap();
    a.write_message(&to_b, "and this", None).await.unwrap();
    until(&a, &to_b, &[NOTED, NOTED]).await;
    soon("offered", async || {
        let jobs = b.jobs.lock().unwrap();
        jobs.values().any(|j| j.snapshot().message == "see this")
    })
    .await;
    let notes: Vec<_> = b.history().into_iter().map(|p| p.message).collect();
    assert_eq!(notes, ["and this"]);
}

/// Neither is said unless it was turned on for that very person.
#[tokio::test(flavor = "multi_thread")]
async fn reading_and_typing_are_told_only_to_those_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, to_a) = pair(dir.path(), ON, ON).await;
    let seen = async |n: &Node| n.messages_overview().await.unwrap().unwrap();
    a.write_message(&to_b, "one", None).await.unwrap();
    until(&a, &to_b, &[DELIVERED]).await;
    assert_eq!(seen(&b).await.unread, [(to_a.clone(), 1)].into());
    b.typing_to(&to_a).await.unwrap();
    b.read_messages(&to_a, i64::MAX).await.unwrap();
    assert!(seen(&b).await.unread.is_empty());
    sleep(Duration::from_millis(500)).await;
    assert_eq!(states(&a, &to_b).await, [DELIVERED]);
    assert!(seen(&a).await.typing.is_empty());

    let choose = |action: people::Action| b.people.lock().unwrap().apply(action).unwrap();
    let person = to_a.clone();
    choose(people::Action::Receipts { person, on: true });
    let person = to_a.clone();
    choose(people::Action::Typing { person, on: true });
    a.write_message(&to_b, "two", None).await.unwrap();
    until(&a, &to_b, &[DELIVERED; 2]).await;
    b.typing_to(&to_a).await.unwrap();
    soon("typing shows", async || {
        seen(&a).await.typing == [to_b.clone()]
    })
    .await;
    b.read_messages(&to_a, i64::MAX).await.unwrap();
    // The first was read before, and stays untold.
    until(&a, &to_b, &[DELIVERED, (State::Read, Why::Away)]).await;
    // What is written ends the writing.
    b.write_message(&to_a, "three", None).await.unwrap();
    soon("typing ends", async || seen(&a).await.typing.is_empty()).await;
}

/// Read while the author was away, so it hears later. Turned off meanwhile,
/// it never does.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_read_is_told_when_the_author_is_back() {
    for still in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (a, b, to_b, to_a) = pair(dir.path(), ON, ON).await;
        a.write_message(&to_b, "one", None).await.unwrap();
        until(&a, &to_b, &[DELIVERED]).await;
        let old = route(&a);
        a.endpoint.close().await;
        drop(a);
        let _gone = vacate(&old);
        let set = |on| {
            let person = to_a.clone();
            let action = people::Action::Receipts { person, on };
            b.people.lock().unwrap().apply(action).unwrap();
        };
        set(true);
        b.read_messages(&to_a, i64::MAX).await.unwrap();
        sleep(Duration::from_millis(300)).await;
        set(still);
        let a = bind(&dir.path().join("a"), ON).await;
        knows(&a, &route(&b));
        knows(&b, &route(&a));
        if still {
            until(&a, &to_b, &[(State::Read, Why::Away)]).await;
        }
        soon("nothing is left to tell", async || {
            let m = b.messages().unwrap();
            m.with(|s| s.waiting(9)).await.unwrap().is_empty()
        })
        .await;
        if !still {
            assert_eq!(states(&a, &to_b).await, [DELIVERED]);
        }
    }
}

/// How long a picture takes from sending to being there, on this computer.
/// Not a gate: it depends on what else the computer does.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "measures, run by itself with --release"]
async fn how_fast_a_preview_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, to_b, to_a) = pair(dir.path(), ON, ON).await;
    let mut changed = b.messages_changed().unwrap();
    let mut took = vec![];
    for n in 0..21 {
        let file = dir.path().join(format!("{n}.jpg"));
        std::fs::write(&file, vec![n; 3 << 20]).unwrap();
        let mut preview = vec![0; msg::Files::PREVIEW];
        preview[..JPEG.len()].copy_from_slice(&JPEG);
        let begun = Instant::now();
        let share = list(vec![file]).unwrap();
        a.write_files(&to_b, vec![at(&route(&b))], share, "", None, preview)
            .await
            .unwrap();
        while b.message_thread(&to_a, None, 99).await.unwrap().len() <= n as usize {
            changed.changed().await.unwrap();
        }
        took.push(begun.elapsed());
    }
    took.sort();
    eprintln!(
        "preview there after {:?}, at worst {:?}",
        took[10], took[20]
    );
}

/// The other process in the tests below. It takes its part from the
/// environment, and does nothing when run by hand.
#[tokio::test(flavor = "multi_thread")]
async fn child() {
    let Ok(dir) = std::env::var("BLOOP_TEST_CHILD") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let node = bind(&dir, ON).await;
    let peer = std::env::var("BLOOP_TEST_PEER").unwrap();
    let to = knows(&node, &peer);
    if std::env::var("BLOOP_TEST_WRITES").is_ok() {
        // Write what is not on disk yet, as a person who looks would.
        let there = texts(&node, &to).await;
        for t in ["one", "two", "three"] {
            if !there.contains(&t.to_owned()) {
                node.write_message(&to, t, None).await.unwrap();
            }
        }
        let mut shown = Instant::now();
        let done = timeout(Duration::from_secs(40), async {
            while states(&node, &to).await != [DELIVERED; 3] {
                if shown.elapsed() > SHOWN {
                    knows(&node, &peer);
                    shown = Instant::now();
                }
                sleep(Duration::from_millis(20)).await;
            }
        });
        if done.await.is_err() {
            panic!("{:?}", states(&node, &to).await);
        }
    } else {
        std::fs::write(dir.join("route.new"), route(&node)).unwrap();
        std::fs::rename(dir.join("route.new"), dir.join("route")).unwrap();
        // Until the parent has seen everything arrive, or is gone itself.
        let done = timeout(Duration::from_secs(80), async {
            while dir.exists() && !dir.join("done").exists() {
                sleep(Duration::from_millis(10)).await;
            }
        });
        done.await.expect("nobody said that all is done");
    }
    node.endpoint.close().await;
}
/// A child that ends when nobody waits for it any more. Otherwise one step that
/// fails would leave the others, and the whole test run, waiting for good.
struct Reap(std::process::Child);
impl Drop for Reap {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
/// Run [`child`] in its own process. Returns whether it was killed at `die`.
async fn run(dir: &Path, peer: &str, writes: bool, die: usize) -> bool {
    let log = dir.join("said");
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["message::tests::child", "--exact", "--nocapture"])
        .env("BLOOP_TEST_CHILD", dir)
        .env("BLOOP_TEST_PEER", peer)
        .env(DIE, die.to_string())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&log).unwrap());
    if writes {
        c.env("BLOOP_TEST_WRITES", "1");
    }
    let mut child = Reap(c.spawn().unwrap());
    let ended = timeout(Duration::from_secs(90), async {
        loop {
            if let Some(status) = child.0.try_wait().unwrap() {
                return status;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    let said = std::fs::read(&log).unwrap_or_default();
    let said = String::from_utf8_lossy(&said);
    let Ok(status) = ended else {
        panic!("step {die}: the child never ended: {said}");
    };
    if status.success() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(libc::SIGKILL), "step {die}: {said}");
    }
    assert!(die > 0, "failed by itself: {said}");
    true
}
/// Do `one` for steps 1, 2, 3 and so on, a few at a time, until a run gets
/// through without reaching its step. How many steps there were.
async fn every_step<F: Future<Output = bool> + Send + 'static>(one: impl Fn(usize) -> F) -> usize {
    let t = Instant::now();
    let mut from = 1;
    loop {
        let mut runs: tokio::task::JoinSet<_> = (from..from + 8).map(&one).collect();
        let mut killed = 0;
        // Whichever ends first, so that a failure is said at once.
        while let Some(r) = runs.join_next().await {
            killed += usize::from(r.unwrap());
        }
        if killed < 8 {
            eprintln!("{:?}", t.elapsed());
            return from - 1 + killed;
        }
        from += 8;
    }
}

/// A step that fails must end the test, not leave it waiting for its child.
#[test]
fn a_child_ends_with_the_test_that_started_it() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().to_owned();
    let peer = format!("{} 9", SecretKey::generate().public());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let to = at.clone();
    rt.spawn(async move { run(&to, &peer, false, 0).await });
    let begun = std::time::Instant::now();
    while !at.join("route").exists() {
        assert!(begun.elapsed() < Duration::from_secs(30), "no child");
        std::thread::sleep(Duration::from_millis(20));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(rt);
        let _ = tx.send(());
    });
    let ended = rx.recv_timeout(Duration::from_secs(10));
    // Never leave one behind.
    std::fs::write(at.join("done"), "").unwrap();
    assert!(ended.is_ok(), "still waiting for the child");
}

#[tokio::test(flavor = "multi_thread")]
async fn killing_the_sender_at_any_step_loses_and_repeats_nothing() {
    let steps = every_step(|n| async move {
        let dir = tempfile::tempdir().unwrap();
        let b = bind(&dir.path().join("b"), ON).await;
        // Who the child is, before it runs.
        let child = dir.path().join("a");
        let a = bind(&child, Modules::NONE).await;
        let to_a = knows(&b, &route(&a));
        a.endpoint.close().await;
        drop(a);
        let at_b = route(&b);
        let killed = run(&child, &at_b, true, n).await;
        if killed {
            assert!(!run(&child, &at_b, true, 0).await);
        }
        assert_eq!(texts(&b, &to_a).await, ["one", "two", "three"], "step {n}");
        killed
    })
    .await;
    eprintln!("sender killed at {steps} steps");
    assert!(steps >= 20, "{steps}");
}

#[tokio::test(flavor = "multi_thread")]
async fn killing_the_receiver_at_any_step_loses_and_repeats_nothing() {
    let steps = every_step(|n| async move {
        let dir = tempfile::tempdir().unwrap();
        let a = bind(&dir.path().join("a"), ON).await;
        let child = dir.path().join("b");
        let b = bind(&child, Modules::NONE).await;
        let at_b = route(&b);
        let to_b = knows(&a, &at_b);
        b.endpoint.close().await;
        drop(b);
        let _gone = vacate(&at_b);
        let at_a = route(&a);
        let (dir2, peer) = (child.clone(), at_a.clone());
        let lives = tokio::spawn(async move {
            let killed = run(&dir2, &peer, false, n).await;
            if killed {
                let at = std::fs::read_to_string(dir2.join("route")).unwrap_or_default();
                let _gone = vacate(&at);
                let _ = std::fs::remove_file(dir2.join("route"));
                assert!(!run(&dir2, &peer, false, 0).await);
            }
            killed
        });
        for t in ["one", "two", "three"] {
            a.write_message(&to_b, t, None).await.unwrap();
        }
        // Follow the child to its new port, as local discovery would.
        let (mut last, mut shown) = (String::new(), Instant::now());
        let done = timeout(Duration::from_secs(40), async {
            while states(&a, &to_b).await != [DELIVERED; 3] {
                if let Ok(now) = std::fs::read_to_string(child.join("route"))
                    && now != last
                {
                    knows(&a, &now);
                    (last, shown) = (now, Instant::now());
                } else if !last.is_empty() && shown.elapsed() > SHOWN {
                    knows(&a, &last);
                    shown = Instant::now();
                }
                sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        std::fs::write(child.join("done"), "").unwrap();
        if done.is_err() {
            panic!("step {n}: {:?}", states(&a, &to_b).await);
        }
        let killed = lives.await.unwrap();
        let b = bind(&child, ON).await;
        let to_a = knows(&b, &at_a);
        assert_eq!(texts(&b, &to_a).await, ["one", "two", "three"], "step {n}");
        killed
    })
    .await;
    eprintln!("receiver killed at {steps} steps");
    assert!(steps >= 10, "{steps}");
}

/// A Mac app may open 256 files, and each endpoint is five of them. In a process
/// of its own, because the tests beside this one open files too.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn calling_many_old_addresses_opens_few_files_and_still_gets_through() {
    const ALONE: &str = "BLOOP_TEST_FILES";
    if std::env::var(ALONE).is_err() {
        let name =
            "message::tests::calling_many_old_addresses_opens_few_files_and_still_gets_through";
        let ran = Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--nocapture"])
            .env(ALONE, "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ran.stderr);
        assert!(ran.status.success(), "{said}");
        assert!(
            said.contains("open files at most"),
            "it did not run: {said}"
        );
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let a = bind(&dir.path().join("a"), ON).await;
    let b = bind(&dir.path().join("b"), ON).await;
    let there = route(&b).split_once(' ').unwrap().1.parse().unwrap();
    // Eight devices at once, each called on its saved and on its fresh route.
    let mut calls = tokio::task::JoinSet::new();
    for n in 0..16 {
        let (a, id) = (a.clone(), b.endpoint.id());
        calls.spawn(async move {
            let last = n == 15;
            let id = if last {
                id
            } else {
                SecretKey::generate().public()
            };
            let mut to = EndpointAddr::new(id);
            for port in 1..=5 {
                to = to.with_ip_addr(([127, 0, 0, 1], port).into());
            }
            to = to.with_ip_addr(([127, 0, 0, 1], if last { there } else { 6 }).into());
            (last, a.reach_apart(to, vec![]).await)
        });
    }
    let (mut most, mut reached) = (0, false);
    // As long as `dial` gives a device.
    let done = timeout(Duration::from_secs(25), async {
        while !reached {
            tokio::select! {
                Some(call) = calls.join_next() => {
                    let (last, c) = call.unwrap();
                    reached = last && c.is_some();
                    assert!(last == c.is_some(), "the wrong device answered");
                }
                _ = sleep(Duration::from_millis(20)) => {}
            }
            most = most.max(std::fs::read_dir("/dev/fd").unwrap().count());
        }
    });
    let done = done.await;
    eprintln!("{most} open files at most");
    assert!(done.is_ok(), "the device that is there was not reached");
    assert!(most <= 170, "{most} open files");
}

/// Only a friend may ask to be rung, only at a browser's own service, and only
/// once this computer's person turned it on.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_asks_to_be_rung_and_is_told_no_until_that_is_on() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _b, to_b, _) = pair(dir.path(), ON, ON).await;
    let push = |endpoint: &str| msg::Push {
        endpoint: endpoint.into(),
        public: vec![4; 65],
        private: [1; 32],
    };
    let wake = |push| Some(Ask::Wake { push });
    let good = || wake(Some(push("https://web.push.apple.com/x")));
    assert_eq!(a.answer(&to_b, good()).await.unwrap(), Answer::Refused);
    a.set_rings_phones(true).await.unwrap();
    assert!(a.messages_overview().await.unwrap().unwrap().rings);
    let stranger = "e".repeat(64);
    assert_eq!(a.answer(&stranger, good()).await.unwrap(), Answer::Refused);
    let inside = wake(Some(push("https://192.168.1.1/x")));
    assert_eq!(a.answer(&to_b, inside).await.unwrap(), Answer::Refused);
    assert_eq!(a.answer(&to_b, good()).await.unwrap(), Answer::Kept);
    a.write_message(&to_b, "hi", None).await.unwrap();
    let asked = |d: String| (a.messages().unwrap()).with(move |s| s.ring(&d, now_ms()));
    until(&a, &to_b, &[DELIVERED]).await;
    // It was there, so there was nothing to ring for.
    assert!(asked(to_b.clone()).await.unwrap().is_none());
    assert_eq!(a.answer(&to_b, wake(None)).await.unwrap(), Answer::Kept);
}
