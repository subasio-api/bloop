//! Calling a computer. This carries what the page and the computer say about
//! the call; the voice itself goes over the browser's own WebRTC connection,
//! the one that has the direct channel (`web/call.ts`). Nobody can call a
//! phone: this offers no such protocol itself.
use super::*;
use iroh::endpoint::{RecvStream, SendStream};
use protocol::{
    INTERACT_ALPN,
    call::{Media, Say, put as say, take as hear},
    screen::Up,
};
use tokio::sync::mpsc;

/// A call from the first ring to the end. Freeing it hangs up.
#[wasm_bindgen]
pub struct VoiceCall(mpsc::UnboundedSender<Say>, Watched);
/// Where to say something about the window they show, while they show one.
type Watched = Rc<RefCell<Option<mpsc::UnboundedSender<Up>>>>;
#[wasm_bindgen]
impl VoiceCall {
    /// `text` is one thing to say, as JSON.
    pub fn say(&self, text: &str) -> Js<()> {
        let _ = self.0.send(serde_json::from_str(text)?);
        Ok(())
    }
    /// The same about the window they show.
    pub fn window(&self, text: &str) -> Js<()> {
        let up = serde_json::from_str(text)?;
        if let Some(to) = &*self.1.borrow() {
            let _ = to.send(up);
        }
        Ok(())
    }
}
impl Engine {
    /// Say the first thing to a saved computer.
    async fn interact(&self, route: &str, first: Say) -> Js<(Connection, SendStream, RecvStream)> {
        let id = parse_device(route).map_err(js)?.id;
        if !self.0.saved.borrow().contains(&id) {
            return Err(JsError::new("away"));
        }
        let opened = async {
            self.0.settle(id).await;
            let dial = self.0.endpoint.connect(self.0.route(route)?, INTERACT_ALPN);
            let c = timeout(Duration::from_secs(15), dial).await??;
            let (mut s, r) = c.open_bi().await?;
            say(&mut s, &first).await?;
            anyhow::Ok((c, s, r))
        };
        opened.await.map_err(|e| {
            let off = e.downcast_ref().is_some_and(message::speaks_neither);
            JsError::new(if off { "off" } else { "away" })
        })
    }
}
#[wasm_bindgen]
impl Engine {
    /// Whether a saved computer is in the voice room of a group.
    pub async fn in_room(&self, route: &str, group: &str) -> Js<bool> {
        let group = group.trim_start_matches("g:").into();
        let (c, _s, mut r) = self.interact(route, Say::Look { group }).await?;
        let said = timeout(Duration::from_secs(10), hear::<Say>(&mut r)).await;
        c.close(0u32.into(), b"");
        Ok(matches!(said, Ok(Ok(Some(Say::Inside)))))
    }
    /// Call a saved computer. `on` gets what it says, as JSON, and at the end
    /// `null`. Rejects with `off` when calls are off there and with `away` when
    /// it cannot be reached. `page` gets what there is to draw of a window that
    /// is shown, as bytes. With a `group` it goes into the voice room of that
    /// one, if the computer is inside, and talks with everybody there through it.
    pub async fn voice_call(
        &self,
        route: &str,
        on: Function,
        page: Function,
        group: Option<String>,
    ) -> Js<VoiceCall> {
        let first = match group {
            None => Say::Call {
                media: Media::Rtc,
                quick: false,
            },
            Some(group) => Say::Join {
                group: group.trim_start_matches("g:").into(),
                media: Media::Rtc,
                stay: (js_sys::Math::random() * f64::from(u32::MAX)) as u32,
            },
        };
        let (c, mut s, mut r) = self.interact(route, first).await?;
        let (tx, mut wants) = mpsc::unbounded_channel();
        let watched = Watched::default();
        let mine = watched.clone();
        spawn_local(async move {
            let listen = async {
                // Something newer than this version is skipped.
                while let Ok(said) = hear::<Say>(&mut r).await {
                    if let Some(said) = said
                        && let Ok(said) = serde_json::to_value(&said)
                    {
                        let _ = on.call1(&JsValue::NULL, &json(said));
                    }
                }
            };
            let speak = async {
                while let Some(what) = wants.recv().await {
                    if say(&mut s, &what).await.is_err() {
                        return;
                    }
                }
                // Hung up here. The last word still has to get there.
                if s.finish().is_ok() {
                    let _ = timeout(Duration::from_secs(1), s.stopped()).await;
                }
            };
            tokio::select! {
                () = listen => {}
                () = speak => {}
                () = watch_theirs(&c, &mine, &page) => {}
            }
            mine.take();
            c.close(0u32.into(), b"");
            let _ = on.call1(&JsValue::NULL, &JsValue::NULL);
        });
        Ok(VoiceCall(tx, watched))
    }
}
/// The windows they show, one after the other. A new one takes the place of the
/// last.
async fn watch_theirs(c: &Connection, watched: &Watched, page: &Function) {
    let mut next = None;
    loop {
        let streams = match next.take() {
            Some(streams) => streams,
            None => match c.accept_bi().await {
                Ok(streams) => streams,
                Err(_) => return,
            },
        };
        let (tx, ups) = mpsc::unbounded_channel();
        watched.replace(Some(tx));
        tokio::select! {
            () = glass::watch(c, streams, ups, page) => {}
            other = c.accept_bi() => match other {
                Ok(other) => next = Some(other),
                Err(_) => return,
            },
        }
        watched.take();
    }
}
