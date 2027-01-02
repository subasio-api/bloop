//! What happens when the networks keep two computers apart, so that all of it goes
//! through a public relay: the computer that is seen opens a [`Lane`], if one of the two
//! has a key for it. It announces the lane as one more address of its own, and what goes
//! on moves over by itself. If the one that sees can't reach that either, as where only
//! web pages are let through, it opens a lane too, and the two servers meet.
//!
//! The lane is opened there because then the server mostly takes in, which costs nothing.
use super::*;
use crate::{
    lane::{Lane, Pass},
    ways::{Called, Looks, public},
};
use ::glass::wire::{Help, Say};
use iroh::endpoint::Path as Way;
use std::net::{IpAddr, Ipv4Addr};

/// A direct way is mostly found sooner than this.
const SOON: Duration = Duration::from_millis(500);
/// How long the other one's lane has to work before this one opens another.
const WORKS: Duration = Duration::from_secs(3);
/// After this it is said that it stays slow.
const STAYS: Duration = Duration::from_secs(5);
const AGAIN: Duration = Duration::from_secs(10);
/// Whether this way leads through a public relay. One of the person's own is as fast as
/// the line it hangs on.
pub(super) fn narrow(way: &Way) -> bool {
    match way.remote_addr() {
        iroh::TransportAddr::Relay(url) => !protocol::is_bloop_relay(url),
        iroh::TransportAddr::Ip(_) => false,
        // In tests a channel of ours stands for the relay.
        _ => cfg!(test),
    }
}
fn kept_apart(c: &Connection) -> bool {
    let paths = c.paths();
    paths
        .iter()
        .find(|p| p.is_selected())
        .is_some_and(|p| narrow(&p))
}
struct Open {
    lane: Lane,
    _called: Option<Called>,
}
/// Ends with whatever needs it.
pub(crate) struct Apart {
    works: tokio::task::JoinHandle<()>,
    tell: mpsc::UnboundedSender<Help>,
    slow: watch::Receiver<bool>,
}
impl Drop for Apart {
    fn drop(&mut self) {
        self.works.abort();
    }
}
impl Apart {
    /// `seen`: whether this is the computer that is seen. `say` brings it to the other.
    pub(super) fn new(
        node: &Arc<Node>,
        c: &Connection,
        seen: bool,
        say: impl Fn(Say) + Send + Sync + 'static,
    ) -> Self {
        let looks = Some(Looks::new(&node.endpoint));
        Self::with(node, c, seen, looks, say)
    }
    /// Beside something that looks for a direct way already.
    pub(crate) fn beside(
        node: &Arc<Node>,
        c: &Connection,
        seen: bool,
        say: impl Fn(Say) + Send + Sync + 'static,
    ) -> Self {
        Self::with(node, c, seen, None, say)
    }
    fn with(
        node: &Arc<Node>,
        c: &Connection,
        seen: bool,
        looks: Option<Looks>,
        say: impl Fn(Say) + Send + Sync + 'static,
    ) -> Self {
        let (tell, told) = mpsc::unbounded_channel();
        let (stays, slow) = watch::channel(false);
        let works = Works {
            node: node.clone(),
            c: c.clone(),
            seen,
            say: Box::new(say),
            stays,
            theirs: None,
            open: None,
            door: None,
            tried: None,
            looks,
        };
        Self {
            works: tokio::spawn(works.run(told)),
            tell,
            slow,
        }
    }
    pub(crate) fn hear(&self, help: Help) {
        let _ = self.tell.send(help);
    }
    /// It goes through the relay, and will.
    pub(super) fn slow(&self) -> bool {
        *self.slow.borrow()
    }
}
struct Works {
    node: Arc<Node>,
    c: Connection,
    seen: bool,
    say: Box<dyn Fn(Say) + Send + Sync>,
    stays: watch::Sender<bool>,
    theirs: Option<(Instant, Help)>,
    open: Option<Open>,
    /// The other one's door, see [`Works::opens_too`].
    door: Option<Called>,
    tried: Option<Instant>,
    looks: Option<Looks>,
}
impl Works {
    async fn run(mut self, mut told: mpsc::UnboundedReceiver<Help>) {
        let mut look = tokio::time::interval(Duration::from_millis(100));
        look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let (mut since, mut said) = (None, None::<Instant>);
        loop {
            tokio::select! {
                help = told.recv() => {
                    let Some(help) = help else { return };
                    self.theirs = Some((Instant::now(), help));
                    if self.seen {
                        self.answers().await;
                    } else {
                        self.lets().await;
                    }
                }
                _ = look.tick() => {}
            }
            if self.open.as_ref().is_some_and(|o| o.lane.over()) {
                crate::note(|| "The fast lane broke".into());
                (self.open, self.tried) = (None, None);
                if self.seen && self.theirs.is_some() {
                    self.answers().await;
                }
            }
            if let Some(looks) = &mut self.looks {
                looks.again(&self.c).await;
            }
            if !kept_apart(&self.c) {
                (since, said) = (None, None);
                self.slow(false);
                continue;
            }
            let long = since.get_or_insert_with(Instant::now).elapsed();
            self.slow(long > STAYS);
            if self.seen || long < SOON {
                continue;
            }
            if said.is_none_or(|at| at.elapsed() > AGAIN) {
                said = Some(Instant::now());
                let pass = self.pass().await;
                self.says(pass);
            }
            let waited = |(at, help): &(Instant, Help)| help.at.is_some() && at.elapsed() > WORKS;
            if long > WORKS && self.theirs.as_ref().is_some_and(waited) {
                self.opens_too().await;
            }
        }
    }
    fn slow(&self, is: bool) {
        self.stays
            .send_if_modified(|was| std::mem::replace(was, is) != is);
    }
    /// Its own one first.
    async fn pass(&self) -> Option<Pass> {
        match self.node.lanes.pass().await {
            Ok(Some(own)) => return Some(own),
            Ok(None) => {}
            Err(e) => crate::note(|| format!("No way into the fast lane: {e:#}")),
        }
        self.theirs.as_ref().and_then(|(_, help)| help.pass.clone())
    }
    fn says(&self, pass: Option<Pass>) {
        (self.say)(Say::Help(self.help(pass)));
    }
    fn help(&self, pass: Option<Pass>) -> Help {
        let own = self.open.as_ref().map(|o| o.lane.at);
        let addr = self.node.endpoint.addr();
        let from = addr.ip_addrs().filter(|a| Some(**a) != own).map(|a| a.ip());
        let from = from.filter(|ip| matches!(ip, IpAddr::V4(ip) if public(*ip)));
        let mut from: Vec<_> = from.collect();
        from.sort_unstable();
        from.dedup();
        from.truncate(8);
        if cfg!(test) {
            from.push(Ipv4Addr::LOCALHOST.into());
        }
        Help {
            from,
            at: own,
            pass,
            door: None,
        }
    }
    /// Lets in whoever comes from where the other one says it is.
    async fn lets(&self) {
        if let (Some(open), Some((_, help))) = (&self.open, &self.theirs) {
            let more = help.at.map(|at| at.ip());
            let all = help.from.iter().copied().chain(more).take(9).collect();
            open.lane.lets(all).await;
        }
    }
    async fn opens(&mut self, pass: &Pass) -> bool {
        self.tried = Some(Instant::now());
        let sockets = self.node.endpoint.bound_sockets();
        let Some(home) = sockets.iter().find(|a| a.is_ipv4()).map(|a| a.port()) else {
            return false;
        };
        let lane = match Lane::open(pass, home, self.node.lane_meter()).await {
            Ok(lane) => lane,
            Err(e) => {
                crate::note(|| format!("No fast lane: {e:#}"));
                self.node.lanes.forget();
                return false;
            }
        };
        let took = self.tried.map_or(0, |t| t.elapsed().as_millis());
        crate::note(|| format!("A fast lane by {} after {took} ms", lane.by));
        let at = lane.at;
        self.open = Some(Open {
            lane,
            _called: None,
        });
        // Whoever looks for it is let in already.
        self.lets().await;
        let called = Called::new(&self.node.endpoint, at).await;
        if let Some(open) = &mut self.open {
            open._called = Some(called);
        }
        true
    }
    fn may_try(&self) -> bool {
        self.open.is_none() && self.tried.is_none_or(|t| t.elapsed() > AGAIN)
    }
    /// The one that is seen, when the other one says that it is slow.
    async fn answers(&mut self) {
        self.lets().await;
        if let Some(door) = self.theirs.as_ref().and_then(|(_, help)| help.door) {
            // Nothing but a door on the other computer itself.
            if door.ip().is_loopback() {
                self.door = Some(Called::new(&self.node.endpoint, door).await);
            }
            return;
        }
        let pass = self.pass().await;
        if let Some(pass) = &pass
            && self.may_try()
        {
            self.opens(pass).await;
        }
        self.says(pass);
    }
    /// The one that sees, when the other one's lane is out of its reach.
    async fn opens_too(&mut self) {
        let Some((
            _,
            Help {
                at: Some(there), ..
            },
        )) = self.theirs
        else {
            return;
        };
        if !self.may_try() {
            return;
        }
        let Some(pass) = self.pass().await else {
            return;
        };
        if !self.opens(&pass).await {
            return;
        }
        self.says(Some(pass.clone()));
        // From one server to the other, should the network there be as strict: a door on
        // this computer leads there. The other one calls it an address of its own, so that
        // this one's connections look for it.
        let door = match &self.open {
            Some(open) => open.lane.toward(there).await,
            None => None,
        };
        if door.is_some() {
            (self.say)(Say::Help(Help {
                door,
                ..self.help(Some(pass))
            }));
        }
    }
}
