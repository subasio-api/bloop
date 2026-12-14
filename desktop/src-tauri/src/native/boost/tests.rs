//! LAN Boost end to end on loopback: bind scope, the token, uploads (out of order, forged,
//! too far ahead) and downloads, with a raw HTTP client.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bloop_net::{CHUNK_LEN, Entry, FileKey, Frame, ManifestSealer, Opener, Sealer, Suite};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::keys::BoostSecret;
use super::outbound::{self, Outbound};
use super::server::{self, BoostEvent, Shared};
use super::{Boost, bind, wifi_qr};
use crate::native::Listen;
use crate::native::nearby::{AccessPoint, Credentials, NearbySwitch};

/// A folder in the temp folder, deleted when dropped (also when a test fails).
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let mut n = [0u8; 8];
        getrandom::fill(&mut n).unwrap();
        let dir = std::env::temp_dir().join(format!("bloop-boost-{}", super::keys::hex(&n)));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Started {
    addr: SocketAddr,
    token: String,
    shared: Arc<Shared>,
    events: Arc<Mutex<Vec<BoostEvent>>>,
    _task: tokio::task::JoinHandle<()>,
}

async fn start(dir: &Path) -> Started {
    let secret = BoostSecret::from_bytes([7; 16]);
    let token = secret.token();
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    let root = dir.to_path_buf();
    let assets: server::Assets = Arc::new(|name| match name {
        "boost.html" => Some(b"<!doctype html><title>boost</title>".to_vec()),
        "assets/app-1.js" => Some(b"export {}".to_vec()),
        _ => None,
    });
    let shared = Shared::new(secret, assets, Arc::new(move || Ok(root.clone())), Arc::new(move |e| sink.lock().unwrap().push(e)));
    let (listener, addr) = bind(vec![Ipv4Addr::LOCALHOST]).await.unwrap().remove(0);
    let task = tokio::spawn(server::serve(listener, shared.clone()));
    Started { addr, token, shared, events, _task: task }
}

struct Reply {
    status: u16,
    head: String,
    body: Vec<u8>,
}

async fn send(addr: SocketAddr, method: &str, path: &str, token: Option<&str>, body: &[u8]) -> Reply {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let auth = token.map(|t| format!("x-bloop-boost: {t}\r\n")).unwrap_or_default();
    let head = format!("{method} {path} HTTP/1.1\r\nHost: x\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(body).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("a response head") + 4;
    let head = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
    let status = head[9..12].parse().unwrap();
    Reply { status, head, body: raw[end..].to_vec() }
}

fn random(len: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; len];
    getrandom::fill(&mut bytes).unwrap();
    bytes
}

/// A file's frames sealed the way the micro-app does.
fn seal(key: &FileKey, number: u64, data: &[u8]) -> Vec<Vec<u8>> {
    let mut sealer = Sealer::with_suite(key, number, Suite::XChaCha20Poly1305);
    let mut frames: Vec<Vec<u8>> = data.chunks(CHUNK_LEN).map(|c| sealer.seal_chunk(c).unwrap()).collect();
    frames.push(sealer.finish().unwrap().0);
    frames
}

fn manifest(key: &FileKey, entries: &[Entry]) -> Vec<u8> {
    let mut sealer = ManifestSealer::with_suite(key, Suite::XChaCha20Poly1305);
    let mut frames = Vec::new();
    for entry in entries {
        frames.extend(sealer.add(entry).unwrap());
    }
    frames.extend(sealer.finish().unwrap());
    outbound::prefixed(&frames)
}

const ID: &str = "a0a1a2a3a4a5a6a7a8a9aaabacadaeaf";
const ID_BYTES: [u8; 16] = [0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xab, 0xac, 0xad, 0xae, 0xaf];

#[tokio::test]
async fn listens_only_on_the_address_it_was_given() {
    let dir = Temp::new();
    let s = start(&dir.0).await;
    assert_eq!(s.addr.ip(), Ipv4Addr::LOCALHOST);
    // Another loopback address of this same computer reaches nothing.
    let other = SocketAddr::from((Ipv4Addr::new(127, 0, 0, 2), s.addr.port()));
    assert!(TcpStream::connect(other).await.is_err(), "the listener must not answer on other addresses");
}

