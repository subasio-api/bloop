//! The connection test (C14): what this network lets Bloop do, answered without a Bloop server.
//!
//! It asks public STUN servers (account-free) whether UDP gets out over IPv4 and IPv6, and
//! whether the router maps one local port to the same outside port for every destination (an
//! easy NAT, which hole punching likes) or to a new one each time (a hard NAT). It opens a TCP
//! connection to each relay port (443) to see whether relays can be reached and how fast, and
//! one to Tor's directory authorities to see whether plain Tor is blocked.
//!
//! A [`Report`] holds only yes, no and milliseconds: the addresses the STUN servers hand back are
//! compared and dropped, never kept, so a shared report shows nobody's IP address. [`Report::save`]
//! keeps it in a file on this device; nothing is sent anywhere.

use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use tokio::net::{TcpStream, UdpSocket, lookup_host};
use tokio::time::timeout;

/// Public STUN servers that need no account.
pub const PUBLIC_STUN: &[&str] = &["stun.l.google.com:19302", "stun.nextcloud.com:443", "stun.stunprotocol.org:3478"];

/// n0's relays (the app's default relay servers), reached over HTTPS.
pub const PUBLIC_RELAY_HOSTS: &[&str] = &[
    "use1-1.relay.n0.iroh-canary.iroh.link:443",
    "euc1-1.relay.n0.iroh-canary.iroh.link:443",
    "aps1-1.relay.n0.iroh-canary.iroh.link:443",
];

/// Tor directory authorities (long-lived, public): any one answering means plain Tor can start.
pub const TOR_AUTHORITIES: &[&str] = &["128.31.0.39:9131", "45.66.35.35:80", "131.188.40.189:80", "66.111.2.131:9030"];

/// What to probe. [`Targets::public`] is what the app uses; tests point it at loopback.
#[derive(Clone, Debug)]
pub struct Targets {
    /// `host:port` of STUN servers (UDP).
    pub stun: Vec<String>,
    /// `host:port` of relays (TCP).
    pub relays: Vec<String>,
    /// `host:port` of Tor directory authorities (TCP).
    pub tor: Vec<String>,
    /// How long each probe waits.
    pub wait: Duration,
}

impl Targets {
    pub fn public() -> Self {
        let own = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect();
        Self { stun: own(PUBLIC_STUN), relays: own(PUBLIC_RELAY_HOSTS), tor: own(TOR_AUTHORITIES), wait: Duration::from_secs(4) }
    }
}

/// Whether the router gives the same outside port to every destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nat {
    /// No UDP, or fewer than two servers answered, so it could not be told.
    Unknown,
    /// The same mapping for every destination: direct connections usually work.
    Easy,
    /// A new mapping per destination: direct connections need the other side to be easy.
    Hard,
}

/// The answers. Contains no address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub udp_v4: bool,
    pub udp_v6: bool,
    pub nat: Nat,
    pub relays_tried: u8,
    pub relays_reached: u8,
    /// The quickest relay's connect time.
    pub relay_ms: Option<u32>,
    pub tor_reachable: bool,
}

/// Runs every probe (in parallel) and gathers the answers.
pub async fn run(targets: &Targets) -> Report {
    let (v4, v6, relays, tor) = tokio::join!(
        stun_round(&targets.stun, false, targets.wait),
        stun_round(&targets.stun, true, targets.wait),
        tcp_round(&targets.relays, targets.wait),
        tcp_round(&targets.tor, targets.wait),
    );
    let nat = match v4.as_slice() {
        [first, rest @ ..] if !rest.is_empty() => {
            if rest.iter().all(|m| m == first) { Nat::Easy } else { Nat::Hard }
        }
        _ => Nat::Unknown,
    };
    Report {
        udp_v4: !v4.is_empty(),
        udp_v6: !v6.is_empty(),
        nat,
        relays_tried: targets.relays.len().min(255) as u8,
        relays_reached: relays.len().min(255) as u8,
        relay_ms: relays.iter().min().copied(),
        tor_reachable: !tor.is_empty(),
    }
}

/// What each STUN server that answered saw, all asked from one socket. Only the outside port is
/// kept (to tell an easy NAT from a hard one); the address is dropped at once.
async fn stun_round(servers: &[String], v6: bool, wait: Duration) -> Vec<u16> {
    let bind = if v6 { "[::]:0" } else { "0.0.0.0:0" };
    let Ok(socket) = UdpSocket::bind(bind).await else { return Vec::new() };
    let mut ports = Vec::new();
    for server in servers {
        let Ok(found) = timeout(wait, lookup_host(server.as_str())).await else { continue };
        let Some(to) = found.ok().and_then(|mut all| all.find(|a| a.is_ipv6() == v6)) else { continue };
        if let Some(port) = ask(&socket, to, wait).await {
            ports.push(port);
        }
    }
    ports
}

const MAGIC: u32 = 0x2112_A442;

