//! What the speed benchmark (`bloop bench`) needs from the engine: the same
//! endpoint the app opens, with the settings under test made changeable.
//! Nothing in the app uses this module.
mod shaper;
use super::*;
pub use iroh::endpoint::{RecvStream, SendStream};
pub use iroh::{Endpoint as RawEndpoint, endpoint::Connection as Link};
pub use protocol::direct::{Inlet, Link as Channel};
pub use shaper::{Dropped, Net, join};

/// How the congestion controller decides how fast to send.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pace {
    /// Cubic, but what gets lost by chance doesn't slow it down.
    #[default]
    Steady,
    Cubic,
    Bbr3,
}
impl Pace {
    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "cubic" => Some(Self::Cubic),
            "bbr3" => Some(Self::Bbr3),
            "steady" => Some(Self::Steady),
            _ => None,
        }
    }
    /// The controller this device uses. `BLOOP_CC` wins, then a file named
    /// `congestion` in the data folder, so the other controller can be tried
    /// on a real network without a new build. Anything else is the default.
    pub(crate) fn chosen(asked: Option<String>, store: &std::path::Path) -> Self {
        asked
            .and_then(|v| Self::parse(&v))
            .or_else(|| Self::parse(&fs::read_to_string(store.join("congestion")).ok()?))
            .unwrap_or_default()
    }
}
/// Transport settings. The default is what the app ships.
#[derive(Clone, Copy, Debug)]
pub struct Flow {
    /// Unacknowledged bytes a sender may have in flight. `None` keeps noq's.
    pub send: Option<u64>,
    pub stream: u32,
    pub connection: u32,
    pub pace: Pace,
    /// No IP sockets at all: only channels attached by the benchmark.
    pub channels_only: bool,
    /// Speak only `bloop/1`, as versions before 0.6 do.
    pub old: bool,
    /// Neither look for devices on the local network nor be found there. Many
    /// nodes on one computer otherwise drown each other's packets.
    pub alone: bool,
    /// The networks keep this one apart from all others: no direct way is taken but
    /// those of a fast lane. For the tests of this crate.
    pub wall: bool,
}
/// The doors in the wall: the ports of lanes.
#[cfg(test)]
pub(crate) struct Gates(Mutex<Vec<u16>>);
#[cfg(test)]
pub(crate) static GATES: Gates = Gates(Mutex::new(vec![]));
#[cfg(test)]
impl Gates {
    pub(crate) fn open(&self, port: u16) {
        self.0.lock().unwrap().push(port);
    }
    fn has(&self, port: u16) -> bool {
        self.0.lock().unwrap().contains(&port)
    }
}
#[cfg(test)]
#[derive(Debug)]
pub(crate) struct Wall;
#[cfg(test)]
impl iroh::endpoint::transports::PathSelector for Wall {
    fn select(
        &self,
        all: &iroh::endpoint::transports::PathSelectionContext<'_>,
    ) -> iroh::endpoint::transports::PathSelection {
        use iroh::endpoint::transports::Addr;
        let mut chosen = iroh::endpoint::transports::PathSelection::none();
        let (mut best, mut found) = (0, None);
        for path in all.paths().filter(|p| p.stats().is_some()) {
            let worth = match path.network_path().remote() {
                Addr::Ip(at) if GATES.has(at.port()) => 2,
                Addr::Ip(_) => 0,
                _ => 1,
            };
            if worth > best {
                best = worth;
                found = Some(path);
            }
        }
        if let Some(path) = found {
            chosen.set(&path);
        }
        chosen
    }
}
impl Default for Flow {
    fn default() -> Self {
        Self {
            send: Some(64 << 20),
            stream: 48 << 20,
            connection: 64 << 20,
            pace: Pace::default(),
            channels_only: false,
            old: false,
            alone: false,
            wall: false,
        }
    }
}
impl Flow {
    /// `lane` is there only while calls are on. Then files make room for a voice.
    pub(crate) fn config(&self, lane: Option<&Arc<call::Lane>>) -> QuicTransportConfig {
        let mut config = QuicTransportConfig::builder()
            .stream_receive_window(self.stream.into())
            .receive_window(self.connection.into());
        if self.pace == Pace::Steady {
            config = config
                .packet_threshold(protocol::steady::OVERTAKES)
                .time_threshold(protocol::steady::LATE);
        }
        if let Some(send) = self.send {
            config = config.send_window(send);
        }
        if let Some(lane) = lane {
            config = config
                .congestion_controller_factory(lane.behind(self.pace))
                // A voice packet that waited longer than this is of no use.
                .datagram_send_buffer_size(call::STALE);
        } else if self.pace == Pace::Bbr3 {
            config = config.congestion_controller_factory(Arc::new(
                noq_proto::congestion::Bbr3Config::default(),
            ));
        } else if self.pace == Pace::Steady {
            config = config.congestion_controller_factory(Arc::new(protocol::steady::SteadyConfig));
        }
        config.build()
    }
}
/// A bare endpoint with the app's transport, for measuring the link itself.
pub async fn raw(flow: Flow, alpn: &[u8]) -> Result<(Endpoint, Direct)> {
    let (endpoint, direct) = open_endpoint(
        SecretKey::generate(),
        protocol::Home::None,
        flow,
        Modules::NONE,
        None,
    )
    .await?;
    endpoint.set_alpns(vec![alpn.to_vec()]);
    Ok((endpoint, direct))
}
impl Node {
    /// An offline node with other transport settings.
    pub async fn bind_lab(
        store: PathBuf,
        folder: PathBuf,
        flow: Flow,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Progress>)> {
        Self::bind_lab_with(store, folder, flow, Modules::NONE).await
    }
    /// The same with modules on, for the end-to-end tests.
    pub async fn bind_lab_with(
        store: PathBuf,
        folder: PathBuf,
        flow: Flow,
        modules: Modules,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Progress>)> {
        let name = "Bench".into();
        Self::bind_flow(store, folder, true, name, false, flow, modules).await
    }
    /// The channel this node uses for packets to `id`.
    pub fn lab_attach(&self, id: EndpointId) -> Channel {
        self.direct.attach(id)
    }
    /// Open a real channel to a browser on this computer, which described its
    /// end in `offer`. It goes over loopback only.
    pub async fn lab_channel(self: &Arc<Self>, id: EndpointId, offer: &str) -> Result<String> {
        direct::ONLY_HERE.store(true, Ordering::Relaxed);
        self.make_channel(id, offer).await
    }
}
impl Job {
    /// The connection the transfer runs on right now.
    pub fn link(&self) -> Option<Connection> {
        self.conn.lock().unwrap().clone()
    }
}
/// Fill a file with `len` bytes, either random or like a log file.
pub fn fill(path: &std::path::Path, len: u64, seed: u64, text: bool) -> Result<()> {
    use std::io::Write;
    let mut f = std::io::BufWriter::with_capacity(1 << 20, fs::File::create(path)?);
    let mut left = len;
    let mut random = blake3::Hasher::new()
        .update(&seed.to_le_bytes())
        .finalize_xof();
    let mut block = vec![0; CHUNK];
    let mut line = 0u64;
    while left > 0 {
        let n = left.min(CHUNK as u64) as usize;
        if text {
            block.clear();
            while block.len() < n {
                let mut id = [0; 8];
                random.fill(&mut id);
                line += 1;
                writeln!(
                    block,
                    "2026-12-25T10:{:02}:{:02}Z INFO request {} id={:016x} path=/v1/items/{} status=200",
                    line / 60 % 60,
                    line % 60,
                    line,
                    u64::from_le_bytes(id),
                    line % 977
                )?;
            }
        } else {
            random.fill(&mut block);
        }
        f.write_all(&block[..n])?;
        left -= n as u64;
    }
    f.flush()?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    /// Sends for some seconds over a line like `net`, or plainly on this computer.
    /// What came in Mbit/s in the second half, and the share dropped because the line
    /// was full.
    async fn sends(pace: Pace, net: Net, seconds: f64) -> (f64, f64) {
        let _quick = Quick::new();
        let flow = Flow {
            pace,
            channels_only: true,
            ..Flow::default()
        };
        let (a, at_a) = raw(flow, b"test").await.unwrap();
        let (b, at_b) = raw(flow, b"test").await.unwrap();
        let mut to = EndpointAddr::new(b.id());
        let dropped = join(at_a.attach(b.id()), at_b.attach(a.id()), net);
        to.addrs.extend(at_a.route(b.id()));
        let got = Arc::new(AtomicU64::new(0));
        let (count, server) = (got.clone(), b.clone());
        let sink = tokio::spawn(async move {
            let c = server.accept().await.unwrap().await.unwrap();
            let mut r = c.accept_uni().await.unwrap();
            while let Ok(Some(chunk)) = r.read_chunk(CHUNK).await {
                count.fetch_add(chunk.len() as u64, Ordering::Relaxed);
            }
        });
        let c = a.connect(to, b"test").await.unwrap();
        let mut s = c.open_uni().await.unwrap();
        let source = tokio::spawn(async move {
            let block = vec![7; 1 << 20];
            while s.write_all(&block).await.is_ok() {}
        });
        let half = Duration::from_secs_f64(seconds / 2.);
        tokio::time::sleep(half).await;
        let (from, before) = (Instant::now(), got.load(Ordering::Relaxed));
        tokio::time::sleep(half).await;
        let came = (got.load(Ordering::Relaxed) - before) as f64;
        let speed = came * 8. / 1e6 / from.elapsed().as_secs_f64();
        let sent = c.stats().udp_tx.datagrams as f64;
        let full = dropped.queued.load(Ordering::Relaxed) as f64;
        source.abort();
        sink.abort();
        (speed, full / sent)
    }
    fn net(rtt: u64, loss: f64, speed: f64, queue: u64, jitter: u64) -> Net {
        Net {
            rtt,
            loss,
            speed,
            queue,
            jitter,
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_gets_lost_by_chance_does_not_slow_a_file_down() {
        // With Cubic alone 2 to 5 Mbit/s are left, with this 25 to 38 on a computer that
        // does nothing else.
        // A campus network, a phone network whose packets overtake each other, and far away.
        for (at, least) in [
            (net(30, 1., 40., 50, 0), 14.),
            (net(40, 0.5, 40., 100, 12), 9.),
            (net(120, 0.5, 40., 100, 0), 12.),
            // Around the world from a bad Wi-Fi.
            (net(200, 4., 40., 100, 0), 9.),
            (net(100, 10., 40., 100, 0), 9.),
        ] {
            let speed = sends(Pace::default(), at, 8.).await.0;
            println!("{speed:.1} Mbit/s over {at:?}");
            assert!(speed > least, "{speed:.1} Mbit/s over {at:?}");
        }
    }
    /// Phone networks and busy Wi-Fi hand packets over in any order. Nothing of that is
    /// lost, and nothing of it says that the line is full.
    #[tokio::test(flavor = "multi_thread")]
    async fn packets_that_come_out_of_turn_do_not_slow_a_file_down() {
        // 13 to 22 Mbit/s with the limits of before, 58 with these.
        let at = net(40, 0.5, 60., 100, 20);
        let speed = sends(Pace::default(), at, 8.).await.0;
        println!("{speed:.1} Mbit/s over {at:?}");
        assert!(speed > 30., "{speed:.1} Mbit/s");
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_full_line_is_still_noticed() {
        // Where nothing can wait it depends on this computer's clock. That one is in
        // `crates/protocol/tests/speed.rs`, with a made-up clock.
        for queue in [40, 300] {
            let at = net(30, 0., 40., queue, 0);
            let ((speed, full), (_, cubic)) =
                tokio::join!(sends(Pace::default(), at, 6.), sends(Pace::Cubic, at, 6.));
            println!("{queue}: {speed:.1} Mbit/s, {full:.3}, Cubic {cubic:.3}");
            assert!(speed > 20., "{speed:.1} Mbit/s, {queue}");
            // At its start Cubic goes past what a line holds, and so does this.
            assert!(full < cubic + 0.02, "{full:.3}, Cubic {cubic:.3}, {queue}");
        }
    }

    #[test]
    fn the_controller_can_be_changed_without_a_new_build() {
        let d = tempfile::tempdir().unwrap();
        let chosen = |asked: Option<&str>| Pace::chosen(asked.map(Into::into), d.path());
        assert_eq!(chosen(None), Pace::default());
        assert_eq!(chosen(Some(" CUBIC ")), Pace::Cubic);
        assert_eq!(chosen(Some("nonsense")), Pace::default());
        fs::write(d.path().join("congestion"), "cubic\n").unwrap();
        assert_eq!(chosen(None), Pace::Cubic);
        assert_eq!(chosen(Some("bbr3")), Pace::Bbr3);
    }
}
