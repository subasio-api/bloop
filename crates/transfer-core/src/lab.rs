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
    #[default]
    Cubic,
    Bbr3,
}
impl Pace {
    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "cubic" => Some(Self::Cubic),
            "bbr3" => Some(Self::Bbr3),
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
}
impl Default for Flow {
    fn default() -> Self {
        Self {
            send: None,
            stream: 16 << 20,
            connection: 32 << 20,
            pace: Pace::Cubic,
            channels_only: false,
            old: false,
            alone: false,
        }
    }
}
impl Flow {
    /// `lane` is there only while calls are on. Then files make room for a voice.
    pub(crate) fn config(&self, lane: Option<&Arc<call::Lane>>) -> QuicTransportConfig {
        let mut config = QuicTransportConfig::builder()
            .stream_receive_window(self.stream.into())
            .receive_window(self.connection.into());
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
