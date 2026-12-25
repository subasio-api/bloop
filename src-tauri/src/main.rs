#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
};
use tauri::{
    AppHandle, Manager, State,
    menu::MenuBuilder,
    tray::{TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;
use transfer_core::*;
#[derive(Clone, Default, Serialize, Deserialize)]
struct Settings {
    #[serde(default)]
    schema: u8,
    #[serde(flatten)]
    extra: std::collections::BTreeMap<String, Value>,
    #[serde(default)]
    groups: std::collections::BTreeMap<String, Vec<String>>,
    #[serde(default)]
    alias: String,
    #[serde(default)]
    last: Option<String>,
    #[serde(default)]
    beam: bool,

    offline: bool,
    light: bool,
    /// Follow the computer's appearance instead of `light`.
    #[serde(default)]
    system_theme: bool,
    folder: Option<PathBuf>,
    trusted: Vec<String>,
    #[serde(default)]
    routes: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    saved: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    login: bool,
    #[serde(default)]
    labels: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pinned: Vec<String>,
    /// Blocked devices and the names they used.
    #[serde(default)]
    blocked: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    known_only: bool,
    #[serde(default)]
    no_history: bool,
    #[serde(default)]
    colors: std::collections::BTreeMap<String, String>,
    /// Saved devices that are phones, so they get a phone icon. Only a label
    /// for display; it grants nothing.
    #[serde(default)]
    phones: Vec<String>,
    /// Seconds a request waits before a trusted friend's files are held.
    /// `0`, or anything not offered, means the 60 s default.
    #[serde(default)]
    hold_after_secs: u64,
    /// The personal relay typed into Settings, as `personal_relay_choice`
    /// keeps it. Empty means the relays this build lists. No token: the relay
    /// admits devices by identity (its allowlist).
    #[serde(default)]
    relay: String,
}
impl Settings {
    fn display_name(&self) -> String {
        if self.alias.is_empty() {
            name()
        } else {
            self.alias.clone()
        }
    }
    /// Received files get their own folder unless another one was chosen.
    fn inbox(&self) -> PathBuf {
        self.folder
            .clone()
            .unwrap_or_else(|| downloads().join("Bloop"))
    }
    /// The people behind the saved devices. The flat lists still decide which
    /// keys are saved and blocked; the `people` entry adds grouping and tiers.
    fn people(&self) -> people::People {
        serde_json::to_value(self)
            .map(|v| people::People::load(&v))
            .unwrap_or_default()
    }
    /// These settings with `people` written back into both forms.
    fn with_people(&self, people: &people::People) -> Result<Settings> {
        let mut v = serde_json::to_value(self)?;
        people.store(&mut v)?;
        Ok(serde_json::from_value(v)?)
    }
    /// Hand the engine the rules about who may send here. They come from the
    /// people model, so a group never saves without asking unless every one
    /// of its devices may, and an unconfirmed key change gains nothing.
    fn apply(&self, n: &Node) {
        let book = self.people();
        let rules = book.legacy();
        // Who may have files held here when nobody answers, and how much.
        *n.people.lock().unwrap() = book;
        *n.trusted.lock().unwrap() = rules.trusted;
        *n.known.lock().unwrap() = rules.saved.into_keys().collect();
        *n.blocked.lock().unwrap() = rules.blocked.into_keys().collect();
        n.known_only
            .store(self.known_only, std::sync::atomic::Ordering::Relaxed);
        n.keep_history(!self.no_history);
        *n.hold_after.lock().unwrap() = hold::hold_after_secs(self.hold_after_secs);
    }
    fn forget(&mut self, id: &str) {
        self.saved.remove(id);
        self.routes.remove(id);
        self.labels.remove(id);
        self.colors.remove(id);
        self.phones.retain(|v| v != id);
        self.groups.remove(id);
        self.pinned.retain(|v| v != id);
        self.trusted.retain(|v| v != id);
        if self.last.as_deref() == Some(id) {
            self.last = None
        }
    }
    fn persist(&self) -> Result<()> {
        settings_file::save(&home(), &serde_json::to_vec(self)?, SCHEMA.into())
    }
}
struct Desktop {
    mutations: tokio::sync::Mutex<()>,
    update: Mutex<Option<(tauri_plugin_updater::Update, Vec<u8>)>>,
    /// What the updater is doing, and whether a required release blocks
    /// sending and pairing (see `transfer_core::update`).
    update_status: Mutex<transfer_core::update::UpdateStatus>,

    node: tokio::sync::RwLock<Option<Arc<Node>>>,
    prefs: Mutex<Settings>,
    bridge: Mutex<Option<web_bridge::Bridge>>,
    args: Mutex<Vec<PathBuf>>,
    /// Selections being read right now.
    preparing: Mutex<Vec<Arc<Preparing>>>,
    pairing: Mutex<Option<Pairing>>,
    /// Something to tell the person about this launch.
    warning: Option<String>,
}
/// A pairing in progress or just finished, as the window shows it.
#[derive(Default, Serialize)]
struct Pairing {
    code: String,
    /// Set once the other computer is saved.
    peer: Option<String>,
    error: String,
    #[serde(skip)]
    task: Option<Waiting>,
}
/// Closing the screen drops this, which ends the code.
struct Waiting(tauri::async_runtime::JoinHandle<()>);
impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.abort()
    }
}
/// Save a device that just proved who it is. Trust is a separate choice.
async fn save_paired(d: &Desktop, n: &Node, peer: Paired) -> Result<String> {
    let _guard = d.mutations.lock().await;
    let mut p = d.prefs.lock().unwrap().clone();
    let id = peer.id.to_string();
    p.blocked.remove(&id);
    p.routes.insert(id.clone(), peer.route);
    // A new key that looks like a known device is held apart with a warning.
    let mut book = p.people();
    book.pair(&id, &peer.name, people::Kind::Computer);
    let p = p.with_people(&book)?;
    p.persist()?;
    p.apply(n);
    *d.prefs.lock().unwrap() = p;
    Ok(id)
}
fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        #[cfg(target_os = "macos")]
        let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
        #[cfg(windows)]
        let _ = w.set_skip_taskbar(false);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
