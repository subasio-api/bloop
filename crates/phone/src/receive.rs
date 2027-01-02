//! Receiving on the phone. Pieces go to the page's private storage as they
//! arrive, and a file is offered for saving only after its full hash matched.
use super::*;
use iroh::endpoint::RecvStream;
use n0_future::{FuturesUnordered, StreamExt};
use protocol::{CHUNK, Digest, Entry, messages};
use serde_json::json;
use std::{cell::Cell, io::Read};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use wasm_bindgen_futures::JsFuture;

/// Small files asked for at the same time.
const AT_ONCE: usize = 4;

/// What already arrived, so a lost connection does not start over.
#[derive(Default)]
pub struct Partial {
    accepted: bool,
    /// Asked and not answered yet, or being received.
    busy: bool,
    /// The page's answer: file positions to take, or `None` for all.
    wanted: Option<Vec<u32>>,
    /// The entries being fetched, fixed once accepted so a resumed attempt
    /// asks for the same ones. Unchosen files are never asked for, so they
    /// never reach the phone's storage.
    picked: Option<Vec<usize>>,
    files: HashMap<usize, Piece>,
}
/// Record which files the person ticked, just before the accept wish.
/// Ignored once a transfer was accepted.
pub fn want(shared: &Shared, id: &str, only: Option<Vec<u32>>) {
    if let Some(p) = shared.partial.borrow_mut().get_mut(id)
        && !p.accepted
    {
        p.wanted = only;
    }
}
/// How far a transfer is, for the page and for the computer that sends.
struct Far {
    shared: Rc<Shared>,
    c: Connection,
    id: String,
    total: u64,
    /// Stored here, and how much of it was before this attempt.
    done: Cell<u64>,
    before: Cell<u64>,
    /// Of pieces that are not whole yet.
    coming: Cell<u64>,
    told: Cell<Option<Instant>>,
}
impl Far {
    fn now(&self) -> u64 {
        (self.done.get() + self.coming.get()).min(self.total)
    }
    /// A slow line shows that it moves, and a fast one does not keep the page busy.
    fn tell(&self, always: bool) {
        let often = Duration::from_millis(250);
        if !always && self.told.get().is_some_and(|at| at.elapsed() < often) {
            return;
        }
        self.told.set(Some(Instant::now()));
        self.shared.tell(json!({
            "id": self.id, "state": "Receiving", "done": self.now(), "total": self.total,
            "direct": is_direct(&self.c), "personal": is_personal(&self.c),
        }));
    }
    /// Tell the computer as well, until this transfer ends here. What it has sent may still
    /// wait over there.
    async fn tell_sender(self: &Rc<Self>) -> Result<()> {
        let (mut s, _) = self.c.open_bi().await?;
        s.write_u32(messages::TOLD).await?;
        let mut last = (0, 0);
        s.write_all(&[0; 16]).await?;
        let far = Rc::downgrade(self);
        spawn_local(async move {
            loop {
                sleep(Duration::from_millis(200)).await;
                let Some(far) = far.upgrade() else { return };
                let now = (far.now(), far.before.get());
                drop(far);
                let mut both = [0; 16];
                both[..8].copy_from_slice(&now.0.to_be_bytes());
                both[8..].copy_from_slice(&now.1.to_be_bytes());
                if now != last && s.write_all(&both).await.is_err() {
                    return;
                }
                last = now;
            }
        });
        Ok(())
    }
}
/// A piece on its way. It is shown, and not any more once this is gone.
struct Coming<'a>(&'a Far, u64);
impl Drop for Coming<'_> {
    fn drop(&mut self) {
        self.0.coming.set(self.0.coming.get() - self.1);
    }
}
struct Piece {
    sink: JsValue,
    hasher: blake3::Hasher,
    size: u64,
    closed: bool,
}
async fn call(sink: &JsValue, method: &str, arg: &JsValue) -> Result<()> {
    const FULL: &str = "The phone could not store it. It may be out of space.";
    let f: Function = js_sys::Reflect::get(sink, &method.into())
        .ok()
        .and_then(|f| f.dyn_into().ok())
        .context(FULL)?;
    let done = f
        .call1(sink, arg)
        .map_err(|e| anyhow::anyhow!(reason(e, FULL)))?;
    JsFuture::from(js_sys::Promise::resolve(&done))
        .await
        .map_err(|e| anyhow::anyhow!(reason(e, FULL)))?;
    Ok(())
}
/// The page's own reason when its store refused on purpose (a `BloopStore`
/// error, such as a file too large to keep in memory), else `fallback`.
/// Other errors may carry browser details, so they are never shown.
fn reason(e: JsValue, fallback: &str) -> String {
    e.dyn_into::<js_sys::Error>()
        .ok()
        .filter(|e| e.name() == "BloopStore")
        .map(|e| String::from(e.message()))
        .map(|m| {
            m.chars()
                .filter(|c| !c.is_control())
                .take(200)
                .collect::<String>()
        })
        .filter(|m: &String| !m.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}
/// Marks a transfer as free again however its attempt ends.
struct Turn<'a>(&'a Shared, String);
impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if let Some(p) = self.0.partial.borrow_mut().get_mut(&self.1) {
            p.busy = false;
        }
        self.0.wishes.borrow_mut().remove(&self.1);
    }
}
pub async fn handle(shared: &Rc<Shared>, c: &Connection) -> Result<()> {
    ensure_saved(shared, c)?;
    let (mut s, mut r) = timeout(Duration::from_secs(20), c.accept_bi()).await??;
    let (hello, extra, more, said) =
        timeout(Duration::from_secs(30), messages::read_release(&mut r)).await??;
    let messages::Hello::Offer(manifest) = hello else {
        anyhow::bail!("Share unavailable")
    };
    manifest.validate()?;
    let extra = extra.checked(manifest.0.len());
    // Only saved computers reach this point (`ensure_saved` above).
    let more = more.checked(&manifest, true);
    let id = format!("in-{}-{}", c.remote_id(), manifest.id());
    // A computer that says it runs an outdated release is turned away before
    // anything is asked or stored. Its screen shows the same reason, and the
    // page keeps one ended card so the person knows why nothing came.
    if let Some(why) = shared.hear(c.remote_id(), said.as_deref()) {
        // Names and sizes only, so the card says what did not come.
        let listed: Vec<_> = (manifest.0.iter())
            .filter(|e| !e.dir)
            .map(|e| json!({"name": e.name, "size": e.size}))
            .collect();
        shared.tell(json!({
            "id": id, "state": "Failed", "from": c.remote_id().to_string(),
            "files": listed, "error": why, "outdated": true,
        }));
        hang_up(c, FAILED, &why);
        let _ = timeout(Duration::from_secs(2), c.closed()).await;
        return Ok(());
    }
    let accepted = {
        let mut all = shared.partial.borrow_mut();
        let p = all.entry(id.clone()).or_default();
        if p.busy {
            hang_up(c, BUSY, "Busy");
            return Ok(());
        }
        p.busy = true;
        p.accepted
    };
    let _turn = Turn(shared, id.clone());
    let mut wish = shared.wish(&id);
    // A checked preview travels with its file, as its type and base64 bytes.
    // The page draws it without putting it in any address or history.
    let files: Vec<_> = (manifest.0.iter().enumerate())
        .filter(|(_, e)| !e.dir)
        .map(|(i, e)| match more.thumb(i) {
            Some(t) => json!({
                "name": e.name, "size": e.size,
                "thumb": {
                    "type": protocol::image_kind(&t.bytes),
                    "data": protocol::base64(&t.bytes),
                },
            }),
            None => json!({"name": e.name, "size": e.size}),
        })
        .collect();
    let state = |state: &str, error: &str| {
        shared.tell(json!({"id": id, "state": state, "error": error}));
    };
    if !accepted {
        shared.tell(json!({
            "id": id, "state": "Request", "from": c.remote_id().to_string(),
            "files": files, "total": manifest.total(), "message": extra.message,
            // What a reply about this transfer names (see `Engine::reply`).
            "transfer": manifest.id(),
        }));
        let yes = tokio::select! {
            w = wish.wait_for(|w| *w != Wish::Run) => *w? == Wish::Accept,
            _ = c.closed() => {
                state("Withdrawn", "");
                shared.partial.borrow_mut().remove(&id);
                return Ok(());
            }
        };
        if !yes {
            shared.partial.borrow_mut().remove(&id);
            state("Declined", "");
            s.write_u8(0).await?;
            s.finish()?;
            let _ = s.stopped().await;
            return Ok(());
        }
        let wanted = shared
            .partial
            .borrow()
            .get(&id)
            .and_then(|p| p.wanted.clone());
        let picked = match manifest.chosen(wanted.as_deref()) {
            Ok(picked) => picked,
            Err(e) => {
                shared.partial.borrow_mut().remove(&id);
                state("Failed", &e.to_string());
                s.write_u8(0).await?;
                s.finish()?;
                let _ = s.stopped().await;
                return Ok(());
            }
        };
        if let Some(p) = shared.partial.borrow_mut().get_mut(&id) {
            p.accepted = true;
            p.picked = Some(picked);
        }
    }
    // Accepted earlier and lost mid-way: the same files as then.
    let picked = shared
        .partial
        .borrow()
        .get(&id)
        .and_then(|p| p.picked.clone());
    let picked = match picked {
        Some(picked) => picked,
        None => manifest.chosen(None)?,
    };
    let total = manifest.size_of(&picked);
    // The chosen size, so progress never measures against unchosen files.
    shared.tell(json!({"id": id, "state": "Receiving", "error": "", "done": 0, "total": total}));
    let work = async {
        shared.settle(c.remote_id()).await;
        if shared.outdated(c) {
            // The computer calls again at once, and finds the direct way.
            hang_up(c, AGAIN, "interrupted");
        }
        shared.carrying.borrow_mut().push(c.clone());
        s.write_u8(1).await?;
        let far = Rc::new(Far {
            shared: shared.clone(),
            c: c.clone(),
            id: id.clone(),
            total,
            done: Cell::new(0),
            before: Cell::new(0),
            coming: Cell::new(0),
            told: Cell::new(None),
        });
        // A computer that says no release may not know what this is.
        if said.is_some() {
            far.tell_sender().await?;
        }
        // Only chosen files are asked for. The sender serves what is asked
        // and finishes on the receipt below, whatever was left out.
        // Small files spend their time waiting for an answer, so a few are
        // asked for at once. A larger one has the link to itself.
        let mut next = picked.iter().copied().peekable();
        let mut running = FuturesUnordered::new();
        let mut first_error = None;
        loop {
            while first_error.is_none()
                && let Some(i) = next.next_if(|&i| {
                    let small = manifest.0[i].size <= CHUNK as u64;
                    running.len() < if small { AT_ONCE } else { 1 }
                })
            {
                running.push(fetch(&far, i, &manifest.0[i]));
            }
            // After a failure the others still finish or fail by themselves,
            // so what each one received is kept for the next attempt.
            let Some(result) = running.next().await else {
                break;
            };
            if let Err(e) = result {
                first_error.get_or_insert(e);
            }
        }
        if let Some(e) = first_error {
            return Err(e);
        }
        s.write_u8(2).await?;
        s.finish()?;
        ensure!(r.read_u8().await? == 2, "Missing receipt");
        anyhow::Ok(())
    };
    let result = tokio::select! {
        r = work => r,
        _ = until(&mut wish, Wish::Cancel) => {
            hang_up(c, CANCELED, "Canceled");
            state("Canceled", "");
            shared.partial.borrow_mut().remove(&id);
            return Ok(());
        }
    };
    let Err(e) = result else {
        shared.partial.borrow_mut().remove(&id);
        state("Complete", "");
        return Ok(());
    };
    match verdict(c, e).await {
        // The computer calls again and continues where this stopped.
        End::Lost | End::Busy => state("Waiting", "Waiting for the other device to continue."),
        End::Canceled => {
            shared.partial.borrow_mut().remove(&id);
            state("Canceled", "Canceled on the other device");
        }
        End::Failed(why) => {
            shared.partial.borrow_mut().remove(&id);
            state("Failed", &why);
        }
    }
    Ok(())
}
async fn fetch(far: &Far, i: usize, e: &Entry) -> Result<()> {
    let (shared, c, id) = (&*far.shared, &far.c, far.id.as_str());
    // Taken out while in use. A failed write leaves it out, so it starts over.
    let kept = |shared: &Shared| {
        let mut all = shared.partial.borrow_mut();
        all.get_mut(id).and_then(|p| p.files.remove(&i))
    };
    let mut piece = match kept(shared) {
        Some(piece) => piece,
        None => {
            let sink = shared
                .store
                .call3(
                    &JsValue::NULL,
                    &id.into(),
                    &(i as u32).into(),
                    &e.name.as_str().into(),
                )
                .map_err(|_| anyhow::anyhow!("The phone could not store it."))?;
            let sink = JsFuture::from(js_sys::Promise::resolve(&sink))
                .await
                .map_err(|_| anyhow::anyhow!("The phone could not store it."))?;
            Piece {
                sink,
                hasher: blake3::Hasher::new(),
                size: 0,
                closed: false,
            }
        }
    };
    let (mut ask, mut r) = c.open_bi().await?;
    ask.write_u32(i as u32).await?;
    ask.write_u64(piece.size).await?;
    ask.finish()?;
    far.done.set(far.done.get() + piece.size);
    far.before.set(far.before.get() + piece.size);
    let mut result = Ok(());
    while piece.size < e.size {
        let want = (e.size - piece.size).min(CHUNK as u64) as usize;
        let (bytes, coming) = match frame(far, &mut r, want).await {
            Ok(both) => both,
            Err(e) => {
                // Everything before this piece is safe.
                result = Err(e);
                break;
            }
        };
        call(&piece.sink, "write", &Uint8Array::from(&bytes[..]).into()).await?;
        piece.hasher.update(&bytes);
        piece.size += want as u64;
        drop(coming);
        far.done.set(far.done.get() + want as u64);
        far.tell(far.done.get() == far.total);
    }
    if result.is_ok() && !piece.closed {
        ensure!(
            piece.hasher.finalize().as_bytes() == &e.hash,
            "{} arrived damaged. Send it again.",
            e.name
        );
        call(&piece.sink, "close", &JsValue::UNDEFINED).await?;
        piece.closed = true;
    }
    if let Some(p) = shared.partial.borrow_mut().get_mut(id) {
        p.files.insert(i, piece);
    }
    result
}
/// One checked piece. Computers may compress it.
async fn frame<'a>(far: &'a Far, r: &mut RecvStream, want: usize) -> Result<(Vec<u8>, Coming<'a>)> {
    let len = r.read_u32().await? as usize;
    ensure!(len > 0 && len <= want, "Invalid frame length");
    let mut digest: Digest = [0; 32];
    r.read_exact(&mut digest).await?;
    let (mut bytes, mut at) = (vec![0; len], 0);
    let mut coming = Coming(far, 0);
    while at < len {
        at += r.read(&mut bytes[at..]).await?.context("Ended early")?;
        let here = (at as u64) * (want as u64) / (len as u64);
        far.coming.set(far.coming.get() + here - coming.1);
        coming.1 = here;
        far.tell(false);
    }
    if len < want {
        let mut plain = Vec::with_capacity(want);
        ruzstd::decoding::StreamingDecoder::new(&bytes[..])
            .map_err(|_| anyhow::anyhow!("Invalid chunk"))?
            // Never unpack more than was announced.
            .take(want as u64 + 1)
            .read_to_end(&mut plain)?;
        bytes = plain;
    }
    ensure!(
        bytes.len() == want && blake3::hash(&bytes).as_bytes() == &digest,
        "Invalid chunk"
    );
    Ok((bytes, coming))
}
