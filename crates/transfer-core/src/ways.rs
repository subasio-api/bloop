//! The way between two computers. Everything Bloop does profits from a direct one: a
//! public relay lets only some hundred kbit/s through. A connection that had to begin on
//! one goes on looking, and moves over by itself while it is used.
use super::*;
use iroh::endpoint::{PathEvent, PathEventStream};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

/// How often a direct way is looked for again. One try takes about 4 seconds, and iroh
/// begins the next only after a minute, unless an address is new.
const LOOK: Duration = Duration::from_secs(6);

/// An address anybody could send to.
pub(crate) fn public(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    let shared = a == 100 && (64..128).contains(&b);
    let own = ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified();
    !own && !shared
}

fn relayed(c: &Connection) -> bool {
    let paths = c.paths();
    let mut chosen = paths.iter().filter(|p| p.is_selected());
    chosen.any(|p| p.is_relay() || cfg!(test) && !p.is_ip())
}
/// Another address this computer may be reached at. Many routers keep the port, or give
/// every new place that is spoken to the next one. `known`: what others saw it come from.
fn guess(known: &[SocketAddr], bound: u16, n: usize) -> Option<SocketAddr> {
    let seen = known.iter().rev().find(|a| match a.ip() {
        IpAddr::V4(ip) => public(ip),
        IpAddr::V6(_) => false,
    })?;
    let next = |by: i32| u16::try_from(i32::from(seen.port()) + by).ok();
    let ports = [Some(bound), next(1), next(2), next(-1), next(3), next(4)];
    let mut ports = ports.into_iter().flatten().filter(|p| {
        let new = SocketAddr::new(seen.ip(), *p);
        *p >= 1024 && !known.contains(&new)
    });
    let count = ports.clone().count().max(1);
    Some(SocketAddr::new(seen.ip(), ports.nth(n % count)?))
}

/// What this computer calls an address of its own, for now.
pub(crate) struct Called(Endpoint, SocketAddr);
impl Called {
    pub async fn new(endpoint: &Endpoint, at: SocketAddr) -> Self {
        let new = Called(endpoint.clone(), at);
        endpoint.add_external_addr(at).await;
        new
    }
}
impl Drop for Called {
    fn drop(&mut self) {
        let (endpoint, at) = (self.0.clone(), self.1);
        tokio::spawn(async move { endpoint.remove_external_addr(&at).await });
    }
}
/// Looks for a direct way again and again while there is none.
pub(crate) struct Looks {
    endpoint: Endpoint,
    /// Announced so that it is looked for again, when, and how often so far.
    called: Option<Called>,
    at: Option<Instant>,
    n: usize,
}
impl Looks {
    pub fn new(endpoint: &Endpoint) -> Self {
        Self {
            endpoint: endpoint.clone(),
            called: None,
            at: None,
            n: 0,
        }
    }
    /// To be called often while the connection is used.
    pub async fn again(&mut self, c: &Connection) {
        let Looks {
            endpoint,
            called,
            at,
            n,
        } = self;
        if !relayed(c) {
            (*called, *at) = (None, None);
            return;
        }
        // The first try is iroh's own.
        if at.get_or_insert_with(Instant::now).elapsed() < LOOK {
            return;
        }
        *at = Some(Instant::now());
        let known: Vec<_> = endpoint.addr().ip_addrs().copied().collect();
        let sockets = endpoint.bound_sockets();
        let bound = sockets.iter().find(|a| a.is_ipv4()).map_or(0, |a| a.port());
        // Without an address from outside there is nothing to guess from, but any change
        // makes it try again.
        let own = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), bound);
        let new = guess(&known, bound, *n).or_else(|| called.is_none().then_some(own));
        crate::note(|| {
            let count = |v4: bool| known.iter().filter(|a| a.is_ipv4() == v4).count();
            let outside = known
                .iter()
                .any(|a| matches!(a.ip(), IpAddr::V4(ip) if public(ip)));
            format!(
                "Looks for a direct way again, {} v4 and {} v6 addresses, seen from outside: {outside}",
                count(true),
                count(false),
            )
        });
        *n += 1;
        // Not the same one anew, as its end could come after that.
        let old = called.take().map(|c| c.1);
        if let Some(new) = new.filter(|a| Some(*a) != old) {
            *called = Some(Called::new(endpoint, new).await);
        }
        endpoint.network_change().await;
    }
}