#[tokio::test]
async fn serves_only_the_micro_app_and_needs_the_token_for_the_api() {
    let dir = Temp::new();
    let s = start(&dir.0).await;
    let page = send(s.addr, "GET", "/", None, b"").await;
    assert_eq!(page.status, 200);
    assert!(page.head.contains("content-security-policy: default-src 'none'"));
    assert!(page.head.contains("cache-control: no-store"));
    assert_eq!(send(s.addr, "GET", "/assets/app-1.js", None, b"").await.status, 200);
    for path in ["/index.html", "/assets/../boost.html", "/assets/.hidden.js", "/assets/x%2f.js"] {
        assert_eq!(send(s.addr, "GET", path, None, b"").await.status, 404, "{path}");
    }
    assert_eq!(send(s.addr, "GET", "/api/hello", None, b"").await.status, 401);
    let wrong = "0".repeat(64);
    assert_eq!(send(s.addr, "GET", "/api/hello", Some(&wrong), b"").await.status, 401);
    let hello = send(s.addr, "GET", "/api/hello", Some(&s.token), b"").await;
    assert_eq!((hello.status, hello.body.as_slice()), (200, &br#"{"v":1}"#[..]));
    assert_eq!(send(s.addr, "PUT", &format!("/api/up/{ID}/manifest"), Some(&wrong), b"x").await.status, 401);
}

#[tokio::test]
async fn an_upload_arrives_whole_even_out_of_order() {
    let dir = Temp::new();
    let s = start(&dir.0).await;
    let key = BoostSecret::from_bytes([7; 16]).transfer_key(&ID_BYTES);
    let data = random(2 * CHUNK_LEN + 12345);
    let body = manifest(&key, &[Entry::folder(&["Trip"]), Entry::file(&["Trip", "photo.jpg"], data.len() as u64)]);
    assert_eq!(send(s.addr, "PUT", &format!("/api/up/{ID}/manifest"), Some(&s.token), &body).await.status, 204);
    assert_eq!(send(s.addr, "PUT", &format!("/api/up/{ID}/manifest"), Some(&s.token), &body).await.status, 409);
    let frames = seal(&key, 1, &data);
    for i in [2usize, 0, 3, 1, 1] {
        let r = send(s.addr, "PUT", &format!("/api/up/{ID}/1/{i}"), Some(&s.token), &frames[i]).await;
        assert_eq!(r.status, 204, "frame {i}");
    }
    let saved = dir.0.join("Trip").join("photo.jpg");
    assert_eq!(std::fs::read(&saved).unwrap(), data);
    let events = s.events.lock().unwrap().clone();
    assert_eq!(events, vec![BoostEvent::Received { name: "photo.jpg".into(), path: saved.to_string_lossy().into_owned() }]);
    // Nothing else is left in the folder: no partial file.
    assert_eq!(std::fs::read_dir(dir.0.join("Trip")).unwrap().count(), 1);
}

#[tokio::test]
async fn a_forged_frame_fails_the_file_and_nothing_is_saved() {
    let dir = Temp::new();
    let s = start(&dir.0).await;
    let key = BoostSecret::from_bytes([7; 16]).transfer_key(&ID_BYTES);
    let data = random(CHUNK_LEN + 10);
    let body = manifest(&key, &[Entry::file(&["notes.txt"], data.len() as u64)]);
    assert_eq!(send(s.addr, "PUT", &format!("/api/up/{ID}/manifest"), Some(&s.token), &body).await.status, 204);
    let frames = seal(&key, 0, &data);
    let other = seal(&BoostSecret::from_bytes([8; 16]).transfer_key(&ID_BYTES), 0, &data);
    let path = |i: usize| format!("/api/up/{ID}/0/{i}");
    assert_eq!(send(s.addr, "PUT", &path(16), Some(&s.token), &frames[0]).await.status, 404, "past the file's end");
    assert_eq!(send(s.addr, "PUT", &path(0), Some(&s.token), &other[0]).await.status, 400);
    assert_eq!(send(s.addr, "PUT", &path(0), Some(&s.token), &frames[0]).await.status, 410);
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0, "no file and no partial file");
    // A manifest under another key doesn't open.
    let id2 = "b0a1a2a3a4a5a6a7a8a9aaabacadaeaf";
    let forged = manifest(&BoostSecret::from_bytes([8; 16]).transfer_key(&ID_BYTES), &[Entry::file(&["x"], 1)]);
    assert_eq!(send(s.addr, "PUT", &format!("/api/up/{id2}/manifest"), Some(&s.token), &forged).await.status, 400);
    s.shared.discard();
}

#[tokio::test]
async fn frames_too_far_ahead_wait_their_turn() {
    let dir = Temp::new();
    let s = start(&dir.0).await;
    let key = BoostSecret::from_bytes([7; 16]).transfer_key(&ID_BYTES);
    let size = 20 * CHUNK_LEN as u64;
    let body = manifest(&key, &[Entry::file(&["big.bin"], size)]);
    assert_eq!(send(s.addr, "PUT", &format!("/api/up/{ID}/manifest"), Some(&s.token), &body).await.status, 204);
    let r = send(s.addr, "PUT", &format!("/api/up/{ID}/0/{}", super::inbound::WINDOW), Some(&s.token), b"later").await;
    assert_eq!(r.status, 503);
    assert!(r.head.contains("retry-after: 1"));
    s.shared.discard();
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
}

#[tokio::test]
async fn a_download_opens_to_the_offered_file() {
    let dir = Temp::new();
    let s = start(&dir.0).await;
    let data = random(CHUNK_LEN * 2 + 77);
    let source = dir.0.join("report.pdf");
    std::fs::write(&source, &data).unwrap();
    assert_eq!(send(s.addr, "GET", "/api/offer", Some(&s.token), b"").await.status, 204);
    s.shared.set_offer(Outbound::offer(s.shared.secret(), &[source]).unwrap());
    let offer = send(s.addr, "GET", "/api/offer", Some(&s.token), b"").await;
    assert_eq!(offer.status, 200);
    let id = offer.head.split("x-bloop-transfer: ").nth(1).unwrap()[..32].to_owned();
    let key = BoostSecret::from_bytes([7; 16]).transfer_key(&super::keys::transfer_id(&id).unwrap());
    let mut opener = bloop_net::ManifestOpener::new(&key);
    let mut entries = Vec::new();
    for frame in outbound::split(&offer.body, usize::MAX).unwrap() {
        entries.extend(opener.open(&frame).unwrap());
    }
    assert_eq!(entries, vec![(0, Entry::file(&["report.pdf"], data.len() as u64))]);
    let file = send(s.addr, "GET", &format!("/api/down/{id}/0"), Some(&s.token), b"").await;
    assert_eq!(file.status, 200);
    assert!(file.head.contains(&format!("content-length: {}", file.body.len())));
    assert_eq!(file.body.len() as u64, outbound::stream_len(data.len() as u64));
    let mut opener = Opener::new(&key, 0);
    let mut got = Vec::new();
    for frame in outbound::split(&file.body, usize::MAX).unwrap() {
        if let Frame::Chunk(chunk) = opener.open(&frame).unwrap() {
            got.extend(chunk.data);
        }
    }
    assert_eq!(got, data);
    assert_eq!(opener.finish().unwrap().len, data.len() as u64);
    assert_eq!(send(s.addr, "GET", &format!("/api/down/{id}/1"), Some(&s.token), b"").await.status, 404);
    assert_eq!(send(s.addr, "GET", "/api/down/b0a1a2a3a4a5a6a7a8a9aaabacadaeaf/0", Some(&s.token), b"").await.status, 404);
}

struct NoPoint;

impl AccessPoint for NoPoint {
    fn start(&mut self, _: &Credentials) -> Result<(), String> {
        Err("no access point in tests".into())
    }
    fn stop(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[tokio::test]
async fn boost_starts_with_a_link_and_stopping_ends_every_connection() {
    let dir = Temp::new();
    let root = dir.0.clone();
    let boost = Boost::new(
        Arc::new(NearbySwitch::new(Box::new(NoPoint))),
        Box::new(|| false),
        Arc::new(|_| None),
        Arc::new(move || Ok(root.clone())),
        Arc::new(|_| {}),
        Listen::Loopback,
    );
    let view = boost.start().await.unwrap();
    let link = view.link.clone().unwrap();
    assert!(link.starts_with("http://127.0.0.1:"), "{link}");
    let fragment = link.split('#').nth(1).unwrap();
    assert_eq!(fragment.len(), 22, "128 bits, base64url");
    assert_eq!(boost.start().await.unwrap(), view, "starting again shows the same session");
    let addr: SocketAddr = link.trim_start_matches("http://").split('/').next().unwrap().parse().unwrap();
    let mut open = TcpStream::connect(addr).await.unwrap();
    boost.stop().await.unwrap();
    let mut rest = Vec::new();
    // The kept-alive connection is closed by the server, and nothing listens any more.
    assert_eq!(open.read_to_end(&mut rest).await.unwrap_or(0), 0);
    assert!(TcpStream::connect(addr).await.is_err());
    assert_eq!(boost.view().await, Default::default());
}

#[test]
fn wifi_codes_escape_what_the_format_reserves() {
    assert_eq!(wifi_qr("bloop-AB12", "pa;ss:w,o\"rd\\"), "WIFI:T:WPA;S:bloop-AB12;P:pa\\;ss\\:w\\,o\\\"rd\\\\;;");
}
