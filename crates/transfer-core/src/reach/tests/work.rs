//! Level 4 over a real connection: unlock, lines, typing, terminals, and what is
//! still allowed after a restart.
use super::*;
use crate::reach::work::BOOK;
use protocol::reach::{Block, What};

/// A phone that is allowed everything, and its page's key.
struct Open {
    t: Two,
    c: Connection,
    page: Page,
    lease: String,
}
impl Open {
    async fn locked() -> Open {
        let t = Two::new().await;
        t.allow(May::All, Duration::ZERO).await.unwrap();
        let c = t.call().await;
        let page = Page::new();
        let lease = leases(&c).await.remove(0);
        assert_eq!(lease.may, "all");
        assert_eq!(ask(&c, Ask::Offer { key: page.key() }).await, Answer::Done);
        let lease = lease.id;
        Open { t, c, page, lease }
    }
    async fn new() -> Open {
        let o = Open::locked().await;
        o.unlock().await;
        let path = o.t.work().to_str().unwrap().into();
        let lease = o.lease.clone();
        assert_eq!(o.ask(Ask::Folder { lease, path }).await, Answer::Done);
        o
    }
    async fn ask(&self, a: Ask) -> Answer {
        ask(&self.c, a).await
    }
    async fn card(&self, terminal: bool) -> (Value, Value) {
        let lease = self.lease.clone();
        let Answer::Card { card } = self.ask(Ask::UnlockCard { lease, terminal }).await else {
            panic!()
        };
        let read: policy::OpenCard = serde_json::from_value(card.clone()).unwrap();
        (card, self.page.sign_card(&read))
    }
    async fn unlock(&self) {
        let (card, approval) = self.card(false).await;
        let lease = self.lease.clone();
        let unlock = Ask::Unlock {
            lease,
            card,
            approval,
        };
        assert_eq!(self.ask(unlock).await, Answer::Done);
    }
    async fn line(&self, line: &str) -> Answer {
        let (lease, line) = (self.lease.clone(), line.into());
        let sure = false;
        self.ask(Ask::Command { lease, line, sure }).await
    }
    async fn started(&self, line: &str) -> String {
        match self.line(line).await {
            Answer::Started { run } => run,
            other => panic!("{other:?}"),
        }
    }
    async fn type_to(&self, block: &str, text: &str) -> Answer {
        let (lease, block) = (self.lease.clone(), block.into());
        let text = text.into();
        self.ask(Ask::Type { lease, block, text }).await
    }
    async fn page(&self) -> Reads {
        Reads::new(&self.c, &self.lease).await
    }
}
/// What a page knows from the events it was told.
struct Reads {
    _s: SendStream,
    r: RecvStream,
    book: String,
    after: u64,
    blocks: Vec<Block>,
    out: HashMap<String, String>,
    now: wire::Now,
}
impl Reads {
    async fn new(c: &Connection, lease: &str) -> Reads {
        Reads::from(c, lease, "", 0).await
    }
    async fn from(c: &Connection, lease: &str, book: &str, after: u64) -> Reads {
        let events = Ask::Events {
            lease: lease.into(),
            book: book.into(),
            after,
        };
        let (s, r) = open(c, &events).await;
        Reads {
            _s: s,
            r,
            book: book.into(),
            after,
            blocks: vec![],
            out: HashMap::new(),
            now: Default::default(),
        }
    }
    async fn until(&mut self, fits: impl Fn(&Reads) -> bool) {
        while !fits(self) {
            let Answer::Events { book, events, now } = next(&mut self.r).await else {
                panic!()
            };
            if book != self.book {
                (self.blocks, self.out, self.after) = Default::default();
                self.book = book;
            }
            self.now = now.unwrap_or(std::mem::take(&mut self.now));
            for e in events {
                self.after = e.seq;
                match e.what {
                    What::Block { block } => {
                        self.blocks.retain(|b| b.id != block.id);
                        self.blocks.push(block);
                    }
                    What::Out { id, text, .. } => {
                        self.out.entry(id).or_default().push_str(&text);
                    }
                }
            }
        }
    }
    fn state(&self, id: &str) -> &str {
        let block = self.blocks.iter().find(|b| b.id == id);
        block.map_or("", |b| &b.state)
    }
    fn wrote(&self, id: &str) -> &str {
        self.out.get(id).map_or("", |s| s)
    }
}
fn files(t: &Two) -> Vec<String> {
    let mut all: Vec<String> = (fs::read_dir(t.work()).unwrap())
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    all.sort();
    all
}

