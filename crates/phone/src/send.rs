//! Sending from the phone. Files are read piece by piece, never all at once.
use super::*;
use iroh::endpoint::{RecvStream, SendStream};
use js_sys::ArrayBuffer;
use protocol::{CHUNK, Digest, Entry, Extra, Manifest, More, RELEASE, clean, free, messages};
use serde_json::json;
use std::{cell::Cell, collections::HashSet};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use wasm_bindgen_futures::JsFuture;
use web_sys::File;

/// Read this much at once while checking files.
const READ: u64 = 4 << 20;

async fn read(file: &File, start: u64, end: u64) -> Result<Vec<u8>> {
    const GONE: &str = "The phone can no longer read this file. Choose it again.";
    let part = file
        .slice_with_f64_and_f64(start as f64, end as f64)
        .map_err(|_| anyhow::anyhow!(GONE))?;
    let bytes = JsFuture::from(part.array_buffer())
        .await
        .map_err(|_| anyhow::anyhow!(GONE))?;
    let bytes = Uint8Array::new(&bytes.unchecked_into::<ArrayBuffer>()).to_vec();
    ensure!(bytes.len() as u64 == end - start, GONE);
    Ok(bytes)
}
struct Outgoing {
    shared: Rc<Shared>,
    id: String,
    files: Vec<File>,
    manifest: Manifest,
    extra: Extra,
    done: Cell<u64>,
    /// The computer says itself how much is there. What was sent may still wait in this
    /// phone for a long time.
    told: Cell<bool>,
}
impl Outgoing {
    fn state(&self, state: &str, error: &str) {
        self.shared
            .tell(json!({"id": self.id, "state": state, "error": error}));
    }
    fn moved(&self, c: &Connection, done: u64) {
        self.done.set(done);
        self.shared.tell(json!({
            "id": self.id, "state": "Sending", "done": done,
            "total": self.manifest.total(), "direct": is_direct(c),
            "personal": is_personal(c),
        }));
    }
}
/// List the files the way a computer would, with safe and unique names.
async fn prepare(
    shared: &Shared,
    id: &str,
    files: &[File],
) -> Result<(Vec<File>, Manifest, Extra)> {
    let total: f64 = files.iter().map(|f| f.size()).sum();
    let mut used = HashSet::new();
    let mut listed = vec![];
    let mut read_so_far = 0;
    for file in files {
        let name = clean(&file.name()).unwrap_or_else(|_| "File".into());
        let name = free(&name, |n| !used.contains(&n.to_lowercase()));
        used.insert(name.to_lowercase());
        let size = file.size() as u64;
        let mut hasher = blake3::Hasher::new();
        let mut at = 0;
        while at < size {
            let end = (at + READ).min(size);
            hasher.update(&read(file, at, end).await?);
            read_so_far += end - at;
            at = end;
            shared
                .tell(json!({"id": id, "state": "Preparing", "done": read_so_far, "total": total}));
        }
        let entry = Entry {
            name,
            size,
            hash: *hasher.finalize().as_bytes(),
            dir: false,
        };
        listed.push((entry, file.clone()));
    }
    listed.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    let (entries, files): (Vec<_>, Vec<File>) = listed.into_iter().unzip();
    let extra = Extra {
        message: String::new(),
        modified: files
            .iter()
            .map(|f| (f.last_modified() / 1000.).max(0.) as u64)
            .collect(),
        executable: vec![],
    };
    let manifest = Manifest(entries);
    manifest.validate()?;
    Ok((files, manifest, extra))
}
pub async fn run(shared: Rc<Shared>, id: String, route: String, files: Vec<File>, message: String) {
    let mut wish = shared.wish(&id);
    // A computer that said it runs an outdated release is not sent to.
    if let Some(why) = parse_device(&route)
        .ok()
        .and_then(|to| shared.refuse_send(to.id))
    {
        shared.tell(json!({"id": id, "state": "Failed", "error": why, "outdated": true}));
        shared.wishes.borrow_mut().remove(&id);
        return;
    }
    let prepared = tokio::select! {
        r = prepare(&shared, &id, &files) => r,
        _ = until(&mut wish, Wish::Cancel) => {
            shared.tell(json!({"id": id, "state": "Canceled"}));
            return;
        }
    };
    let (files, manifest, mut extra) = match prepared {
        Ok(x) => x,
        Err(e) => {
            shared.tell(json!({"id": id, "state": "Failed", "error": e.to_string()}));
            return;
        }
    };
    extra.message = message;
    let extra = extra.checked(manifest.0.len());
    let out = Rc::new(Outgoing {
        shared: shared.clone(),
        id: id.clone(),
        files,
        manifest,
        extra,
        done: Cell::new(0),
        told: Cell::new(false),
    });
    let mut wait = 1;
    let mut reached = 0;
    loop {
        out.state("Connecting", "");
        let link = RefCell::new(None);
        let attempt = async {
            shared.settle(parse_device(&route)?.id).await;
            let to = shared.route(&route)?;
            let dial = shared.endpoint.connect(to, ALPN);
            let c = timeout(Duration::from_secs(15), dial).await??;
            *link.borrow_mut() = Some(c.clone());
            offer(&out, &c).await
        };
        let result = tokio::select! {
            r = attempt => r,
            _ = until(&mut wish, Wish::Cancel) => {
                if let Some(c) = link.borrow().as_ref() {
                    hang_up(c, CANCELED, "Canceled");
                }
                out.state("Canceled", "");
                break;
            }
        };
        let c = link.borrow_mut().take();
        let end = match (result, c) {
            (Ok(true), _) => {
                out.state("Complete", "");
                break;
            }
            (Ok(false), _) => {
                out.state("Declined", "");
                break;
            }
            (Err(e), Some(c)) => verdict(&c, e).await,
            (Err(_), None) => End::Lost,
        };
        match end {
            End::Canceled => {
                out.state("Canceled", "Canceled on the other device");
                break;
            }
            End::Failed(why) => {
                out.state("Failed", &why);
                break;
            }
            End::Busy => out.state(
                "Waiting",
                "The other device still has an earlier request open.",
            ),
            // It was moving a moment ago, so go straight on.
            End::Lost if out.done.get() > reached => {
                reached = out.done.get();
                wait = 1;
                continue;
            }
            End::Lost => out.state(
                "Waiting",
                "Looking for the other device. Is Bloop open there?",
            ),
        }
        tokio::select! {
            _ = sleep(Duration::from_secs(wait)) => {}
            _ = until(&mut wish, Wish::Cancel) => {
                out.state("Canceled", "");
                break;
            }
        }
        wait = (wait * 2).min(8);
    }
    shared.wishes.borrow_mut().remove(&id);
}
/// One attempt. `false` when the computer declined.
async fn offer(out: &Rc<Outgoing>, c: &Connection) -> Result<bool> {
    out.done.set(0);
    out.told.set(false);
    let (mut s, mut r) = c.open_bi().await?;
    let hello = messages::Hello::Offer(out.manifest.clone());
    // The phone's release follows an empty block, so a computer can tell an
    // outdated page apart. v0.4.2 and earlier 0.5 builds read the offer and
    // note exactly as before (see `protocol::messages::decode_release`).
    let said = (hello, &out.extra, &More::new(), RELEASE);
    messages::send(&mut s, &said).await?;
    // What a reply about this transfer names (see `Engine::reply`).
    out.shared.tell(json!({
        "id": out.id, "state": "Asking", "error": "", "transfer": out.manifest.id(),
    }));
    if r.read_u8().await? != 1 {
        return Ok(false);
    }
    if out.shared.outdated(c) {
        hang_up(c, AGAIN, "interrupted");
    }
    out.shared.carrying.borrow_mut().push(c.clone());
    out.state("Sending", "");
    let failed: Rc<RefCell<Option<String>>> = Default::default();
    loop {
        tokio::select! {
            b = r.read_u8() => {
                ensure!(b? == 2, "Missing confirmation");
                break;
            }
            stream = c.accept_bi() => {
                let (s, r) = stream?;
                let (out, c, failed) = (out.clone(), c.clone(), failed.clone());
                spawn_local(async move {
                    if let Err(e) = give(&out, &c, s, r).await {
                        // The computer leaves this file out and says so.
                        failed.borrow_mut().get_or_insert(e.to_string());
                    }
                });
            }
        }
    }
    s.write_u8(2).await?;
    s.finish()?;
    let _ = s.stopped().await;
    Ok(true)
}
/// Send one file from where the computer wants it.
async fn give(out: &Outgoing, c: &Connection, mut s: SendStream, mut r: RecvStream) -> Result<()> {
    let i = r.read_u32().await?;
    if i == messages::TOLD {
        while let (Ok(done), Ok(_)) = (r.read_u64().await, r.read_u64().await) {
            out.told.set(true);
            out.moved(c, done.min(out.manifest.total()));
        }
        return Ok(());
    }
    let i = i as usize;
    let mut at = r.read_u64().await?;
    let entry = out.manifest.0.get(i).context("Invalid file")?;
    ensure!(
        at <= entry.size && (at == entry.size || at.is_multiple_of(CHUNK as u64)),
        "Invalid range"
    );
    if !out.told.get() {
        out.done.set(out.done.get() + at);
    }
    while at < entry.size {
        let end = (at + CHUNK as u64).min(entry.size);
        let bytes = read(&out.files[i], at, end).await?;
        let digest: Digest = *blake3::hash(&bytes).as_bytes();
        s.write_u32(bytes.len() as u32).await?;
        s.write_all(&digest).await?;
        s.write_all(&bytes).await?;
        if !out.told.get() {
            out.moved(c, out.done.get() + end - at);
        }
        at = end;
    }
    s.finish()?;
    Ok(())
}
