//! Calling a computer. This carries what the page and the computer say about
//! the call; the voice itself goes over the browser's own WebRTC connection,
//! the one that has the direct channel (`web/call.ts`). Nobody can call a
//! phone: this offers no such protocol itself.
use super::*;
use protocol::{
    INTERACT_ALPN,
    call::{Media, Say, put as say, take as hear},
};
use tokio::sync::mpsc;

/// A call from the first ring to the end. Freeing it hangs up.
#[wasm_bindgen]
pub struct VoiceCall(mpsc::UnboundedSender<Say>);
#[wasm_bindgen]
impl VoiceCall {
    /// `text` is one thing to say, as JSON.
    pub fn say(&self, text: &str) -> Js<()> {
        let _ = self.0.send(serde_json::from_str(text)?);
        Ok(())
    }
}
#[wasm_bindgen]
impl Engine {
    /// Call a saved computer. `on` gets what it says, as JSON, and at the end
    /// `null`. Rejects with `off` when calls are off there and with `away` when
    /// it cannot be reached.
    pub async fn voice_call(&self, route: &str, on: Function) -> Js<VoiceCall> {
        let id = parse_device(route).map_err(js)?.id;
        if !self.0.saved.borrow().contains(&id) {
            return Err(JsError::new("away"));
        }
        let opened = async {
            self.0.settle(id).await;
            let dial = self.0.endpoint.connect(self.0.route(route)?, INTERACT_ALPN);
            let c = timeout(Duration::from_secs(15), dial).await??;
            let (mut s, r) = c.open_bi().await?;
            say(&mut s, &Say::Call { media: Media::Rtc }).await?;
            anyhow::Ok((c, s, r))
        };
        let (c, mut s, mut r) = opened.await.map_err(|e| {
            let off = e.downcast_ref().is_some_and(message::speaks_neither);
            JsError::new(if off { "off" } else { "away" })
        })?;
        let (tx, mut wants) = mpsc::unbounded_channel();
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
            }
            c.close(0u32.into(), b"");
            let _ = on.call1(&JsValue::NULL, &JsValue::NULL);
        });
        Ok(VoiceCall(tx))
    }
}
