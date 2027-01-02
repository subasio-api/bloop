use super::*;
use iroh::{Endpoint, EndpointAddr, endpoint::presets};

/// The addresses at servers. One server always reaches the other.
static SERVERS: Mutex<Vec<u16>> = Mutex::new(vec![]);
/// A server as strict as a real one: it wants the proof, and lets in only who may.
pub(crate) struct Pretend {
    at: SocketAddr,
    _works: JoinSet<()>,
}
#[derive(Default)]
struct There {
    /// Whoever is behind a wall reaches its address too.
    reached: bool,
    relayed: Option<Arc<UdpSocket>>,
    allowed: Vec<IpAddr>,
    channels: Vec<(u16, SocketAddr)>,
    asked: u32,
}
fn proof(nonce: &[u8]) -> Proof {
    Proof {
        user: "me".into(),
        pass: "secret".into(),
        realm: b"here".into(),
        nonce: nonce.into(),
    }
}
impl There {
    /// What it answers. Every seventh question gets lost, and halfway it wants another nonce.
    async fn hears(&mut self, m: &[u8]) -> Option<Vec<u8>> {
        if let Some((channel, bytes)) = turn::unpacket(m) {
            let to = self.channels.iter().find(|c| c.0 == channel)?.1;
            let _ = self.relayed.as_ref()?.send_to(bytes, to).await;
            return None;
        }
        let w = Words::read(m)?;
        if w.kind == Kind::Tell {
            let to = w.place(has::PEER)?;
            if self.allowed.contains(&to.ip()) {
                let bytes = w.get(has::DATA)?;
                let _ = self.relayed.as_ref()?.send_to(bytes, to).await;
            }
            return None;
        }
        if w.what == ask::BINDING {
            return Some(turn::write(Kind::Done, w.what, w.id, &[], None));
        }
        self.asked += 1;
        if self.asked.is_multiple_of(7) {
            return None;
        }
        let nonce: &[u8] = if self.asked < 5 { b"one" } else { b"two" };
        let refuse = |code: [u8; 4]| {
            let all: [(u16, &[u8]); 3] = [
                (has::ERROR, &code),
                (has::REALM, b"here"),
                (has::NONCE, nonce),
            ];
            Some(turn::write(Kind::Refused, w.what, w.id, &all, None))
        };
        let Some(tag) = w.get(has::PROOF) else {
            return refuse([0, 0, 4, 1]);
        };
        if w.get(has::NONCE) != Some(nonce) {
            return refuse([0, 0, 4, 38]);
        }
        // The same words said with the right password have the same proof.
        let all: Vec<_> = (w.all.iter().copied())
            .take_while(|a| a.0 != has::USER)
            .collect();
        let again = turn::write(Kind::Ask, w.what, w.id, &all, Some(&proof(nonce)));
        if Words::read(&again)?.get(has::PROOF) != Some(tag) {
            return refuse([0, 0, 4, 1]);
        }
        let mut says = vec![];
        match w.what {
            ask::ALLOCATE => {
                if self.relayed.is_none() {
                    let own = udp((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
                    self.relayed = Some(Arc::new(own));
                }
                let at = self.relayed.as_ref()?.local_addr().unwrap();
                SERVERS.lock().unwrap().push(at.port());
                if self.reached {
                    lab::GATES.open(at.port());
                }
                says = turn::place(at)?.to_vec();
            }
            ask::PERMIT => {
                let peers = w.all.iter().filter(|a| a.0 == has::PEER);
                for (_, v) in peers {
                    let all = [(has::PEER, *v)];
                    let one = turn::write(Kind::Ask, 1, [0; 12], &all, None);
                    self.allowed.push(Words::read(&one)?.place(has::PEER)?.ip());
                }
            }
            ask::CHANNEL => {
                let n = w.get(has::CHANNEL)?;
                let n = u16::from_be_bytes([n[0], n[1]]);
                self.channels.push((n, w.place(has::PEER)?));
            }
            ask::REFRESH if w.get(has::LIFETIME) == Some(&[0; 4]) => self.relayed = None,
            _ => {}
        }
        let all: Vec<(u16, &[u8])> = (!says.is_empty())
            .then_some((has::RELAYED, &says[..]))
            .into_iter()
            .collect();
        Some(turn::write(Kind::Done, w.what, w.id, &all, None))
    }
    /// What comes from outside, as the server hands it on.
    fn hands_on(&self, from: SocketAddr, bytes: &[u8], stream: bool) -> Option<Vec<u8>> {
        let server = SERVERS.lock().unwrap().contains(&from.port());
        if !self.allowed.contains(&from.ip()) || !self.reached && !server {
            return None;
        }
        if let Some((n, _)) = self.channels.iter().find(|c| c.1 == from) {
            return Some(turn::packet(*n, bytes, stream));
        }
        let at = turn::place(from)?;
        let all: [(u16, &[u8]); 2] = [(has::PEER, &at), (has::DATA, bytes)];
        Some(turn::write(Kind::Tell, ask::DATA, id(), &all, None))
    }
}
async fn outside(relayed: &Option<Arc<UdpSocket>>) -> (SocketAddr, Vec<u8>) {
    let Some(s) = relayed else {
        return std::future::pending().await;
    };
    let mut m = vec![0; LONGEST];
    loop {
        if let Ok((n, from)) = s.recv_from(&mut m).await {
            m.truncate(n);
            return (from, m);
        }
    }
}
async fn serves(mut link: Link, first: Option<Vec<u8>>, mut there: There) {
    let stream = link.is_stream();
    if let Some(answer) = there.hears(&first.unwrap_or_default()).await {
        link.send(answer);
    }
    loop {
        let relayed = there.relayed.clone();
        tokio::select! {
            m = link.next() => {
                let Some(m) = m else { return };
                if let Some(answer) = there.hears(&m).await {
                    link.send(answer);
                }
            }
            (from, bytes) = outside(&relayed) => {
                if let Some(m) = there.hands_on(from, &bytes, stream) {
                    link.send(m);
                }
            }
        }
    }
}
impl Pretend {
    async fn new(by: By) -> Self {
        Self::with(by, true).await
    }
    /// `reached`: whether the network of the other computer lets it send there.
    pub(crate) async fn for_walls(reached: bool) -> (Self, Pass) {
        let new = Self::with(By::Udp, reached).await;
        let pass = new.pass(By::Udp);
        (new, pass)
    }
    async fn with(by: By, reached: bool) -> Self {
        let there = There {
            reached,
            ..Default::default()
        };
        let mut works = JoinSet::new();
        let at = if by == By::Udp {
            let s = udp((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
            let at = s.local_addr().unwrap();
            works.spawn(async move {
                let mut m = vec![0; LONGEST];
                let (n, from) = s.recv_from(&mut m).await.unwrap();
                m.truncate(n);
                s.connect(from).await.unwrap();
                serves(Link::Udp(s), Some(m), there).await;
            });
            at
        } else {
            let s = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let at = s.local_addr().unwrap();
            works.spawn(async move {
                let (s, _) = s.accept().await.unwrap();
                serves(Link::stream(s), None, there).await;
            });
            at
        };
        Self { at, _works: works }
    }
    fn pass(&self, by: By) -> Pass {
        let how = if by == By::Udp { "udp" } else { "tcp" };
        Pass {
            // The first one never answers, as where a network blocks it.
            servers: vec![
                "turn:127.0.0.1:9?transport=udp".into(),
                format!("turn:{}?transport={how}", self.at),
            ],
            user: "me".into(),
            pass: "secret".into(),
        }
    }
}
async fn endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .alpns(vec![b"x".to_vec()])
        .bind()
        .await
        .unwrap()
}
fn port(e: &Endpoint) -> u16 {
    e.bound_sockets()[0].port()
}

/// Bloop's own encrypted connection through the lane, both ways, as large as a picture.
async fn carries(by: By) {
    let server = Pretend::new(by).await;
    carries_by(by, &server.pass(by)).await;
}
async fn carries_by(by: By, pass: &Pass) {
    let (here, there) = (endpoint().await, endpoint().await);
    let lane = Lane::open(pass, port(&here), Default::default())
        .await
        .unwrap();
    assert_ne!(lane.at.port(), port(&here));
    lane.lets(vec![Ipv4Addr::LOCALHOST.into()]).await;
    let to = EndpointAddr::new(here.id()).with_ip_addr(lane.at);
    let meet = async {
        tokio::join!(there.connect(to, b"x"), async {
            here.accept().await.unwrap().await
        })
    };
    let (a, b) = timeout(Duration::from_secs(20), meet).await.unwrap();
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(b.remote_id(), there.id());
    for (from, to) in [(&a, &b), (&b, &a)] {
        let begun = Instant::now();
        let all = async {
            let says = async {
                let mut s = from.open_uni().await.unwrap();
                s.write_all(&vec![5; 3 << 20]).await.unwrap();
                s.finish().unwrap();
            };
            let hears = async {
                let mut r = to.accept_uni().await.unwrap();
                r.read_to_end(4 << 20).await.unwrap()
            };
            tokio::join!(says, hears).1
        };
        let all = timeout(Duration::from_secs(20), all).await.unwrap();
        assert_eq!(all, vec![5; 3 << 20]);
        println!("{by:?}: 3 MB in {:?} each", begun.elapsed());
    }
    let began = Instant::now();
    let mut worst = Duration::ZERO;
    for n in 0..200u32 {
        let at = Instant::now();
        a.send_datagram(n.to_be_bytes().to_vec().into()).unwrap();
        let got = timeout(Duration::from_secs(2), b.read_datagram());
        assert_eq!(got.await.unwrap().unwrap()[..], n.to_be_bytes());
        worst = worst.max(at.elapsed());
    }
    println!(
        "{by:?}: {:?} each, {worst:?} at worst",
        began.elapsed() / 200
    );
    assert!(!lane.over());
}
#[tokio::test(flavor = "multi_thread")]
async fn a_connection_goes_through_a_lane() {
    carries(By::Udp).await;
}
/// Against a real server: `BLOOP_LANE="turn:host:port?transport=udp user pass"`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn a_connection_goes_through_a_real_lane() {
    let text = std::env::var("BLOOP_LANE").unwrap();
    let all: Vec<_> = text.split(' ').map(String::from).collect();
    let pass = Pass {
        servers: vec![all[0].clone()],
        user: all[1].clone(),
        pass: all[2].clone(),
    };
    let by = Server::read(&all[0]).unwrap().by;
    carries_by(by, &pass).await;
}
/// Cloudflare's servers say who may use them, which takes no key.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the internet"]
async fn the_real_servers_are_reached_and_ask_who_it_is() {
    for (kind, port, how) in [
        ("turn", 3478, "udp"),
        ("turn", 443, "udp"),
        ("turns", 443, "tcp"),
    ] {
        let begun = Instant::now();
        let text = format!("{kind}:turn.cloudflare.com:{port}?transport={how}");
        let mut link = Link::open(&Server::read(&text).unwrap()).await.unwrap();
        let id = id();
        let udp: [(u16, &[u8]); 1] = [(has::TRANSPORT, &[17, 0, 0, 0])];
        link.send(turn::write(Kind::Ask, ask::ALLOCATE, id, &udp, None));
        let answer = timeout(Duration::from_secs(5), link.next()).await;
        let answer = answer.unwrap().unwrap();
        let w = Words::read(&answer).unwrap();
        assert_eq!((w.kind, w.id, w.error()), (Kind::Refused, id, 401));
        let mut proof = Proof::default();
        assert!(learns(&mut proof, &w) && !proof.realm.is_empty());
        println!("{text}: {:?}", begun.elapsed());
    }
}
/// Where UDP is blocked.
#[tokio::test(flavor = "multi_thread")]
async fn a_connection_goes_through_a_lane_in_a_stream() {
    carries(By::Tcp).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn nobody_who_was_not_let_in_reaches_this_computer() {
    let server = Pretend::new(By::Udp).await;
    let home = udp((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
    let (pass, port) = (server.pass(By::Udp), home.local_addr().unwrap().port());
    let lane = Lane::open(&pass, port, Default::default()).await.unwrap();
    let other = udp((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
    let mut m = [0; 64];
    lane.lets(vec!["192.0.2.7".parse().unwrap()]).await;
    other.send_to(b"hello", lane.at).await.unwrap();
    let got = timeout(Duration::from_millis(300), home.recv_from(&mut m)).await;
    assert!(got.is_err(), "it was not let in");
    lane.lets(vec![Ipv4Addr::LOCALHOST.into()]).await;
    other.send_to(b"hello", lane.at).await.unwrap();
    let (n, from) = timeout(Duration::from_secs(2), home.recv_from(&mut m))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&m[..n], b"hello");
    // And the answer finds its way back.
    home.send_to(b"you too", from).await.unwrap();
    let (n, from) = timeout(Duration::from_secs(2), other.recv_from(&mut m))
        .await
        .unwrap()
        .unwrap();
    assert_eq!((&m[..n], from), (&b"you too"[..], lane.at));
}
#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_pass_and_a_server_that_is_gone_are_noticed() {
    let mut server = Pretend::new(By::Udp).await;
    let mut wrong = server.pass(By::Udp);
    wrong.pass = "guessed".into();
    let e = Lane::open(&wrong, 1, Default::default())
        .await
        .err()
        .unwrap();
    assert!(e.to_string().contains("fast lane"), "{e}");
    server = Pretend::new(By::Udp).await;
    let lane = Lane::open(&server.pass(By::Udp), 1, Default::default())
        .await
        .unwrap();
    drop(server);
    let from = Instant::now();
    while !lane.over() {
        assert!(from.elapsed() < Duration::from_secs(15), "never noticed");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
#[test]
fn a_key_is_read_as_it_is_copied() {
    let (id, secret) = ("2b9c5ee75e3a45f034f2a9d688661035", "k1".repeat(30));
    for text in [
        format!("{id}:{secret}"),
        format!(" {id}\r\n{secret}\n"),
        format!("{id} {secret}"),
    ] {
        assert!(Key::read(&text).is_ok(), "{text}");
    }
    for text in [
        String::new(),
        id.into(),
        format!("{id}/../x:{secret}"),
        format!("{id}:{secret}:more"),
        format!("short:{secret}"),
    ] {
        assert!(Key::read(&text).is_err(), "{text}");
    }
}
#[test]
fn a_key_is_kept_until_it_is_taken_away() {
    let dir = tempfile::tempdir().unwrap();
    let files = || std::fs::read_dir(dir.path()).unwrap().count();
    assert!(kept::load(dir.path()).unwrap().is_none());
    assert_eq!(files(), 0, "no trace before");
    let key = Key::read(&format!("{}:{}", "a".repeat(32), "k1".repeat(40))).unwrap();
    kept::keep(dir.path(), Some(&key)).unwrap();
    assert!(kept::load(dir.path()).unwrap() == Some(key));
    kept::keep(dir.path(), None).unwrap();
    kept::keep(dir.path(), None).unwrap();
    assert_eq!(files(), 0, "nor after");
}
#[test]
fn the_answer_of_the_service_is_understood() {
    let answer = br#"{"iceServers":[{"urls":["stun:stun.cloudflare.com:3478"]},{"urls":[
        "turn:turn.cloudflare.com:53?transport=udp","turn:turn.cloudflare.com:80?transport=tcp",
        "turns:turn.cloudflare.com:5349?transport=tcp","turns:turn.cloudflare.com:443?transport=tcp",
        "turn:turn.cloudflare.com:3478?transport=udp"],"username":"u","credential":"c"}]}"#;
    let pass = Key::understand(answer).unwrap();
    assert_eq!((&pass.user[..], &pass.pass[..]), ("u", "c"));
    let all: Vec<_> = Server::all(&pass).iter().map(|s| (s.by, s.port)).collect();
    let want = [
        (By::Udp, 3478),
        (By::Udp, 443),
        (By::Tls, 443),
        (By::Tls, 5349),
        (By::Tcp, 80),
    ];
    assert_eq!(all, want);
    assert!(Key::understand(br#"{"iceServers":[]}"#).is_err());
    assert!(!format!("{pass:?}").contains('c'), "not in any log");
}
