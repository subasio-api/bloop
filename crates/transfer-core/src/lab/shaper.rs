//! A made-up network between two nodes in one process: slow, far away, lossy
//! and uneven as asked. Used by `bloop bench` and the tests.
use super::*;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use tokio::time::sleep_until;

#[derive(Clone, Copy, Debug)]
pub struct Net {
    /// Round trip in ms. Zero with no loss means plain loopback.
    pub rtt: u64,
    /// Lost packets in percent, in both directions.
    pub loss: f64,
    /// Speed of the link in Mbit/s, each way. Zero is unlimited.
    pub speed: f64,
    /// How long a packet may wait at a full link before it is dropped, in ms.
    /// Home routers range from a few ms to several hundred.
    pub queue: u64,
    /// Each packet is late by up to this much more, in ms, at random. Then they
    /// also overtake each other.
    pub jitter: u64,
}
impl Net {
    /// `RTT[:LOSS[:MBIT[:QUEUE[:JITTER]]]]`
    pub fn parse(text: &str) -> Result<Self> {
        let mut part = text.split(':');
        let mut next = |or: f64| part.next().map_or(Ok(or), str::parse);
        Ok(Self {
            rtt: next(0.)? as u64,
            loss: next(0.)?,
            speed: next(0.)?,
            queue: next(50.)? as u64,
            jitter: next(0.)? as u64,
        })
    }
    pub fn shaped(&self) -> bool {
        self.rtt > 0 || self.loss > 0. || self.speed > 0. || self.jitter > 0
    }
    pub fn name(&self) -> String {
        if self.speed > 0. {
            let Net {
                rtt,
                loss,
                speed,
                queue,
                ..
            } = self;
            format!("{rtt}ms/{loss}%/{speed}Mb/q{queue}")
        } else if self.shaped() {
            format!("{}ms/{}%", self.rtt, self.loss)
        } else {
            "loopback".into()
        }
    }
}
/// What the link between two nodes dropped on purpose.
#[derive(Default)]
pub struct Dropped {
    /// At random, as on bad Wi-Fi.
    pub lost: AtomicU64,
    /// Because the link was full.
    pub queued: AtomicU64,
    /// Set to stop carrying anything at all, as when a network goes away.
    pub cut: AtomicBool,
    /// Set once the link has become a slower one, as after a handover.
    pub moved: AtomicBool,
}
impl Dropped {
    pub fn view(&self) -> Value {
        json!({"at_random": self.lost.load(Relaxed), "link_full": self.queued.load(Relaxed)})
    }
}
/// Carry packets one way, late, and leave some out.
async fn carry(mut from: Channel, to: Inlet, mut net: Net, dropped: Arc<Dropped>, mut seed: u64) {
    let mut delay = Duration::from_micros(net.rtt * 500);
    let mut waiting: BTreeMap<(tokio::time::Instant, u64), Vec<u8>> = BTreeMap::new();
    let mut count = 0;
    // When the link has sent everything already on it.
    let mut free = tokio::time::Instant::now();
    let patience = Duration::from_millis(net.queue);
    loop {
        let due = waiting.first_key_value().map(|w| w.0.0);
        tokio::select! {
            biased;
            _ = async { sleep_until(due.unwrap()).await }, if due.is_some() => {
                let now = tokio::time::Instant::now();
                while let Some(next) = waiting.first_entry()
                    && next.key().0 <= now
                {
                    to.received(next.remove());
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
                        if net.jitter > 0 {
                            let more = Duration::from_micros((seed >> 20) % (net.jitter * 1000));
                            count += 1;
                            waiting.insert((free + delay + more, count), rest[..n].to_vec());
                        } else {
                            kept.extend_from_slice(&rest[..n]);
                        }
                    }
                    rest = &rest[n..];
                }
                count += 1;
                waiting.insert((free + delay, count), kept);
            }
        }
    }
}
/// Everything between these two channels goes over a link like `net`.
pub fn join(a: Channel, b: Channel, net: Net) -> Arc<Dropped> {
    let dropped = Arc::new(Dropped::default());
    let (to_a, to_b) = (a.inlet(), b.inlet());
    tokio::spawn(carry(a, to_b, net, dropped.clone(), 0x9E37_79B9_7F4A_7C15));
    tokio::spawn(carry(b, to_a, net, dropped.clone(), 0xD1B5_4A32_D192_ED03));
    dropped
}