#[tokio::test]
async fn nothing_happens_before_the_person_said_it_is_them() {
    let o = Open::locked().await;
    let locked = no("locked");
    assert_eq!(o.line("echo hi").await, locked);
    assert_eq!(o.type_to("a", "x").await, locked);
    let lease = || o.lease.clone();
    let path = "~".into();
    let folder = Ask::Folder {
        lease: lease(),
        path,
    };
    assert_eq!(o.ask(folder).await, locked);
    assert_eq!(o.ask(Ask::Clear { lease: lease() }).await, locked);
    assert_eq!(o.ask(Ask::Windows { lease: lease() }).await, locked);
    let events = Ask::Events {
        lease: lease(),
        book: String::new(),
        after: 0,
    };
    for a in [events, Ask::Look { lease: lease() }] {
        assert_eq!(ask(&o.c, a).await, locked);
    }
    let terminal = Ask::UnlockCard {
        lease: lease(),
        terminal: true,
    };
    assert_eq!(o.ask(terminal).await, locked);
    // A signature of somebody else's opens nothing, and neither does an old one.
    let (card, approval) = o.card(false).await;
    let other =
        Page::new().sign_card(&serde_json::from_value::<policy::OpenCard>(card.clone()).unwrap());
    let unlock = |card: &Value, approval: Value| Ask::Unlock {
        lease: lease(),
        card: card.clone(),
        approval,
    };
    assert_eq!(o.ask(unlock(&card, other)).await, no("bad-signature"));
    let (card, approval) = match o.ask(unlock(&card, approval)).await {
        Answer::Done => (card, Value::Null),
        // The wrong signature used the card up.
        _ => o.card(false).await,
    };
    if approval != Value::Null {
        assert_eq!(o.ask(unlock(&card, approval.clone())).await, Answer::Done);
        assert_eq!(o.ask(unlock(&card, approval)).await, no("card-used"));
    }
    // Open, one lease is enough for all there is, and only that one is shown.
    let (_s, mut look) = open(&o.c, &Ask::Look { lease: lease() }).await;
    assert!(matches!(next(&mut look).await, Answer::Pulse(_)));
    assert_eq!(leases(&o.c).await.len(), 1);
    let live = || o.t.reach.overview().live().count();
    assert!(o.t.reach.overview().devices[0].open);
    assert_eq!(live(), 1);
    // Locked again, that ends too.
    assert_eq!(o.ask(Ask::Lock { lease: lease() }).await, Answer::Done);
    let ended = loop {
        if let Answer::No { why } = next(&mut look).await {
            break why;
        }
    };
    assert_eq!(ended, "revoked");
    assert_eq!(o.line("echo hi").await, locked);
    assert!(!o.t.reach.overview().devices[0].open);
    // Allowed for good is not live: nothing can happen before the next unlock.
    assert_eq!(live(), 0);
}

/// In whatever shell this system has.
#[tokio::test]
async fn a_line_runs_in_the_shell_that_is_here() {
    let o = Open::new().await;
    let mut page = o.page().await;
    let id = o.started("echo hello; exit 3").await;
    page.until(|p| p.state(&id) == "ended").await;
    assert!(page.wrote(&id).contains("hello"), "{:?}", page.out);
    let block = page.blocks.iter().find(|b| b.id == id).unwrap();
    assert_eq!(block.code, Some(3));
}

