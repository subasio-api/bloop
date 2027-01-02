//! This computer as the one that asks: it looks after another of the person's
//! computers, as a phone does. It only carries what the window asks there and the
//! answers back, and signs what the person here said yes to.
use super::*;
use anyhow::bail;
use iroh::{
    SecretKey,
    endpoint::{ConnectError, ConnectOptions},
};
use policy::{ActionCard, OpenCard};
use protocol::screen::Up;
use serde_json::Value;

const ANSWER: Duration = Duration::from_secs(20);
/// The secret half of the key that says yes for the person. It never leaves this
/// computer, and is another than the one this computer connects with.
const KEY: &str = "reach-key";
/// Answers go on for as long as the window listens.
const ONGOING: [&str; 4] = ["hello", "look", "follow", "events"];

/// The open lines to other computers.
#[derive(Default)]
pub(crate) struct Lines(Mutex<HashMap<EndpointId, Connection>>);

/// How a question ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Done,
    /// It can't be reached, or the line broke.
    Away,
    /// Reach is off there.
    Off,
}
impl How {
    pub fn word(self) -> &'static str {
        match self {
            How::Done => "done",
            How::Away => "away",
            How::Off => "off",
        }
    }
}
pub(super) fn off(e: &anyhow::Error) -> How {
    let neither = (e.downcast_ref::<ConnectError>()).is_some_and(message::speaks_neither);
    if neither { How::Off } else { How::Away }
}

/// The key of the person at this computer, made when it is first wanted.
fn key(store: &std::path::Path) -> Result<SecretKey> {
    let at = store.join(KEY);
    if let Ok(bytes) = fs::read(&at) {
        let bytes: [u8; 32] = bytes.try_into().ok().context("The key is damaged")?;
        return Ok(SecretKey::from_bytes(&bytes));
    }
    let new = SecretKey::generate();
    timeline::keep_private(&at, &new.to_bytes())?;
    Ok(new)
}
fn text(bytes: &[u8]) -> String {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    URL_SAFE_NO_PAD.encode(bytes)
}
fn id(key: &SecretKey) -> Vec<u8> {
    key.public().as_bytes()[..16].to_vec()
}

