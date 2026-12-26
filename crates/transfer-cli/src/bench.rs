//! `bloop bench`: how fast is Bloop, and what held it back?
//!
//! Two real nodes in this process send to each other, over loopback or over a
//! channel with added delay and loss. Every case is preceded by a bare stream
//! on the same kind of link, so a result can be read as a share of what the
//! link can do. One JSON object per run goes to stdout, a table to stderr.
//!
//! Everything lives in a temporary folder. The app's own data is never opened.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::time::{sleep, sleep_until, timeout};
use transfer_core::{
    lab::{Channel, Flow, Inlet, Link, Pace, RawEndpoint, fill, raw},
    *,
};

const ALPN_RAW: &[u8] = b"bloop/bench";

/// Panics anywhere in this process. A task that panics would otherwise only
/// show as a failed or stalled transfer.
static PANICS: AtomicU64 = AtomicU64::new(0);
/// How long nothing gets through during the `switch` case.
const OUTAGE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy)]
struct Net {
    /// Round trip in ms. Zero with no loss means plain loopback.
    rtt: u64,
    /// Lost packets in percent, in both directions.
    loss: f64,
    /// Speed of the link in Mbit/s, each way. Zero is unlimited.
    speed: f64,
    /// How long a packet may wait at a full link before it is dropped, in ms.
    /// Home routers range from a few ms to several hundred.
    queue: u64,
}
impl Net {
    /// `RTT[:LOSS[:MBIT[:QUEUE]]]`
    fn parse(text: &str) -> Result<Self> {
        let mut part = text.split(':');
        let mut next = |or: f64| part.next().map_or(Ok(or), str::parse);
        Ok(Self {
            rtt: next(0.)? as u64,
            loss: next(0.)?,
            speed: next(0.)?,
            queue: next(50.)? as u64,
        })
    }
    fn shaped(&self) -> bool {
        self.rtt > 0 || self.loss > 0. || self.speed > 0.
    }
    fn name(&self) -> String {
        if self.speed > 0. {
            let Net {
                rtt,
                loss,
                speed,
                queue,
            } = self;
            format!("{rtt}ms/{loss}%/{speed}Mb/q{queue}")
        } else if self.shaped() {
            format!("{}ms/{}%", self.rtt, self.loss)
        } else {
            "loopback".into()
        }
    }
}
struct Options {
    runs: usize,
    large: u64,
    small: usize,
    seconds: u64,
    cases: Vec<String>,
    nets: Vec<Net>,
    flow: Flow,
    samples: bool,
    label: String,
    /// Reach the other node at this address of this computer.
    at: std::net::IpAddr,
}
fn options(args: &[String]) -> Result<Options> {
    let mut o = Options {
        runs: 5,
        large: 4096,
        small: 5000,
        seconds: 20,
        cases: ["raw", "random", "text", "small", "mixed", "resume"]
            .map(String::from)
            .to_vec(),
        nets: vec![Net::parse("0")?],
        flow: Flow::default(),
        samples: false,
        label: String::new(),
        at: [127, 0, 0, 1].into(),
    };
    let mut args = args.iter();
    while let Some(name) = args.next() {
        if name == "--samples" {
            o.samples = true;
            continue;
        }
        let v = args
            .next()
            .with_context(|| format!("{name} needs a value"))?;
        match name.as_str() {
            "--runs" => o.runs = v.parse()?,
            "--large" => o.large = v.parse()?,
            "--small" => o.small = v.parse()?,
            "--seconds" => o.seconds = v.parse()?,
            "--label" => o.label = v.clone(),
            "--at" => o.at = v.parse()?,
            "--cases" => o.cases = v.split(',').map(Into::into).collect(),
            "--nets" => o.nets = v.split(',').map(Net::parse).collect::<Result<_>>()?,
            // Megabytes: sender, stream, connection.
            "--windows" => {
                let w: Vec<u32> = v.split(',').map(str::parse).collect::<Result<_, _>>()?;
                ensure!(w.len() == 3, "--windows SEND,STREAM,CONNECTION in MB");
                o.flow.send = (w[0] > 0).then(|| (w[0] as u64) << 20);
                o.flow.stream = w[1] << 20;
                o.flow.connection = w[2] << 20;
            }
            "--pace" => {
                o.flow.pace = match v.as_str() {
                    "cubic" => Pace::Cubic,
                    "bbr3" => Pace::Bbr3,
                    _ => bail!("--pace cubic|bbr3"),
                }
            }
            _ => bail!("Unknown option {name}"),
        }
    }
    ensure!(o.runs > 0, "--runs must be at least 1");
    Ok(o)
}

