//! A fast lane between two computers whose networks keep them apart: a guest Wi-Fi, a
//! university, a hotel. Without one, everything goes over a shared public relay, which
//! lets only some hundred kbit/s through.
//!
//! The lane is a TURN server close by, which the person has a key of. It gives this
//! computer a public address. What the other one sends there comes out here, on a socket
//! of this computer's own, and goes on to Bloop's ordinary one. So nothing else has to
//! know of lanes: it is one more address of this computer, and a connection that is
//! already there moves over to it. The server sees packets that are encrypted for the
//! other computer, as every router on the way does.
//!
//! Where UDP is blocked, the way to the server is a TLS connection to port 443, like
//! that of any web page.
mod kept;
mod most;
mod turn;
use crate::*;
use anyhow::bail;
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpStream, UdpSocket},
    sync::oneshot,
    task::JoinSet,
};
use turn::{Id, Kind, LONGEST, Proof, Words, ask, has};

pub use ::glass::wire::Pass;

/// The person's own key at Cloudflare, which makes passes. Never leaves this computer
/// but for asking for one.
#[derive(Clone, PartialEq)]
pub struct Key {
    id: String,
    secret: String,
}
impl Key {
    /// `id:secret`, or with a space or a new line between them, as it is copied.
    pub fn read(text: &str) -> Result<Self> {
        let mut words = text.split([':', ' ', '\n', '\r', '\t']);
        let mut words = words.by_ref().filter(|w| !w.is_empty());
        let (id, secret) = (words.next(), words.next());
        let (Some(id), Some(secret), None) = (id, secret, words.next()) else {
            bail!("Enter the key's ID and its secret");
        };
        let plain = |s: &str| {
            s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        };
        ensure!(
            (16..=64).contains(&id.len()) && (32..=512).contains(&secret.len()),
            "That is not a key: the ID and the secret are longer"
        );
        ensure!(plain(id) && plain(secret), "That is not a key");
        Ok(Self {
            id: id.into(),
            secret: secret.into(),
        })
    }
    pub async fn pass(&self) -> Result<Pass> {
        let tls = iroh::tls::CaTlsConfig::default().client_config(iroh::tls::default_provider())?;
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(8))
            .build()?;
        let url = format!(
            "https://rtc.live.cloudflare.com/v1/turn/keys/{}/credentials/generate-ice-servers",
            self.id
        );
        let answer = client
            .post(url)
            .bearer_auth(&self.secret)
            .header("content-type", "application/json")
            .body(format!("{{\"ttl\":{COUNTS}}}"))
            .send()
            .await?;
        match answer.status().as_u16() {
            200..300 => {}
            401 | 403 | 404 => {
                bail!("Cloudflare doesn't know this key. Copy its ID and its secret again")
            }
            status => bail!("The fast lane's service answered {status}"),
        }
        let bytes = answer.bytes().await?;
        ensure!(bytes.len() < 64 << 10, "Too long");
        Self::understand(&bytes)
    }
    fn understand(bytes: &[u8]) -> Result<Pass> {
        #[derive(Deserialize)]
        struct Answer {
            #[serde(rename = "iceServers")]
            servers: Vec<Server>,
        }
        #[derive(Deserialize)]
        struct Server {
            urls: Vec<String>,
            username: Option<String>,
            credential: Option<String>,
        }
        let answer: Answer = serde_json::from_slice(bytes)?;
        let found = answer.servers.into_iter().find_map(|s| {
            Some(Pass {
                servers: s.urls,
                user: s.username?,
                pass: s.credential?,
            })
        });
        found.context("The fast lane's service gave no way in")
    }
}
/// The key, if there is one, and the last pass it made.
#[derive(Default)]
pub(crate) struct Lanes {
    meter: std::sync::OnceLock<Arc<most::Meter>>,
    key: Mutex<Option<Key>>,
    last: Mutex<Option<(Instant, Pass)>>,
}
impl Lanes {
    pub(crate) fn set(&self, key: Option<Key>) {
        let mut own = self.key.lock().unwrap();
        if *own != key {
            *own = key;
            self.forget();
        }
    }
    pub(crate) fn forget(&self) {
        *self.last.lock().unwrap() = None;
    }
    /// None without a key.
    pub(crate) async fn pass(&self) -> Result<Option<Pass>> {
        let fresh = |(at, _): &&(Instant, Pass)| at.elapsed() < Duration::from_secs(6 * 3600);
        let last = self.last.lock().unwrap().as_ref().filter(fresh).cloned();
        if let Some((_, pass)) = last {
            return Ok(Some(pass));
        }
        let key = self.key.lock().unwrap().clone();
        let Some(key) = key else { return Ok(None) };
        let pass = key.pass().await?;
        *self.last.lock().unwrap() = Some((Instant::now(), pass.clone()));
        Ok(Some(pass))
    }
    #[cfg(test)]
    pub(crate) fn have(&self, pass: Pass) {
        *self.last.lock().unwrap() = Some((Instant::now(), pass));
    }
}
impl Node {
    /// Whether this computer has a key for the fast lane. It never leaves the core.
    pub fn has_lane_key(&self) -> bool {
        self.lanes.key.lock().unwrap().is_some()
    }
    /// The person's key for the fast lane, tried out first. An empty text takes it away.
    pub async fn set_lane_key(&self, text: &str) -> Result<()> {
        let key = match text.trim() {
            "" => None,
            text => {
                let key = Key::read(text)?;
                key.pass().await.map_err(|e| {
                    let away = e.is::<reqwest::Error>();
                    match away {
                        true => anyhow::anyhow!(
                            "Cloudflare can't be reached. Check the internet and try again"
                        ),
                        false => e,
                    }
                })?;
                Some(key)
            }
        };
        kept::keep(&self.store, key.as_ref())?;
        self.lanes.set(key);
        Ok(())
    }
    /// What this computer used so far, also with the key of another one.
    pub(crate) fn lane_meter(&self) -> Arc<most::Meter> {
        let new = || Arc::new(most::Meter::new(Some(self.store.join("lane.used"))));
        self.lanes.meter.get_or_init(new).clone()
    }
    /// The key kept from before, if there is one. Asks nobody anything.
    pub(crate) fn find_lane_key(&self) {
        match kept::load(&self.store) {
            Ok(key) => self.lanes.set(key),
            Err(e) => eprintln!("The fast lane's key can't be read: {e:#}"),
        }
    }
}
/// How long a pass counts, in seconds. A session that lasts longer gets a new one.
const COUNTS: u32 = 12 * 60 * 60;
/// So long the server keeps the address if nothing is said, and how often it is said.
const KEEPS: u32 = 600;
const AGAIN: Duration = Duration::from_secs(240);
/// How often it is looked whether the server is still there, and how often it may miss.
const LOOK: Duration = Duration::from_secs(2);
const MISSES: u32 = 4;
/// A question that got lost is asked again this soon.
const ASK: Duration = Duration::from_millis(250);
/// The other computer may come from this many places at once.
const PLACES: usize = 8;
/// A whole picture has to find room on its way through this computer.
const ROOM: usize = 4 << 20;

