//! LAN Boost's HTTP server: the micro-app (`web/boost.html` and its assets, from the app's own
//! bundle) and a small API. Every API request carries the token from the link's secret; every
//! byte of a file travels sealed under a key from that secret, so plain HTTP on the access point
//! shows nothing but sizes.
//!
//! - `GET /api/hello`: `{"v":1}`, to check the link.
//! - `PUT /api/up/<id>/manifest`: a new upload's sealed manifest (length-prefixed frames).
//! - `PUT /api/up/<id>/<file>/<frame>`: one sealed frame of a file, in any order within a window.
//! - `GET /api/offer`: what this computer offers (`x-bloop-transfer` and its sealed manifest), or 204.
//! - `GET /api/down/<id>/<file>`: that file, as length-prefixed sealed frames.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use bloop_net::MAX_FRAME_LEN;
use serde::Serialize;
use tokio::io::{AsyncWriteExt, BufWriter};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

use super::http::{self, Buffer, Head, HttpError, Response};
use super::inbound::{Inbound, Refused, Taken};
use super::keys::{BoostSecret, TRANSFER_ID_LEN, hex, same, transfer_id};
use super::outbound::{self, Outbound};

/// The largest sealed manifest an upload may send.
const MAX_MANIFEST: usize = 32 << 20;
/// Uploads open at once.
const MAX_UPLOADS: usize = 16;
/// The policy the micro-app runs under (on top of the one in its page).
const CSP: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; \
                   img-src 'self' data: blob:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// The app's bundled files by path ("boost.html", "assets/…").
pub type Assets = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;
/// Where uploads are saved (the person's save folder, looked up when an upload starts).
pub type SaveDir = Arc<dyn Fn() -> Result<PathBuf, String> + Send + Sync>;
pub type BoostEmit = Arc<dyn Fn(BoostEvent) + Send + Sync>;

/// What the webview hears (event [`EVENT`]).
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum BoostEvent {
    /// A file from the phone is saved at `path`.
    Received { name: String, path: String },
    /// The phone started fetching file `file` of the offer.
    Fetching { file: u64 },
}

pub const EVENT: &str = "bloop-boost";

/// What every connection of one Boost session shares.
pub struct Shared {
    secret: BoostSecret,
    token: String,
    assets: Assets,
    save_dir: SaveDir,
    emit: BoostEmit,
    uploads: Mutex<HashMap<[u8; TRANSFER_ID_LEN], Arc<Inbound>>>,
    offer: Mutex<Option<Arc<Outbound>>>,
}

impl Shared {
    pub fn new(secret: BoostSecret, assets: Assets, save_dir: SaveDir, emit: BoostEmit) -> Arc<Self> {
        let token = secret.token();
        Arc::new(Self { secret, token, assets, save_dir, emit, uploads: Mutex::default(), offer: Mutex::default() })
    }

    pub fn secret(&self) -> &BoostSecret {
        &self.secret
    }

    /// Offers `outbound` in place of any earlier offer.
    pub fn set_offer(&self, outbound: Outbound) {
        *lock(&self.offer) = Some(Arc::new(outbound));
    }

    /// Deletes every unfinished upload (the session is ending).
    pub fn discard(&self) {
        for upload in lock(&self.uploads).drain().map(|(_, u)| u) {
            upload.discard();
        }
    }
}

/// Answers connections on `listener` until the task is aborted, which also ends every
/// connection it took (they live in its `JoinSet`).
pub async fn serve(listener: TcpListener, shared: Arc<Shared>) {
    let mut connections = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    let _ = stream.set_nodelay(true);
                    connections.spawn(connection(stream, shared.clone()));
                }
                Err(_) => return,
            },
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
}

async fn connection(stream: TcpStream, shared: Arc<Shared>) {
    let (mut read, write) = stream.into_split();
    let mut write = BufWriter::with_capacity(256 * 1024, write);
    let mut buf = Buffer::default();
    loop {
        let head = match http::read_head(&mut read, &mut buf).await {
            Ok(Some(head)) => head,
            Ok(None) | Err(HttpError::Gone) => return,
            Err(_) => return drop(http::write(&mut write, &Response::status(400), true).await),
        };
        let response = match handle(&shared, &head, &mut read, &mut buf).await {
            Ok(Reply::Whole(response)) => response,
            Ok(Reply::Stream(offer, file)) => {
                if stream_file(&shared, offer, file, &mut write, head.close).await.is_err() || head.close {
                    return;
                }
                continue;
            }
            Err(HttpError::TooLarge) => return drop(http::write(&mut write, &Response::status(413), true).await),
            Err(_) => return,
        };
        // An unauthorized request may have left its body unread: close after answering it.
        let close = head.close || response.status == 401;
        if http::write(&mut write, &response, close).await.is_err() || close {
            return;
        }
    }
}

enum Reply {
    Whole(Response),
    Stream(Arc<Outbound>, u64),
}

