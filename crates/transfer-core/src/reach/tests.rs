//! One device asking another, over a real connection.
mod far;
mod seen;
mod whole;
mod work;

use super::*;
use crate::people::{Kind, Tier};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::endpoint::{RecvStream, SendStream};
use ring::{rand::SystemRandom, signature as sign};
use serde_json::Value;
use sign::KeyPair as _;
use std::path::Path;

const ON: Modules = Modules {
    reach: true,
    ..Modules::NONE
};
pub(super) const HOUR: Duration = Duration::from_secs(3600);
const PAGE: &str = "https://192.168.1.20:8443";

pub(super) async fn bind(dir: &Path, modules: Modules) -> Arc<Node> {
    bind_behind(false, dir, modules).await
}
/// `wall`: its network keeps it apart from others.
pub(super) async fn bind_behind(wall: bool, dir: &Path, modules: Modules) -> Arc<Node> {
    let flow = lab::Flow {
        alone: true,
        wall,
        ..Default::default()
    };
    (Node::bind_lab_with(dir.join("store"), dir.join("out"), flow, modules).await)
        .unwrap()
        .0
}
/// A computer with Reach on, and a phone of the same person.
pub(super) struct Two {
    dir: tempfile::TempDir,
    pub host: Arc<Node>,
    pub reach: Arc<Reach>,
    phone: Arc<Node>,
    pub me: String,
}
impl Two {
    pub async fn new() -> Two {
        Two::behind(false).await
    }
    pub async fn behind(wall: bool) -> Two {
        let dir = tempfile::tempdir().unwrap();
        let host = bind_behind(wall, &dir.path().join("host"), ON).await;
        let phone = bind(&dir.path().join("phone"), Modules::NONE).await;
        let me = phone.endpoint.id().to_string();
        {
            let mut people = host.people.lock().unwrap();
            people.pair(&me, "Phone", Kind::Phone);
            people.set_tier(&me, Tier::Own).unwrap();
        }
        let reach = Reach::new(&host.endpoint.id(), host.store.clone(), None);
        host.set_reach(reach.clone());
        fs::create_dir(dir.path().join("work")).unwrap();
        Two {
            dir,
            host,
            reach,
            phone,
            me,
        }
    }
    pub fn work(&self) -> PathBuf {
        self.dir.path().join("work").canonicalize().unwrap()
    }
    pub async fn call(&self) -> Connection {
        dial(&self.phone, &self.host).await.unwrap()
    }
    pub async fn allow(&self, may: May, lasts: Duration) -> Result<()> {
        let (reach, me) = (self.reach.clone(), self.me.clone());
        spawn_blocking(move || {
            // As in the app, on a thread of its own.
            reach.allow(&me, may, lasts)
        })
        .await?
    }
}
async fn dial(from: &Node, to: &Node) -> Result<Connection> {
    let sockets = to.endpoint.bound_sockets();
    let port = sockets.iter().find(|a| a.is_ipv4()).unwrap().port();
    let at = EndpointAddr::new(to.endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into());
    let asked = from.endpoint.connect(at, protocol::REACH_ALPN);
    Ok(timeout(Duration::from_secs(10), asked).await??)
}
pub(super) async fn open(c: &Connection, ask: &Ask) -> (SendStream, RecvStream) {
    let (mut s, r) = c.open_bi().await.unwrap();
    wire::put(&mut s, ask).await.unwrap();
    (s, r)
}
async fn next(r: &mut RecvStream) -> Answer {
    let frame = timeout(Duration::from_secs(15), wire::take(r)).await;
    frame.expect("an answer in time").unwrap().unwrap()
}
pub(super) async fn ask(c: &Connection, a: Ask) -> Answer {
    next(&mut open(c, &a).await.1).await
}
pub(super) fn no(why: &str) -> Answer {
    Answer::no(why)
}
pub(super) async fn leases(c: &Connection) -> Vec<wire::Lease> {
    match ask(c, Ask::Hello).await {
        Answer::Allowed { leases, .. } => leases,
        other => panic!("{other:?}"),
    }
}
/// What `hello` says once `fits` agrees.
pub(super) async fn hears(r: &mut RecvStream, fits: impl Fn(&Answer) -> bool) -> Answer {
    loop {
        let a = next(r).await;
        if fits(&a) {
            return a;
        }
        assert!(!matches!(a, Answer::No { .. }), "{a:?}");
    }
}