#[cfg(unix)]
#[tokio::test]
async fn a_line_runs_and_everybody_sees_what_it_writes() {
    let o = Open::new().await;
    let mut page = o.page().await;
    let id = o
        .started("printf 'one\\ntwo\\n'; printf '\\033[31mred\\033[0m'; exit 3")
        .await;
    page.until(|p| p.state(&id) == "ended").await;
    assert_eq!(page.wrote(&id), "one\r\ntwo\r\n\x1b[31mred\x1b[0m");
    let block = page.blocks.iter().find(|b| b.id == id).unwrap().clone();
    assert_eq!((block.kind.as_str(), block.code), ("run", Some(3)));
    assert!(block.until.unwrap() >= block.began);
    assert_eq!(block.folder, o.t.work().to_str().unwrap());
    // Somebody who reads on later is told only the rest.
    let (book, after) = (page.book.clone(), page.after);
    drop(page);
    let second = o.started("echo later").await;
    let mut again = Reads::from(&o.c, &o.lease, &book, after).await;
    again.until(|p| p.state(&second) == "ended").await;
    assert_eq!((again.blocks.len(), again.wrote(&second)), (1, "later\r\n"));
    // A question is answered from there.
    let asks = o.started("printf 'sure? '; read x; echo \"got $x\"").await;
    again.until(|p| p.wrote(&asks).contains("sure?")).await;
    assert_eq!(o.type_to(&asks, "yes\r").await, Answer::Done);
    again.until(|p| p.state(&asks) == "ended").await;
    assert!(again.wrote(&asks).contains("got yes"), "{:?}", again.out);
    assert_eq!(o.type_to(&asks, "x").await, no("not-taken"));
    // `cd` stays for the next line.
    fs::create_dir(o.t.work().join("in")).unwrap();
    assert_eq!(o.line("cd in").await, Answer::Done);
    let pwd = o.started("pwd").await;
    again.until(|p| p.state(&pwd) == "ended").await;
    assert!(again.wrote(&pwd).trim_end().ends_with("work/in"));
    assert!(again.now.folder.ends_with("work/in"));
    assert_eq!(o.line("cd nowhere").await, no("no-folder"));
}

#[tokio::test]
async fn a_risky_line_waits_for_its_own_yes_and_runs_once() {
    let o = Open::new().await;
    fs::write(o.t.work().join("a"), "").unwrap();
    let mut page = o.page().await;
    let Answer::Asks { card, why, line } = o.line("rm a").await else {
        panic!()
    };
    assert_eq!((why.as_str(), line.as_str()), ("deletes", "rm a"));
    // Saying that one is sure counts only at the computer itself.
    let sure = Ask::Command {
        lease: o.lease.clone(),
        line: "rm a".into(),
        sure: true,
    };
    assert!(matches!(o.ask(sure).await, Answer::Asks { .. }));
    let read: policy::ActionCard = serde_json::from_value(card.clone()).unwrap();
    let approval = o.page.sign_card(&read);
    let signed = |card: Value| Ask::CommandSigned {
        lease: o.lease.clone(),
        card,
        approval: approval.clone(),
    };
    let mut other = card.clone();
    let args = other["args"].as_array_mut().unwrap();
    *args.last_mut().unwrap() = "rm -r .".into();
    assert_eq!(o.ask(signed(other)).await, no("card-changed"));
    assert_eq!(files(&o.t), ["a"]);
    let Answer::Asks { card, .. } = o.line("rm a").await else {
        panic!()
    };
    let read: policy::ActionCard = serde_json::from_value(card.clone()).unwrap();
    let signed = Ask::CommandSigned {
        lease: o.lease.clone(),
        card,
        approval: o.page.sign_card(&read),
    };
    let Answer::Started { run } = o.ask(signed.clone()).await else {
        panic!()
    };
    page.until(|p| p.state(&run) == "ended").await;
    assert_eq!(page.blocks.len(), 1, "what was refused never showed up");
    assert!(files(&o.t).is_empty());
    assert_eq!(o.ask(signed).await, no("card-used"));
}