#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Udp,
    Tcp,
    Tls,
}
#[derive(Clone, Debug, PartialEq)]
struct Server {
    by: By,
    host: String,
    port: u16,
}
impl Server {
    fn read(text: &str) -> Option<Self> {
        let (kind, rest) = text.split_once(':')?;
        let (place, how) = rest.split_once('?').unwrap_or((rest, "transport=udp"));
        let (host, port) = place.rsplit_once(':')?;
        let by = match (kind, how) {
            ("turn", "transport=udp") => By::Udp,
            ("turn", "transport=tcp") => By::Tcp,
            ("turns", "transport=tcp") => By::Tls,
            _ => return None,
        };
        Some(Self {
            by,
            host: host.into(),
            port: port.parse().ok()?,
        })
    }
    /// The quickest first. Port 443 is seldom blocked, and 53 seldom left alone.
    fn all(pass: &Pass) -> Vec<Self> {
        let mut all: Vec<_> = pass.servers.iter().filter_map(|s| Self::read(s)).collect();
        all.retain(|s| s.port != 53);
        // Cloudflare listens there too, but leaves it out of its answer.
        if let Some(more) = all
            .iter()
            .find(|s| s.by == By::Udp && s.host == "turn.cloudflare.com" && s.port == 3478)
        {
            let more = Self {
                port: 443,
                ..more.clone()
            };
            if !all.contains(&more) {
                all.push(more);
            }
        }
        all.sort_by_key(|s| match (s.by, s.port) {
            (By::Udp, p) => (0, p == 443),
            (By::Tls, p) => (1, p != 443),
            (By::Tcp, _) => (2, false),
        });
        all.truncate(6);
        all
    }
}

