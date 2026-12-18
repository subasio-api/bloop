mod files;
mod wire;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
pub use files::*;
use futures_lite::StreamExt;
use iroh::{
    Endpoint, SecretKey, TransportAddr,
    endpoint::{Connection, QuicTransportConfig, presets},
};
pub use iroh::{EndpointAddr, EndpointId};
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, watch},
    time::{sleep, timeout},
};
const ALPN: &[u8] = b"bloop/1";
pub fn home() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Bloop")
}
pub fn downloads() -> PathBuf {
    dirs::download_dir().unwrap_or_else(|| home().join("Received"))
}
pub fn name() -> String {
    hostname::get()
        .unwrap_or_default()
        .to_string_lossy()
        .trim_end_matches(".local")
        .chars()
        .take(50)
        .collect()
}
pub fn fingerprint(id: EndpointId) -> String {
    let k = id.to_string().to_uppercase();
    format!("{} {} {} {}", &k[..4], &k[4..8], &k[8..12], &k[12..16])
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Ticket {
    pub addr: EndpointAddr,
    token: Digest,
}
impl Ticket {
    pub fn text(&self) -> Result<String> {
        Ok(format!("bloop1-{}", B64.encode(postcard::to_stdvec(self)?)))
    }
    pub fn parse(s: &str) -> Result<Self> {
        ensure!(s.len() < 8192, "Ticket too long");
        Ok(postcard::from_bytes(
            &B64.decode(
                s.trim()
                    .strip_prefix("bloop1-")
                    .context("Invalid Bloop ticket")?,
            )?,
        )?)
    }
}
#[derive(Clone, Serialize)]
pub struct Peer {
    #[serde(skip)]
    pub route: String,
    pub name: String,
    pub id: EndpointId,
}
#[derive(Clone, Serialize, Default)]
pub struct Progress {
    pub id: String,
    pub file: String,
    pub count: usize,
    pub total: u64,
    pub done: u64,
    pub speed: f64,
    pub route: String,
    pub rtt: u64,
    pub state: String,
    pub peer: String,
    pub sending: bool,
    pub path: Option<PathBuf>,
    pub error: String,
    pub resumed: u64,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Run,
    Pause,
    Cancel,
    Accept,
    Decline,
}
pub struct Job {
    pub info: Mutex<Progress>,
    pub action: watch::Sender<Action>,
    sample: Mutex<(Instant, u64)>,
    conn: Mutex<Option<Connection>>,
    changed: tokio::sync::Notify,
}
impl Job {
    fn new(id: String) -> Arc<Self> {
        Arc::new(Self {
            info: Mutex::new(Progress {
                id,
                state: "Connecting".into(),
                ..Default::default()
            }),
            sample: Mutex::new((Instant::now(), 0)),
            action: watch::channel(Action::Run).0,
            conn: Mutex::new(None),
            changed: Default::default(),
        })
    }
    pub fn snapshot(&self) -> Progress {
        self.info.lock().unwrap().clone()
    }
    pub fn disconnect(&self) {
        if let Some(c) = self.conn.lock().unwrap().as_ref() {
            c.close(1u32.into(), b"interrupted")
        }
    }
    fn state(&self, state: &str) {
        self.info.lock().unwrap().state = state.into();
        self.changed.notify_waiters()
    }
    fn update(&self, n: u64, resumed: bool) {
        let mut p = self.info.lock().unwrap();
        p.done += n;
        if resumed {
            p.resumed += n
        }
        let mut s = self.sample.lock().unwrap();
        if resumed {
            s.1 += n
        }
        let t = s.0.elapsed().as_secs_f64();
        if t >= 0.25 {
            p.speed = p.done.saturating_sub(s.1) as f64 / t / 1e6;
            *s = (Instant::now(), p.done);
            if let Some(c) = self.conn.lock().unwrap().as_ref()
                && let Some(path) = c.paths().iter().find(|x| x.is_selected())
            {
                p.rtt = path.rtt().as_millis() as u64;
                p.route = match path.remote_addr() {
                    TransportAddr::Ip(a) => {
                        if match a.ip() {
                            std::net::IpAddr::V4(v) => {
                                v.is_private() || v.is_loopback() || v.is_link_local()
                            }
                            std::net::IpAddr::V6(v) => {
                                v.is_unique_local() || v.is_loopback() || v.is_unicast_link_local()
                            }
                        } {
                            "Direct LAN"
                        } else {
                            "Direct P2P"
                        }
                    }
                    _ => "Encrypted Relay",
                }
                .into()
            }
        }
    }
    pub async fn wait(&self) -> Result<()> {
        loop {
            let changed = self.changed.notified();
            let p = self.snapshot();
            match p.state.as_str() {
                "Complete" => return Ok(()),
                "Failed" | "Canceled" | "Declined" => anyhow::bail!("{} {}", p.state, p.error),
                _ => changed.await,
            }
        }
    }
}
type Map<V> = Mutex<BTreeMap<String, V>>;
pub struct Node {
    pub endpoint: Endpoint,
    pub peers: Map<Peer>,
    discovered: watch::Sender<EndpointId>,
    pub jobs: Map<Arc<Job>>,
    pub folder: Mutex<PathBuf>,
    pub trusted: Mutex<Vec<String>>,
    pub offline: bool,
    store: PathBuf,
    shares: Map<Arc<Share>>,
    events: mpsc::UnboundedSender<Progress>,
}
#[derive(Clone, Serialize, Deserialize)]
enum Task {
    Pull(Ticket),
    Push(EndpointAddr, Box<Share>),
    Serve(Box<Share>),
}
impl Node {
    pub async fn bind(
        store: PathBuf,
        folder: PathBuf,
        offline: bool,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Progress>)> {
        Self::bind_named(store, folder, offline, name()).await
    }
    pub async fn bind_named(
        store: PathBuf,
        folder: PathBuf,
        offline: bool,
        advertised: String,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Progress>)> {
        fs::create_dir_all(&store)?;
        let key = store.join("identity");
        if !key.exists() {
            let mut f = tempfile::NamedTempFile::new_in(&store)?;
            std::io::Write::write_all(&mut f, &SecretKey::generate().to_bytes())?;
            if let Err(e) = f.persist_noclobber(&key)
                && !key.exists()
            {
                return Err(e.into());
            }
        }
        let secret =
            SecretKey::from_bytes(&fs::read(key)?.try_into().ok().context("Invalid identity")?);
        let config = QuicTransportConfig::builder()
            .stream_receive_window((16u32 << 20).into())
            .receive_window((32u32 << 20).into())
            .build();
        let builder = if offline {
            Endpoint::builder(presets::Minimal)
                .clear_relay_transports()
                .clear_address_lookup()
        } else {
            Endpoint::builder(presets::N0)
        };
        let endpoint = builder
            .secret_key(secret)
            .alpns(vec![ALPN.to_vec()])
            .transport_config(config)
            .bind()
            .await?;
        let mdns = MdnsAddressLookup::builder()
            .service_name("bloop")
            .build(endpoint.id())?;
        let mut stream = mdns.subscribe().await;
        endpoint.address_lookup()?.add(LocalName(mdns, advertised));
        let (events, rx) = mpsc::unbounded_channel();
        let node = Arc::new(Self {
            discovered: watch::channel(endpoint.id()).0,
            endpoint,
            peers: Default::default(),
            jobs: Default::default(),
            folder: Mutex::new(folder),
            trusted: Default::default(),
            offline,
            store,
            shares: Default::default(),
            events,
        });
        let n = node.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    Some(event) = stream.next() => n.discovery(event),
                    incoming = n.endpoint.accept() => {
                        let Some(incoming) = incoming else { break };
                        let n = n.clone();
                        tokio::spawn(async move {
                            if let Ok(c) = incoming.await && n.handle(c).await.is_err() {
                                eprintln!("Incoming transfer interrupted");
                            }
                        });
                    }
                }
            }
        });
        Ok((node, rx))
    }
    fn discovery(&self, event: DiscoveryEvent) {
        match event {
            DiscoveryEvent::Discovered { endpoint_info, .. } => {
                let id = endpoint_info.endpoint_id;
                if id == self.endpoint.id() {
                    return;
                }
                let name = endpoint_info
                    .user_data()
                    .map(|x| {
                        x.to_string()
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(50)
                            .collect::<String>()
                    })
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| fingerprint(id));
                let mut addr = EndpointAddr::new(id);
                for ip in endpoint_info.data.ip_addrs().take(16) {
                    addr = addr.with_ip_addr(*ip);
                }
                let route = device_code(&addr);
                let mut peers = self.peers.lock().unwrap();
                if peers.len() < 1024 || peers.contains_key(&id.to_string()) {
                    peers.insert(id.to_string(), Peer { name, id, route });
                    self.discovered.send_replace(id);
                }
            }
            DiscoveryEvent::Expired { endpoint_id } => {
                self.peers.lock().unwrap().remove(&endpoint_id.to_string());
            }
            _ => {}
        }
    }
    pub fn share(self: &Arc<Self>, s: Share) -> Result<(String, Arc<Job>)> {
        let t = Ticket {
            addr: self.endpoint.addr(),
            token: s.token,
        };
        let j = self.launch(Task::Serve(Box::new(s)))?;
        let mut ticket = t;
        ticket.token = self
            .shares
            .lock()
            .unwrap()
            .get(&j.snapshot().id)
            .context("Ticket expired")?
            .token;
        Ok((ticket.text()?, j))
    }
    pub fn pull(self: &Arc<Self>, t: Ticket) -> Result<Arc<Job>> {
        self.launch(Task::Pull(t))
    }
    pub fn push(self: &Arc<Self>, addr: EndpointAddr, s: Share) -> Result<Arc<Job>> {
        self.launch(Task::Push(addr, Box::new(s)))
    }
    fn revoke(&self, j: &Job) {
        let id = j.snapshot().id;
        self.shares.lock().unwrap().remove(&id);
        let _ = fs::remove_file(self.store.join(format!("{id}.job")));
    }
    pub fn restore(self: &Arc<Self>) -> Result<()> {
        for e in fs::read_dir(&self.store)? {
            let path = e?.path();
            if path.extension().is_some_and(|x| x == "job") {
                self.launch(serde_json::from_slice(&fs::read(path)?)?)?;
            }
        }
        Ok(())
    }
    fn launch(self: &Arc<Self>, task: Task) -> Result<Arc<Job>> {
        let id = match &task {
            Task::Serve(s) => s.manifest.id(),
            Task::Push(a, s) => format!("{}-{}", a.id, s.manifest.id()),
            Task::Pull(t) => format!("get-{}", blake3::hash(&t.token)),
        };
        let mut jobs = self.jobs.lock().unwrap();
        if let Some(j) = jobs.get(&id)
            && !matches!(
                j.snapshot().state.as_str(),
                "Canceled" | "Declined" | "Failed" | "Complete"
            )
        {
            return Ok(j.clone());
        }
        let j = Job::new(id.clone());
        let path = self.store.join(format!("{id}.job"));
        atomic(&path, &serde_json::to_vec(&task)?)?;
        jobs.insert(id.clone(), j.clone());
        drop(jobs);
        let node = self.clone();
        let job = j.clone();
        if let Task::Serve(s) = task {
            job.describe(&s.manifest, true, "".into());
            job.state("Sharing");
            self.shares.lock().unwrap().insert(id.clone(), Arc::new(*s));
            tokio::spawn(async move {
                let mut rx = job.action.subscribe();
                loop {
                    tokio::select! {
                        _=rx.wait_for(|x| *x==Action::Cancel)=>{
                            node.revoke(&job);
                            job.state("Canceled");
                            break;
                        }
                        _=sleep(Duration::from_secs(2))=>{
                            if node.endpoint.is_closed()||!node.shares.lock().unwrap().contains_key(&id){break}
                        }
                    }
                }
            });
        } else {
            tokio::spawn(async move {
                node.run(job.clone(), task).await;
                // A new send may have reused this manifest while the old job finished.
                let jobs = node.jobs.lock().unwrap();
                if !node.endpoint.is_closed()
                    && jobs
                        .get(&id)
                        .is_some_and(|current| Arc::ptr_eq(current, &job))
                {
                    let _ = fs::remove_file(path);
                }
            });
        }
        Ok(j)
    }
}
use iroh::{
    Watcher,
    address_lookup::{self, AddressLookup, EndpointData},
};
#[derive(Debug)]
struct LocalName(MdnsAddressLookup, String);
impl AddressLookup for LocalName {
    fn publish(&self, data: &EndpointData) {
        let mut local = data.clone();
        local.set_user_data(self.1.parse().ok());
        self.0.publish(&local)
    }
    fn resolve(
        &self,
        id: EndpointId,
    ) -> Option<
        std::pin::Pin<
            Box<
                dyn futures_lite::Stream<Item = Result<address_lookup::Item, address_lookup::Error>>
                    + Send,
            >,
        >,
    > {
        self.0.resolve(id)
    }
}
impl Node {
    pub fn online(&self) -> bool {
        self.endpoint
            .home_relay_status()
            .get()
            .iter()
            .any(|x| x.is_connected())
    }
}

/// Public identity and current LAN candidates, never a file capability.
pub fn device_code(addr: &EndpointAddr) -> String {
    std::iter::once(addr.id.to_string())
        .chain(
            addr.ip_addrs()
                .filter(|a| local_candidate(a))
                .map(ToString::to_string),
        )
        .collect::<Vec<_>>()
        .join("@")
}
fn local_candidate(a: &std::net::SocketAddr) -> bool {
    a.port() != 0
        && match a.ip() {
            std::net::IpAddr::V4(v) => v.is_private() || v.is_link_local(),
            std::net::IpAddr::V6(v) => v.is_unique_local(),
        }
}
pub fn parse_device(code: &str) -> Result<EndpointAddr> {
    ensure!(code.len() < 4096, "Device code too long");
    let mut parts = code.trim().split('@');
    let mut addr = EndpointAddr::new(parts.next().unwrap_or_default().parse()?);
    for value in parts {
        let candidate = value.parse()?;
        ensure!(local_candidate(&candidate), "Invalid local address");
        addr = addr.with_ip_addr(candidate);
    }
    Ok(addr)
}
