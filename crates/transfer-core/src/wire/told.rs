//! How far a transfer is. What a sender has handed to its own computer may still wait
//! there for minutes on a slow line, and a piece takes that long too. So the receiver
//! counts bytes as they come, and tells the sender.
use super::*;

/// How often the sender hears of it.
const TELL: Duration = Duration::from_millis(200);

/// Bytes of a piece that is not whole yet. They are shown at once, and not any more if the
/// piece never becomes whole.
pub(super) struct Arriving {
    pub job: Arc<Job>,
    shown: u64,
}
impl Arriving {
    pub fn new(job: &Arc<Job>) -> Self {
        let job = job.clone();
        Self { job, shown: 0 }
    }
    /// So much of it is here now.
    fn grow(&mut self, now: u64) {
        let new = now.saturating_sub(self.shown);
        let mut p = self.job.info.lock().unwrap();
        self.job.arriving.fetch_add(new, Ordering::Relaxed);
        self.shown += new;
        self.job.feel(&mut p);
    }
    /// The piece is checked and written.
    pub fn land(mut self, n: u64) {
        let mut p = self.job.info.lock().unwrap();
        let shown = std::mem::take(&mut self.shown);
        self.job.arriving.fetch_sub(shown, Ordering::Relaxed);
        p.done += n;
        self.job.feel(&mut p);
    }
}
impl Drop for Arriving {
    fn drop(&mut self) {
        self.job.arriving.fetch_sub(self.shown, Ordering::Relaxed);
    }
}
/// Read one piece of `len` bytes, which are `n` once unpacked.
pub(super) async fn piece(
    j: &Arc<Job>,
    r: &mut RecvStream,
    len: usize,
    n: usize,
) -> Result<(Vec<u8>, Arriving)> {
    let mut here = Arriving::new(j);
    let (mut bytes, mut at) = (vec![0; len], 0);
    while at < len {
        at += r.read(&mut bytes[at..]).await?.context("Ended early")?;
        here.grow((at as u64) * (n as u64) / (len as u64));
    }
    Ok((bytes, here))
}