/// The page's key, as WebCrypto makes one.
pub(super) struct Page(sign::EcdsaKeyPair);
impl Page {
    pub fn new() -> Page {
        let (form, random) = (&sign::ECDSA_P256_SHA256_FIXED_SIGNING, SystemRandom::new());
        let saved = sign::EcdsaKeyPair::generate_pkcs8(form, &random).unwrap();
        Page(sign::EcdsaKeyPair::from_pkcs8(form, saved.as_ref(), &random).unwrap())
    }
    pub fn key(&self) -> Key {
        Key {
            kind: "web-crypto".into(),
            id: URL_SAFE_NO_PAD.encode(b"page"),
            point: URL_SAFE_NO_PAD.encode(self.0.public_key()),
            origin: PAGE.into(),
        }
    }
    #[cfg(unix)]
    fn sign(&self, card: &Value) -> Value {
        let card: policy::ActionCard = serde_json::from_value(card.clone()).unwrap();
        self.sign_card(&card)
    }
    pub fn sign_card(&self, card: &impl policy::Signable) -> Value {
        let bytes = Approval::web_crypto_bytes(card, PAGE);
        let signature = self.0.sign(&SystemRandom::new(), &bytes).unwrap();
        serde_json::to_value(Approval::WebCrypto {
            id: b"page".to_vec(),
            origin: PAGE.into(),
            signature: signature.as_ref().to_vec(),
        })
        .unwrap()
    }
}

#[tokio::test]
async fn while_reach_is_off_nothing_answers_and_nothing_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let host = bind(&dir.path().join("host"), Modules::NONE).await;
    let phone = bind(&dir.path().join("phone"), Modules::NONE).await;
    assert!(dial(&phone, &host).await.is_err());
    assert!(host.reach.borrow().is_none());
    assert!(!host.store.join(RECORD).exists());
}

#[tokio::test]
async fn on_allows_nobody_anything_and_starts_nothing() {
    let t = Two::new().await;
    let c = t.call().await;
    assert_eq!(leases(&c).await, []);
    let lease = "00".repeat(16);
    let look = Ask::Look {
        lease: lease.clone(),
    };
    assert_eq!(ask(&c, look).await, no("no-lease"));
    let run = Ask::Propose {
        lease,
        words: vec!["ls".into()],
        folder: "/".into(),
    };
    assert_eq!(ask(&c, run).await, no("no-lease"));
    // No session, no reader of numbers, and not even the log.
    assert!(t.reach.desk.lock().unwrap().is_none());
    assert!(t.reach.kill.lock().unwrap().is_none());
    assert_eq!(t.reach.looks.available_permits(), LOOKS);
    assert!(!t.host.store.join(RECORD).exists());
    assert_eq!(t.reach.overview(), Overview::default());
}

#[tokio::test]
async fn only_the_persons_own_devices_are_answered() {
    let t = Two::new().await;
    t.allow(May::Look, HOUR).await.unwrap();
    let c = t.call().await;
    let (_s, mut hello) = open(&c, &Ask::Hello).await;
    hears(&mut hello, |_| true).await;
    // A friend is trusted with files, and with nothing here.
    let tier = |tier| (t.host.people.lock().unwrap().set_tier(&t.me, tier)).unwrap();
    tier(Tier::Trusted);
    t.reach.keep_only(|d| t.host.people.lock().unwrap().own(d));
    assert_eq!(next(&mut hello).await, no("not-yours"));
    assert_eq!(ask(&c, Ask::Hello).await, no("not-yours"));
    assert!(t.reach.overview().devices.is_empty());
    // Being trusted again brings nothing back.
    tier(Tier::Own);
    assert_eq!(leases(&c).await, []);
    t.host.blocked.lock().unwrap().push(t.me.clone());
    assert_eq!(ask(&c, Ask::Hello).await, no("not-yours"));
}