/// Stays with a transfer: looks for a better way, and keeps what is shown about it true.
/// Ends with it.
pub(crate) struct Along {
    looks: tokio::task::JoinHandle<()>,
    /// Every change of the way. They can be read after the connection is gone as well.
    changes: PathEventStream,
    job: Arc<Job>,
}
impl Drop for Along {
    fn drop(&mut self) {
        use futures_lite::{StreamExt as _, future};
        self.looks.abort();
        // The rest may have taken less time than there is between two looks.
        let mut next = || {
            let next = tokio::task::unconstrained(self.changes.next());
            future::block_on(future::poll_once(next)).flatten()
        };
        let mut last = None;
        while let Some(event) = next() {
            if let PathEvent::Selected { remote_addr, .. } = event {
                last = Some(remote_addr);
            }
        }
        if let Some(to) = last {
            self.job.info.lock().unwrap().route = presence::address_route(&to).into();
        }
    }
}
impl Along {
    pub fn new(endpoint: &Endpoint, c: &Connection, j: &Arc<Job>) -> Self {
        let (changes, job) = (c.path_events(), j.clone());
        let (mut looks, c, j) = (Looks::new(endpoint), c.clone(), j.clone());
        let looks = tokio::spawn(async move {
            let mut look = tokio::time::interval(Duration::from_millis(250));
            look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut told = (Instant::now(), j.info.lock().unwrap().done);
            loop {
                look.tick().await;
                looks.again(&c).await;
                let (route, rtt) = presence::connection_path(&c);
                // What it was is still true once it is over.
                if c.close_reason().is_some() {
                    return;
                }
                let (done, sending) = {
                    let mut info = j.info.lock().unwrap();
                    (info.route, info.rtt) = (route.clone(), rtt);
                    (info.done, info.sending)
                };
                let took = told.0.elapsed().as_secs_f64();
                if took >= 2. && done > told.1 {
                    note(|| how(&c, &route, sending, (done - told.1) as f64 / 1e6 / took));
                    told = (Instant::now(), done);
                }
            }
        });
        Self {
            looks,
            changes,
            job,
        }
    }
}
/// For the notes of a test build: what held a transfer back.
fn how(c: &Connection, route: &str, sending: bool, speed: f64) -> String {
    let paths = c.paths();
    let path = paths.iter().find(|p| p.is_selected());
    let more = path.map_or(String::new(), |p| {
        let s = p.stats();
        format!(
            ", {} ms, {} kB may be under way, {} of {} packets lost, {} bytes each",
            p.rtt().as_millis(),
            s.cwnd / 1000,
            s.lost_packets,
            s.udp_tx.datagrams,
            s.current_mtu
        )
    });
    let what = if sending { "Sends" } else { "Gets" };
    format!("{what} {speed:.2} MB/s, {route}{more}")
}

#[cfg(test)]
#[test]
fn it_guesses_its_own_other_doors_and_nobody_elses() {
    let at = |s: &str| s.parse::<SocketAddr>().unwrap();
    let known = [at("192.168.1.5:5000"), at("198.51.100.7:40000")];
    let all: Vec<_> = (0..7).map(|n| guess(&known, 5000, n).unwrap()).collect();
    assert_eq!(all[0], at("198.51.100.7:5000"));
    assert_eq!(all[1], at("198.51.100.7:40001"));
    assert_eq!(all[6], all[0], "from the beginning again");
    assert!(
        all.iter()
            .all(|a| a.ip() == known[1].ip() && !known.contains(a))
    );
    // Behind a provider's shared address, or with none, there is nothing to go by.
    assert_eq!(guess(&[at("100.70.0.1:9"), known[0]], 5000, 0), None);
}

/// A transfer that began on a slow way goes over to a better one while it runs, and the
/// screen says so.
#[cfg(test)]
#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_moves_to_a_better_way_while_it_runs() {
    moves_over(30_000_000, 4.).await;
}
/// Also if the rest takes no time at all there, which is less than between two looks.
#[cfg(test)]
#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_that_ends_at_once_on_the_better_way_says_so() {
    moves_over(1_500_000, 0.6).await;
}
#[cfg(test)]
async fn moves_over(size: usize, speed: f64) {
    use lab::{GATES, Net, join};
    let d = tempfile::tempdir().unwrap();
    let flow = || lab::Flow {
        alone: true,
        wall: true,
        ..Default::default()
    };
    let bind = async |name: &str| {
        let at = d.path().join(name);
        let (store, out) = (at.join("store"), at.join("out"));
        let node = Node::bind_lab_with(store, out, flow(), Modules::NONE).await;
        node.unwrap().0
    };
    let (a, b) = (bind("a").await, bind("b").await);
    let (ia, ib) = (a.endpoint.id(), b.endpoint.id());
    // As wide as a shared public relay is.
    let net = Net {
        rtt: 40,
        loss: 0.,
        speed,
        queue: 100,
        jitter: 0,
    };
    join(a.lab_attach(ib), b.lab_attach(ia), net);
    let port = |n: &Node| {
        let all = n.endpoint.bound_sockets();
        all.iter().find(|a| a.is_ipv4()).unwrap().port()
    };
    let mut to = EndpointAddr::new(ib);
    to.addrs.extend(a.direct.route(ib));
    let file = d.path().join("big.bin");
    let mut what = vec![0; size];
    blake3::Hasher::new().finalize_xof().fill(&mut what);
    fs::write(&file, &what).unwrap();
    let sends = a.push(to, prepare(vec![file]).unwrap()).unwrap();
    let until = async |j: &Arc<Job>, is: &dyn Fn(&Progress) -> bool, secs: u64| {
        let waits = async {
            while !is(&j.snapshot()) {
                sleep(Duration::from_millis(20)).await;
            }
        };
        let all = timeout(Duration::from_secs(secs), waits).await;
        let p = j.snapshot();
        assert!(
            all.is_ok(),
            "{} {} {} {}",
            p.state,
            p.route,
            p.done,
            p.error
        );
    };
    let gets = timeout(Duration::from_secs(20), async {
        loop {
            if let Some(j) = b.jobs.lock().unwrap().values().next() {
                return j.clone();
            }
            sleep(Duration::from_millis(20)).await;
        }
    });
    let gets = gets.await.unwrap();
    gets.accept(None);
    // The channel stands for the relay.
    let slow = |p: &Progress| p.done > 0 && p.route == presence::DIRECT;
    until(&sends, &slow, 20).await;
    GATES.open(port(&a));
    GATES.open(port(&b));
    // All of it would take a minute the slow way, or 20 seconds.
    for j in [&sends, &gets] {
        until(j, &|p| p.state == "Complete", 35).await;
        assert_eq!(j.snapshot().route, presence::LAN);
    }
}