/// Tells the sender for as long as this is kept.
pub(super) struct Telling(Option<tokio::task::JoinHandle<()>>);
impl Telling {
    /// `said`: the sender said its release, so it is new enough to be asked for
    /// something it may not know.
    pub async fn new(c: &Connection, j: &Arc<Job>, said: bool) -> Self {
        if c.alpn() != ALPN2 && !said {
            return Self(None);
        }
        // Before any file is asked for, so the sender never has to guess.
        let Ok(mut s) = tell(c, j).await else {
            return Self(None);
        };
        let j = j.clone();
        Self(Some(tokio::spawn(async move {
            let mut last = (0, 0);
            loop {
                sleep(TELL).await;
                let now = reached(&j);
                if now != last && say(&mut s, now).await.is_err() {
                    return;
                }
                last = now;
            }
        })))
    }
}
impl Drop for Telling {
    fn drop(&mut self) {
        if let Some(task) = &self.0 {
            task.abort();
        }
    }
}
fn reached(j: &Job) -> (u64, u64) {
    let p = j.info.lock().unwrap();
    (j.so_far(&p), p.resumed)
}
async fn tell(c: &Connection, j: &Job) -> Result<SendStream> {
    let (mut s, _) = c.open_bi().await?;
    s.write_u32(TOLD).await?;
    say(&mut s, reached(j)).await?;
    Ok(s)
}
async fn say(s: &mut SendStream, (done, before): (u64, u64)) -> Result<()> {
    let mut both = [0; 16];
    both[..8].copy_from_slice(&done.to_be_bytes());
    both[8..].copy_from_slice(&before.to_be_bytes());
    Ok(s.write_all(&both).await?)
}
/// What the receiver says, until the transfer or the connection ends.
pub(super) async fn hear(j: Arc<Job>, mut r: RecvStream) {
    if !j.begin_told() {
        return;
    }
    while let (Ok(done), Ok(before)) = (r.read_u64().await, r.read_u64().await) {
        if !j.told(done, before) {
            return;
        }
    }
}
impl Job {
    /// From now on the receiver says how far it is. Only one at a time does.
    fn begin_told(&self) -> bool {
        let p = self.info.lock().unwrap();
        let mut sent = self.sent.lock().unwrap();
        let new = sent.is_none() && p.state == "Transferring";
        if new {
            *sent = Some((p.done, p.resumed));
        }
        new
    }
    fn told(&self, done: u64, before: u64) -> bool {
        let mut p = self.info.lock().unwrap();
        if self.sent.lock().unwrap().is_none() {
            return false;
        }
        let done = done.min(p.total);
        let before = before.min(done);
        let was = (p.done, p.resumed);
        (p.done, p.resumed) = (done, before);
        {
            let mut s = self.sample.lock().unwrap();
            s.1 = (s.1 + before.saturating_sub(was.1)).min(done);
        }
        if was.0 != done {
            self.feel(&mut p);
        }
        true
    }
    /// The receiver has everything it asked for.
    pub(super) fn arrived(&self) {
        let mut p = self.info.lock().unwrap();
        if let Some(sent) = self.sent.lock().unwrap().take() {
            (p.done, p.resumed) = sent;
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::lab::{Flow, Net, join};

    /// Two computers whose only way to each other is this line, or `lanes` too.
    pub async fn two(d: &Path, net: Net, lanes: bool) -> (Arc<Node>, Arc<Node>, EndpointAddr) {
        let bind = async |name: &str| {
            let at = d.join(name);
            let (store, out) = (at.join("store"), at.join("out"));
            let flow = Flow {
                alone: true,
                channels_only: !lanes,
                wall: lanes,
                ..Default::default()
            };
            let node = Node::bind_lab_with(store, out, flow, Modules::NONE).await;
            node.unwrap().0
        };
        let (a, b) = (bind("a").await, bind("b").await);
        let (ia, ib) = (a.endpoint.id(), b.endpoint.id());
        join(a.lab_attach(ib), b.lab_attach(ia), net);
        let mut to = EndpointAddr::new(ib);
        to.addrs.extend(a.direct.route(ib));
        (a, b, to)
    }
    pub async fn asked(b: &Node) -> Arc<Job> {
        let job = timeout(Duration::from_secs(20), async {
            loop {
                if let Some(j) = b.jobs.lock().unwrap().values().next() {
                    return j.clone();
                }
                sleep(Duration::from_millis(20)).await;
            }
        });
        job.await.unwrap()
    }
    /// A line that breaks now and then is no reason to wait longer each time: it worked a
    /// moment ago.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_transfer_that_moves_goes_on_at_once_after_every_break() {
        let d = tempfile::tempdir().unwrap();
        let net = Net {
            rtt: 20,
            loss: 0.,
            speed: 16.,
            queue: 100,
            jitter: 0,
        };
        let (a, b, to) = two(d.path(), net, false).await;
        let file = d.path().join("film.bin");
        crate::lab::fill(&file, 40 << 20, 7, false).unwrap();
        let sends = a.push(to, prepare(vec![file]).unwrap()).unwrap();
        asked(&b).await.accept(None);
        let moves = async || {
            let new = async {
                while !matches!(sends.snapshot(), p if p.state == "Transferring" && p.done >= p.resumed + 1_500_000)
                {
                    sleep(Duration::from_millis(20)).await;
                }
            };
            timeout(Duration::from_secs(20), new).await.unwrap();
        };
        moves().await;
        for n in 0..4 {
            let from = Instant::now();
            sends.disconnect();
            sleep(Duration::from_millis(100)).await;
            moves().await;
            assert!(
                from.elapsed() < Duration::from_secs(4),
                "{n}: {:?}",
                from.elapsed()
            );
        }
        sends.action.send_replace(Action::Cancel);
    }
    /// On a slow line both screens show the truth all the time: how much is there, and
    /// how fast it goes.
    #[tokio::test(flavor = "multi_thread")]
    async fn both_ends_show_how_much_has_really_arrived() {
        let d = tempfile::tempdir().unwrap();
        // A busy public relay: 0.25 MB/s.
        let net = Net {
            rtt: 60,
            loss: 0.,
            speed: 2.,
            queue: 200,
            jitter: 0,
        };
        let (a, b, to) = two(d.path(), net, false).await;
        let file = d.path().join("film.bin");
        let size = 1_700_000;
        crate::lab::fill(&file, size, 7, false).unwrap();
        let sends = a.push(to, prepare(vec![file]).unwrap()).unwrap();
        let gets = asked(&b).await;
        gets.accept(None);
        let (mut last, mut seen) = (0, 0);
        let start = Instant::now();
        while !sends.ended() || !gets.ended() {
            assert!(start.elapsed() < Duration::from_secs(40), "too slow");
            sleep(Duration::from_millis(500)).await;
            let (s, g) = (sends.snapshot(), gets.snapshot());
            if s.state != "Transferring" || g.state != "Transferring" || g.done == size {
                continue;
            }
            seen += 1;
            assert!(!s.stalled && !g.stalled, "{} {}", s.done, g.done);
            assert!(s.done <= g.done + 50_000, "{} of {}", s.done, g.done);
            // Never more than the line can do, and never nothing.
            assert!(
                g.done > last && g.done - last < 400_000,
                "{last} {}",
                g.done
            );
            last = g.done;
            if seen > 4 {
                for (who, p) in [("sends", &s), ("gets", &g)] {
                    assert!((0.1..0.4).contains(&p.speed), "{who} {}", p.speed);
                }
            }
        }
        assert!(seen > 6, "{seen}");
        for j in [&sends, &gets] {
            let p = j.snapshot();
            assert_eq!(
                (p.state.as_str(), p.done),
                ("Complete", size),
                "{}",
                p.error
            );
        }
    }
}