/// The way to the server. What can't go now is thrown away, as on any line.
enum Link {
    Udp(UdpSocket),
    Stream {
        out: mpsc::Sender<Vec<u8>>,
        come: mpsc::Receiver<Vec<u8>>,
        _works: JoinSet<()>,
    },
}
impl Link {
    async fn open(s: &Server) -> Result<Self> {
        let mut all = tokio::net::lookup_host((s.host.as_str(), s.port)).await?;
        let to = all.find(SocketAddr::is_ipv4).context("No such server")?;
        if s.by == By::Udp {
            let own = udp((Ipv4Addr::UNSPECIFIED, 0).into())?;
            own.connect(to).await?;
            // A new one takes nothing before this.
            own.writable().await?;
            return Ok(Self::Udp(own));
        }
        let tcp = TcpStream::connect(to).await?;
        tcp.set_nodelay(true)?;
        if s.by == By::Tcp {
            return Ok(Self::stream(tcp));
        }
        let tls = iroh::tls::CaTlsConfig::default().client_config(iroh::tls::default_provider())?;
        let name = s.host.clone().try_into().context("No name of a server")?;
        let tls = tokio_rustls::TlsConnector::from(Arc::new(tls));
        Ok(Self::stream(tls.connect(name, tcp).await?))
    }
    fn stream(s: impl AsyncRead + AsyncWrite + Send + 'static) -> Self {
        let (mut r, mut w) = tokio::io::split(s);
        // Not much: what waits here is late.
        let (out, mut next) = mpsc::channel::<Vec<u8>>(128);
        let (came, come) = mpsc::channel(1024);
        let mut works = JoinSet::new();
        works.spawn(async move {
            while let Some(m) = next.recv().await {
                let done = w.write_all(&m).await.is_ok();
                if !done || (next.is_empty() && w.flush().await.is_err()) {
                    return;
                }
            }
        });
        works.spawn(async move {
            loop {
                let mut m = vec![0; 4];
                if r.read_exact(&mut m).await.is_err() {
                    return;
                }
                let Some(long) = turn::long(&m).filter(|l| (4..=LONGEST).contains(l)) else {
                    return;
                };
                m.resize(long, 0);
                if r.read_exact(&mut m[4..]).await.is_err() || came.send(m).await.is_err() {
                    return;
                }
            }
        });
        Self::Stream {
            out,
            come,
            _works: works,
        }
    }
    fn is_stream(&self) -> bool {
        matches!(self, Self::Stream { .. })
    }
    fn send(&self, m: Vec<u8>) {
        match self {
            Self::Udp(s) => drop(s.try_send(&m)),
            Self::Stream { out, .. } => drop(out.try_send(m)),
        }
    }
    /// None when it is gone for good.
    async fn next(&mut self) -> Option<Vec<u8>> {
        match self {
            Self::Udp(s) => loop {
                let mut m = vec![0; LONGEST];
                match s.recv(&mut m).await {
                    Ok(n) => {
                        m.truncate(n);
                        return Some(m);
                    }
                    // Windows reports here that nobody took an earlier packet.
                    Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
                }
            },
            Self::Stream { come, .. } => come.recv().await,
        }
    }
}
fn udp(at: SocketAddr) -> Result<UdpSocket> {
    use socket2::{Domain, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
    // Less than asked for is fine.
    let _ = s.set_recv_buffer_size(ROOM);
    let _ = s.set_send_buffer_size(ROOM);
    s.set_nonblocking(true)?;
    s.bind(&at.into())?;
    Ok(UdpSocket::from_std(s.into())?)
}
fn id() -> Id {
    rand::random()
}
/// Asks until there is an answer, and once more when the server says how to ask.
async fn asks(
    link: &mut Link,
    proof: &mut Proof,
    what: u16,
    all: &[(u16, &[u8])],
) -> Result<Vec<u8>> {
    for _ in 0..3 {
        let id = id();
        let m = turn::write(Kind::Ask, what, id, all, Some(proof));
        let answer = 'again: {
            for tries in 0..5 {
                link.send(m.clone());
                let until = tokio::time::Instant::now() + ASK * (tries + 1);
                while let Ok(next) = tokio::time::timeout_at(until, link.next()).await {
                    let next = next.context("The fast lane's server hung up")?;
                    if Words::read(&next).is_some_and(|w| w.id == id && w.what == what) {
                        break 'again next;
                    }
                }
            }
            bail!("The fast lane's server doesn't answer");
        };
        let w = Words::read(&answer).context("No answer")?;
        if w.kind == Kind::Done {
            return Ok(answer);
        }
        if !learns(proof, &w) {
            bail!("The fast lane's server refused: {}", w.error());
        }
    }
    bail!("The fast lane's server refused")
}
/// Whether to ask again, now that it is known how.
fn learns(proof: &mut Proof, w: &Words) -> bool {
    let new = matches!(w.error(), 401 | 438);
    if let (true, Some(nonce)) = (new, w.get(has::NONCE)) {
        if w.error() == 401 && !proof.realm.is_empty() && proof.nonce == nonce {
            // Asked rightly, and still refused.
            return false;
        }
        proof.nonce = nonce.into();
        if let Some(realm) = w.get(has::REALM) {
            proof.realm = realm.into();
        }
        return true;
    }
    false
}