impl Node {
    async fn far(&self, to: &EndpointAddr) -> Result<Connection> {
        let kept = self.reaching.0.lock().unwrap().get(&to.id).cloned();
        if let Some(c) = kept.filter(|c| c.close_reason().is_none()) {
            return Ok(c);
        }
        let c = (self.dial_far(to, protocol::REACH_ALPN, ConnectOptions::new())).await?;
        let mut all = self.reaching.0.lock().unwrap();
        all.retain(|_, c| c.close_reason().is_none());
        all.insert(to.id, c.clone());
        Ok(c)
    }
    /// A new line to another computer of this person, for one of Reach's protocols.
    pub(super) async fn dial_far(
        &self,
        to: &EndpointAddr,
        alpn: &[u8],
        options: ConnectOptions,
    ) -> Result<Connection> {
        ensure!(self.modules().on(Module::Reach), "Reach is off here");
        ensure!(
            self.own_device(&to.id.to_string()),
            "Only your own computers"
        );
        let refused = Mutex::new(None);
        let dialing = self.dial(to.clone(), |a| async {
            let connecting = async {
                let begun = self.endpoint.connect_with_opts(a, alpn, options.clone());
                Ok::<_, ConnectError>(begun.await?.await?)
            };
            match connecting.await {
                Ok(c) => Ok(c),
                Err(e) if message::speaks_neither(&e) => {
                    *refused.lock().unwrap() = Some(e);
                    bail!("Reach is off there")
                }
                Err(e) => Err(e.into()),
            }
        });
        (dialing.await).map_err(|e| refused.into_inner().unwrap().map_or(e, Into::into))
    }
    /// Ask another computer of this person, and give `on` each answer until it says
    /// that it wants no more. Dropping this tells that computer to stop, too.
    pub async fn ask_far(
        &self,
        to: &EndpointAddr,
        ask: &Value,
        mut on: impl FnMut(Value) -> bool,
    ) -> How {
        let c = match self.far(to).await {
            Ok(c) => c,
            Err(e) => return off(&e),
        };
        let ongoing = ONGOING.contains(&ask["ask"].as_str().unwrap_or(""));
        let asked = async {
            let (mut s, mut r) = c.open_bi().await?;
            wire::put(&mut s, ask).await?;
            loop {
                let next = wire::take::<Value>(&mut r);
                let answer = match ongoing {
                    true => next.await?,
                    false => timeout(ANSWER, next).await??,
                };
                if !on(answer.context("Not an answer")?) {
                    return anyhow::Ok(());
                }
            }
        };
        match asked.await {
            Ok(()) => How::Done,
            Err(_) => How::Away,
        }
    }
    /// Hang up. Everything that is still being answered ends.
    pub fn leave_far(&self, id: &EndpointId) {
        if let Some(c) = self.reaching.0.lock().unwrap().remove(id) {
            c.close(0u32.into(), b"");
        }
    }
    /// See a window there. `page` gets every message. What is sent to the other end
    /// of `ups` is said there; dropping that ends it. The error is a reason, as
    /// `Answer::No` has them.
    pub async fn glass_far(
        &self,
        to: &EndpointAddr,
        lease: &str,
        window: u32,
        ups: mpsc::Receiver<Up>,
        page: impl Fn(Vec<u8>) + Send + 'static,
    ) -> Result<(), String> {
        let lost = |how: How| how.word().to_owned();
        let c = self.far(to).await.map_err(|e| lost(off(&e)))?;
        let opened = async {
            let (mut s, mut r) = c.open_bi().await?;
            let lease = lease.to_owned();
            wire::put(&mut s, &Ask::Glass { lease, window }).await?;
            let first = timeout(ANSWER, wire::take::<Answer>(&mut r)).await??;
            anyhow::Ok((s, r, first))
        };
        let (s, r, first) = opened.await.map_err(|_| lost(How::Away))?;
        match first {
            Some(Answer::Done) => {}
            Some(Answer::No { why }) => return Err(why),
            _ => return Err(lost(How::Away)),
        }
        tokio::spawn(async move {
            let (tell, packets) = mpsc::channel(256);
            let read = async {
                while let Ok(p) = c.read_datagram().await {
                    // One that has to wait is worth nothing any more.
                    let _ = tell.try_send(p.to_vec());
                }
                std::future::pending::<()>().await;
            };
            tokio::select! {
                () = crate::show::watch_window(s, r, packets, ups, page) => {}
                () = read => {}
            }
        });
        Ok(())
    }
    /// The public half of the key that says yes for the person here, to offer to
    /// another computer.
    pub fn far_key(&self) -> Result<Key> {
        let key = key(&self.store)?;
        Ok(Key {
            kind: "computer".into(),
            id: text(&id(&key)),
            point: text(key.public().as_bytes()),
            origin: String::new(),
        })
    }
    /// Says yes to exactly this card of that computer. Only for code that made sure
    /// just now that the person is here.
    pub fn sign_far(&self, to: &EndpointId, card: &Value) -> Result<Value> {
        let (them, me) = (
            peer_key(&to.to_string())?,
            peer_key(&self.endpoint.id().to_string())?,
        );
        let bytes = if let Ok(c) = serde_json::from_value::<OpenCard>(card.clone()) {
            ensure!((c.host, c.peer) == (them, me), "Not a card for this");
            Approval::computer_bytes(&c)
        } else {
            let c: ActionCard = serde_json::from_value(card.clone())?;
            ensure!((c.host, c.peer) == (them, me), "Not a card for this");
            Approval::computer_bytes(&c)
        };
        let key = key(&self.store)?;
        let approval = Approval::Computer {
            id: id(&key),
            signature: key.sign(&bytes).to_bytes().to_vec(),
        };
        Ok(serde_json::to_value(approval)?)
    }
}