/// What the link between two nodes dropped on purpose.
#[derive(Default)]
struct Dropped {
    /// At random, as on bad Wi-Fi.
    lost: AtomicU64,
    /// Because the link was full.
    queued: AtomicU64,
    /// Set to stop carrying anything at all, as when a network goes away.
    cut: AtomicBool,
    /// Set once the link has become a slower one, as after a handover.
    moved: AtomicBool,
}
impl Dropped {
    fn view(&self) -> Value {
        json!({"at_random": self.lost.load(Relaxed), "link_full": self.queued.load(Relaxed)})
    }
}
/// Carry packets one way, late, and leave some out.
async fn carry(mut from: Channel, to: Inlet, mut net: Net, dropped: Arc<Dropped>, mut seed: u64) {
    let mut delay = Duration::from_micros(net.rtt * 500);
    let mut waiting: VecDeque<(tokio::time::Instant, Vec<u8>)> = VecDeque::new();
    // When the link has sent everything already on it.
    let mut free = tokio::time::Instant::now();
    let patience = Duration::from_millis(net.queue);
    loop {
        let due = waiting.front().map(|w| w.0);
        tokio::select! {
            biased;
            _ = async { sleep_until(due.unwrap()).await }, if due.is_some() => {
                let now = tokio::time::Instant::now();
                while waiting.front().is_some_and(|w| w.0 <= now) {
                    to.received(waiting.pop_front().unwrap().1);
                }
            }
            bundle = from.next() => {
                let Some(bundle) = bundle else { return };
                let now = tokio::time::Instant::now();
                if dropped.moved.load(Relaxed) && delay == Duration::from_micros(net.rtt * 500) {
                    // Four times as far and a quarter as fast.
                    delay *= 4;
                    net.speed = if net.speed > 0. { net.speed / 4. } else { 100. };
                }
                free = free.max(now);
                let mut kept = Vec::with_capacity(bundle.len());
                let mut rest = &bundle[..];
                while rest.len() > 2 {
                    let n = 2 + u16::from_be_bytes([rest[0], rest[1]]) as usize;
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    if dropped.cut.load(Relaxed) {
                    } else if ((seed % 1_000_000) as f64) < net.loss * 10_000. {
                        dropped.lost.fetch_add(1, Relaxed);
                    } else if net.speed > 0. && free - now > patience {
                        dropped.queued.fetch_add(1, Relaxed);
                    } else {
                        if net.speed > 0. {
                            free += Duration::from_secs_f64(n as f64 * 8. / net.speed / 1e6);
                        }
                        kept.extend_from_slice(&rest[..n]);
                    }
                    rest = &rest[n..];
                }
                waiting.push_back((free + delay, kept));
            }
        }
    }
}
fn join(a: Channel, b: Channel, net: Net) -> Arc<Dropped> {
    let dropped = Arc::new(Dropped::default());
    let (to_a, to_b) = (a.inlet(), b.inlet());
    tokio::spawn(carry(a, to_b, net, dropped.clone(), 0x9E37_79B9_7F4A_7C15));
    tokio::spawn(carry(b, to_a, net, dropped.clone(), 0xD1B5_4A32_D192_ED03));
    dropped
}