async fn handle(shared: &Arc<Shared>, head: &Head, read: &mut (impl tokio::io::AsyncRead + Unpin), buf: &mut Buffer) -> Result<Reply, HttpError> {
    let path = head.path.split(['?', '#']).next().unwrap_or("");
    let parts: Vec<&str> = path.split('/').skip(1).collect();
    if head.method == "GET" && parts.first() != Some(&"api") {
        return Ok(Reply::Whole(asset(shared, path)));
    }
    if parts.first() != Some(&"api") {
        return Ok(Reply::Whole(Response::status(405)));
    }
    if !head.token.as_deref().is_some_and(|t| same(t, &shared.token)) {
        return Ok(Reply::Whole(Response::status(401)));
    }
    let whole = |r| Ok(Reply::Whole(r));
    match (head.method.as_str(), &parts[1..]) {
        ("GET", ["hello"]) => whole(Response::json(r#"{"v":1}"#.into())),
        ("GET", ["offer"]) => whole(offer(shared)),
        ("GET", ["down", id, file]) => {
            let offer = lock(&shared.offer).clone();
            match (offer, transfer_id(id), file.parse::<u64>()) {
                (Some(offer), Some(id), Ok(file)) if offer.id == id && offer.file(file).is_some() => Ok(Reply::Stream(offer, file)),
                _ => whole(Response::status(404)),
            }
        }
        ("PUT", ["up", id, "manifest"]) => {
            let body = http::read_body(read, buf, head.length, MAX_MANIFEST).await?;
            whole(start_upload(shared, id, &body).await)
        }
        ("PUT", ["up", id, file, frame]) => {
            let body = http::read_body(read, buf, head.length, MAX_FRAME_LEN).await?;
            whole(take_frame(shared, id, file, frame, body).await)
        }
        _ => {
            http::read_body(read, buf, head.length, MAX_FRAME_LEN).await?;
            whole(Response::status(404))
        }
    }
}

fn asset(shared: &Shared, path: &str) -> Response {
    let name = match path {
        "/" => "boost.html".to_owned(),
        _ => match path.strip_prefix("/assets/") {
            Some(file) if !file.is_empty() && file.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) && !file.starts_with('.') => {
                format!("assets/{file}")
            }
            _ => return Response::status(404),
        },
    };
    let kind = match name.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        _ => return Response::status(404),
    };
    match (shared.assets)(&name) {
        Some(bytes) => Response::new(200, kind, bytes).header("Content-Security-Policy", CSP.into()),
        None => Response::status(404),
    }
}

fn offer(shared: &Shared) -> Response {
    match lock(&shared.offer).clone() {
        Some(offer) => Response::new(200, "application/octet-stream", offer.manifest.clone()).header("x-bloop-transfer", hex(&offer.id)),
        None => Response::status(204),
    }
}

async fn start_upload(shared: &Arc<Shared>, id: &str, body: &[u8]) -> Response {
    let Some(id) = transfer_id(id) else { return Response::status(404) };
    if lock(&shared.uploads).contains_key(&id) {
        return Response::status(409);
    }
    if lock(&shared.uploads).len() >= MAX_UPLOADS {
        return Response::status(503);
    }
    let Some(frames) = outbound::split(body, MAX_FRAME_LEN) else { return Response::status(400) };
    let (key, save_dir) = (shared.secret.transfer_key(&id), shared.save_dir.clone());
    let opened = tokio::task::spawn_blocking(move || save_dir().and_then(|root| Inbound::open(key, &frames, &root))).await;
    match opened {
        Ok(Ok(inbound)) => {
            lock(&shared.uploads).entry(id).or_insert_with(|| Arc::new(inbound));
            Response::status(204)
        }
        _ => Response::status(400),
    }
}

async fn take_frame(shared: &Arc<Shared>, id: &str, file: &str, frame: &str, body: Vec<u8>) -> Response {
    let upload = transfer_id(id).and_then(|id| lock(&shared.uploads).get(&id).cloned());
    let (Some(upload), Ok(file), Ok(index)) = (upload, file.parse::<u64>(), frame.parse::<u64>()) else {
        return Response::status(404);
    };
    let taker = upload.clone();
    let Ok(taken) = tokio::task::spawn_blocking(move || taker.take(file, index, body)).await else {
        return Response::status(500);
    };
    match taken {
        Ok(Taken::Kept | Taken::Again) => Response::status(204),
        Ok(Taken::Saved(path)) => {
            let name = upload.name(file).unwrap_or_default();
            (shared.emit)(BoostEvent::Received { name, path: path.to_string_lossy().into_owned() });
            Response::status(204)
        }
        Err(Refused::Unknown) => Response::status(404),
        Err(Refused::Busy) => Response::status(503).header("Retry-After", "1".into()),
        Err(Refused::Forged) => Response::status(400),
        Err(Refused::Failed) => Response::status(410),
        Err(Refused::Disk(e)) => Response::new(500, "text/plain; charset=utf-8", e.into_bytes()),
    }
}

/// Sends file `file` of `offer`: read and sealed on a blocking thread a few frames ahead.
async fn stream_file<W: tokio::io::AsyncWrite + Unpin>(shared: &Shared, offer: Arc<Outbound>, file: u64, write: &mut W, close: bool) -> std::io::Result<()> {
    let (_, size) = offer.file(file).expect("checked by the route");
    (shared.emit)(BoostEvent::Fetching { file });
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(4);
    let reader = tokio::task::spawn_blocking(move || offer.stream(file, |frame| tx.blocking_send(frame).is_ok()));
    http::write_head(write, 200, "application/octet-stream", &[], outbound::stream_len(size), close).await?;
    while let Some(frame) = rx.recv().await {
        write.write_all(&frame).await?;
    }
    match reader.await {
        // A file that changed or failed to read ends the response short: the phone sees it cut.
        Ok(Ok(())) => write.flush().await,
        _ => Err(std::io::Error::other("the file could not be read")),
    }
}

fn lock<T>(shared: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}
