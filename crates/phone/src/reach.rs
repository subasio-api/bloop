//! Bloop Reach on the phone: carries what the page asks a computer on
//! `bloop/reach/1`, and the answers back. It decides nothing, and this phone
//! offers no such protocol itself: nobody can ask anything of a phone.
use super::*;
use protocol::{
    REACH_ALPN,
    reach::{put as say, take as hear},
};
use serde_json::Value;

const ANSWER: Duration = Duration::from_secs(20);

#[wasm_bindgen]
impl Engine {
    /// Ask a saved computer, and give `on` each answer as JSON until it says
    /// anything but `true`. Tells how it ended: `done`, `away`, or `off` when
    /// Reach is off on that computer. Of `follow` there is one at a time: a new
    /// one ends the last, which is `done` then.
    pub async fn reach_ask(&self, route: &str, ask: &str, on: Function) -> Js<String> {
        let ask: Value = serde_json::from_str(ask)?;
        let id = parse_device(route).map_err(js)?.id;
        // Only the sender in `following` keeps this waiting.
        let mut left = None;
        if ask["ask"] == "follow" {
            let (stay, leave) = oneshot::channel();
            self.0.following.replace(Some(stay));
            left = Some(leave);
        }
        let left = async {
            match left {
                Some(leave) => drop(leave.await),
                None => std::future::pending().await,
            }
        };
        if !self.0.saved.borrow().contains(&id) {
            return Ok("away".into());
        }
        let c = match self.reach_line(route, id).await {
            Ok(c) => c,
            Err(e) if e.downcast_ref().is_some_and(message::speaks_neither) => {
                return Ok("off".into());
            }
            Err(_) => return Ok("away".into()),
        };
        // `hello`, `look`, `follow` and `events` go on for as long as they like.
        let ongoing =
            ["hello", "look", "follow", "events"].contains(&ask["ask"].as_str().unwrap_or(""));
        let asked = async {
            let (mut s, mut r) = c.open_bi().await?;
            say(&mut s, &ask).await?;
            loop {
                let next = async {
                    match ongoing {
                        true => hear::<Value>(&mut r).await,
                        false => timeout(ANSWER, hear::<Value>(&mut r)).await?,
                    }
                };
                let answer = next.await?.context("Not an answer")?;
                let more = on.call1(&JsValue::NULL, &json(answer));
                if more.ok().and_then(|m| m.as_bool()) != Some(true) {
                    return anyhow::Ok(());
                }
            }
        };
        // Dropping its streams tells the computer to stop, too.
        let how = tokio::select! {
            how = asked => how,
            () = left => Ok(()),
        };
        Ok(match how {
            Ok(()) => "done",
            Err(_) => "away",
        }
        .into())
    }
    /// Stop the `follow` there is, if any, and nothing else.
    pub fn reach_leave(&self) {
        self.0.following.take();
    }
    /// Hang up. Everything that is still being answered ends.
    pub fn reach_end(&self, id: &str) {
        let Ok(id) = id.parse::<EndpointId>() else {
            return;
        };
        if let Some(c) = self.0.reaching.borrow_mut().remove(&id) {
            c.close(0u32.into(), b"");
        }
    }
}
impl Engine {
    /// One connection for everything asked of a computer.
    pub(crate) async fn reach_line(&self, route: &str, id: EndpointId) -> Result<Connection> {
        let open = |c: &&Connection| c.close_reason().is_none();
        // A slow way is left for a better one, as files do.
        let kept = (self.0.reaching.borrow().get(&id).filter(open)).cloned();
        if let Some(c) = kept.filter(|c| !self.0.outdated(c)) {
            return Ok(c);
        }
        self.0.settle(id).await;
        let to = self.0.route(route)?;
        let dial = self.0.endpoint.connect(to, REACH_ALPN);
        let c = timeout(Duration::from_secs(15), dial).await??;
        self.0.reaching.borrow_mut().insert(id, c.clone());
        Ok(c)
    }
}
