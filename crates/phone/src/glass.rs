//! Watching a window of a computer, in a call or with Bloop Reach. The packets
//! come over the connection the two already have, so also over the direct
//! channel; the page decodes and draws what this hands it (`ui/glass.ts`).
use super::*;
use iroh::endpoint::{RecvStream, SendStream};
use protocol::{
    call::put as put_up,
    reach::{Answer, Ask, put as say, take as hear},
    screen::{Down, SAID, Up, Viewer, take_down},
};
use tokio::sync::mpsc;

const JOIN: Duration = Duration::from_millis(5);

/// One window, until its stream ends or nobody wants it any more.
pub(crate) async fn watch(
    c: &Connection,
    (mut s, mut r): (SendStream, RecvStream),
    mut ups: mpsc::UnboundedReceiver<Up>,
    page: &Function,
) {
    let show = |m: &[u8]| {
        let _ = page.call1(&JsValue::NULL, &Uint8Array::from(m));
    };
    let start = Instant::now();
    let mut viewer = Viewer::default();
    // Reading a piece must not be given up halfway. Dropping `pieces` ends it.
    let (tell, mut pieces) = mpsc::channel(4);
    spawn_local(async move {
        let read = async {
            while let Ok(piece) = take_down(&mut r).await {
                if tell.send(piece).await.is_err() {
                    return;
                }
            }
        };
        tokio::select! {
            () = read => {}
            () = tell.closed() => {}
        }
    });
    let mut over = false;
    loop {
        let mut say = vec![];
        tokio::select! {
            piece = pieces.recv() => {
                let Some(piece) = piece else { break };
                match viewer.piece(&piece) {
                    Ok(Some(m)) => {
                        over |= m[0] == SAID
                            && matches!(serde_json::from_slice(&m[1..]), Ok(Down::Over { .. }));
                        show(&m);
                    }
                    Ok(None) => {}
                    Err(_) => break,
                }
            }
            packet = c.read_datagram() => match packet {
                Ok(p) => viewer.packet(&p, start.elapsed()),
                Err(_) => break,
            },
            up = ups.recv() => match up {
                Some(up) => say.push(up),
                None => break,
            },
            () = sleep(JOIN) => {}
        }
        let (pictures, asks) = viewer.poll(start.elapsed());
        pictures.iter().for_each(|p| show(p));
        for up in say.into_iter().chain(asks) {
            if put_up(&mut s, &up).await.is_err() {
                break;
            }
        }
    }
    let _ = put_up(&mut s, &Up::Bye).await;
    let _ = s.finish();
    if !over {
        let why = if c.close_reason().is_some() {
            "lost"
        } else {
            "over"
        };
        let said = serde_json::to_vec(&Down::Over { why: why.into() }).unwrap_or_default();
        show(&[&[SAID][..], &said].concat());
    }
}

/// A window being watched. Freeing it ends that.
#[wasm_bindgen]
pub struct Glass(mpsc::UnboundedSender<Up>);
#[wasm_bindgen]
impl Glass {
    /// `text` is one thing to say, as JSON.
    pub fn say(&self, text: &str) -> Js<()> {
        let _ = self.0.send(serde_json::from_str(text)?);
        Ok(())
    }
}
#[wasm_bindgen]
impl Engine {
    /// See a window of a saved computer under a lease of Bloop Reach. `page`
    /// gets every message as bytes. Rejects with the computer's reason, or
    /// with `off` or `away`.
    pub async fn glass(&self, route: &str, lease: &str, window: u32, page: Function) -> Js<Glass> {
        let id = parse_device(route).map_err(js)?.id;
        if !self.0.saved.borrow().contains(&id) {
            return Err(JsError::new("away"));
        }
        let opened = async {
            let c = self.reach_line(route, id).await?;
            let (mut s, mut r) = c.open_bi().await?;
            let lease = lease.to_owned();
            say(&mut s, &Ask::Glass { lease, window }).await?;
            let first = timeout(Duration::from_secs(20), hear::<Answer>(&mut r)).await??;
            anyhow::Ok((c, s, r, first))
        };
        let (c, s, r, first) = opened.await.map_err(|e| {
            let off = e.downcast_ref().is_some_and(message::speaks_neither);
            JsError::new(if off { "off" } else { "away" })
        })?;
        match first {
            Some(Answer::Done) => {}
            Some(Answer::No { why }) => return Err(JsError::new(&why)),
            _ => return Err(JsError::new("away")),
        }
        let (tx, ups) = mpsc::unbounded_channel();
        spawn_local(async move { watch(&c, (s, r), ups, &page).await });
        Ok(Glass(tx))
    }
}