/// The selected path right now, and the counters that explain its speed.
fn path_now(c: &Link) -> Value {
    let paths = c.paths();
    let Some(p) = paths
        .iter()
        .find(|p| p.is_selected())
        .or(paths.iter().next())
    else {
        return json!({"type": "none"});
    };
    let s = p.stats();
    json!({
        "type": if p.is_relay() { "relay" } else if p.is_ip() { "direct" } else { "channel" },
        "remote": p.remote_addr().to_string(),
        "open_paths": paths.len(),
        "rtt_ms": s.rtt.as_secs_f64() * 1e3,
        "cwnd": s.cwnd,
        "mtu": s.current_mtu,
        "sent_packets": s.sent_packets,
        "lost_packets": s.lost_packets,
        "lost_bytes": s.lost_bytes,
        "congestion_events": s.congestion_events,
        "spurious_congestion_events": s.spurious_congestion_events,
        "black_holes": s.black_holes_detected,
    })
}
/// Totals for the whole connection. QUIC never resends a packet; it sends the
/// lost bytes again in new ones, so `lost_bytes` is what was retransmitted.
fn totals(c: &Link) -> Value {
    let s = c.stats();
    json!({
        "sent_packets": s.sent_packets,
        "sent_bytes": s.sent_bytes,
        "lost_packets": s.lost_packets,
        "retransmitted_bytes_estimate": s.lost_bytes,
        "udp_datagrams": s.udp_tx.datagrams,
        "sender_blocked_by_connection_window": s.frame_tx.data_blocked,
        "sender_blocked_by_stream_window": s.frame_tx.stream_data_blocked,
        "window_updates_received": s.frame_rx.max_data + s.frame_rx.max_stream_data,
    })
}
/// Follow a connection until told to stop.
struct Watch {
    stop: tokio::sync::oneshot::Sender<()>,
    task: tokio::task::JoinHandle<Value>,
}
impl Watch {
    fn start(get: impl Fn() -> Option<Link> + Send + 'static, keep: bool) -> Self {
        let (stop, mut stopped) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            let began = Instant::now();
            let mut last: Option<Link> = None;
            let (mut samples, mut remotes) = (vec![], vec![]);
            let (mut rtts, mut cwnds) = (vec![], vec![]);
            loop {
                if let Some(c) = get() {
                    last = Some(c);
                }
                if let Some(c) = &last
                    && c.close_reason().is_none()
                {
                    let mut now = path_now(c);
                    let remote = format!("{} {}", now["type"], now["remote"]);
                    if remotes.last() != Some(&remote) {
                        remotes.push(remote);
                    }
                    if let Some(r) = now["rtt_ms"].as_f64() {
                        rtts.push(r);
                    }
                    if let Some(w) = now["cwnd"].as_f64() {
                        cwnds.push(w);
                    }
                    now["at_ms"] = json!(began.elapsed().as_millis() as u64);
                    samples.push(now);
                }
                tokio::select! {
                    _ = sleep(Duration::from_millis(100)) => {}
                    _ = &mut stopped => break,
                }
            }
            let end = samples.last().cloned().unwrap_or(Value::Null);
            let mut v = json!({
                "path": end["type"],
                "mtu": end["mtu"],
                "path_changes": remotes.len().saturating_sub(1),
                "paths_used": remotes,
                "rtt_ms_median": middle(&mut rtts),
                "rtt_ms_max": rtts.iter().copied().fold(0., f64::max),
                "cwnd_median": middle(&mut cwnds),
                "congestion_events": end["congestion_events"],
                "spurious_congestion_events": end["spurious_congestion_events"],
                "totals": last.as_ref().map(totals),
            });
            if keep {
                v["samples"] = json!(samples);
            }
            v
        });
        Self { stop, task }
    }
    async fn end(self) -> Result<Value> {
        let _ = self.stop.send(());
        Ok(self.task.await?)
    }
}
fn middle(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or_default()
}