#[tokio::test]
async fn level_0_sees_how_the_computer_does_and_can_do_nothing() {
    let t = Two::new().await;
    t.allow(May::Look, HOUR).await.unwrap();
    let c = t.call().await;
    let lease = leases(&c).await.remove(0);
    assert_eq!((lease.may.as_str(), lease.folders.len()), ("look", 0));
    let id = lease.id;
    let (s, mut look) = open(&c, &Ask::Look { lease: id.clone() }).await;
    for _ in 0..2 {
        let Answer::Pulse(p) = next(&mut look).await else {
            panic!()
        };
        assert!(p.memory[1] > 0 && !p.busy.is_empty() && p.windows.is_none());
    }
    // Every other request is refused by the level itself.
    let run = |words: &[&str]| Ask::Propose {
        lease: id.clone(),
        words: words.iter().map(|w| w.to_string()).collect(),
        folder: t.work().to_str().unwrap().into(),
    };
    assert_eq!(ask(&c, run(&["ls"])).await, no("wrong-level"));
    let watch = Ask::Watch {
        lease: id.clone(),
        path: "/etc/hosts".into(),
    };
    assert_eq!(ask(&c, watch).await, no("wrong-level"));
    let forged = Ask::Run {
        lease: id.clone(),
        card: Value::Null,
        approval: Value::Null,
        rules: Rules::default(),
    };
    assert_eq!(ask(&c, forged).await, no("wrong-level"));
    let offer = Ask::Offer {
        key: Page::new().key(),
    };
    assert_eq!(ask(&c, offer).await, no("no-lease"));
    // Not looking any more ends the reading.
    drop((s, look));
    for _ in 0..100 {
        if t.reach.looks.available_permits() == LOOKS {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(t.reach.looks.available_permits(), LOOKS);
    // The record has the look and every refusal.
    let log = policy::audit::read(&t.reach.record()).unwrap();
    let count = |f: fn(&policy::audit::Event) -> bool| log.iter().filter(|e| f(&e.event)).count();
    use policy::audit::Event::*;
    assert_eq!(count(|e| matches!(e, Observed { .. })), 1);
    assert_eq!(count(|e| matches!(e, Refused { .. })), 3);
    assert_eq!(count(|e| matches!(e, Running { .. })), 0);
}

#[tokio::test]
async fn a_device_that_is_removed_while_it_looks_sees_nothing_more() {
    let t = Two::new().await;
    t.allow(May::Look, HOUR).await.unwrap();
    let c = t.call().await;
    let lease = leases(&c).await.remove(0).id;
    let (_s, mut look) = open(&c, &Ask::Look { lease }).await;
    assert!(matches!(next(&mut look).await, Answer::Pulse(_)));
    t.reach.end(&t.me).unwrap();
    assert_eq!(next(&mut look).await, no("revoked"));
}

#[test]
fn a_key_counts_only_from_a_page_where_it_belongs() {
    let key = |kind: &str, origin: &str| Key {
        kind: kind.into(),
        origin: origin.into(),
        ..Page::new().key()
    };
    for (kind, origin, want) in [
        ("web-crypto", PAGE, None),
        ("web-crypto", "https://studio.local:8443", None),
        ("passkey", "https://subasio-api.github.io", None),
        // Plain http, also where a browser calls it secure.
        (
            "web-crypto",
            "http://192.168.1.20:8443",
            Some(Denied::InsecureOrigin),
        ),
        ("passkey", "http://localhost", Some(Denied::InsecureOrigin)),
        // A page on the internet has passkeys.
        (
            "web-crypto",
            "https://subasio-api.github.io",
            Some(Denied::WrongOrigin),
        ),
        ("web-crypto", "https://8.8.8.8", Some(Denied::WrongOrigin)),
        (
            "web-crypto",
            "https://192.168.1.20.evil.com",
            Some(Denied::WrongOrigin),
        ),
        ("passkey", PAGE, Some(Denied::WrongOrigin)),
        ("password", PAGE, Some(Denied::BadGrant)),
    ] {
        assert_eq!(check_key(&key(kind, origin)).err(), want, "{kind} {origin}");
    }
    let short = Key {
        point: "BAAA".into(),
        ..Page::new().key()
    };
    assert_eq!(check_key(&short).err(), Some(Denied::BadGrant));
}

#[test]
fn a_program_is_found_only_where_the_system_keeps_them() {
    let sort = find_program("sort").unwrap();
    assert!(Path::new(&sort).is_absolute(), "{sort}");
    for none in [
        "",
        ".",
        "..",
        "./sort",
        "../bin/sort",
        "bin/sort",
        "no-such-program",
    ] {
        assert_eq!(find_program(none), None, "{none}");
    }
    assert_eq!(find_program(&sort), Some(sort));
}

/// Only the crate `screen` can, and only `glass.rs` gives it a touch.
#[test]
fn nothing_here_can_capture_the_screen_or_make_input() {
    let others = [
        include_str!("mod.rs"),
        include_str!("board.rs"),
        include_str!("pulse.rs"),
        include_str!("rules.rs"),
        include_str!("pilot/mod.rs"),
        include_str!("pilot/mcp.rs"),
        include_str!("pilot/line.rs"),
    ];
    assert!(!others.concat().contains("show::touch"));
    let glass = include_str!("glass.rs");
    assert_eq!(glass.matches("show::touch(").count(), 1);
    assert_eq!(glass.matches("session.input()").count(), 1);
    // An agent's touch has one way there, and a signature is on it.
    assert_eq!(others.concat().matches("signed_touch(").count(), 1);
    assert_eq!(others.concat().matches("touch_signed(").count(), 1);
    assert!(!others.concat().contains("session.input()"));
    let all = [
        include_str!("mod.rs"),
        include_str!("board.rs"),
        include_str!("pulse.rs"),
        include_str!("rules.rs"),
        include_str!("glass.rs"),
        include_str!("pilot/mod.rs"),
        include_str!("pilot/mcp.rs"),
        include_str!("pilot/line.rs"),
        include_str!("../../Cargo.toml"),
        include_str!("../../../../src-tauri/src/main.rs"),
        include_str!("../../../../src-tauri/src/reach.rs"),
        include_str!("../../../../src-tauri/Cargo.toml"),
    ]
    .concat();
    for call in [
        "CGEventPost",
        "CGEventTap",
        "CGDisplayStream",
        "CGWindowListCreateImage",
        "ScreenCaptureKit",
        "SendInput",
        "SetWindowsHook",
        "BitBlt",
        "enigo",
        "rdev",
        "scrap",
    ] {
        assert!(!all.contains(call), "{call}");
    }
}

#[cfg(unix)]
mod commands {
    use super::*;

    async fn propose(t: &Two, c: &Connection, lease: &str, words: &[&str]) -> Answer {
        let folder = t.work().to_str().unwrap().into();
        let words = words.iter().map(|w| w.to_string()).collect();
        let lease = lease.into();
        ask(
            c,
            Ask::Propose {
                lease,
                words,
                folder,
            },
        )
        .await
    }
    /// Allowed to run commands, with a page whose key the person accepted.
    async fn ready(t: &Two) -> (Connection, String, Page) {
        t.allow(May::Run(t.work()), HOUR).await.unwrap();
        let (c, page) = (t.call().await, Page::new());
        let lease = leases(&c).await.remove(0).id;
        assert_eq!(ask(&c, Ask::Offer { key: page.key() }).await, Answer::Done);
        t.reach.answer_offer(&t.me, &page.key().id, true).unwrap();
        (c, lease, page)
    }
    async fn start(t: &Two, c: &Connection, lease: &str, page: &Page, sh: &str) -> String {
        start_with(t, c, lease, page, sh, Rules::default()).await
    }
    async fn start_with(
        t: &Two,
        c: &Connection,
        lease: &str,
        page: &Page,
        sh: &str,
        rules: Rules,
    ) -> String {
        let Answer::Card { card } = propose(t, c, lease, &["sh", "-c", sh]).await else {
            panic!()
        };
        let approval = page.sign(&card);
        let lease = lease.into();
        match ask(
            c,
            Ask::Run {
                lease,
                card,
                approval,
                rules,
            },
        )
        .await
        {
            Answer::Started { run } => run,
            other => panic!("{other:?}"),
        }
    }
    /// Reads until the program is over: all of its text and how it ended.
    async fn read(c: &Connection, run: &str) -> (String, wire::Run) {
        let follow = Ask::Follow {
            run: run.into(),
            from: 0,
        };
        let (_s, mut r) = open(c, &follow).await;
        let mut all = String::new();
        loop {
            match next(&mut r).await {
                Answer::Output { text, run, .. } => {
                    all += &text;
                    if run.state != board::RUNNING && text.is_empty() || run.state == "ended" {
                        return (all, run);
                    }
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn a_command_runs_once_a_person_signed_exactly_it() {
        let t = Two::new().await;
        t.allow(May::Run(t.work()), HOUR).await.unwrap();
        let (c, page) = (t.call().await, Page::new());
        let lease = leases(&c).await.remove(0).id;
        let sh = "pwd; echo \"$0 $1\"; exit 7";
        let words = ["sh", "-c", sh, "ünï", "$(id)"];
        let Answer::Card { card } = propose(&t, &c, &lease, &words).await else {
            panic!()
        };
        // The card says which file it is, and nothing was run for it.
        assert_eq!(
            card["program"],
            Path::new("/bin/sh")
                .canonicalize()
                .unwrap()
                .to_str()
                .unwrap()
        );
        assert!(t.reach.overview().devices[0].runs.is_empty());
        let run = |card: &Value, approval: Value| Ask::Run {
            lease: lease.clone(),
            card: card.clone(),
            approval,
            rules: Rules::default(),
        };
        // A key nobody at the computer accepted is worth nothing.
        assert_eq!(
            ask(&c, run(&card, page.sign(&card))).await,
            no("unknown-key")
        );
        assert_eq!(ask(&c, Ask::Offer { key: page.key() }).await, Answer::Done);
        assert_eq!(
            ask(&c, run(&card, page.sign(&card))).await,
            no("unknown-key")
        );
        assert!(t.reach.answer_offer(&t.me, "another", true).is_err());
        let shown = t.reach.overview().devices.remove(0);
        assert_eq!((shown.offer, shown.approves), (Some(page.key()), None));
        t.reach.answer_offer(&t.me, &page.key().id, true).unwrap();
        // Another key, and the right signature for another card.
        assert_eq!(
            ask(&c, run(&card, Page::new().sign(&card))).await,
            no("bad-signature")
        );
        let mut other = card.clone();
        other["args"][1] = "id".into();
        assert_eq!(
            ask(&c, run(&other, page.sign(&other))).await,
            no("card-changed")
        );
        // A bad rule does not use the card up.
        let odd = Ask::Run {
            lease: lease.clone(),
            card: card.clone(),
            approval: page.sign(&card),
            rules: Rules {
                line: Some("(".into()),
                ..Rules::default()
            },
        };
        assert_eq!(ask(&c, odd).await, no("bad-pattern"));

        let Answer::Started { run: id } = ask(&c, run(&card, page.sign(&card))).await else {
            panic!()
        };
        let (text, end) = read(&c, &id).await;
        let want = format!("{}\nünï $(id)\n", t.work().display());
        assert_eq!(text.replace("\r\n", "\n"), want);
        assert_eq!((end.state.as_str(), end.code), ("ended", Some(7)));
        // Once.
        assert_eq!(ask(&c, run(&card, page.sign(&card))).await, no("card-used"));

        // And no means no, for good.
        let Answer::Card { card } = propose(&t, &c, &lease, &["ls"]).await else {
            panic!()
        };
        let nonce = card["nonce"].as_str().unwrap().into();
        let decline = Ask::Decline {
            lease: lease.clone(),
            nonce,
        };
        assert_eq!(ask(&c, decline).await, Answer::Done);
        assert_eq!(ask(&c, run(&card, page.sign(&card))).await, no("card-used"));

        // All of it is in the record, which is whole.
        use policy::audit::Event::*;
        let log = policy::audit::read(&t.reach.record()).unwrap();
        let ran: Vec<_> = (log.iter())
            .filter(|e| matches!(e.event, Approved { .. } | Running { .. } | Declined { .. }))
            .collect();
        assert_eq!(ran.len(), 3, "{ran:?}");
        policy::audit::verify(&t.reach.record(), None).unwrap();
    }

    #[tokio::test]
    async fn a_command_outside_its_folder_or_unknown_is_not_even_a_card() {
        let t = Two::new().await;
        let (c, lease, _) = ready(&t).await;
        let outside = Ask::Propose {
            lease: lease.clone(),
            words: vec!["ls".into()],
            folder: "/etc".into(),
        };
        assert_eq!(ask(&c, outside).await, no("outside-folders"));
        let words = ["no-such-program"];
        assert_eq!(
            propose(&t, &c, &lease, &words).await,
            no("program-not-found")
        );
        assert_eq!(propose(&t, &c, &lease, &[]).await, no("text"));
        let hidden = ["ls", "a\u{202e}b"];
        assert_eq!(propose(&t, &c, &lease, &hidden).await, no("text"));
    }

    #[tokio::test]
    async fn a_program_goes_on_without_the_phone_and_can_be_picked_up_again() {
        let t = Two::new().await;
        let (c, lease, page) = ready(&t).await;
        let sh = "echo one; while [ ! -e go ]; do sleep 0.05; done; echo two";
        let run = start(&t, &c, &lease, &page, sh).await;
        let follow = Ask::Follow {
            run: run.clone(),
            from: 0,
        };
        let (_s, mut r) = open(&c, &follow).await;
        let mut from = 0;
        while from < 3 {
            if let Answer::Output { next, .. } = next(&mut r).await {
                from = next;
            }
        }
        c.close(0u32.into(), b"");
        fs::write(t.work().join("go"), "").unwrap();
        let c = t.call().await;
        let (text, _) = read(&c, &run).await;
        assert_eq!(text.replace("\r\n", "\n"), "one\ntwo\n");
    }

    #[tokio::test]
    async fn stopping_everything_ends_what_runs_at_once() {
        let t = Two::new().await;
        let (c, lease, page) = ready(&t).await;
        t.allow(May::Look, HOUR).await.unwrap();
        let sh = "trap '' HUP TERM; echo $$; sleep 100 & wait; sleep 100";
        let run = start(&t, &c, &lease, &page, sh).await;
        let follow = Ask::Follow {
            run: run.clone(),
            from: 0,
        };
        let (_s, mut out) = open(&c, &follow).await;
        let mut said = String::new();
        while !said.contains('\n') {
            if let Answer::Output { text, .. } = next(&mut out).await {
                said += &text;
            }
        }
        let pid: i32 = said.trim().parse().unwrap();
        let alive = || unsafe { libc::kill(pid, 0) } == 0;
        assert!(alive());
        let look = |l: &Vec<wire::Lease>| l.iter().find(|l| l.may == "look").unwrap().id.clone();
        let look = look(&leases(&c).await);
        let (_s, mut seen) = open(&c, &Ask::Look { lease: look }).await;
        assert!(matches!(next(&mut seen).await, Answer::Pulse(_)));
        let Answer::Card { card } = propose(&t, &c, &lease, &["ls"]).await else {
            panic!()
        };

        let (reach, began) = (t.reach.clone(), Instant::now());
        let all = spawn_blocking(move || reach.stop_and_wait(Duration::from_secs(5)));
        assert!(all.await.unwrap());
        assert!(!alive());
        assert!(
            began.elapsed() < Duration::from_secs(1),
            "{:?}",
            began.elapsed()
        );
        // Neither view goes on, and what was signed before counts no more.
        assert_eq!(next(&mut seen).await, no("killed"));
        hears_no(&mut out, "killed").await;
        let approval = page.sign(&card);
        let late = Ask::Run {
            lease: lease.clone(),
            card,
            approval,
            rules: Rules::default(),
        };
        assert_eq!(ask(&c, late).await, no("no-lease"));
        assert_eq!(leases(&c).await, []);
        assert_eq!(t.reach.overview(), Overview::default());

        // Only the person here can begin again, and then with nothing of before.
        t.allow(May::Run(t.work()), HOUR).await.unwrap();
        let shown = t.reach.overview().devices.remove(0);
        assert_eq!((shown.approves, shown.runs.len()), (None, 0));
        policy::audit::verify(&t.reach.record(), None).unwrap();
    }
    async fn hears_no(r: &mut RecvStream, why: &str) {
        loop {
            match next(r).await {
                Answer::Output { .. } => {}
                other => return assert_eq!(other, no(why)),
            }
        }
    }

    #[tokio::test]
    async fn a_program_is_stopped_alone_and_only_by_its_own_device() {
        let t = Two::new().await;
        let (c, lease, page) = ready(&t).await;
        let one = start(&t, &c, &lease, &page, "sleep 100").await;
        let two = start(&t, &c, &lease, &page, "sleep 100").await;
        let stranger = PeerKey::new([9; 32]);
        let stop = |run: &str| Ask::Stop { run: run.into() };
        assert_eq!(t.reach.answer(stranger, stop(&one)), no("no-lease"));
        assert_eq!(ask(&c, stop(&one)).await, Answer::Done);
        assert_eq!(read(&c, &one).await.1.state, "stopped");
        let states = |r: &Reach| {
            let runs = r.overview().devices.remove(0).runs;
            runs.into_iter().map(|r| r.state).collect::<Vec<_>>()
        };
        assert_eq!(states(&t.reach), ["stopped", "running"]);
        t.reach.stop_run(&two).unwrap();
        assert_eq!(read(&c, &two).await.1.state, "stopped");
    }

    #[tokio::test]
    async fn rules_tell_of_lines_the_end_and_changed_files() {
        let t = Two::new().await;
        let (c, lease, page) = ready(&t).await;
        fs::write(t.work().join("report"), "1").unwrap();
        let watch = |path: PathBuf| Ask::Watch {
            lease: lease.clone(),
            path: path.to_str().unwrap().into(),
        };
        let report = t.work().join("report");
        assert_eq!(ask(&c, watch(report.clone())).await, Answer::Done);
        assert_eq!(
            ask(&c, watch("/etc/hosts".into())).await,
            no("outside-folders")
        );
        let (_s, mut hello) = open(&c, &Ask::Hello).await;
        let rules = Rules {
            line: Some("^error".into()),
            end: true,
            quiet: None,
        };
        let sh = "echo fine; echo error: 1; echo 22 > report; exit 3";
        let run = start_with(&t, &c, &lease, &page, sh, rules).await;
        let all = |a: &Answer| match a {
            Answer::Allowed { notices, .. } => notices.len() == 3,
            _ => false,
        };
        let Answer::Allowed { notices, .. } = hears(&mut hello, all).await else {
            panic!()
        };
        let of = |what: &str| notices.iter().find(|n| n.what == what).unwrap();
        assert_eq!(of("line").text, "error: 1");
        assert_eq!((of("end").text.as_str(), &of("end").run), ("3", &Some(run)));
        assert_eq!(of("file").text, report.to_str().unwrap());
        // Ending it all leaves no watcher.
        t.reach.end(&t.me).unwrap();
        for _ in 0..60 {
            if t.reach.desk.lock().unwrap().is_none() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(t.reach.desk.lock().unwrap().is_none());
    }
}

// On several threads, as in the app: a new endpoint holds up a single one.
#[tokio::test(flavor = "multi_thread")]
async fn one_task_keeps_watch_however_often_it_is_stopped_and_begun() {
    let t = Two::new().await;
    // Each of them holds one.
    let tasks = || Arc::weak_count(&t.reach);
    assert_eq!(tasks(), 0);
    for _ in 0..5 {
        t.reach.stop();
        t.allow(May::Look, HOUR).await.unwrap();
    }
    tokio::time::sleep(TICK * 2).await;
    assert_eq!(tasks(), 1);
    t.reach.stop();
    tokio::time::sleep(TICK * 2).await;
    assert_eq!(tasks(), 0);
}

#[tokio::test]
async fn time_ends_it_by_itself() {
    let t = Two::new().await;
    t.allow(May::Look, Duration::from_secs(2)).await.unwrap();
    let c = t.call().await;
    let (_s, mut hello) = open(&c, &Ask::Hello).await;
    let none = |a: &Answer| matches!(a, Answer::Allowed { leases, .. } if leases.is_empty());
    hears(&mut hello, |a| !none(a)).await;
    hears(&mut hello, none).await;
    assert!(t.reach.desk.lock().unwrap().is_none());
}

#[tokio::test]
async fn a_damaged_record_allows_nothing_until_a_new_one_is_begun() {
    let t = Two::new().await;
    t.allow(May::Look, HOUR).await.unwrap();
    t.reach.stop();
    assert!(!t.reach.record_damaged());
    t.reach.new_record().unwrap();
    let whole = fs::read_to_string(t.reach.record()).unwrap();
    fs::write(t.reach.record(), whole.replacen("started", "stopped", 1)).unwrap();
    assert!(t.allow(May::Look, HOUR).await.is_err());
    assert!(t.reach.record_damaged());
    assert!(t.reach.overview().devices.is_empty());
    t.reach.new_record().unwrap();
    t.allow(May::Look, HOUR).await.unwrap();
    // The old one is still there to be looked at.
    assert_eq!(fs::read_dir(t.host.store.join(RECORD)).unwrap().count(), 3);
}

/// Every way to stop, while the desk is busy with the disk and the window is
/// waiting to look at it.
#[tokio::test(flavor = "multi_thread")]
async fn no_work_holds_up_stopping() {
    type Way = fn(&Place<()>);
    let ways: [(&str, Way); 3] = [
        ("the shortcut", |p| {
            p.stop();
        }),
        ("quitting", |p| {
            p.stop_and_wait(Duration::from_secs(3));
        }),
        ("the switch", |p| {
            p.end();
        }),
    ];
    let mut late = vec![];
    for (name, stop) in ways {
        let t = Two::new().await;
        t.allow(May::Look, HOUR).await.unwrap();
        let place = Arc::new(Place::default());
        place.or_begin(|| (t.reach.clone(), ()));
        let kill = t.reach.kill.lock().unwrap().clone().unwrap();
        let reach = t.reach.clone();
        let look = place.clone();
        let done = spawn_blocking(move || {
            let desk = reach.desk.lock().unwrap();
            let view = std::thread::spawn(move || look.view(|_| ()));
            std::thread::sleep(Duration::from_millis(200));
            let stopping = std::thread::spawn(move || stop(&place));
            let until = Instant::now() + Duration::from_secs(1);
            while !kill.was_used() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            let used = kill.was_used();
            // Neither of them was let through instead.
            assert!(!view.is_finished() && !stopping.is_finished());
            drop(desk);
            view.join().unwrap();
            stopping.join().unwrap();
            used
        });
        if !done.await.unwrap() {
            late.push(name);
        }
        assert_eq!(t.reach.overview(), Overview::default());
    }
    assert!(late.is_empty(), "held up: {late:?}");
}

/// The app's menu item is made by the main thread, which may be about to quit
/// just then and look here first.
#[tokio::test]
async fn while_reach_begins_the_app_can_still_quit() {
    let t = Two::new().await;
    let place = Arc::new(Place::default());
    let (main, reach) = (place.clone(), t.reach.clone());
    let answered = spawn_blocking(move || {
        let mut answered = false;
        place.or_begin(|| {
            let (tell, told) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                main.stop_and_wait(Duration::from_secs(3));
                let _ = tell.send(());
            });
            answered = told.recv_timeout(Duration::from_secs(2)).is_ok();
            (reach, ())
        });
        assert!(place.reach().is_some());
        answered
    });
    assert!(
        answered.await.unwrap(),
        "quitting waited for Reach to begin"
    );
}

/// A click that waited for the disk does not undo a stop that came after it.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_being_allowed_ends_with_a_stop() {
    let t = Two::new().await;
    let (reach, me) = (t.reach.clone(), t.me.clone());
    let allowed = spawn_blocking(move || {
        let desk = reach.desk.lock().unwrap();
        let on = tokio::runtime::Handle::current();
        let allow = reach.clone();
        let allowing = std::thread::spawn(move || {
            let _on = on.enter();
            allow.allow(&me, May::Look, HOUR)
        });
        std::thread::sleep(Duration::from_millis(200));
        let stop = reach.clone();
        let stopping = std::thread::spawn(move || stop.stop());
        std::thread::sleep(Duration::from_millis(200));
        drop(desk);
        stopping.join().unwrap();
        allowing.join().unwrap()
    });
    let why = allowed.await.unwrap().expect_err("it was allowed anyway");
    assert_eq!(why.downcast_ref(), Some(&Denied::Killed));
    assert_eq!(t.reach.overview(), Overview::default());
    t.allow(May::Look, HOUR).await.unwrap();
    assert_eq!(t.reach.overview().devices.len(), 1);
}