/// One STUN binding request, answered with the port the server saw.
async fn ask(socket: &UdpSocket, to: SocketAddr, wait: Duration) -> Option<u16> {
    let mut id = [0u8; 12];
    getrandom::fill(&mut id).ok()?;
    let mut request = [0u8; 20];
    request[..2].copy_from_slice(&0x0001u16.to_be_bytes());
    request[4..8].copy_from_slice(&MAGIC.to_be_bytes());
    request[8..].copy_from_slice(&id);
    socket.send_to(&request, to).await.ok()?;
    let mut buf = [0u8; 576];
    let end = Instant::now() + wait;
    loop {
        let left = end.checked_duration_since(Instant::now())?;
        let (n, from) = timeout(left, socket.recv_from(&mut buf)).await.ok()?.ok()?;
        if from == to && n >= 20 && buf[8..20] == id {
            return mapped_port(&buf[..n]);
        }
    }
}

/// The port in the XOR-MAPPED-ADDRESS (or plain MAPPED-ADDRESS) of a binding success response.
fn mapped_port(message: &[u8]) -> Option<u16> {
    if message.get(..2)? != 0x0101u16.to_be_bytes() {
        return None;
    }
    let end = (20 + usize::from(u16::from_be_bytes([message[2], message[3]]))).min(message.len());
    let mut at = 20;
    while at + 4 <= end {
        let kind = u16::from_be_bytes([message[at], message[at + 1]]);
        let len = usize::from(u16::from_be_bytes([message[at + 2], message[at + 3]]));
        let value = message.get(at + 4..at + 4 + len)?;
        if kind == 0x0020 || kind == 0x0001 {
            let mut port = u16::from_be_bytes([*value.get(2)?, *value.get(3)?]);
            if kind == 0x0020 {
                port ^= (MAGIC >> 16) as u16;
            }
            return Some(port);
        }
        at += 4 + len.div_ceil(4) * 4;
    }
    None
}

/// The connect time in milliseconds of each TCP target that answered.
async fn tcp_round(targets: &[String], wait: Duration) -> Vec<u32> {
    let tries = targets.iter().map(|target| async move {
        let start = Instant::now();
        let connected = timeout(wait, TcpStream::connect(target.as_str())).await;
        matches!(connected, Ok(Ok(_))).then(|| start.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
    });
    futures_util::future::join_all(tries).await.into_iter().flatten().collect()
}

impl Report {
    /// Keeps the report in `file` on this device (and nowhere else).
    pub fn save(&self, file: &Path) -> io::Result<()> {
        std::fs::write(file, self.to_lines())
    }

    /// The report last saved to `file`, or none if there is none or it is damaged.
    pub fn load(file: &Path) -> Option<Self> {
        Self::from_lines(&std::fs::read_to_string(file).ok()?)
    }

    /// The report in words, to paste to whoever is helping. It says only what the network allows,
    /// never an address, so it is safe to share.
    pub fn text(&self) -> String {
        let yes = |on: bool| if on { "yes" } else { "no" };
        let nat = match self.nat {
            Nat::Unknown => "could not be told",
            Nat::Easy => "easy (direct connections usually work)",
            Nat::Hard => "hard (direct connections need the other side to be easy)",
        };
        let relays = match self.relay_ms {
            Some(ms) => format!("{} of {} reached, quickest {ms} ms", self.relays_reached, self.relays_tried),
            None => format!("0 of {} reached", self.relays_tried),
        };
        [
            "Network".to_owned(),
            format!("UDP out over IPv4: {}", yes(self.udp_v4)),
            format!("UDP out over IPv6: {}", yes(self.udp_v6)),
            format!("NAT: {nat}"),
            format!("Relays: {relays}"),
            format!("Tor reachable without bridges: {}", yes(self.tor_reachable)),
        ]
        .join("\n")
    }

    fn to_lines(&self) -> String {
        let nat = match self.nat {
            Nat::Unknown => "unknown",
            Nat::Easy => "easy",
            Nat::Hard => "hard",
        };
        let ms = self.relay_ms.map_or_else(|| "none".to_owned(), |ms| ms.to_string());
        format!(
            "udp_v4={}\nudp_v6={}\nnat={nat}\nrelays_tried={}\nrelays_reached={}\nrelay_ms={ms}\ntor={}\n",
            self.udp_v4, self.udp_v6, self.relays_tried, self.relays_reached, self.tor_reachable
        )
    }

    fn from_lines(text: &str) -> Option<Self> {
        let get = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='));
        Some(Self {
            udp_v4: get("udp_v4")?.parse().ok()?,
            udp_v6: get("udp_v6")?.parse().ok()?,
            nat: match get("nat")? {
                "easy" => Nat::Easy,
                "hard" => Nat::Hard,
                "unknown" => Nat::Unknown,
                _ => return None,
            },
            relays_tried: get("relays_tried")?.parse().ok()?,
            relays_reached: get("relays_reached")?.parse().ok()?,
            relay_ms: match get("relay_ms")? {
                "none" => None,
                ms => Some(ms.parse().ok()?),
            },
            tor_reachable: get("tor")?.parse().ok()?,
        })
    }
}