async fn start(app: &AppHandle, d: &Desktop) -> Result<()> {
    start_home(app, d, false).await
}
/// Start (or restart) the network engine. `own_dropped`: the owner's relay
/// was lost while running, so wait on the public relays without trying it.
async fn start_home(app: &AppHandle, d: &Desktop, own_dropped: bool) -> Result<()> {
    let mut current = d.node.write().await;
    if let Some(node) = current.take() {
        node.endpoint.close().await;
    }
    let p = d.prefs.lock().unwrap().clone();
    let (n, mut events) =
        Node::bind_home(home(), p.inbox(), p.offline, p.display_name(), own_dropped).await?;
    p.apply(&n);
    // Said after offers to saved devices, the same number the updater judges by.
    *n.release.lock().unwrap() = app.package_info().version.to_string();
    let handle = app.clone();
    let node = Arc::downgrade(&n);
    tokio::spawn(async move {
        while let Some(info) = events.recv().await {
            announce(&handle, &node, info);
        }
    });
    n.restore()?;
    tidy(&home().join("clipboard"), |p| n.needs(p));
    *current = Some(n);
    Ok(())
}
/// While running, move to the public relays if the owner's relay stays
/// unreachable (see `protocol::HomeWatch`), and back to it once it answers
/// again (see `protocol::OwnRetry`). Waits for transfers that are moving or
/// asking first; saved transfers resume after either move.
async fn watch_home(app: AppHandle) {
    let mut watch = HomeWatch::default();
    let mut back = OwnRetry::default();
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let d = app.state::<Desktop>();
        let Some(n) = d.node.read().await.clone() else {
            watch = Default::default();
            back = Default::default();
            continue;
        };
        let now = std::time::Instant::now();
        if back.due(n.home, n.home_move_blocked(), now) {
            // Asked beside the running engine, which keeps working meanwhile.
            if !own_relay_answers(&home()).await {
                back.missed(std::time::Instant::now());
                continue;
            }
            let _guard = d.mutations.lock().await;
            let same = d
                .node
                .read()
                .await
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, &n));
            if !same || n.home_move_blocked() {
                back.soon(std::time::Instant::now());
                continue;
            }
            drop(n);
            eprintln!("Own relay answers again; moving back to it");
            if let Err(e) = start(&app, &d).await {
                eprintln!("Could not move back to the own relay: {e:#}");
                // Nothing is running now; wait on the public relays as before.
                if let Err(e) = start_home(&app, &d, true).await {
                    eprintln!("Bloop network restart failed: {e:#}");
                }
            }
            watch = Default::default();
            // Starting tries the own relay again; if it still did not settle
            // there, wait longer before the next ask.
            let landed = d.node.read().await.as_ref().map(|n| n.home);
            if landed == Some(Home::Fallback) {
                back.missed(std::time::Instant::now());
            } else {
                back = Default::default();
            }
            continue;
        }
        if !watch.observe(n.home, n.online(), n.home_move_blocked(), now) {
            continue;
        }
        let _guard = d.mutations.lock().await;
        // Check again: the engine may have restarted or a transfer begun.
        let same = d
            .node
            .read()
            .await
            .as_ref()
            .is_some_and(|c| Arc::ptr_eq(c, &n));
        if !same || n.online() || n.home_move_blocked() {
            continue;
        }
        drop(n);
        eprintln!("Own relay lost; waiting on the public relays");
        if let Err(e) = start_home(&app, &d, true).await {
            eprintln!("Could not move to the public relays: {e:#}");
            // Nothing is running now; bring the engine back as it was.
            if let Err(e) = start(&app, &d).await {
                eprintln!("Bloop network restart failed: {e:#}");
            }
        }
        watch = Default::default();
    }
}
/// The name a person knows this device by.
fn who(app: &AppHandle, node: &Weak<Node>, id: &str) -> String {
    let prefs = app.state::<Desktop>().prefs.lock().unwrap().clone();
    prefs
        .labels
        .get(id)
        .or_else(|| prefs.saved.get(id))
        .cloned()
        .or_else(|| {
            let node = node.upgrade()?;
            let peers = node.peers.lock().unwrap();
            // Anyone can pick any name, so never show it as if it were saved.
            peers.get(id).map(|p| format!("“{}” (not saved)", p.name))
        })
        .unwrap_or_else(|| match id.parse().map(fingerprint) {
            Ok(code) => format!("Unknown device {code}"),
            // Browser sessions name themselves.
            Err(_) => id.to_owned(),
        })
}
/// What to tell someone who may not be looking at the window.
fn notice(who: &str, p: &Progress) -> Option<(String, String)> {
    let what = if p.count == 1 {
        p.file.clone()
    } else {
        format!("{} files", p.count)
    };
    let mut body = p.notes.first().cloned().unwrap_or_default();
    let title = match p.state.as_str() {
        "Request" => {
            body = if p.programs > 0 {
                "Contains a program. Accept only if you expected it.".into()
            } else if !p.message.is_empty() {
                format!("“{}”", p.message)
            } else {
                "Open Bloop to accept or decline.".into()
            };
            format!("{who} wants to send you {what}")
        }
        "Receiving" => format!("{who} is sending you {what}"),
        "Held" => {
            body = "Kept safely until you review it in Ready to Accept.".into();
            format!("{who} left {what} for you")
        }
        "Complete" if p.sending && p.held => {
            body = "Held for recipient — waiting for them to review.".into();
            format!("{what} is waiting for {who}")
        }
        "Complete" if p.sending => format!("{who} received {what}"),
        "Complete" => {
            if let Some(folder) = p.path.as_ref().and_then(|x| x.parent()?.file_name()) {
                let saved = format!("Saved in {}.", folder.to_string_lossy());
                body = if !p.message.is_empty() {
                    format!("“{}” {saved}", p.message)
                } else if body.is_empty() {
                    saved
                } else {
                    format!("{saved} {body}")
                };
            }
            format!("{who} sent you {what}")
        }
        "Failed" => {
            body = p.error.clone();
            match (p.sending, p.failed) {
                (true, _) => format!("{what} did not reach {who}"),
                (false, 0) => format!("{what} from {who} did not arrive"),
                (false, n) if n < p.count => format!("Some files from {who} were not saved"),
                (false, _) => format!("{what} from {who} could not be saved"),
            }
        }
        // A reply from the other device: `message` is the reply.
        "Reply" => {
            body = p.message.clone();
            if p.file.is_empty() {
                format!("{who} replied")
            } else {
                format!("{who} replied about {what}")
            }
        }
        "Note" if !p.sending => {
            body = p.message.clone();
            format!("Note from {who}")
        }
        // Only when the other person decided. Your own choice needs no notice.
        "Declined" if p.sending => format!("{who} declined {what}"),
        "Canceled" if !p.error.is_empty() => format!("{who} canceled {what}"),
        _ => return None,
    };
    Some((title, body))
}
/// The most files a held transfer lists for ticking. Bigger ones are taken
/// whole or discarded, like requests.
const HELD_FILES: usize = 500;
/// Held transfers as Ready to Accept shows them. `entry` is each file's
/// position in the manifest, which is what unpacking takes.
fn held_view(held: &[hold::Held]) -> Vec<Value> {
    held.iter()
        .map(|h| {
            let all: Vec<_> = (h.manifest.0.iter().enumerate())
                .filter(|(_, e)| !e.dir)
                .collect();
            let files: Vec<Value> = (all.iter().take(HELD_FILES))
                .map(|(i, e)| {
                    let mut f = json!({"entry": i, "name": e.name, "size": e.size});
                    let thumb = h.thumbs.iter().find(|t| t.entry as usize == *i);
                    if let Some(v) = thumb.and_then(thumb_view) {
                        f["thumb"] = v;
                    }
                    f
                })
                .collect();
            json!({
                "id": h.id,
                "peer": h.peer,
                "heldAt": h.held_at,
                // The sender's own keep-for hint in ms; 0 means none.
                "expiryHint": h.expiry_ms,
                // Replies name the transfer by its manifest.
                "transfer": h.manifest.id(),
                "message": h.message,
                "total": h.size(),
                "count": all.len(),
                "files": files,
            })
        })
        .collect()
}
/// Which manifest entries to unpack. `null` takes everything; otherwise a
/// list of file positions as [`held_view`] gave them, never folders, never
/// empty, and only when every file was listed.
fn held_choice(h: &hold::Held, only: &Value) -> Result<std::collections::BTreeSet<usize>> {
    let files: Vec<usize> = (h.manifest.0.iter().enumerate())
        .filter(|(_, e)| !e.dir)
        .map(|(i, _)| i)
        .collect();
    if only.is_null() {
        return Ok((0..h.manifest.0.len()).collect());
    }
    let only: std::collections::BTreeSet<usize> =
        serde_json::from_value(only.clone()).context("Bloop did not understand that choice")?;
    anyhow::ensure!(!only.is_empty(), "Tick at least one file, or discard it");
    anyhow::ensure!(
        files.len() <= HELD_FILES,
        "Too many files to choose from. Save them all or discard them."
    );
    anyhow::ensure!(
        only.iter().all(|i| files.contains(i)),
        "Bloop did not understand that choice"
    );
    Ok(only)
}
fn announce(app: &AppHandle, node: &Weak<Node>, info: Progress) {
    let app = app.clone();
    let node = node.clone();
    tokio::spawn(async move {
        if info.state == "Receiving" {
            // Small files are done by now and get a single notice instead of two.
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            let running = node.upgrade().is_some_and(|n| {
                n.jobs.lock().unwrap().get(&info.id).is_some_and(|j| {
                    matches!(j.snapshot().state.as_str(), "Transferring" | "Paused")
                })
            });
            if !running {
                return;
            }
        }
        // Muted people still show in the window, just without a notice.
        let muted = app
            .state::<Desktop>()
            .prefs
            .lock()
            .unwrap()
            .people()
            .quiet(&info.peer);
        if muted {
            return;
        }
        if let Some((title, body)) = notice(&who(&app, &node, &info.peer), &info) {
            let _ = app.notification().builder().title(title).body(body).show();
        }
    });
}
/// Put phone uploads in the transfer list, one entry per burst.
fn watch_uploads(app: AppHandle, mut uploads: web_bridge::Uploads) {
    tokio::spawn(async move {
        while let Some(first) = uploads.recv().await {
            let mut files = vec![first];
            while let Ok(Some(next)) =
                tokio::time::timeout(std::time::Duration::from_secs(2), uploads.recv()).await
            {
                files.push(next);
            }
            let d = app.state::<Desktop>();
            if let Some(node) = d.node.read().await.as_ref() {
                node.record_received("Phone", files);
            }
        }
    });
}
/// Copied text and screenshots are saved here to be sent. Remove them after a
/// month, unless a transfer is still waiting to read them.
fn tidy(dir: &std::path::Path, needed: impl Fn(&std::path::Path) -> bool) {
    let month = std::time::Duration::from_secs(30 * 24 * 60 * 60);
    for item in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = item.path();
        let ours = ["Text-", "Note-", "Screenshot-"]
            .iter()
            .any(|p| item.file_name().to_string_lossy().starts_with(p));
        let old = item.metadata().is_ok_and(|m| {
            m.is_file()
                && m.modified()
                    .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > month))
        });
        // Transfers remember the resolved path.
        let real = path.canonicalize().unwrap_or_else(|_| path.clone());
        if ours && old && !needed(&path) && !needed(&real) {
            let _ = std::fs::remove_file(path);
        }
    }
}
fn paste() -> Result<Vec<PathBuf>> {
    let mut cb = arboard::Clipboard::new()?;
    if let Ok(paths) = cb.get().file_list()
        && !paths.is_empty()
    {
        return Ok(paths);
    }
    let dir = home().join("clipboard");
    std::fs::create_dir_all(&dir)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    let path = if let Ok(im) = cb.get_image() {
        let path = dir.join(format!("Screenshot-{now}.png"));
        image::save_buffer(
            &path,
            &im.bytes,
            im.width as u32,
            im.height as u32,
            image::ColorType::Rgba8,
        )?;
        path
    } else {
        let path = dir.join(format!("Note-{now}.txt"));
        atomic(&path, cb.get_text()?.as_bytes())?;
        path
    };
    Ok(vec![path])
}
fn code(text: String) -> Result<Value> {
    let svg = qrcode::QrCode::new(text.as_bytes())?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(320, 320)
        .build();
    Ok(json!({"text":text,"svg":svg}))
}
/// The permanent address of the phone web app, fixed when Bloop is built
/// (`BLOOP_WEB_ORIGIN`). Browser storage, including the phone's identity,
/// belongs to this address, so it is never typed in or changed at run time.
/// Only a plain `https://host[:port]` address is accepted: no credentials,
/// path, query or fragment, so nothing secret can ride along in the QR code.
fn phone_app_address(raw: Option<&str>) -> Option<String> {
    let host = raw?.trim().strip_prefix("https://")?.trim_end_matches('/');
    let (name, port) = match host.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => (h, Some(p)),
        _ => (host, None),
    };
    // Return the address in the browser's own form (`location.origin`):
    // lower-case host and no port when it is the https default.
    let suffix = match port {
        None => String::new(),
        Some(p) => match p.parse::<u16>() {
            Ok(443) => String::new(),
            Ok(n) if n > 0 => format!(":{n}"),
            _ => return None,
        },
    };
    let valid = !name.is_empty()
        && !name.starts_with(['.', '-'])
        && !name.ends_with(['.', '-'])
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    valid.then(|| format!("https://{}{suffix}/", name.to_ascii_lowercase()))
}
async fn execute(
    app: AppHandle,
    d: &Desktop,
    op: String,
    value: String,
    paths: Vec<PathBuf>,
) -> Result<Value> {
    if op == "init" {
        let _guard = d.mutations.lock().await;
        if d.node.read().await.is_none() {
            start(&app, d).await?;
            if !cfg!(debug_assertions) {
                tauri::async_runtime::spawn(check_update(app));
            }
        }
        return Ok(Value::Null);
    }
    // The updater works even when the network engine did not start, so a
    // broken copy can still be replaced.
    match op.as_str() {
        "update" => return Ok(json!(*d.update_status.lock().unwrap())),
        "update-check" => {
            anyhow::ensure!(
                !d.prefs.lock().unwrap().offline,
                "Turn internet help back on to download the update."
            );
            run_update_check(&app).await;
            return Ok(json!(*d.update_status.lock().unwrap()));
        }
        "update-install" => {
            install_update(&app)?;
            return Ok(Value::Null);
        }
        "update-manual" => {
            app.opener().open_url(RELEASES_PAGE, None::<&str>)?;
            return Ok(Value::Null);
        }
        // Nothing new starts with an outdated copy once a required release
        // has been verified. Running transfers, held files, history and
        // replies keep working.
        _ => {}
    }
    if transfer_core::update::gated(&op) {
        transfer_core::update::ensure_current(&d.update_status.lock().unwrap())?;
    }
    let n = d
        .node
        .read()
        .await
        .as_ref()
        .context("Network unavailable. Restart Bloop.")?
        .clone();
    match op.as_str() {
        "snapshot" | "refresh-network" => {
            let jobs: Vec<_> = n
                .jobs
                .lock()
                .unwrap()
                .values()
                .map(|j| {
                    let p = j.snapshot();
                    let retry = matches!(p.state.as_str(), "Failed" | "Canceled" | "Declined")
                        && n.can_retry(&p.id);
                    let request = p.state == "Request";
                    let mut p = json!(p);
                    p["retry"] = json!(retry);
                    if request {
                        p["files"] = json!(j.files());
                        // Previews by position in `files`.
                        let previews: serde_json::Map<String, Value> = (j.previews().iter())
                            .filter_map(|t| Some((t.entry.to_string(), thumb_view(t)?)))
                            .collect();
                        p["previews"] = Value::Object(previews);
                    }
                    p
                })
                .collect();
            let history = n.history();
            let held = held_view(&n.held());
            let preparing = {
                let all = d.preparing.lock().unwrap();
                let sum = |f: fn(&Preparing) -> &std::sync::atomic::AtomicU64| {
                    all.iter()
                        .map(|p| f(p).load(std::sync::atomic::Ordering::Relaxed))
                        .sum::<u64>()
                };
                (!all.is_empty())
                    .then(|| json!({"done":sum(|p| &p.done),"total":sum(|p| &p.total)}))
            };
            let mut warnings = n.restore_warnings.lock().unwrap().clone();
            warnings.extend(d.warning.clone());
            let peers = n
                .peers
                .lock()
                .unwrap()
                .values()
                .cloned()
                .collect::<Vec<_>>();
            let prefs = d.prefs.lock().unwrap().clone();
            let mut targets = std::collections::BTreeMap::new();
            for id in prefs.saved.keys() {
                let route = prefs.routes.get(id).map(String::as_str).unwrap_or(id);
                if let Ok(addr) = parse_device(route)
                    .and_then(|a| {
                        anyhow::ensure!(a.id.to_string() == *id, "Saved route identity mismatch");
                        Ok(a)
                    })
                    .or_else(|_| parse_device(id))
                {
                    targets.insert(id.clone(), addr);
                }
            }
            for peer in &peers {
                if let Ok(addr) = parse_device(&peer.route) {
                    targets
                        .entry(peer.id.to_string())
                        .and_modify(|a| a.addrs.extend(addr.addrs.clone()))
                        .or_insert(addr);
                }
            }
            let presence =
                n.check_devices(targets.into_values().collect(), op == "refresh-network");
            if op == "refresh-network" {
                return Ok(Value::Null);
            }
            let sharing = d
                .bridge
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|b| b.active());
            let args = std::mem::take(&mut *d.args.lock().unwrap());
            let mut book = prefs.people();
            // Remember when saved devices were last reachable. Writes are rare
            // (see `People::observe`) and skipped while another change is
            // being saved; the next poll catches up.
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |t| t.as_millis() as u64);
            let sightings: Vec<(String, people::Reach)> = presence
                .iter()
                .filter_map(|(id, p)| match p.state {
                    "Reachable" => Some((id.clone(), people::Reach::Online)),
                    "Unreachable" => Some((id.clone(), people::Reach::Offline)),
                    _ => None,
                })
                .collect();
            // Release numbers saved devices said with their offers, saved with
            // the device so an outdated one is named and refused next time too.
            let releases = n.heard_releases();
            let mut changed = false;
            for (id, reach) in &sightings {
                changed |= book.observe(id, *reach, now);
            }
            for (id, release) in &releases {
                changed |= book.hear_release(id, release);
            }
            if changed && let Ok(_guard) = d.mutations.try_lock() {
                let current = d.prefs.lock().unwrap().clone();
                let mut fresh = current.people();
                for (id, reach) in &sightings {
                    fresh.observe(id, *reach, now);
                }
                for (id, release) in &releases {
                    fresh.hear_release(id, release);
                }
                if let Ok(next) = current.with_people(&fresh)
                    && next.persist().is_ok()
                {
                    *d.prefs.lock().unwrap() = next;
                    book = fresh;
                }
            }
            let people = json!(book.view());
            let mut snapshot = json!({"update":*d.update_status.lock().unwrap(),"people":people,"sharing":sharing,"version":app.package_info().version.to_string(),"name":prefs.display_name(),"key":device_code(&n.endpoint.addr()),"id":fingerprint(n.endpoint.id()),"online":n.online(),"relayStatus":n.relay_diagnostic(),"relays":bloop_relays().iter().map(ToString::to_string).collect::<Vec<_>>(),"discovery":n.discovery_available,"presence":presence,"warnings":warnings,"pairing":*d.pairing.lock().unwrap(),"history":history,"held":held,"preparing":preparing,"peers":peers,"prefs":prefs,"folder":*n.folder.lock().unwrap(),"jobs":jobs,"args":args});
            // Which relay this computer waits on: "own", "fallback", "public" or "none".
            snapshot["home"] = json!(n.home.as_str());
            return Ok(snapshot);
        }
        "device-code" => {
            // Give a newly started relay time to register. Local-only use
            // must never wait for external infrastructure.
            if !n.offline && !n.online() {
                let _ =
                    tokio::time::timeout(std::time::Duration::from_secs(6), n.endpoint.online())
                        .await;
            }
            return Ok(json!(device_code(&n.endpoint.addr())));
        }
        "review-device" => {
            let addr = parse_device(&value)?;
            anyhow::ensure!(
                addr.id != n.endpoint.id(),
                "Enter the other computer's device code"
            );
            return Ok(json!({"id":addr.id.to_string(),"safety":fingerprint(addr.id)}));
        }
        "pick" => {
            let dialog = rfd::AsyncFileDialog::new();
            let paths = if value == "folders" {
                dialog.pick_folders().await
            } else {
                dialog.pick_files().await
            };
            return Ok(json!(
                paths
                    .unwrap_or_default()
                    .into_iter()
                    .map(|f| f.path().to_owned())
                    .collect::<Vec<_>>()
            ));
        }
        "ticket-file" => {
            use std::io::Read;
            let mut bytes = Vec::new();
            let file = std::fs::File::open(value)?;
            anyhow::ensure!(file.metadata()?.is_file(), "Choose a ticket file");
            file.take(8192).read_to_end(&mut bytes)?;
            return Ok(json!(Ticket::parse(std::str::from_utf8(&bytes)?)?.text()?));
        }
        // Sizes for the list. A folder has none: adding it up could take minutes.
        "measure" => {
            return Ok(json!(
                paths
                    .iter()
                    .filter_map(|p| Some((p, p.metadata().ok()?)))
                    .map(|(p, m)| (p, if m.is_dir() { None } else { Some(m.len()) }))
                    .collect::<Vec<_>>()
            ));
        }
        "paste" => return Ok(json!(tokio::task::spawn_blocking(paste).await??)),
        "text" => {
            anyhow::ensure!(value.len() <= 1_000_000, "Text is limited to 1 MB");
            let dir = home().join("clipboard");
            std::fs::create_dir_all(&dir)?;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis();
            let path = dir.join(format!("Text-{now}.txt"));
            atomic(&path, value.as_bytes())?;
            return Ok(json!(path));
        }
        "beam" | "alias" | "forget" | "folder" | "theme" | "offline" | "trust" | "save"
        | "login" | "label" | "pin" | "color" | "phone-mark" | "block" | "known-only"
        | "keep-history" | "hold-after" | "relay" => {
            let _guard = d.mutations.lock().await;
            let mut p = d.prefs.lock().unwrap().clone();
            match op.as_str() {
                "folder" => {
                    if let Some(f) = rfd::AsyncFileDialog::new().pick_folder().await {
                        p.folder = Some(f.path().to_owned());
                        *n.folder.lock().unwrap() = f.path().to_owned()
                    }
                }
                "login" => {
                    if p.login {
                        app.autolaunch().disable()?
                    } else {
                        app.autolaunch().enable()?
                    }
                    p.login = app.autolaunch().is_enabled()?;
                }
                "save" => {
                    let addr = parse_device(&value)?;
                    let id = addr.id.to_string();
                    anyhow::ensure!(
                        id != n.endpoint.id().to_string(),
                        "Enter the other computer's device key"
                    );
                    let route = if addr.is_empty() {
                        n.peers
                            .lock()
                            .unwrap()
                            .get(&id)
                            .map(|peer| peer.route.clone())
                            .or_else(|| p.routes.get(&id).cloned())
                            .unwrap_or_else(|| device_code(&addr))
                    } else {
                        device_code(&addr)
                    };
                    p.routes.insert(id.clone(), route);
                    let label = n
                        .peers
                        .lock()
                        .unwrap()
                        .get(&id)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| format!("Computer {}", id[..6].to_uppercase()));
                    p.blocked.remove(&id);
                    if !p.saved.contains_key(&id) {
                        let mut book = p.people();
                        book.pair(&id, &label, people::Kind::Computer);
                        p = p.with_people(&book)?;
                    }
                }
                "forget" => p.forget(&value),
                "block" => {
                    let id = value.parse::<EndpointId>()?.to_string();
                    if p.blocked.remove(&id).is_none() {
                        let name = p
                            .labels
                            .get(&id)
                            .or_else(|| p.saved.get(&id))
                            .cloned()
                            .or_else(|| n.peers.lock().unwrap().get(&id).map(|x| x.name.clone()))
                            .unwrap_or_else(|| "Unknown device".into());
                        p.forget(&id);
                        p.blocked.insert(id, name);
                    }
                }
                "known-only" => p.known_only = !p.known_only,
                "keep-history" => p.no_history = !p.no_history,
                "hold-after" => {
                    let secs: u64 = value.trim().parse().context("Choose a wait")?;
                    anyhow::ensure!(
                        hold::HOLD_AFTER_CHOICES.contains(&secs),
                        "Choose one of the offered waits"
                    );
                    p.hold_after_secs = secs;
                }
                "relay" => {
                    // Checked first, so a refused address changes nothing.
                    let chosen = personal_relay_choice(&value)?;
                    // Switching restarts the connections, the same rule as
                    // moving between relays: never under a moving transfer
                    // or a request someone is answering.
                    anyhow::ensure!(
                        !n.home_move_blocked(),
                        "Wait until no files are moving and no request is waiting, then save the relay again."
                    );
                    p.relay = chosen;
                }
                "alias" => {
                    anyhow::ensure!(value.len() <= 120, "Name too long");
                    p.alias = value.trim().to_owned();
                }
                "beam" => {
                    set_beam(&app, !p.beam)?;
                    p.beam = !p.beam;
                }
                "theme" => {
                    p.system_theme = value == "system";
                    p.light = value == "light";
                }
                "offline" => {
                    anyhow::ensure!(
                        n.jobs.lock().unwrap().values().all(|j| matches!(
                            j.snapshot().state.as_str(),
                            "Queued"
                                | "Reconnecting"
                                | "Complete"
                                | "Failed"
                                | "Canceled"
                                | "Declined"
                        )),
                        "Finish or cancel active transfers and tickets before changing connection mode."
                    );
                    p.offline = !p.offline;
                }
                "label" | "pin" | "color" | "phone-mark" => {
                    let data: serde_json::Value = serde_json::from_str(&value)?;
                    let id = data["id"].as_str().context("Missing device ID")?.to_owned();
                    match op.as_str() {
                        "phone-mark" => {
                            // Set or clear, never toggle, so a repeat is harmless.
                            p.phones.retain(|item| item != &id);
                            if data["phone"].as_bool() == Some(true) {
                                p.phones.push(id);
                            }
                        }
                        "label" => {
                            let groups = group_names(data["groups"].as_str().unwrap_or_default())?;
                            if groups.is_empty() {
                                p.groups.remove(&id);
                            } else {
                                p.groups.insert(id.clone(), groups);
                            }
                            let label = data["label"].as_str().unwrap_or("").trim();
                            if label.is_empty() {
                                p.labels.remove(&id);
                            } else {
                                p.labels.insert(id, label.chars().take(48).collect());
                            }
                        }
                        "pin" => {
                            if p.pinned.contains(&id) {
                                p.pinned.retain(|item| item != &id);
                            } else {
                                p.pinned.push(id);
                            }
                        }
                        _ => {
                            let color = data["color"].as_str().unwrap_or("blue");
                            if color == "blue" {
                                p.colors.remove(&id);
                            } else {
                                p.colors.insert(id, color.to_owned());
                            }
                        }
                    }
                }
                _ => {
                    let id = value.parse::<EndpointId>()?.to_string();
                    // A person's devices move together, so a group never
                    // half-trusts and the switch never silently snaps back.
                    let group = p.people().siblings(&id)?;
                    if p.trusted.contains(&id) {
                        p.trusted.retain(|i| !group.contains(i))
                    } else {
                        for key in group {
                            if !p.trusted.contains(&key) {
                                p.trusted.push(key)
                            }
                        }
                    }
                }
            }
            // A grouped device's name and colour belong to its person.
            if matches!(op.as_str(), "label" | "color")
                && let Ok(data) = serde_json::from_str::<Value>(&value)
                && let Some(id) = data["id"].as_str()
            {
                let mut book = p.people();
                let grouped = book
                    .device(id)
                    .filter(|(x, _)| x.devices.len() > 1)
                    .map(|(x, _)| x.id.clone());
                if let Some(person) = grouped {
                    let label = data["label"].as_str().unwrap_or("").trim();
                    if op == "color" {
                        book.set_color(&person, data["color"].as_str().unwrap_or("blue"))?;
                    } else if !label.is_empty() {
                        book.rename(&person, label)?;
                    }
                    p = p.with_people(&book)?;
                }
            }
            // Keep both forms in step so the next load reads exactly this.
            p = p.with_people(&p.people())?;
            if let Err(e) = p.persist() {
                if op == "beam" {
                    set_beam(&app, !p.beam)?;
                }
                return Err(e);
            }
            p.apply(&n);
            if op == "block" && p.blocked.contains_key(&value) {
                n.stop_from(&value);
            }
            let relay = p.relay.clone();
            *d.prefs.lock().unwrap() = p;
            if op == "relay" {
                // Saved above, so the next launch uses the same relay.
                use_personal_relay(&relay);
            }
            if op == "offline" || op == "relay" {
                start(&app, d).await?;
            }
        }
        "people" => {
            let action: people::Action =
                serde_json::from_str(&value).context("Bloop did not understand that change")?;
            let _guard = d.mutations.lock().await;
            let p = d.prefs.lock().unwrap().clone();
            let (next, stopped) = change_people(&p, action)?;
            next.persist()?;
            next.apply(&n);
            for key in stopped {
                n.stop_from(&key);
            }
            *d.prefs.lock().unwrap() = next;
        }
        "phone-app" => {
            // Not configured: say so rather than show a QR code that goes nowhere.
            return match phone_app_address(option_env!("BLOOP_WEB_ORIGIN")) {
                Some(address) => {
                    let mut qr = code(address)?;
                    qr["configured"] = json!(true);
                    Ok(qr)
                }
                None => Ok(json!({"configured": false})),
            };
        }
        "phone-interfaces" => {
            return Ok(json!(web_bridge::Bridge::local_addresses()?));
        }
        "phone" => {
            let _guard = d.mutations.lock().await;
            if let Some(bridge) = d.bridge.lock().unwrap().as_ref().filter(|b| b.active()) {
                return code(bridge.url.clone());
            }
            anyhow::ensure!(
                value != "existing",
                "Session ended. Start a new phone session."
            );
            let folder = n.folder.lock().unwrap().clone();
            let bridge = if value.is_empty() {
                web_bridge::Bridge::lan(folder, paths).await?
            } else {
                let ip = value.parse()?;
                anyhow::ensure!(
                    web_bridge::Bridge::local_addresses()?
                        .iter()
                        .any(|(_, candidate)| *candidate == ip),
                    "Network interface changed. Reopen phone sharing and choose a current network."
                );
                web_bridge::Bridge::start(ip, folder, paths).await?
            };
            let qr = code(bridge.url.clone())?;
            if let Some(uploads) = bridge.take_uploads() {
                watch_uploads(app.clone(), uploads);
            }
            *d.bridge.lock().unwrap() = Some(bridge);
            return Ok(qr);
        }
        "stop" => {
            let _guard = d.mutations.lock().await;
            d.bridge.lock().unwrap().take();
        }
        "share-ticket" => {
            if !n.offline && !n.online() {
                let _ =
                    tokio::time::timeout(std::time::Duration::from_secs(6), n.endpoint.online())
                        .await;
            }
            return Ok(json!({"text": n.ticket_for(&value)?}));
        }
        "clear-history" => n.clear_history(),
        "pair-show" => {
            // The old code ends before a new one begins.
            d.pairing.lock().unwrap().take();
            let showing = n.pair_show().await?;
            let code = showing.code.to_string();
            let handle = app.clone();
            let shown = code.clone();
            let mut pairing = d.pairing.lock().unwrap();
            let task = tauri::async_runtime::spawn(async move {
                let d = handle.state::<Desktop>();
                let result = match showing.wait(&n).await {
                    Ok(peer) => save_paired(&d, &n, peer).await,
                    Err(e) => Err(e),
                };
                // A newer code may be on screen by now.
                if let Some(p) = d
                    .pairing
                    .lock()
                    .unwrap()
                    .as_mut()
                    .filter(|p| p.code == shown)
                {
                    p.task = None;
                    match result {
                        Ok(id) => p.peer = Some(id),
                        Err(e) => p.error = e.to_string(),
                    }
                }
            });
            *pairing = Some(Pairing {
                code,
                task: Some(Waiting(task)),
                ..Default::default()
            });
        }
        "pair-join" => {
            let peer = n.pair_join(&value).await?;
            let id = save_paired(d, &n, peer).await?;
            *d.pairing.lock().unwrap() = Some(Pairing {
                peer: Some(id),
                ..Default::default()
            });
        }
        "pair-end" => {
            d.pairing.lock().unwrap().take();
        }
        "cancel-prepare" => {
            for p in d.preparing.lock().unwrap().iter() {
                p.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        "retry" => {
            n.retry(&value)?;
        }
        "receive" => {
            n.pull(Ticket::parse(&value)?)?;
        }
        "send" => {
            // The device, then a message on the lines below it.
            let (value, message) = match value.split_once('\n') {
                Some((id, message)) => (id.to_owned(), message.trim().to_owned()),
                None => (value, String::new()),
            };
            anyhow::ensure!(
                message.chars().count() <= Extra::MESSAGE,
                "Keep the message under 1,000 characters."
            );
            let addr = if value.is_empty() {
                None
            } else {
                let saved = d.prefs.lock().unwrap().routes.get(&value).cloned();
                let mut addr = saved
                    .as_deref()
                    .and_then(|route| parse_device(route).ok())
                    .map(Ok)
                    .unwrap_or_else(|| parse_device(&value))?;
                if let Some(peer) = n.peers.lock().unwrap().get(&addr.id.to_string())
                    && let Ok(fresh) = parse_device(&peer.route)
                {
                    addr.addrs.extend(fresh.addrs);
                }
                Some(addr)
            };
            let progress = Arc::new(Preparing::default());
            d.preparing.lock().unwrap().push(progress.clone());
            let watched = progress.clone();
            let share = tokio::task::spawn_blocking(move || prepare_with(paths, &watched)).await;
            d.preparing
                .lock()
                .unwrap()
                .retain(|p| !Arc::ptr_eq(p, &progress));
            let mut share = share??;
            share.extra.message = message;
            let Some(addr) = addr else {
                if !n.offline && !n.online() {
                    let _ = tokio::time::timeout(
                        std::time::Duration::from_secs(6),
                        n.endpoint.online(),
                    )
                    .await;
                }
                return Ok(json!({"text":n.share(share)?.0}));
            };
            let id = addr.id.to_string();
            n.push(addr, share)?;
            let _guard = d.mutations.lock().await;
            let mut p = d.prefs.lock().unwrap();
            p.last = p.saved.contains_key(&id).then_some(id);
            p.persist()?;
        }
        // Send the files of an earlier send again, to the computer they went
        // to. Files moved or deleted since are left out and named in the
        // answer; if none is left nothing is sent.
        "send-again" => {
            let (at, to) = transfer_core::again_request(&value)?;
            let (entry, found) = n.send_again(at)?;
            anyhow::ensure!(
                !found.present.is_empty(),
                "These files were moved or deleted. Select them again to send."
            );
            // Another computer must be one of the saved ones.
            let target = match to {
                Some(id) => {
                    anyhow::ensure!(
                        d.prefs.lock().unwrap().saved.contains_key(&id),
                        "Send again goes to saved computers only."
                    );
                    id
                }
                None => entry.peer.clone(),
            };
            let saved = d.prefs.lock().unwrap().routes.get(&target).cloned();
            let mut addr = saved
                .as_deref()
                .and_then(|route| parse_device(route).ok())
                .map(Ok)
                .unwrap_or_else(|| parse_device(&target))
                .context("That computer is no longer saved. Select the files again.")?;
            if let Some(peer) = n.peers.lock().unwrap().get(&addr.id.to_string())
                && let Ok(fresh) = parse_device(&peer.route)
            {
                addr.addrs.extend(fresh.addrs);
            }
            let present = found.present;
            let mut share = tokio::task::spawn_blocking(move || prepare(present)).await??;
            share.extra.message = entry.message;
            n.push(addr, share)?;
            return Ok(json!({"missing": found.missing}));
        }
        // Reply about a history entry, to the computer on the other end.
        "reply" => {
            let data: Value = serde_json::from_str(&value)?;
            let text = data["text"].as_str().unwrap_or_default();
            // A request or held transfer has no history entry yet, so it is
            // named by the other computer and the transfer instead.
            if let (Some(peer), Some(re)) = (data["peer"].as_str(), data["transfer"].as_str()) {
                return Ok(json!(n.reply_to(peer, re, text).await?));
            }
            let at = data["at"]
                .as_u64()
                .context("That transfer is no longer in the history")?;
            return Ok(json!(n.reply(at, text).await?));
        }
        // A short note to a saved computer, about no transfer.
        "quick-note" => {
            let data: Value = serde_json::from_str(&value)?;
            let id = data["id"].as_str().context("Choose a computer")?;
            let text = data["text"].as_str().unwrap_or_default();
            anyhow::ensure!(
                d.prefs.lock().unwrap().saved.contains_key(id),
                "Quick notes go to saved computers only."
            );
            let saved = d.prefs.lock().unwrap().routes.get(id).cloned();
            let mut addr = saved
                .as_deref()
                .and_then(|route| parse_device(route).ok())
                .map(Ok)
                .unwrap_or_else(|| parse_device(id))?;
            if let Some(peer) = n.peers.lock().unwrap().get(&addr.id.to_string())
                && let Ok(fresh) = parse_device(&peer.route)
            {
                addr.addrs.extend(fresh.addrs);
            }
            n.quick_note(addr, text).await?;
        }
        "copy" => {
            arboard::Clipboard::new()?.set_text(value)?;
        }
        // One file of a history entry's list, by position: the page never
        // names a path, so it can only reveal what the history recorded.
        "reveal-file" => {
            let data: Value = serde_json::from_str(&value)?;
            let at = data["at"]
                .as_u64()
                .context("That transfer is no longer in the history")?;
            let i = data["i"].as_u64().context("That file is not listed")?;
            let path = n.history_file(at, usize::try_from(i)?)?;
            app.opener().reveal_item_in_dir(path)?;
        }
        "reveal" | "copy-text" => {
            let at: u64 = value.parse()?;
            let info = n
                .history()
                .into_iter()
                .find(|p| p.at == at)
                .context("That transfer is no longer in the history")?;
            let path = info.path.context("No saved file")?;
            anyhow::ensure!(path.exists(), "That file was moved or deleted.");
            if op == "reveal" {
                app.opener().reveal_item_in_dir(path)?;
            } else {
                anyhow::ensure!(
                    !info.sending
                        && info.count == 1
                        && path
                            .extension()
                            .is_some_and(|x| x.eq_ignore_ascii_case("txt")),
                    "Only text files can be copied"
                );
                anyhow::ensure!(
                    path.metadata()?.len() <= 1_000_000,
                    "Text is too large to copy"
                );
                arboard::Clipboard::new()?.set_text(std::fs::read_to_string(path)?)?;
            }
        }
        // Accept only the ticked files; the others are never asked for.
        "accept-only" => {
            let data: Value = serde_json::from_str(&value)?;
            let id = data["id"].as_str().context("Transfer ended")?;
            let only: Vec<u32> = serde_json::from_value(data["only"].clone())
                .context("Bloop did not understand that choice")?;
            anyhow::ensure!(!only.is_empty(), "Tick at least one file to accept");
            let j = n
                .jobs
                .lock()
                .unwrap()
                .get(id)
                .context("Transfer ended")?
                .clone();
            // Every file must be listed to choose among them.
            anyhow::ensure!(
                j.files().len() == j.snapshot().count,
                "Too many files to choose from. Accept them all or decline."
            );
            j.accept(Some(only));
        }
        // Save the ticked files of a held transfer; the rest are deleted.
        "unpack-held" => {
            let data: Value = serde_json::from_str(&value)?;
            let id = data["id"].as_str().context("Already reviewed")?;
            let held = n
                .held()
                .into_iter()
                .find(|h| h.id == id)
                .context("Already reviewed")?;
            let chosen = held_choice(&held, &data["only"])?;
            let got = n.unpack_held(id, &chosen)?;
            return Ok(json!({"saved": got.saved.len(), "refused": got.refused}));
        }
        "discard-held" => n.discard_held(&value)?,
        _ => {
            let j = n
                .jobs
                .lock()
                .unwrap()
                .get(&value)
                .context("Transfer ended")?
                .clone();
            j.action.send_replace(match op.as_str() {
                "pause" => Action::Pause,
                "resume" => Action::Run,
                "cancel" => Action::Cancel,
                "accept" => Action::Accept,
                "decline" => Action::Decline,
                _ => anyhow::bail!("Unknown action"),
            });
        }
    }
    Ok(Value::Null)
}
#[tauri::command]
async fn command(
    app: AppHandle,
    d: State<'_, Desktop>,
    op: String,
    value: String,
    paths: Vec<PathBuf>,
) -> Result<Value, String> {
    execute(app, &d, op, value, paths)
        .await
        .map_err(|e| format!("{e:#}"))
}
/// The settings schema this build writes. Raising it means writing the
/// upgrade below; `settings_file` keeps the older file recoverable.
const SCHEMA: u8 = 1;
#[cfg(test)]
fn load_settings(dir: &std::path::Path) -> Result<Settings> {
    load_settings_noting(dir).map(|(p, _)| p)
}
/// Like `load_settings`, plus a plain notice when the pre-update backup could
/// not be written (so the file was left as it was and saves are paused).
fn load_settings_noting(dir: &std::path::Path) -> Result<(Settings, Option<String>)> {
    let path = dir.join(settings_file::SETTINGS);
    let mut notice = None;
    match std::fs::read(&path) {
        Ok(bytes) => {
            let mut p: Settings = serde_json::from_slice(&bytes)?;
            anyhow::ensure!(
                p.schema <= SCHEMA,
                "This settings file requires a newer Bloop"
            );
            if p.schema < SCHEMA {
                // Keep the file exactly as it was before upgrading it, so a
                // failed or undone update can always go back to it.
                let from = p.schema.into();
                p.schema = SCHEMA;
                if let Err(e) = settings_file::upgrade(dir, &bytes, from, &serde_json::to_vec(&p)?)
                {
                    // No room for the backup: open these settings anyway and
                    // leave the file as it was. Saves are refused until the
                    // backup can be written, so nothing is lost.
                    eprintln!("Settings opened without upgrading the file: {e:#}");
                    notice = Some(
                        "Your settings opened, but Bloop couldn't save a backup of them first. \
                         Changes won't be saved until there is free disk space."
                            .to_string(),
                    );
                }
            }
            Ok((p, notice))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((
            Settings {
                schema: SCHEMA,
                system_theme: true,
                ..Default::default()
            },
            None,
        )),
        Err(e) => Err(e.into()),
    }
}
/// Bad settings must never keep Bloop from opening. Keep the file, open the
/// newest sound copy (see `settings_file`), and say so. Starting fresh is the
/// last resort and safe: it trusts no one.
fn settings_or_default(dir: &std::path::Path) -> (Settings, Option<String>) {
    let error = match load_settings_noting(dir) {
        Ok(loaded) => return loaded,
        Err(e) => e,
    };
    eprintln!("Could not load settings: {error:#}");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let recovered = settings_file::recover(
        dir,
        SCHEMA.into(),
        |b| serde_json::from_slice::<Settings>(b).is_ok(),
        now,
    );
    let settings = recovered
        .bytes
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Settings {
            schema: SCHEMA,
            ..Default::default()
        });
    (settings, Some(recovered.notice))
}
/// Keep the computer awake while bytes are moving, and only then.
fn stay_awake(app: AppHandle) {
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        let mut awake: Option<std::process::Child> = None;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let moving = app
                .state::<Desktop>()
                .node
                .try_read()
                .is_ok_and(|n| n.as_ref().is_some_and(|n| n.moving()));
            // Lets a trusted friend's request be held once nobody is here,
            // instead of waiting out the timer. Only the duration is read.
            if let Some(idle) = idle_for()
                && let Ok(n) = app.state::<Desktop>().node.try_read()
                && let Some(n) = n.as_ref()
            {
                n.set_idle(idle);
            }
            #[cfg(target_os = "macos")]
            if moving && awake.is_none() {
                // Ends by itself if Bloop does.
                awake = std::process::Command::new("/usr/bin/caffeinate")
                    .args(["-i", "-w", &std::process::id().to_string()])
                    .spawn()
                    .ok();
            } else if !moving && let Some(mut child) = awake.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            #[cfg(windows)]
            {
                #[link(name = "kernel32")]
                unsafe extern "system" {
                    fn SetThreadExecutionState(flags: u32) -> u32;
                }
                const CONTINUOUS: u32 = 0x8000_0000;
                const SYSTEM_REQUIRED: u32 = 1;
                // SAFETY: takes flags only. The state belongs to this thread.
                unsafe {
                    SetThreadExecutionState(if moving {
                        CONTINUOUS | SYSTEM_REQUIRED
                    } else {
                        CONTINUOUS
                    });
                }
            }
            #[cfg(not(any(target_os = "macos", windows)))]
            let _ = moving;
        }
    });
}
/// How long since anyone used the keyboard, mouse or trackpad. A locked
/// screen keeps counting. `None` where the system cannot say, and then only
/// the hold timer applies.
#[cfg(target_os = "macos")]
fn idle_for() -> Option<std::time::Duration> {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event: u32) -> f64;
    }
    const HID_SYSTEM_STATE: i32 = 1;
    const ANY_INPUT: u32 = u32::MAX;
    // SAFETY: takes two plain values and returns a number. Needs no permission.
    let s = unsafe { CGEventSourceSecondsSinceLastEventType(HID_SYSTEM_STATE, ANY_INPUT) };
    std::time::Duration::try_from_secs_f64(s).ok()
}
#[cfg(windows)]
fn idle_for() -> Option<std::time::Duration> {
    #[repr(C)]
    struct LastInputInfo {
        size: u32,
        time: u32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetLastInputInfo(info: *mut LastInputInfo) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTickCount() -> u32;
    }
    let mut info = LastInputInfo {
        size: std::mem::size_of::<LastInputInfo>() as u32,
        time: 0,
    };
    // SAFETY: `info` is a correctly sized LASTINPUTINFO that outlives the call.
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return None;
    }
    // SAFETY: no arguments. Both counts wrap together every 49.7 days.
    let now = unsafe { GetTickCount() };
    Some(std::time::Duration::from_millis(
        now.wrapping_sub(info.time).into(),
    ))
}
#[cfg(not(any(target_os = "macos", windows)))]
fn idle_for() -> Option<std::time::Duration> {
    None
}
/// The usual menus, with a Quit that asks before stopping a transfer.
#[cfg(target_os = "macos")]
fn app_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{MenuItem, SubmenuBuilder};
    let quit = MenuItem::with_id(app, "quit", "Quit Bloop", true, Some("CmdOrCtrl+Q"))?;
    let bloop = SubmenuBuilder::new(app, "Bloop")
        .about(None)
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .item(&quit)
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .close_window()
        .build()?;
    MenuBuilder::new(app)
        .items(&[&bloop, &edit, &window])
        .build()
}
fn main() {
    let (prefs, warning) = settings_or_default(&home());
    // Before anything reads the relay list: the engine, the watcher, Settings.
    use_personal_relay(&prefs.relay);
    tauri::Builder::default()
        .manage(Desktop {
            mutations: Default::default(),
            update: Default::default(),
            update_status: Default::default(),
            node: Default::default(),
            prefs: Mutex::new(prefs),
            bridge: Default::default(),
            preparing: Default::default(),
            pairing: Default::default(),
            warning,
            args: Mutex::new(
                std::env::args_os()
                    .skip(1)
                    .map(PathBuf::from)
                    .filter(|p| p.exists())
                    .collect(),
            ),
        })
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            app.state::<Desktop>().args.lock().unwrap().extend(
                args.into_iter()
                    .skip(1)
                    .map(|p| PathBuf::from(&cwd).join(p))
                    .filter(|p| p.exists()),
            );
            show(app);
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .arg("--background")
                .build(),
        )
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            #[cfg(target_os = "macos")]
            app.set_menu(app_menu(app.handle())?)?;
            stay_awake(app.handle().clone());
            let prefs = app.state::<Desktop>().prefs.lock().unwrap().clone();
            if prefs.beam && set_beam(app.handle(), true).is_err() {
                app.state::<Desktop>().prefs.lock().unwrap().beam = false;
            }
            let login = app.autolaunch().is_enabled().unwrap_or(false);
            app.state::<Desktop>().prefs.lock().unwrap().login = login;
            if !std::env::args().any(|s| s == "--background") {
                show(app.handle());
            }
            // The receiver must be listening even when the WebView is hidden
            // or suspended at login. The UI's init call is only a guarded retry.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let d = handle.state::<Desktop>();
                if let Err(e) =
                    execute(handle.clone(), &d, "init".into(), String::new(), vec![]).await
                {
                    eprintln!("Bloop network startup failed: {e:#}");
                    let _ = handle
                        .notification()
                        .builder()
                        .title("Bloop could not start networking")
                        .body("Open Bloop to retry. Your files are unchanged.")
                        .show();
                }
            });
            // Watches the own relay whenever one is in use. A personal relay
            // can be chosen in Settings later, so it always runs; with none
            // the home is public and each check returns at once.
            tauri::async_runtime::spawn(watch_home(app.handle().clone()));
            let mut pixels =
                image::load_from_memory(include_bytes!("../icons/tray.png"))?.into_rgba8();
            if cfg!(windows) {
                for px in pixels.pixels_mut() {
                    px.0[..3].copy_from_slice(&[42, 184, 170]);
                }
            }
            let menu = MenuBuilder::new(app)
                .text("show", "Open Bloop")
                .text("shelf", "Drop files…")
                .text("stop-phone", "Stop phone sharing")
                .text("quit", "Quit Bloop")
                .build()?;
            TrayIconBuilder::new()
                .icon_templated(tauri::image::Image::new_owned(pixels.into_raw(), 64, 64))
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "shelf" => {
                        if let Some(w) = app.get_webview_window("shelf") {
                            let _ = w.set_focus();
                        } else if tauri::WebviewWindowBuilder::new(
                            app,
                            "shelf",
                            tauri::WebviewUrl::App("shelf.html".into()),
                        )
                        .title("Bloop")
                        .inner_size(320., 140.)
                        .always_on_top(true)
                        .resizable(false)
                        .build()
                        .is_err()
                        {
                            show(app)
                        }
                    }
                    "show" => show(app),
                    "stop-phone" => {
                        app.state::<Desktop>().bridge.lock().unwrap().take();
                    }
                    "quit" => quit(app),
                    _ => {}
                })
                .on_tray_icon_event(|t, e| {
                    if matches!(
                        e,
                        TrayIconEvent::Click {
                            button: tauri::tray::MouseButton::Left,
                            button_state: tauri::tray::MouseButtonState::Up,
                            ..
                        }
                    ) {
                        show(t.app_handle())
                    }
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|w, e| {
            if w.label() == "shelf" {
                if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = e {
                    w.state::<Desktop>()
                        .args
                        .lock()
                        .unwrap()
                        .extend(paths.iter().cloned());
                    show(w.app_handle());
                    let _ = w.destroy();
                }
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();

                if w.hide().is_ok() {
                    #[cfg(target_os = "macos")]
                    let _ = w
                        .app_handle()
                        .set_activation_policy(tauri::ActivationPolicy::Accessory);
                    #[cfg(windows)]
                    let _ = w.set_skip_taskbar(true);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![command])
        .build(tauri::generate_context!())
        .expect("Could not launch Bloop")
        .run(|app, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                show(app)
            }
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = event {
                app.state::<Desktop>()
                    .args
                    .lock()
                    .unwrap()
                    .extend(urls.into_iter().filter_map(|u| u.to_file_path().ok()));
                show(app)
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}

/// Apply a Friends & Devices change. Returns the new settings and the keys
/// whose transfers must stop because they were just revoked. Devices that
/// are no longer saved lose their route, pin, groups and shortcut too.
fn change_people(p: &Settings, action: people::Action) -> Result<(Settings, Vec<String>)> {
    let mut book = p.people();
    let before = book.legacy();
    book.apply(action)?;
    let mut next = p.with_people(&book)?;
    for key in before.saved.keys() {
        if !next.saved.contains_key(key) {
            next.forget(key);
        }
    }
    let stopped = next
        .blocked
        .keys()
        .filter(|k| !before.blocked.contains_key(*k))
        .cloned()
        .collect();
    Ok((next, stopped))
}
fn group_names(raw: &str) -> Result<Vec<String>> {
    let mut names: Vec<String> = vec![];
    for item in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        anyhow::ensure!(
            item.chars().count() <= 32 && !item.contains(char::is_control),
            "Use up to 32 characters per group"
        );
        if !names
            .iter()
            .any(|x| x.to_lowercase() == item.to_lowercase())
        {
            names.push(item.to_owned())
        }
    }
    anyhow::ensure!(names.len() <= 16, "Choose up to 16 groups per device");
    Ok(names)
}
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
fn set_beam(app: &AppHandle, enabled: bool) -> Result<()> {
    let key = if cfg!(target_os = "macos") {
        "Super+Shift+B"
    } else {
        "Control+Shift+B"
    };
    if !enabled {
        app.global_shortcut().unregister(key)?;
        return Ok(());
    }
    app.global_shortcut().on_shortcut(key, |app, _, e| {
        if e.state() != ShortcutState::Pressed {
            return;
        }
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let d = app.state::<Desktop>();
            let result = beam(&d).await;
            let title = match result {
                Ok(label) => format!("Clipboard queued for {label}"),
                Err(_) => {
                    "Clipboard not sent. Send to a saved device first and check your clipboard."
                        .to_string()
                }
            };
            let _ = app.notification().builder().title(title).show();
        });
    })?;
    Ok(())
}
async fn beam(d: &Desktop) -> Result<String> {
    let prefs = d.prefs.lock().unwrap().clone();
    let id = prefs.last.context("No destination")?;
    let label = prefs.saved.get(&id).context("Forgotten device")?;
    let addr = parse_device(prefs.routes.get(&id).unwrap_or(&id))?;
    let share = tokio::task::spawn_blocking(|| prepare(paste()?)).await??;
    let n = d.node.read().await;
    let p = d.prefs.lock().unwrap();
    anyhow::ensure!(
        p.beam && p.last.as_ref() == Some(&id) && p.saved.contains_key(&id),
        "Destination changed"
    );
    n.as_ref().context("Offline")?.push(addr, share)?;
    Ok(p.labels.get(&id).unwrap_or(label).clone())
}

use tauri_plugin_updater::UpdaterExt;
/// The releases page, for installing by hand when the updater cannot.
const RELEASES_PAGE: &str = "https://github.com/subasio-api/bloop/releases/latest";
async fn check_update(app: AppHandle) {
    loop {
        let offline = app.state::<Desktop>().prefs.lock().unwrap().offline;
        if !offline {
            run_update_check(&app).await;
        }
        // A required release that failed to arrive is tried again sooner.
        let required = app
            .state::<Desktop>()
            .update_status
            .lock()
            .unwrap()
            .required;
        let wait = if required { 15 * 60 } else { 6 * 3600 };
        tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
    }
}
/// One check at a time, from the timer or from "Try again".
async fn run_update_check(app: &AppHandle) {
    static CHECKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::SeqCst;
    if CHECKING.swap(true, SeqCst) {
        return;
    }
    let d = app.state::<Desktop>();
    d.update_status.lock().unwrap().checking();
    if let Err(e) = download_update(app).await {
        eprintln!("Signed update unavailable. Retrying later.");
        d.update_status
            .lock()
            .unwrap()
            .failed(if e.to_string().contains("Bloop kept") {
                e.to_string()
            } else {
                "Bloop could not download the update. Check the connection and try again.".into()
            });
    }
    CHECKING.store(false, SeqCst);
}
async fn download_update(app: &AppHandle) -> Result<()> {
    use transfer_core::update::{Need, Release, judge};
    let d = app.state::<Desktop>();
    let updater = app
        .updater_builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()?;
    let Some(update) = updater.check().await? else {
        d.update_status.lock().unwrap().nothing();
        return Ok(());
    };
    anyhow::ensure!(
        update
            .download_url
            .as_str()
            .starts_with("https://github.com/subasio-api/bloop/releases/download/"),
        "Unexpected release source. Bloop kept this version."
    );
    let running = app.package_info().version.to_string();
    let need = judge(&running, &update.version, &update.signature)?;
    if need == Need::None {
        d.update_status.lock().unwrap().nothing();
        return Ok(());
    }
    let offered = Release::parse(&update.version).context("The update has no release number")?;
    if d.update
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|(pending, _)| pending.version == update.version)
    {
        d.update_status.lock().unwrap().ready(offered, need);
        return Ok(());
    }
    if d.prefs.lock().unwrap().offline {
        d.update_status.lock().unwrap().nothing();
        return Ok(());
    }
    d.update_status.lock().unwrap().downloading(offered);
    let bytes = update
        .download(
            |chunk, total| {
                app.state::<Desktop>()
                    .update_status
                    .lock()
                    .unwrap()
                    .progress(chunk as u64, total);
            },
            || {},
        )
        .await?;
    // `download` returns only bytes that match the signature and the public
    // key built into Bloop; `judge` checked that signature names this release.
    *d.update.lock().unwrap() = Some((update, bytes));
    d.update_status.lock().unwrap().ready(offered, need);
    Ok(())
}
/// Install a downloaded release now and start it. Nothing running is cut
/// off, and local data lives outside the app, so it is kept as it is.
fn install_update(app: &AppHandle) -> Result<()> {
    let d = app.state::<Desktop>();
    let sharing = d
        .bridge
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|b| b.active());
    {
        let mut status = d.update_status.lock().unwrap();
        transfer_core::update::may_install(&status, interrupted(&d), sharing)?;
        status.installing()?;
    }
    let pending = d.update.lock().unwrap().take();
    let installed = match pending {
        Some((update, bytes)) => update.install(bytes).map_err(anyhow::Error::from),
        None => Err(anyhow::anyhow!("The download is gone")),
    };
    match installed {
        Ok(()) => app.restart(),
        Err(e) => {
            eprintln!("Update install failed: {e}");
            d.update_status.lock().unwrap().install_failed();
            anyhow::bail!("The update did not install. Your files are unchanged.")
        }
    }
}
/// Transfers that quitting would interrupt.
fn interrupted(d: &Desktop) -> usize {
    d.node.try_read().ok().map_or(0, |n| {
        n.as_ref().map_or(0, |n| {
            n.jobs
                .lock()
                .unwrap()
                .values()
                .filter(|j| {
                    matches!(
                        j.snapshot().state.as_str(),
                        "Transferring" | "Paused" | "Reconnecting"
                    )
                })
                .count()
        })
    })
}
fn quit(app: &AppHandle) {
    static ASKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::Relaxed;
    let count = interrupted(&app.state::<Desktop>());
    if count == 0 {
        return finish_quit(app);
    }
    if ASKING.swap(true, Relaxed) {
        return;
    }
    let dialog = rfd::AsyncMessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title("Quit Bloop?")
        .set_description(format!(
            "{} will stop. Unfinished files continue when Bloop is open again on both computers.",
            if count == 1 {
                "1 transfer".into()
            } else {
                format!("{count} transfers")
            }
        ))
        .set_buttons(rfd::MessageButtons::OkCancelCustom(
            "Quit".into(),
            "Keep going".into(),
        ))
        .show();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let answer = dialog.await;
        ASKING.store(false, Relaxed);
        if matches!(answer, rfd::MessageDialogResult::Ok)
            || matches!(&answer, rfd::MessageDialogResult::Custom(x) if x == "Quit")
        {
            finish_quit(&app);
        }
    });
}
fn finish_quit(app: &AppHandle) {
    let d = app.state::<Desktop>();
    let idle = d.node.try_read().is_ok_and(|node| {
        node.as_ref().is_some_and(|n| {
            n.jobs.lock().unwrap().values().all(|job| {
                matches!(
                    job.snapshot().state.as_str(),
                    "Canceled" | "Complete" | "Failed" | "Declined"
                )
            })
        })
    });
    if idle
        && !d.prefs.lock().unwrap().offline
        && !d
            .bridge
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|b| b.active())
        && let Some((update, bytes)) = d.update.lock().unwrap().take()
        && update.install(bytes).is_err()
    {
        let _ = app
            .notification()
            .builder()
            .title("Update failed. Bloop will retry next launch.")
            .show();
    }
    app.exit(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Ready to Accept lists files by manifest position; choices must be
    /// files of that transfer, never folders, never empty.
    #[test]
    fn held_choices_take_only_listed_files() -> Result<()> {
        let e = |name: &str, dir: bool| Entry {
            name: name.into(),
            size: if dir { 0 } else { 3 },
            hash: [0; 32],
            dir,
        };
        let h = hold::Held {
            id: "0".repeat(32),
            peer: "a".repeat(64),
            held_at: 1,
            expiry_ms: 0,
            manifest: Manifest(vec![
                e("Trip", true),
                e("Trip/a.jpg", false),
                e("Trip/b.mov", false),
            ]),
            message: String::new(),
            thumbs: vec![Thumb {
                entry: 1,
                bytes: vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4],
            }],
            sealed: true,
        };
        let view = held_view(std::slice::from_ref(&h));
        assert_eq!(view[0]["count"], 2);
        assert_eq!(view[0]["files"][1]["entry"], 2);
        // The preview rides with its own file only.
        assert_eq!(view[0]["files"][0]["thumb"]["type"], "image/jpeg");
        assert!(view[0]["files"][1].get("thumb").is_none());
        assert_eq!(held_choice(&h, &Value::Null)?, [0, 1, 2].into());
        assert_eq!(held_choice(&h, &json!([2]))?, [2].into());
        for bad in [json!([]), json!([0]), json!([3]), json!(["x"])] {
            assert!(held_choice(&h, &bad).is_err(), "{bad}");
        }
        Ok(())
    }
    #[test]
    fn phone_app_address_accepts_only_plain_https_origins() {
        assert_eq!(
            phone_app_address(Some("https://app.example.org")).as_deref(),
            Some("https://app.example.org/")
        );
        assert_eq!(
            phone_app_address(Some(" https://app.example.org:8443/ ")).as_deref(),
            Some("https://app.example.org:8443/")
        );
        // Returned in the browser's own origin form so the boot check matches.
        for (given, want) in [
            ("https://App.Example.org", "https://app.example.org/"),
            ("https://app.example.org:443", "https://app.example.org/"),
            ("https://App.Example.org:443/", "https://app.example.org/"),
            (
                "https://app.example.org:08443",
                "https://app.example.org:8443/",
            ),
        ] {
            assert_eq!(
                phone_app_address(Some(given)).as_deref(),
                Some(want),
                "{given}"
            );
        }
        for bad in [
            "",
            "http://app.example.org",
            "https://",
            "https://user:pw@app.example.org",
            "https://app.example.org/path",
            "https://app.example.org/?code=1",
            "https://app.example.org/#key",
            "https://app example.org",
            "https://-app.example.org",
            "https://app.example.org.",
            "https://app.example.org:0",
            "https://app.example.org:99999",
            "javascript:alert(1)",
        ] {
            assert_eq!(phone_app_address(Some(bad)), None, "{bad}");
        }
        assert_eq!(phone_app_address(None), None);
    }
    #[test]
    fn settings_upgrade_is_reversible() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("settings.json");
        let old=br#"{"light":true,"offline":false,"trusted":["friend"],"saved":{"friend":"Studio"},"rooms":["film"]}"#;
        std::fs::write(&file, old)?;
        load_settings(dir.path())?;
        let p = load_settings(dir.path())?;
        assert_eq!(p.saved["friend"], "Studio");
        assert_eq!(p.extra["rooms"], json!(["film"]));
        assert_eq!(p.trusted, ["friend"]);
        assert_eq!(
            std::fs::read(dir.path().join("settings-v0.backup.json"))?,
            old
        );
        let future = serde_json::to_vec(&Settings { schema: 2, ..p })?;
        std::fs::write(&file, &future)?;
        assert!(load_settings(dir.path()).is_err());
        assert_eq!(std::fs::read(&file)?, future);
        Ok(())
    }
    #[test]
    fn the_personal_relay_setting_is_kept_and_older_settings_have_none() -> Result<()> {
        // Settings written before the choice existed load with no relay chosen,
        // so the build's list applies exactly as before.
        let old: Settings = serde_json::from_slice(
            br#"{"light":true,"offline":false,"trusted":[],"hold_after_secs":120}"#,
        )?;
        assert_eq!(old.relay, "");
        assert_eq!(old.hold_after_secs, 120);
        assert!(!old.extra.contains_key("relay"));
        // A chosen relay is saved under its own name and reads back the same.
        let chosen = personal_relay_choice("https://relay.example.org")?;
        let saved = serde_json::to_value(Settings {
            relay: chosen.clone(),
            ..old
        })?;
        assert_eq!(saved["relay"], json!(chosen));
        let back: Settings = serde_json::from_value(saved)?;
        assert_eq!(back.relay, chosen);
        assert!(!back.extra.contains_key("relay"));
        // Nothing secret is stored with it: the relay judges devices by identity.
        let text = serde_json::to_string(&back)?;
        assert!(!text.to_ascii_lowercase().contains("token"), "{text}");
        Ok(())
    }
    #[test]
    fn old_clipboard_files_are_removed_unless_needed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 86400);
        for (name, aged) in [
            ("Text-1.txt", true),
            ("Note-2.txt", true),
            ("Text-3.txt", false),
            ("mine.txt", true),
        ] {
            let f = std::fs::File::create(dir.path().join(name))?;
            if aged {
                f.set_modified(old)?;
            }
        }
        tidy(dir.path(), |p| p.ends_with("Note-2.txt"));
        let mut left: Vec<_> = std::fs::read_dir(dir.path())?
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["Note-2.txt", "Text-3.txt", "mine.txt"]);
        Ok(())
    }
    #[test]
    fn unreadable_settings_start_fresh_and_are_kept() -> Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("settings.json"), b"{broken")?;
        let (p, warning) = settings_or_default(dir.path());
        assert!(p.trusted.is_empty() && p.schema == 1);
        assert!(warning.unwrap().contains("settings-unreadable-"));
        let kept: Vec<_> = std::fs::read_dir(dir.path())?.collect::<Result<_, _>>()?;
        assert_eq!(kept.len(), 1);
        assert_eq!(std::fs::read(kept[0].path())?, b"{broken");
        // The next launch is an ordinary one.
        assert!(settings_or_default(dir.path()).1.is_none());
        Ok(())
    }
    /// An update that a newer Bloop migrated, then undone by installing this
    /// release again: the devices saved before the update come back, and the
    /// newer file is kept untouched for when the newer release returns.
    #[test]
    fn settings_survive_an_undone_update() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let ours = Settings {
            schema: SCHEMA,
            saved: [("friend".to_string(), "Studio".to_string())].into(),
            trusted: vec!["friend".into()],
            ..Default::default()
        };
        let ours_bytes = serde_json::to_vec(&ours)?;
        std::fs::write(
            dir.path().join(settings_file::backup_name(SCHEMA.into())),
            &ours_bytes,
        )?;
        let newer = br#"{"schema":2,"light":false,"offline":false,"trusted":["friend"],"modules":{"msg":true}}"#;
        std::fs::write(dir.path().join("settings.json"), newer)?;
        let (p, warning) = settings_or_default(dir.path());
        assert_eq!(p.saved["friend"], "Studio");
        assert_eq!(p.trusted, ["friend"]);
        let warning = warning.unwrap();
        assert!(warning.contains("newer Bloop"), "{warning}");
        assert!(!warning.contains("Add your devices again"), "{warning}");
        let aside: Vec<_> = std::fs::read_dir(dir.path())?
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with("settings-from-newer-bloop-v2-"))
            .collect();
        assert_eq!(aside.len(), 1);
        assert_eq!(std::fs::read(dir.path().join(&aside[0]))?, newer);
        // The reopened file is an ordinary one from now on.
        assert!(settings_or_default(dir.path()).1.is_none());
        Ok(())
    }
    /// v0.4.2 settings on a disk with no room for the pre-update backup
    /// (its name taken by a folder here): the devices open, nothing is set
    /// aside, and the v0.4.2 file is left exactly as it was.
    #[test]
    fn old_settings_open_when_the_backup_cannot_be_written() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old =
            br#"{"light":false,"offline":false,"saved":{"friend":"Studio"},"trusted":["friend"]}"#;
        std::fs::write(dir.path().join("settings.json"), old)?;
        std::fs::create_dir(dir.path().join(settings_file::backup_name(0)))?;
        let (p, warning) = settings_or_default(dir.path());
        assert!(
            warning
                .as_deref()
                .is_some_and(|w| w.contains("free disk space")),
            "{warning:?}"
        );
        assert_eq!(p.saved["friend"], "Studio");
        assert_eq!(p.trusted, ["friend"]);
        assert_eq!(p.schema, SCHEMA);
        assert_eq!(std::fs::read(dir.path().join("settings.json"))?, old);
        Ok(())
    }
    /// Every save keeps the file it replaces, so a damaged file reopens the
    /// last good one instead of starting over.
    #[test]
    fn a_damaged_settings_file_reopens_the_last_good_save() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let first = Settings {
            schema: SCHEMA,
            saved: [("a".to_string(), "Laptop".to_string())].into(),
            ..Default::default()
        };
        settings_file::save(dir.path(), &serde_json::to_vec(&first)?, SCHEMA.into())?;
        let second = Settings {
            alias: "Desk".into(),
            ..first.clone()
        };
        settings_file::save(dir.path(), &serde_json::to_vec(&second)?, SCHEMA.into())?;
        std::fs::write(dir.path().join("settings.json"), b"\0\0\0")?;
        let (p, warning) = settings_or_default(dir.path());
        assert_eq!(p.saved["a"], "Laptop");
        assert!(warning.unwrap().contains("settings.previous.json"));
        Ok(())
    }
    #[test]
    fn notices_name_the_person_and_the_outcome() {
        let mut p = Progress {
            file: "trip.mov".into(),
            count: 1,
            state: "Complete".into(),
            path: Some("/Users/me/Downloads/trip.mov".into()),
            ..Default::default()
        };
        let say = |p: &Progress| notice("Maya", p);
        assert_eq!(
            say(&p),
            Some((
                "Maya sent you trip.mov".into(),
                "Saved in Downloads.".into()
            ))
        );
        p.state = "Failed".into();
        p.count = 8;
        p.failed = 1;
        p.error = "Saved 7 of 8 files.".into();
        assert_eq!(
            say(&p),
            Some((
                "Some files from Maya were not saved".into(),
                "Saved 7 of 8 files.".into()
            ))
        );
        p.state = "Canceled".into();
        assert!(say(&p).is_some());
        p.error.clear();
        assert_eq!(say(&p), None);
    }
    #[test]
    fn replies_and_quick_notes_are_announced() {
        let reply = Progress {
            file: "deck.key".into(),
            count: 1,
            state: "Reply".into(),
            message: "Missing slide 4".into(),
            ..Default::default()
        };
        assert_eq!(
            notice("Maya", &reply),
            Some((
                "Maya replied about deck.key".into(),
                "Missing slide 4".into()
            ))
        );
        let mut note = Progress {
            state: "Note".into(),
            message: "Leaving in 5".into(),
            ..Default::default()
        };
        assert_eq!(
            notice("Maya", &note),
            Some(("Note from Maya".into(), "Leaving in 5".into()))
        );
        // Your own note needs no notice.
        note.sending = true;
        assert_eq!(notice("Maya", &note), None);
    }
    #[test]
    fn groups_are_bounded() {
        assert_eq!(group_names(" Film, ,film, Lab ").unwrap(), ["Film", "Lab"]);
        assert!(group_names(&"a".repeat(33)).is_err());
    }
    fn v042_settings() -> Settings {
        serde_json::from_value(json!({
            "schema": 1, "light": true, "offline": false,
            "trusted": ["mac"], "saved": {"mac": "Leo's MacBook", "sam": "Studio"},
            "labels": {"sam": "Sam"}, "routes": {"sam": "route-sam"},
            "pinned": ["sam"], "rooms": ["film"]
        }))
        .unwrap()
    }
    #[test]
    fn people_wiring_keeps_v042_settings_and_rules() -> Result<()> {
        let p = v042_settings();
        let normal = p.with_people(&p.people())?;
        assert_eq!(normal.saved, p.saved);
        assert_eq!(normal.trusted, p.trusted);
        assert_eq!(normal.labels, p.labels);
        assert_eq!(normal.routes, p.routes);
        assert_eq!(normal.extra["rooms"], json!(["film"]));
        assert!(normal.extra.contains_key("people"));
        // Saved and reloaded, the same people come back.
        let reloaded: Settings = serde_json::from_slice(&serde_json::to_vec(&normal)?)?;
        assert_eq!(reloaded.people(), normal.people());

        let sam = normal.people().device("sam").unwrap().0.id.clone();
        let (next, stopped) = change_people(
            &normal,
            serde_json::from_value(json!({"do": "tier", "person": sam, "tier": "trusted"}))?,
        )?;
        assert!(stopped.is_empty() && !next.trusted.contains(&"sam".to_owned()));
        let (next, stopped) = change_people(
            &next,
            serde_json::from_value(json!({"do": "revoke", "key": "sam"}))?,
        )?;
        assert_eq!(stopped, ["sam"]);
        assert!(next.blocked.contains_key("sam"));
        assert!(!next.saved.contains_key("sam") && !next.routes.contains_key("sam"));
        assert!(next.pinned.is_empty() && next.labels.is_empty());
        assert_eq!(next.trusted, ["mac"]);
        Ok(())
    }
    #[test]
    fn grouped_devices_trust_together_and_remove_cleanly() -> Result<()> {
        let p = v042_settings();
        let mac = p.people().device("mac").unwrap().0.id.clone();
        let (p, _) = change_people(
            &p,
            serde_json::from_value(json!({"do": "link", "key": "sam", "person": mac}))?,
        )?;
        // Joined the own-devices person, so both save without asking.
        let mut trusted = p.trusted.clone();
        trusted.sort();
        assert_eq!(trusted, ["mac", "sam"]);
        assert_eq!(p.people().siblings("mac")?.len(), 2);
        let (p, stopped) = change_people(
            &p,
            serde_json::from_value(json!({"do": "remove", "person": mac}))?,
        )?;
        assert!(stopped.is_empty(), "removing is forgetting, not blocking");
        assert!(p.saved.is_empty() && p.trusted.is_empty() && p.routes.is_empty());
        assert!(p.blocked.is_empty());
        Ok(())
    }
    #[test]
    fn forgetting_revokes_shortcut_and_trust() {
        let mut p = Settings::default();
        p.trusted.push("x".into());
        p.last = Some("x".into());
        p.groups.insert("x".into(), vec!["Lab".into()]);
        p.forget("x");
        assert!(p.groups.is_empty() && p.trusted.is_empty() && p.last.is_none())
    }
}