#[cfg(unix)]
#[tokio::test]
async fn a_terminal_needs_its_own_yes_and_then_stays() {
    let o = Open::new().await;
    let terminal = |card, approval| Ask::Terminal {
        lease: o.lease.clone(),
        rows: 24,
        columns: 80,
        card,
        approval,
    };
    let (card, approval) = o.card(true).await;
    assert_ne!(
        o.ask(terminal(Value::Null, Value::Null)).await,
        Answer::Done
    );
    let Answer::Started { run } = o.ask(terminal(card, approval)).await else {
        panic!()
    };
    let mut page = o.page().await;
    // A shell throws away what was typed before it is ready, so wait for it to ask.
    page.until(|p| !p.wrote(&run).is_empty()).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    o.type_to(&run, "stty size; echo a$((40+2))\r").await;
    page.until(|p| p.wrote(&run).contains("a42")).await;
    assert!(page.wrote(&run).contains("24 80"), "{}", page.wrote(&run));
    let resize = Ask::Resize {
        lease: o.lease.clone(),
        block: run.clone(),
        rows: 30,
        columns: 120,
    };
    assert_eq!(o.ask(resize).await, Answer::Done);
    o.type_to(&run, "stty size\r").await;
    page.until(|p| p.wrote(&run).contains("30 120")).await;
    // Locked, nobody types into it, but it can still be ended.
    let lease = o.lease.clone();
    o.ask(Ask::Lock { lease }).await;
    assert_eq!(o.type_to(&run, "x").await, no("locked"));
    let halt = Ask::Halt {
        lease: o.lease.clone(),
        block: run.clone(),
    };
    assert_eq!(o.ask(halt).await, Answer::Done);
    o.unlock().await;
    let mut page = o.page().await;
    page.until(|p| p.state(&run) == "stopped").await;
}