/// An address of this computer at a server close by. Dropping it gives it back.
pub struct Lane {
    /// Where the other computer finds this one.
    pub at: SocketAddr,
    /// How the server is reached, for the notes.
    pub by: String,
    lets: mpsc::UnboundedSender<Wish>,
    over: watch::Receiver<bool>,
}
impl Lane {
    /// `home`: the port of Bloop's own socket.
    pub(crate) async fn open(pass: &Pass, home: u16, meter: Arc<most::Meter>) -> Result<Self> {
        ensure!(meter.left(), "The free amount of this month is used up");
        let all = Server::all(pass);
        ensure!(!all.is_empty(), "No server for the fast lane");
        // The next one begins a little later, so the quickest that works wins.
        let mut tries = JoinSet::new();
        for (n, s) in all.into_iter().enumerate() {
            let mut proof = Proof {
                user: pass.user.clone(),
                pass: pass.pass.clone(),
                ..Default::default()
            };
            tries.spawn(async move {
                tokio::time::sleep(Duration::from_millis(400) * n as u32).await;
                let tried = async {
                    let mut link = Link::open(&s).await?;
                    let udp = [17, 0, 0, 0];
                    let keeps = KEEPS.to_be_bytes();
                    let what: [(u16, &[u8]); 2] = [(has::TRANSPORT, &udp), (has::LIFETIME, &keeps)];
                    let answer = asks(&mut link, &mut proof, ask::ALLOCATE, &what).await?;
                    let at = Words::read(&answer).and_then(|w| w.place(has::RELAYED));
                    let at = at.context("The fast lane's server gave no address")?;
                    Ok::<_, anyhow::Error>((link, proof, at, format!("{:?} {}", s.by, s.port)))
                };
                timeout(Duration::from_secs(8), tried).await?
            });
        }
        let mut why = anyhow::anyhow!("No server for the fast lane");
        while let Some(next) = tries.join_next().await {
            match next? {
                Ok((link, proof, at, by)) => {
                    let (lets, asked) = mpsc::unbounded_channel();
                    let (ends, over) = watch::channel(false);
                    let carries = Carries::new(link, proof, home, meter);
                    tokio::spawn(async move {
                        carries.run(asked).await;
                        ends.send_replace(true);
                    });
                    return Ok(Self { at, by, lets, over });
                }
                Err(e) => why = e,
            }
        }
        Err(why)
    }
    /// Lets packets from there in. Returns once the server knows.
    pub async fn lets(&self, from: Vec<IpAddr>) {
        let (done, is) = oneshot::channel();
        if self.lets.send(Wish::Let(from, done)).is_ok() {
            let _ = timeout(Duration::from_secs(3), is).await;
        }
    }
    /// An address on this computer that leads through the lane to `there`.
    pub async fn toward(&self, there: SocketAddr) -> Option<SocketAddr> {
        let (tell, told) = oneshot::channel();
        self.lets.send(Wish::Toward(there, tell)).ok()?;
        timeout(Duration::from_secs(3), told).await.ok()?.ok()?
    }
    /// The server is gone, or the network is another one now.
    pub fn over(&self) -> bool {
        *self.over.borrow()
    }
}
/// A packet for a channel.
type Sent = (u16, Vec<u8>);
enum Wish {
    Let(Vec<IpAddr>, oneshot::Sender<()>),
    Toward(SocketAddr, oneshot::Sender<Option<SocketAddr>>),
}
/// One place the other computer comes from, and the socket that stands for it here.
struct Place {
    at: SocketAddr,
    channel: u16,
    /// The server knows the channel.
    open: bool,
    own: Arc<UdpSocket>,
}
enum Asked {
    Permit(Vec<IpAddr>, Option<oneshot::Sender<()>>),
    Channel(u16),
    Refresh,
}
impl Drop for Carries {
    fn drop(&mut self) {
        self.meter.write_down();
    }
}
/// Carries packets between the server and Bloop's own socket.
struct Carries {
    meter: Arc<most::Meter>,
    link: Link,
    proof: Proof,
    home: u16,
    places: Vec<Place>,
    allowed: Vec<IpAddr>,
    asked: HashMap<Id, (Asked, Instant, u32)>,
    works: JoinSet<()>,
    /// From the sockets here, to go to the server.
    out: (mpsc::Sender<Sent>, mpsc::Receiver<Sent>),
}
impl Carries {
    fn new(link: Link, proof: Proof, home: u16, meter: Arc<most::Meter>) -> Self {
        Self {
            meter,
            link,
            proof,
            home,
            places: vec![],
            allowed: vec![],
            asked: HashMap::new(),
            works: JoinSet::new(),
            out: mpsc::channel(4096),
        }
    }
    async fn run(mut self, mut lets: mpsc::UnboundedReceiver<Wish>) {
        let mut look = tokio::time::interval(LOOK);
        let mut ticks = tokio::time::interval(ASK);
        let (mut heard, mut kept) = (Instant::now(), Instant::now());
        loop {
            tokio::select! {
                next = self.link.next() => {
                    let Some(m) = next else { return };
                    heard = Instant::now();
                    // With what every packet has around it on its way.
                    self.meter.add(m.len() + 48);
                    if !self.came(&m).await {
                        return;
                    }
                }
                Some((channel, bytes)) = self.out.1.recv() => self.sends(channel, &bytes),
                next = lets.recv() => match next {
                    Some(Wish::Toward(there, tell)) => {
                        self.allow(there.ip());
                        let own = self.place(there).await;
                        let _ = tell.send(own.and_then(|s| s.local_addr().ok()));
                    }
                    Some(Wish::Let(from, done)) => {
                        from.into_iter().for_each(|ip| self.allow(ip));
                        let all = self.allowed.clone();
                        self.ask(Asked::Permit(all, Some(done)), 0);
                    }
                    None => {
                        // Gives the address back.
                        let none = 0u32.to_be_bytes();
                        let all: [(u16, &[u8]); 1] = [(has::LIFETIME, &none)];
                        let proof = Some(&self.proof);
                        self.link.send(turn::write(Kind::Ask, ask::REFRESH, id(), &all, proof));
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        return;
                    }
                },
                _ = look.tick() => {
                    if heard.elapsed() > LOOK * MISSES || !self.meter.left() {
                        return;
                    }
                    self.link.send(turn::write(Kind::Ask, ask::BINDING, id(), &[], None));
                    if kept.elapsed() >= AGAIN {
                        kept = Instant::now();
                        self.ask(Asked::Refresh, 0);
                        let all = self.allowed.clone();
                        self.ask(Asked::Permit(all, None), 0);
                        for channel in self.places.iter().map(|p| p.channel).collect::<Vec<_>>() {
                            self.ask(Asked::Channel(channel), 0);
                        }
                    }
                }
                _ = ticks.tick() => {
                    let late: Vec<Id> = (self.asked.iter())
                        .filter(|(_, (_, at, tries))| at.elapsed() >= ASK * (tries + 1))
                        .map(|(id, _)| *id)
                        .collect();
                    for id in late {
                        if let Some((what, _, tries)) = self.asked.remove(&id)
                            && tries < 8
                        {
                            self.ask(what, tries + 1);
                        }
                    }
                }
            }
        }
    }
    fn allow(&mut self, ip: IpAddr) {
        if ip.is_ipv4() && !self.allowed.contains(&ip) && self.allowed.len() < 32 {
            self.allowed.push(ip);
        }
    }
    fn ask(&mut self, what: Asked, tries: u32) {
        let id = id();
        let proof = Some(&self.proof);
        let m = match &what {
            Asked::Refresh => {
                let keeps = KEEPS.to_be_bytes();
                turn::write(
                    Kind::Ask,
                    ask::REFRESH,
                    id,
                    &[(has::LIFETIME, &keeps)],
                    proof,
                )
            }
            Asked::Permit(ips, _) => {
                let ips = ips.iter().filter_map(|ip| turn::place((*ip, 0).into()));
                let ips: Vec<_> = ips.collect();
                let all: Vec<_> = ips.iter().map(|ip| (has::PEER, &ip[..])).collect();
                turn::write(Kind::Ask, ask::PERMIT, id, &all, proof)
            }
            Asked::Channel(channel) => {
                let Some(p) = self.places.iter().find(|p| p.channel == *channel) else {
                    return;
                };
                let Some(at) = turn::place(p.at) else { return };
                let [a, b] = channel.to_be_bytes();
                let number = [a, b, 0, 0];
                let all: [(u16, &[u8]); 2] = [(has::CHANNEL, &number), (has::PEER, &at)];
                turn::write(Kind::Ask, ask::CHANNEL, id, &all, proof)
            }
        };
        self.link.send(m);
        self.asked.insert(id, (what, Instant::now(), tries));
    }
    fn sends(&self, channel: u16, bytes: &[u8]) {
        let Some(p) = self.places.iter().find(|p| p.channel == channel) else {
            return;
        };
        let m = if p.open {
            turn::packet(channel, bytes, self.link.is_stream())
        } else {
            let Some(at) = turn::place(p.at) else { return };
            let all: [(u16, &[u8]); 2] = [(has::PEER, &at), (has::DATA, bytes)];
            turn::write(Kind::Tell, ask::SEND, id(), &all, None)
        };
        self.link.send(m);
    }
    /// Whether it goes on.
    async fn came(&mut self, m: &[u8]) -> bool {
        if let Some((channel, bytes)) = turn::unpacket(m) {
            if let Some(p) = self.places.iter().find(|p| p.channel == channel) {
                let _ = p.own.try_send(bytes);
            }
            return true;
        }
        let Some(w) = Words::read(m) else { return true };
        if (w.kind, w.what) == (Kind::Tell, ask::DATA) {
            if let (Some(from), Some(bytes)) = (w.place(has::PEER), w.get(has::DATA))
                && let Some(own) = self.place(from).await
            {
                let _ = own.try_send(bytes);
            }
            return true;
        }
        let Some((what, _, tries)) = self.asked.remove(&w.id) else {
            return true;
        };
        match (w.kind, what) {
            (Kind::Done, Asked::Permit(_, done)) => drop(done.map(|d| d.send(()))),
            (Kind::Done, Asked::Channel(n)) => {
                (self.places.iter_mut().filter(|p| p.channel == n)).for_each(|p| p.open = true);
            }
            (Kind::Refused, what) => {
                if learns(&mut self.proof, &w) && tries < 8 {
                    self.ask(what, tries + 1);
                } else if matches!(what, Asked::Refresh) {
                    // The address is gone.
                    return false;
                }
            }
            _ => {}
        }
        true
    }
    async fn place(&mut self, at: SocketAddr) -> Option<Arc<UdpSocket>> {
        if let Some(p) = self.places.iter().find(|p| p.at == at) {
            return Some(p.own.clone());
        }
        // The server lets only those in that were allowed. Looked at here as well.
        if self.places.len() >= PLACES || !self.allowed.contains(&at.ip()) {
            return None;
        }
        let own = Arc::new(udp((Ipv4Addr::LOCALHOST, 0).into()).ok()?);
        // Nothing else on this computer can say anything through it.
        own.connect((Ipv4Addr::LOCALHOST, self.home)).await.ok()?;
        own.writable().await.ok()?;
        #[cfg(test)]
        lab::GATES.open(own.local_addr().ok()?.port());
        let channel = 0x4000 + self.places.len() as u16;
        let (hears, out) = (own.clone(), self.out.0.clone());
        self.works.spawn(async move {
            let mut m = vec![0; LONGEST];
            loop {
                match hears.recv(&mut m).await {
                    Ok(n) => drop(out.try_send((channel, m[..n].to_vec()))),
                    Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
                }
                if out.is_closed() {
                    return;
                }
            }
        });
        self.places.push(Place {
            at,
            channel,
            open: false,
            own: own.clone(),
        });
        self.ask(Asked::Channel(channel), 0);
        Some(own)
    }
}

#[cfg(test)]
#[path = "lane/tests.rs"]
pub(crate) mod tests;
