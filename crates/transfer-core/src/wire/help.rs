//! A fast lane for files between two computers of one person whose networks keep them
//! apart ([`Apart`]). The one that receives notices that all of it goes through a public
//! relay and says so on a stream of its own. The one that sends opens the lane, if one of
//! the two has a key. Nobody else is ever asked, as a pass is the person's own.
use super::*;
use crate::reach::{Apart, hears, say};
use ::glass::wire::Say;

/// Whether the other end is a computer of the same person that knows of this.
fn ours(node: &Node, c: &Connection) -> bool {
    c.alpn() == ALPN2 && node.own_computer(&c.remote_id().to_string())
}
/// Looks for a faster way for as long as this is kept.
pub(super) struct Helps(Option<tokio::task::JoinHandle<()>>);
impl Helps {
    pub fn new(node: &Arc<Node>, c: &Connection) -> Self {
        Self(ours(node, c).then(|| {
            let (node, c) = (node.clone(), c.clone());
            tokio::spawn(async move { drop(asks(&node, &c).await) })
        }))
    }
}
impl Drop for Helps {
    fn drop(&mut self) {
        if let Some(task) = &self.0 {
            task.abort();
        }
    }
}
async fn asks(node: &Arc<Node>, c: &Connection) -> Result<()> {
    let (tell, mut told) = mpsc::unbounded_channel();
    let apart = Apart::beside(node, c, false, move |say| drop(tell.send(say)));
    // Not a word while the way is a good one.
    let first = told.recv().await.context("Over")?;
    let (mut s, r) = c.open_bi().await?;
    s.write_u32(HELP).await?;
    say(&mut s, &first).await?;
    talk(apart, s, r, told).await
}
/// The one that receives asked. Ends with the transfer.
pub(super) async fn answers(node: Arc<Node>, c: Connection, s: SendStream, r: RecvStream) {
    if !ours(&node, &c) {
        return;
    }
    let (tell, told) = mpsc::unbounded_channel();
    let apart = Apart::beside(&node, &c, true, move |say| drop(tell.send(say)));
    let _ = talk(apart, s, r, told).await;
}
async fn talk(
    apart: Apart,
    mut s: SendStream,
    r: RecvStream,
    mut told: mpsc::UnboundedReceiver<Say>,
) -> Result<()> {
    let mut heard = hears(r);
    loop {
        tokio::select! {
            next = heard.recv() => match next {
                Some(Say::Help(help)) => apart.hear(help),
                Some(_) => {}
                None => return Ok(()),
            },
            Some(next) = told.recv() => say(&mut s, &next).await?,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        told::tests::{asked, two},
        *,
    };
    use crate::{
        lab::Net,
        people::{Kind, Tier},
    };

    /// 20 MB, where the public relay would take 80 seconds. Gives how much came within `most`.
    async fn sent(tier: Tier, sender_has: bool, most: Duration) -> (u64, String) {
        let d = tempfile::tempdir().unwrap();
        let net = Net {
            rtt: 60,
            loss: 0.,
            speed: 2.,
            queue: 200,
            jitter: 0,
        };
        let (a, b, to) = two(d.path(), net, true).await;
        for (x, y) in [(&a, &b), (&b, &a)] {
            let id = y.endpoint.id().to_string();
            let mut people = x.people.lock().unwrap();
            people.pair(&id, "Other", Kind::Computer);
            people.set_tier(&id, tier).unwrap();
        }
        let (_server, pass) = crate::lane::tests::Pretend::for_walls(true).await;
        if sender_has { &a } else { &b }.lanes.have(pass);
        let file = d.path().join("film.bin");
        crate::lab::fill(&file, 20_000_000, 7, false).unwrap();
        let sends = a.push(to, prepare(vec![file]).unwrap()).unwrap();
        let gets = asked(&b).await;
        gets.accept(None);
        let from = Instant::now();
        while from.elapsed() < most && !gets.ended() {
            sleep(Duration::from_millis(50)).await;
        }
        println!("{:?}, {:?}", from.elapsed(), gets.snapshot().route);
        let p = gets.snapshot();
        sends.action.send_replace(Action::Cancel);
        (p.done, p.state)
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn files_take_the_lane_of_the_computer_that_sends_them() {
        let got = sent(Tier::Own, true, Duration::from_secs(25)).await;
        assert_eq!(got, (20_000_000, "Complete".into()));
    }
    /// One key serves both.
    #[tokio::test(flavor = "multi_thread")]
    async fn files_take_the_lane_of_the_computer_that_gets_them() {
        let got = sent(Tier::Own, false, Duration::from_secs(25)).await;
        assert_eq!(got, (20_000_000, "Complete".into()));
    }
    /// A pass is money. Nobody else gets one, nor has one opened for them.
    #[tokio::test(flavor = "multi_thread")]
    async fn files_for_somebody_else_never_take_it() {
        for has in [true, false] {
            let (done, state) = sent(Tier::Trusted, has, Duration::from_secs(8)).await;
            assert!(done < 4_000_000, "{done} {state}");
        }
    }
}