/// Send and receive buffer sizes the system granted to this process's UDP
/// sockets, as (send, receive) with how many sockets have them.
#[cfg(unix)]
fn granted() -> Value {
    let get = |fd, name| {
        let (mut v, mut len) = (0i32, size_of::<i32>() as libc::socklen_t);
        // SAFETY: `v` and `len` are valid for the call and match the option.
        let r =
            unsafe { libc::getsockopt(fd, libc::SOL_SOCKET, name, (&raw mut v).cast(), &mut len) };
        (r == 0).then_some(v)
    };
    let mut found = BTreeMap::<String, usize>::new();
    for fd in 0..1024 {
        if get(fd, libc::SO_TYPE) == Some(libc::SOCK_DGRAM)
            && let (Some(s), Some(r)) = (get(fd, libc::SO_SNDBUF), get(fd, libc::SO_RCVBUF))
        {
            *found.entry(format!("send={s} receive={r}")).or_default() += 1;
        }
    }
    json!(found)
}
#[cfg(not(unix))]
fn granted() -> Value {
    // Windows cannot list a process's sockets this way. iroh asks for 7 MB and
    // Windows normally grants what is asked, but that is not read back here.
    Value::Null
}
/// UDP packets this whole computer dropped because a socket buffer was full.
fn full_buffers() -> Option<u64> {
    let out = std::process::Command::new("netstat")
        .args(["-s", "-p", "udp"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let line = text.lines().find(|l| l.contains("full socket buffers"))?;
    line.split_whitespace().next()?.parse().ok()
}
/// Processor seconds this process has used.
#[cfg(unix)]
fn cpu() -> f64 {
    // SAFETY: `u` is plain data that the call fills in.
    let u = unsafe {
        let mut u: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut u);
        u
    };
    let s = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
    s(u.ru_utime) + s(u.ru_stime)
}
#[cfg(not(unix))]
fn cpu() -> f64 {
    0.
}

fn local(n: &RawEndpoint, at: std::net::IpAddr) -> Result<EndpointAddr> {
    let sockets = n.bound_sockets();
    let port = sockets.iter().find(|a| a.is_ipv4()).context("No IPv4")?;
    Ok(EndpointAddr::new(n.id()).with_ip_addr((at, port.port()).into()))
}

/// The bare link: one stream, no files, no hashing.
async fn bare(o: &Options, net: Net, bytes: u64) -> Result<Value> {
    let flow = Flow {
        channels_only: net.shaped(),
        ..o.flow
    };
    let (a, ways_a) = raw(flow, ALPN_RAW).await?;
    let (b, ways_b) = raw(flow, ALPN_RAW).await?;
    let mut to = EndpointAddr::new(b.id());
    let dropped = if net.shaped() {
        let d = join(ways_a.attach(b.id()), ways_b.attach(a.id()), net);
        to.addrs.extend(ways_a.route(b.id()));
        Some(d)
    } else {
        to = local(&b, o.at)?;
        None
    };
    let got = Arc::new(AtomicU64::new(0));
    let (count, server) = (got.clone(), b.clone());
    let sink = tokio::spawn(async move {
        let c = server.accept().await.context("Closed")?.await?;
        let (mut s, mut r) = c.accept_bi().await?;
        while let Some(chunk) = r.read_chunk(CHUNK).await? {
            count.fetch_add(chunk.len() as u64, Relaxed);
        }
        s.write_all(b"k").await?;
        s.finish()?;
        c.closed().await;
        anyhow::Ok(())
    });
    let c = timeout(Duration::from_secs(20), a.connect(to, ALPN_RAW)).await??;
    let link = c.clone();
    let watch = Watch::start(move || Some(link.clone()), o.samples);
    let (began, used, full) = (Instant::now(), cpu(), full_buffers());
    let work = async {
        let (mut s, mut r) = c.open_bi().await?;
        let block = vec![0x5a; CHUNK];
        let mut left = bytes;
        while left > 0 {
            let n = left.min(CHUNK as u64) as usize;
            s.write_all(&block[..n]).await?;
            left -= n as u64;
        }
        s.finish()?;
        r.read_to_end(1).await?;
        anyhow::Ok(())
    };
    let whole = match timeout(Duration::from_secs(o.seconds), work).await {
        Ok(r) => {
            r?;
            true
        }
        Err(_) => false,
    };
    let (took, moved) = (began.elapsed().as_secs_f64(), got.load(Relaxed));
    let mut v = watch.end().await?;
    v["seconds"] = json!(took);
    v["bytes"] = json!(moved);
    v["complete"] = json!(whole);
    v["mb_per_s"] = json!(moved as f64 / took / 1e6);
    v["cpu_seconds"] = json!(cpu() - used);
    v["udp_buffers"] = granted();
    v["system_full_buffer_drops"] = json!(since(full));
    v["dropped_on_purpose"] = json!(dropped.map(|d| d.view()));
    c.close(0u32.into(), b"");
    let _ = timeout(Duration::from_secs(2), sink).await;
    a.close().await;
    b.close().await;
    Ok(v)
}
fn since(before: Option<u64>) -> Option<u64> {
    Some(full_buffers()?.saturating_sub(before?))
}

/// One whole transfer between two nodes, the way the app does it.
async fn transfer(o: &Options, net: Net, dir: &Path, source: &Path, case: &str) -> Result<Value> {
    // A handover: nothing gets through for a while, then a slower link.
    let switch = case == "switch";
    ensure!(!switch || net.shaped(), "switch needs a shaped net");
    let flow = Flow {
        channels_only: net.shaped(),
        ..o.flow
    };
    let run = tempfile::tempdir_in(dir)?;
    let out = run.path().join("out");
    let (a, _ea) = Node::bind_lab(run.path().join("a"), run.path().join("aout"), flow).await?;
    let (b, _eb) = Node::bind_lab(run.path().join("b"), out.clone(), flow).await?;
    b.trusted.lock().unwrap().push(a.endpoint.id().to_string());
    let (to, dropped) = if net.shaped() {
        let (ia, ib) = (a.endpoint.id(), b.endpoint.id());
        (
            EndpointAddr::new(ib),
            Some(join(a.lab_attach(ib), b.lab_attach(ia), net)),
        )
    } else {
        (local(&b.endpoint, o.at)?, None)
    };
    let (began, used, full) = (Instant::now(), cpu(), full_buffers());
    let src = source.to_path_buf();
    let share = tokio::task::spawn_blocking(move || list(vec![src])).await??;
    let prepared = began.elapsed().as_secs_f64();
    let total = share.manifest.total();
    let job = a.push(to, share)?;
    let link = job.clone();
    let watch = Watch::start(move || link.link(), o.samples);
    let arriving = || {
        let jobs = b.jobs.lock().unwrap();
        jobs.values().next().map(|j| (j.clone(), j.snapshot()))
    };
    let sending = Instant::now();
    let (mut first, mut stopped) = (None, case != "resume");
    // Pause on each side in turn, or take the first network away, once.
    let (mut paused, mut cut) = (0, false);
    let mut moved_at = Instant::now();
    let (mut last_done, mut longest) = (0, Duration::ZERO);
    let limit = Duration::from_secs(if net.shaped() { o.seconds } else { 600 });
    let mut whole = false;
    let result = loop {
        if let Some((there, p)) = arriving() {
            if p.done > 0 && first.is_none() {
                first = Some(began.elapsed().as_secs_f64());
            }
            if !stopped && p.done * 2 >= p.total {
                stopped = true;
                there.disconnect();
            }
            if p.done != last_done {
                if first.is_some() {
                    longest = longest.max(moved_at.elapsed());
                }
                (last_done, moved_at) = (p.done, Instant::now());
            }
            if case == "pause"
                && (paused == 0 && p.done * 4 >= p.total
                    || paused == 1 && p.done * 5 >= p.total * 3)
            {
                let held = if paused == 0 { &job } else { &there };
                held.action.send_replace(Action::Pause);
                sleep(Duration::from_millis(1500)).await;
                held.action.send_replace(Action::Run);
                paused += 1;
                moved_at = Instant::now();
            }
            if switch && !cut && p.done * 2 >= p.total {
                cut = true;
                if let Some(d) = &dropped {
                    d.cut.store(true, Relaxed);
                    let d = d.clone();
                    tokio::spawn(async move {
                        sleep(OUTAGE).await;
                        d.moved.store(true, Relaxed);
                        d.cut.store(false, Relaxed);
                    });
                }
            }
        }
        tokio::select! {
            r = job.wait() => { whole = r.is_ok(); break r }
            _ = sleep(Duration::from_millis(5)) => {}
        }
        if sending.elapsed() > limit {
            break Ok(());
        }
    };
    let (took, moving) = (
        began.elapsed().as_secs_f64(),
        sending.elapsed().as_secs_f64(),
    );
    result?;
    let at = arriving().map(|x| x.1).unwrap_or_default();
    // Resumed bytes are counted again by the engine when a link is replaced.
    let moved = if whole { total } else { at.done };
    let mut v = watch.end().await?;
    v["prepare_seconds"] = json!(prepared);
    v["first_byte_seconds"] = json!(first);
    v["transfer_seconds"] = json!(moving);
    v["seconds"] = json!(took);
    v["bytes"] = json!(moved);
    v["complete"] = json!(whole);
    v["resumed_bytes"] = json!(at.resumed);
    if !whole && first.is_some() {
        longest = longest.max(moved_at.elapsed());
    }
    v["longest_stall_seconds"] = json!(longest.as_secs_f64());
    v["pauses"] = json!(paused);
    v["network_cut"] = json!(cut);
    v["mb_per_s"] = json!(moved as f64 / moving / 1e6);
    v["mb_per_s_with_prepare"] = json!(moved as f64 / took / 1e6);
    v["cpu_seconds"] = json!(cpu() - used);
    v["udp_buffers"] = granted();
    v["system_full_buffer_drops"] = json!(since(full));
    v["dropped_on_purpose"] = json!(dropped.map(|d| d.view()));
    job.action.send_replace(Action::Cancel);
    if whole {
        let name = source.file_name().context("No name")?;
        same(source, &out.join(name))?;
    }
    a.endpoint.close().await;
    b.endpoint.close().await;
    Ok(v)
}
/// A speed only counts if everything arrived as it was.
fn same(a: &Path, b: &Path) -> Result<()> {
    if a.is_dir() {
        for e in std::fs::read_dir(a)? {
            let e = e?;
            same(&e.path(), &b.join(e.file_name()))?;
        }
        return Ok(());
    }
    ensure!(
        a.metadata()?.len() == b.metadata()?.len() && hash(a)? == hash(b)?,
        "{} arrived different",
        b.display()
    );
    Ok(())
}
fn sources(o: &Options, dir: &Path) -> Result<BTreeMap<&'static str, PathBuf>> {
    let mut all = BTreeMap::new();
    let want = |n: &str| o.cases.iter().any(|c| c == n);
    let large = o.large * 1_000_000;
    if want("random") || want("resume") || want("pause") || want("switch") {
        let p = dir.join("random.bin");
        fill(&p, large, 1, false)?;
        all.insert("random", p.clone());
        all.insert("resume", p);
    }
    if want("text") {
        let p = dir.join("log.txt");
        fill(&p, large, 2, true)?;
        all.insert("text", p);
    }
    if want("small") {
        let p = dir.join("small");
        for i in 0..o.small {
            let d = p.join(format!("{}", i % 50));
            std::fs::create_dir_all(&d)?;
            // 1 to 32 KB, like source code, notes and thumbnails.
            let n = 1024 + (i as u64 * 7919) % (31 * 1024);
            fill(&d.join(format!("{i}.dat")), n, i as u64, i % 2 == 0)?;
        }
        all.insert("small", p);
    }
    if want("mixed") {
        let p = dir.join("mixed");
        std::fs::create_dir_all(&p)?;
        for i in 0..o.small / 5 {
            let n = 1024 + (i as u64 * 7919) % (31 * 1024);
            fill(&p.join(format!("{i}.txt")), n, i as u64, true)?;
        }
        for i in 0..40 {
            fill(&p.join(format!("IMG_{i}.jpg")), 5_000_000, i, false)?;
        }
        fill(&p.join("clip.mov"), large / 4, 9, false)?;
        all.insert("mixed", p);
    }
    Ok(all)
}
pub async fn main(args: &[String]) -> Result<()> {
    let o = options(args)?;
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        PANICS.fetch_add(1, Relaxed);
        report(info);
    }));
    let dir = tempfile::Builder::new().prefix("bloop-bench").tempdir()?;
    eprintln!("Making test files in {}", dir.path().display());
    let files = sources(&o, dir.path())?;
    let mut table = vec![];
    for net in &o.nets {
        for case in &o.cases {
            let (mut speeds, mut walls) = (vec![], vec![]);
            for run in 0..o.runs {
                let mut v = match (case.as_str(), files.get(case.as_str())) {
                    ("raw", _) => bare(&o, *net, o.large * 1_000_000).await,
                    (_, Some(f)) => transfer(&o, *net, dir.path(), f, case).await,
                    ("pause" | "switch", None) => {
                        let f = files.get("random").context("No test file")?;
                        transfer(&o, *net, dir.path(), f, case).await
                    }
                    _ => bail!("Unknown case {case}"),
                }
                .with_context(|| format!("{case} on {}", net.name()))?;
                v["panics"] = json!(PANICS.load(Relaxed));
                v["label"] = json!(o.label);
                v["net"] = json!(net.name());
                v["case"] = json!(case);
                v["run"] = json!(run);
                v["flow"] = json!(format!("{:?}", o.flow));
                println!("{v}");
                eprintln!(
                    "{:>10} {:>7} #{run}  {:7.1} MB/s  {:6.2} s  lost {}  rtt {:.1} ms",
                    net.name(),
                    case,
                    v["mb_per_s"].as_f64().unwrap_or_default(),
                    v["seconds"].as_f64().unwrap_or_default(),
                    v["totals"]["lost_packets"],
                    v["rtt_ms_median"].as_f64().unwrap_or_default(),
                );
                speeds.push(v["mb_per_s"].as_f64().unwrap_or_default());
                walls.push(v["seconds"].as_f64().unwrap_or_default());
            }
            let slowest = speeds.iter().copied().fold(f64::MAX, f64::min);
            table.push(format!(
                "{:>10} {:>7}  median {:7.1}  worst {:7.1} MB/s   {:6.2} s in all",
                net.name(),
                case,
                middle(&mut speeds),
                slowest,
                middle(&mut walls)
            ));
        }
    }
    eprintln!("\n{}", table.join("\n"));
    Ok(())
}