#[tokio::test]
async fn it_is_allowed_after_a_restart_but_not_after_a_stop() {
    let o = Open::new().await;
    let id = o.started("echo kept; sleep 60").await;
    let mut page = o.page().await;
    page.until(|p| p.wrote(&id).contains("kept")).await;
    drop(page);
    let saved = o.t.host.store.join(RECORD).join("allowed.json");
    let restart = async || {
        let old = o.t.host.reach.borrow().clone().unwrap();
        spawn_blocking(move || assert!(old.stop_and_wait(Duration::from_secs(5))))
            .await
            .unwrap();
        let reach = Reach::new(&o.t.host.endpoint.id(), o.t.host.store.clone(), None);
        o.t.host.set_reach(reach.clone());
        let host = o.t.host.clone();
        spawn_blocking(move || host.restore_reach()).await.unwrap();
        reach
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(&saved).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    restart().await;
    let c = o.t.call().await;
    let lease = leases(&c).await.remove(0).id;
    assert_ne!(lease, o.lease);
    let o = Open {
        c,
        lease,
        t: o.t,
        page: o.page,
    };
    // It is locked again, and the same key opens it.
    assert_eq!(o.line("ls").await, no("locked"));
    o.unlock().await;
    let mut page = o.page().await;
    page.until(|p| p.state(&id) == "stopped").await;
    assert!(page.wrote(&id).contains("kept"));
    // A new key does not count by itself any more.
    let other = Page::new();
    let mut key = other.key();
    key.id = URL_SAFE_NO_PAD.encode(b"new");
    assert_eq!(o.ask(Ask::Offer { key }).await, Answer::Done);
    let reach = o.t.host.reach.borrow().clone().unwrap();
    assert!(reach.overview().devices[0].offer.is_some());
    // Taken back by the person, it stays away.
    let stopping = reach.clone();
    spawn_blocking(move || stopping.stop()).await.unwrap();
    assert!(!saved.exists());
    let restart = async || {
        let reach = Reach::new(&o.t.host.endpoint.id(), o.t.host.store.clone(), None);
        o.t.host.set_reach(reach.clone());
        let host = o.t.host.clone();
        spawn_blocking(move || host.restore_reach()).await.unwrap();
        reach
    };
    let reach = restart().await;
    assert_eq!(reach.overview(), Overview::default());
    // A device that is not the person's any more gets nothing back.
    let me = o.t.me.clone();
    spawn_blocking(move || reach.allow(&me, May::All, Duration::ZERO).unwrap())
        .await
        .unwrap();
    assert!(saved.exists());
    let tier = |t| (o.t.host.people.lock().unwrap().set_tier(&o.t.me, t)).unwrap();
    tier(Tier::Trusted);
    let old = o.t.host.reach.borrow().clone().unwrap();
    spawn_blocking(move || old.stop_and_wait(Duration::from_secs(5)))
        .await
        .unwrap();
    let reach = restart().await;
    assert_eq!(reach.overview(), Overview::default());
    assert!(!saved.exists());
}

#[tokio::test]
async fn a_stop_ends_what_runs_and_a_removed_device_sees_nothing_more() {
    let o = Open::new().await;
    o.started("sleep 60").await;
    let mut page = o.page().await;
    page.until(|p| p.blocks.len() == 1).await;
    let work = o.t.reach.desk(|d| Ok(d.work.clone())).unwrap();
    assert_eq!(work.running(), 1);
    o.t.reach.end(&o.t.me).unwrap();
    let gone = loop {
        if let Answer::No { why } = next(&mut page.r).await {
            break why;
        }
    };
    assert_eq!(gone, "revoked");
    for _ in 0..100 {
        if work.running() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(work.running(), 0);
}

#[tokio::test]
async fn the_window_here_needs_no_lock_and_is_no_device() {
    let t = Two::new().await;
    let reach = t.reach.clone();
    let lease = spawn_blocking(move || reach.here()).await.unwrap().unwrap();
    assert_eq!(t.reach.overview(), Overview::default());
    let me = t.reach.host;
    let here = |ask: Ask| {
        let reach = t.reach.clone();
        async move { spawn_blocking(move || reach.answer(me, ask)).await.unwrap() }
    };
    let folder = Ask::Folder {
        lease: lease.clone(),
        path: t.work().to_str().unwrap().into(),
    };
    assert_eq!(here(folder).await, Answer::Done);
    fs::write(t.work().join("a"), "").unwrap();
    let rm = |sure| Ask::Command {
        lease: lease.clone(),
        line: "rm a".into(),
        sure,
    };
    let Answer::Asks { card, .. } = here(rm(false)).await else {
        panic!()
    };
    assert_eq!(card, Value::Null);
    assert!(matches!(here(rm(true)).await, Answer::Started { .. }));
    let (to, mut from) = mpsc::channel(8);
    let (reach, id) = (t.reach.clone(), lease.clone());
    let telling = tokio::spawn(async move {
        let mut to = to;
        reach
            .tell(me, &id, String::new(), 0, || true, &mut to)
            .await
    });
    loop {
        let Some(Answer::Events { events, .. }) = from.recv().await else {
            panic!()
        };
        let ended =
            |e: &wire::Event| matches!(&e.what, What::Block { block } if block.state == "ended");
        if events.iter().any(ended) {
            break;
        }
    }
    assert!(files(&t).is_empty());
    // The other device cannot use that lease.
    let c = t.call().await;
    let stolen = Ask::Command {
        lease,
        line: "ls".into(),
        sure: true,
    };
    assert_eq!(ask(&c, stolen).await, no("wrong-device"));
    // Closed, nothing of it is left after a while, and what happened is kept.
    drop(from);
    telling.await.unwrap().unwrap();
    for _ in 0..100 {
        if t.reach.desk.lock().unwrap().is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(t.reach.desk.lock().unwrap().is_none());
    assert!(t.host.store.join(RECORD).join(BOOK).exists());
    assert!(!t.host.store.join(RECORD).join("allowed.json").exists());
}
