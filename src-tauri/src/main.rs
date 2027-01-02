#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};
use tauri::{
    AppHandle, Emitter, Manager, State,
    menu::MenuBuilder,
    tray::{TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;
use transfer_core::*;
mod commands;
mod far;
mod glass;
mod interact;
mod live;
mod menu;
mod ops;
mod person;
mod reach;
mod settings;
mod snapshot;
mod updates;
use commands::{execute, pairing::*};
#[cfg(test)]
use commands::{held::*, people::*};
use ops::Op;
use settings::*;
use updates::*;
struct Desktop {
    mutations: tokio::sync::Mutex<()>,
    update: Mutex<Option<(tauri_plugin_updater::Update, Vec<u8>)>>,
    /// What the updater is doing, and whether a required release blocks
    /// sending and pairing (see `transfer_core::update`).
    update_status: Mutex<transfer_core::update::UpdateStatus>,

    node: tokio::sync::RwLock<Option<Arc<Node>>>,
    prefs: Mutex<Settings>,
    talking: interact::Talks,
    bridge: Mutex<Option<web_bridge::Bridge>>,
    args: Mutex<Vec<PathBuf>>,
    /// Selections being read right now.
    preparing: Mutex<Vec<Arc<Preparing>>>,
    pairing: Mutex<Option<Pairing>>,
    /// Bloop Reach, while that module is on.
    reach: transfer_core::reach::Place<reach::On>,
    /// Something to tell the person about this launch.
    warning: Option<String>,
}
fn show(app: &AppHandle) {
    let app = app.clone();
    // Away from whoever asks: a window cannot be made while another one's message is handled.
    tauri::async_runtime::spawn(async move {
        if let Err(e) = open_window(&app) {
            eprintln!("Could not open the window: {e}");
        }
    });
}
/// Show the window, or make it if nobody needed it so far. Its page takes more memory than
/// all the rest, so a Bloop that only waits for files goes without.
fn open_window(app: &AppHandle) -> tauri::Result<()> {
    static MAKING: Mutex<()> = Mutex::new(());
    {
        let _one = MAKING.lock().unwrap_or_else(|e| e.into_inner());
        if app.get_webview_window("main").is_none() {
            let windows = &app.config().app.windows;
            let main = windows.iter().find(|w| w.label == "main");
            let main = main.ok_or(tauri::Error::WindowNotFound)?;
            tauri::WebviewWindowBuilder::from_config(app, main)?.build()?;
        }
    }
    if let Some(w) = app.get_webview_window("main") {
        #[cfg(target_os = "macos")]
        let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
        #[cfg(windows)]
        let _ = w.set_skip_taskbar(false);
        rests(&w, false);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        live::OPENED.notify_one();
    }
    Ok(())
}
/// A page nobody sees gives back the memory it can do without.
fn rests(window: &tauri::WebviewWindow, hidden: bool) {
    #[cfg(windows)]
    let _ = window.with_webview(move |view| {
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        use windows_core::Interface;
        let level = match hidden {
            true => COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
            false => COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        // SAFETY: plain calls on the thread the page belongs to. Older systems lack it.
        let _ = unsafe {
            (view.controller().CoreWebView2())
                .and_then(|page| page.cast::<ICoreWebView2_19>())
                .and_then(|page| page.SetMemoryUsageTargetLevel(level))
        };
    });
    #[cfg(not(windows))]
    let _ = (window, hidden);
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
    let (n, mut events) = Node::bind_modules(
        home(),
        p.inbox(),
        p.offline,
        p.display_name(),
        own_dropped,
        p.modules,
    )
    .await?;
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
    if let Some(mut changed) = n.messages_changed() {
        // Ends with this engine. Without messages there is no such task.
        let handle = app.clone();
        tokio::spawn(async move {
            while changed.changed().await.is_ok() {
                let _ = handle.emit_to("main", "messages", ());
                // Many at once are one look.
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
        });
    }
    reach::follow(app, d, &n);
    interact::follow(app, &n);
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
            let name = (node.called(id)).or_else(|| Some(peers.get(id)?.name.clone()))?;
            Some(format!("“{name}” (not saved)"))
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
        message::ARRIVED => {
            body = p.message.chars().take(200).collect();
            // From a group, whose name is where a file's is otherwise.
            match p.file.as_str() {
                "" => format!("Message from {who}"),
                group => format!("{who} in {group}"),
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
        // Someone who looks at Bloop sees a message there.
        let looking = info.state == message::ARRIVED
            && (app.get_webview_window("main")).is_some_and(|w| w.is_focused().unwrap_or(false));
        if looking {
            return;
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
/// Where the phone web app is published (`.github/workflows/pages.yml`).
const PHONE_WEB_ADDRESS: &str = "https://subasio-api.github.io/bloop/";
/// The permanent address of the phone web app, fixed when Bloop is built:
/// `PHONE_WEB_ADDRESS`, or `BLOOP_WEB_ORIGIN` for a test build. Browser
/// storage, including the phone's identity, belongs to this address, so it is
/// never typed in or changed at run time. Accepts `https://host[:port]`, alone
/// or with a folder: no credentials, query or fragment, so nothing secret can
/// ride along in the QR code. A malformed override is `None`, never a quiet
/// return to the published address. Same rule as `lockedOrigin` in
/// web/origin.ts.
fn phone_app_address(raw: Option<&str>) -> Option<String> {
    let raw = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(PHONE_WEB_ADDRESS);
    let address = raw.strip_prefix("https://")?.trim_end_matches('/');
    let (host, path) = address.split_once('/').unwrap_or((address, ""));
    let plain = |folder: &str| {
        !matches!(folder, "" | "." | "..")
            && folder
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b))
    };
    if !path.is_empty() && !path.split('/').all(plain) {
        return None;
    }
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
    let path = if path.is_empty() {
        String::new()
    } else {
        format!("{path}/")
    };
    valid.then(|| format!("https://{}{suffix}/{path}", name.to_ascii_lowercase()))
}
/// What the computer has to stay awake for. Somebody who only looks at a screen from afar
/// touches nothing on either of the two computers, and a screen that went dark shows nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Awake {
    No,
    System,
    Screen,
}
impl Awake {
    fn new(works: bool, seen: bool) -> Self {
        match (works, seen) {
            (_, true) => Self::Screen,
            (true, _) => Self::System,
            _ => Self::No,
        }
    }
}
/// Keep the computer awake while bytes are moving, somebody talks or a screen is seen from
/// afar, and only then.
fn stay_awake(app: AppHandle) {
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        let mut awake: Option<std::process::Child> = None;
        #[cfg(target_os = "macos")]
        let mut before = Awake::No;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let d = app.state::<Desktop>();
            let moving = (d.node.try_read())
                .is_ok_and(|n| n.as_ref().is_some_and(|n| n.moving() || n.in_call()));
            let reach = d.reach.reach();
            let seen =
                app.state::<glass::Seeing>().any() || reach.as_ref().is_some_and(|r| r.shows());
            let now = Awake::new(moving || reach.is_some_and(|r| r.works()), seen);
            // Lets a trusted friend's request be held once nobody is here,
            // instead of waiting out the timer. Only the duration is read.
            if let Some(idle) = idle_for()
                && let Ok(n) = app.state::<Desktop>().node.try_read()
                && let Some(n) = n.as_ref()
            {
                n.set_idle(idle);
            }
            #[cfg(target_os = "macos")]
            if now != before || now != Awake::No && awake.is_none() {
                if let Some(mut child) = awake.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                before = now;
                let how = match now {
                    Awake::No => None,
                    Awake::System => Some("-i"),
                    Awake::Screen => Some("-di"),
                };
                // Ends by itself if Bloop does.
                awake = how.and_then(|how| {
                    std::process::Command::new("/usr/bin/caffeinate")
                        .args([how, "-w", &std::process::id().to_string()])
                        .spawn()
                        .ok()
                });
            }
            #[cfg(windows)]
            {
                #[link(name = "kernel32")]
                unsafe extern "system" {
                    fn SetThreadExecutionState(flags: u32) -> u32;
                }
                const CONTINUOUS: u32 = 0x8000_0000;
                const SYSTEM_REQUIRED: u32 = 1;
                const DISPLAY_REQUIRED: u32 = 2;
                // SAFETY: takes flags only. The state belongs to this thread.
                unsafe {
                    SetThreadExecutionState(match now {
                        Awake::No => CONTINUOUS,
                        Awake::System => CONTINUOUS | SYSTEM_REQUIRED,
                        Awake::Screen => CONTINUOUS | SYSTEM_REQUIRED | DISPLAY_REQUIRED,
                    });
                }
            }
            #[cfg(not(any(target_os = "macos", windows)))]
            let _ = now;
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
    // An agent started this to speak with the Bloop that runs. It opens no
    // window, reads no settings and is not a second Bloop.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == reach::PILOT)
    {
        std::process::exit(reach::carry());
    }
    // Nor is it when Explorer wants to hand over files.
    #[cfg(windows)]
    if std::env::args_os().nth(1).is_some_and(|a| a == menu::SERVE) {
        std::process::exit(menu::serve().is_err().into());
    }
    let context = tauri::generate_context!();
    glass::notes(&context.package_info().version.to_string());
    let (prefs, warning) = settings_or_default(&home());
    // Before anything reads the relay list: the engine, the watcher, Settings.
    use_personal_relay(&prefs.relay);
    tauri::Builder::default()
        .manage(far::Open::default())
        .manage(glass::Seeing::default())
        .manage(Desktop {
            mutations: Default::default(),
            update: Default::default(),
            update_status: Default::default(),
            node: Default::default(),
            prefs: Mutex::new(prefs),
            talking: interact::Talks::default(),
            bridge: Default::default(),
            preparing: Default::default(),
            pairing: Default::default(),
            reach: Default::default(),
            warning,
            args: Default::default(),
        })
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            let files = menu::given(args.into_iter().skip(1).map(Into::into), Path::new(&cwd));
            app.state::<Desktop>().args.lock().unwrap().extend(files);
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
            // Not before: a second Bloop ends above, and a list of files is for the first one.
            let files = menu::given(std::env::args_os().skip(1), Path::new(""));
            app.state::<Desktop>().args.lock().unwrap().extend(files);
            tauri::async_runtime::spawn(live::run(app.handle().clone()));
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            #[cfg(target_os = "macos")]
            app.set_menu(app_menu(app.handle())?)?;
            stay_awake(app.handle().clone());
            let prefs = app.state::<Desktop>().prefs.lock().unwrap().clone();
            if prefs.beam && set_beam(app.handle(), true).is_err() {
                app.state::<Desktop>().prefs.lock().unwrap().beam = false;
            }
            let mut login = app.autolaunch().is_enabled().unwrap_or(false);
            // Files can only come while Bloop runs, so once it starts with the computer by
            // itself. After that it is as the person leaves it in Settings.
            let first = menu::installed() && !prefs.login_decided;
            if first && !login {
                login = app.autolaunch().enable().is_ok();
            }
            {
                let d = app.state::<Desktop>();
                let mut p = d.prefs.lock().unwrap();
                p.login = login;
                if first {
                    p.login_decided = true;
                    if let Err(e) = p.persist() {
                        eprintln!("Could not save that Bloop starts with the computer: {e:#}");
                    }
                }
            }
            // Anew each time: an update can have moved Bloop.
            let offered = !prefs.no_file_menu;
            std::thread::spawn(move || {
                if let Err(e) = menu::offer(offered) {
                    eprintln!("No entry in the menu of files: {e:#}");
                }
            });
            let unseen = began_unseen();
            if !unseen && !std::env::args().any(|s| s == "--background") {
                show(app.handle());
            }
            // The receiver must be listening even when the WebView is hidden
            // or suspended at login. The UI's init call is only a guarded retry.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let d = handle.state::<Desktop>();
                if let Err(e) = execute(handle.clone(), &d, Op::Init, String::new(), vec![]).await {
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
            let tray_menu = menu.clone();
            #[cfg(not(target_os = "macos"))]
            let shown = pixels.clone().into_raw();
            let icon = TrayIconBuilder::new()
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
                    reach::STOP => reach::stop_now(app),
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
            app.manage(reach::Tray {
                icon,
                menu: tray_menu,
                #[cfg(not(target_os = "macos"))]
                pixels: shown,
            });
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
                    if let Some(w) = w.app_handle().get_webview_window(w.label()) {
                        rests(&w, true);
                    }
                    #[cfg(target_os = "macos")]
                    let _ = w
                        .app_handle()
                        .set_activation_policy(tauri::ActivationPolicy::Accessory);
                    #[cfg(windows)]
                    let _ = w.set_skip_taskbar(true);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::command,
            interact::look,
            far::reach_ask,
            far::reach_leave,
            far::reach_end,
            far::reach_key,
            far::reach_sign,
            far::reach_glass,
            far::reach_touch,
            glass::reach_screen,
            glass::reach_screen_end
        ])
        .build(context)
        .expect("Could not launch Bloop")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                reach::before_quit(app);
            }
            // Without a window Bloop goes on. Only Quit ends it, which gives a code.
            if let tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } = &event
            {
                api.prevent_exit();
            }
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
    let share = tokio::task::spawn_blocking(|| list(paste()?)).await??;
    let n = d.node.read().await;
    let p = d.prefs.lock().unwrap();
    anyhow::ensure!(
        p.beam && p.last.as_ref() == Some(&id) && p.saved.contains_key(&id),
        "Destination changed"
    );
    n.as_ref().context("Offline")?.push(addr, share)?;
    Ok(p.labels.get(&id).unwrap_or(label).clone())
}

/// Would quitting now cut this transfer short?
fn quit_interrupts(state: &str) -> bool {
    matches!(
        state,
        "Transferring" | "Paused" | "Reconnecting" | "Holding"
    )
}
/// May the connection restart, or an update install, while a job is in this
/// state? Ended ones do not mind.
fn at_rest(state: &str) -> bool {
    transfer_core::ended(state)
}
/// Ask for something in a system dialog, then take the lock on settings. The
/// dialog can stay open for minutes and must not block pairing meanwhile.
async fn after_picking<T>(
    lock: &tokio::sync::Mutex<()>,
    pick: impl Future<Output = T>,
) -> (T, tokio::sync::MutexGuard<'_, ()>) {
    let picked = pick.await;
    (picked, lock.lock().await)
}
/// Read a selection for sending while the window shows how far it is, with a
/// way to stop.
async fn prepare_shown(
    preparing: &Mutex<Vec<Arc<Preparing>>>,
    paths: Vec<PathBuf>,
) -> Result<Share> {
    let progress = Arc::new(Preparing::default());
    preparing.lock().unwrap().push(progress.clone());
    let watched = progress.clone();
    let share = tokio::task::spawn_blocking(move || list_with(paths, &watched)).await;
    preparing
        .lock()
        .unwrap()
        .retain(|p| !Arc::ptr_eq(p, &progress));
    share?
}
/// Transfers that quitting would interrupt.
fn interrupted(d: &Desktop) -> usize {
    d.node.try_read().ok().map_or(0, |n| {
        n.as_ref().map_or(0, |n| {
            n.jobs
                .lock()
                .unwrap()
                .values()
                .filter(|j| quit_interrupts(&j.snapshot().state))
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
    // Installing an update can end Bloop without another word.
    reach::before_quit(app);
    let d = app.state::<Desktop>();
    let idle = d.node.try_read().is_ok_and(|node| {
        node.as_ref().is_some_and(|n| {
            let jobs = n.jobs.lock().unwrap();
            jobs.values().all(|j| at_rest(&j.snapshot().state))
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
    /// A transfer that ended in the holding area is over: it stops neither
    /// the switch to local-only use nor an update waiting for Quit.
    #[test]
    fn a_held_transfer_is_over() {
        for state in ["Complete", "Held", "Failed", "Canceled", "Declined"] {
            assert!(at_rest(state), "{state}");
        }
        for state in ["Transferring", "Holding", "Request", "Paused", "Sharing"] {
            assert!(!at_rest(state), "{state}");
        }
    }
    /// What arrives into the holding area is lost if Bloop quits part way,
    /// so Quit asks first, as for any other transfer.
    #[test]
    fn quitting_while_files_are_being_held_asks_first() {
        for state in ["Transferring", "Paused", "Reconnecting", "Holding"] {
            assert!(quit_interrupts(state), "{state}");
        }
        for state in ["Complete", "Held", "Queued", "Request", "Sharing"] {
            assert!(!quit_interrupts(state), "{state}");
        }
    }
    /// Pairing and every other setting work while a folder picker is open.
    #[tokio::test]
    async fn an_open_picker_blocks_nothing() {
        let lock = tokio::sync::Mutex::new(());
        let (answer, picked) = tokio::sync::oneshot::channel::<u8>();
        let picking = after_picking(&lock, picked);
        tokio::pin!(picking);
        let wait = std::time::Duration::from_millis(50);
        assert!(tokio::time::timeout(wait, &mut picking).await.is_err());
        assert!(lock.try_lock().is_ok(), "free while the picker is open");
        answer.send(7).unwrap();
        let (got, _guard) = picking.await;
        assert_eq!(got, Ok(7));
        assert!(lock.try_lock().is_err(), "held while settings change");
    }
    /// Sending again shows its progress and can be stopped, like any send.
    #[tokio::test(flavor = "multi_thread")]
    async fn reading_files_is_shown_and_can_be_stopped() -> Result<()> {
        let d = tempfile::tempdir()?;
        // Files are listed, not read, so it takes many of them to be caught.
        let big = d.path().join("many");
        std::fs::create_dir(&big)?;
        for i in 0..20_000 {
            std::fs::File::create(big.join(i.to_string()))?;
        }
        let shown = Arc::new(Mutex::new(vec![]));
        let (list, paths) = (shown.clone(), vec![big]);
        let work = tokio::spawn(async move { prepare_shown(&list, paths).await });
        while !work.is_finished() {
            if let Some(p) = shown.lock().unwrap().first() {
                let p: &Arc<Preparing> = p;
                p.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        assert!(work.await?.is_err(), "stopped");
        assert!(shown.lock().unwrap().is_empty(), "and no longer shown");
        let small = d.path().join("small.txt");
        std::fs::write(&small, "x")?;
        assert_eq!(
            prepare_shown(&shown, vec![small]).await?.manifest.0.len(),
            1
        );
        Ok(())
    }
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
            modified: vec![],
            executable: vec![],
            sealed: true,
            offered: String::new(),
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
    fn phone_app_address_accepts_only_plain_https_addresses() {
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
            "http://app.example.org",
            "https://",
            "https://user:pw@app.example.org",
            "https://app.example.org//bloop/",
            "https://app.example.org/a//b/",
            "https://app.example.org/../b/",
            "https://app.example.org/./b/",
            "https://app.example.org/a%2fb/",
            "https://app.example.org/a b/",
            "https://app.example.org/a\\b/",
            "https://app.example.org/bloop/?code=1",
            "https://app.example.org/bloop/#key",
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
    }
    #[test]
    fn phone_app_address_accepts_a_folder() {
        for given in [
            "https://subasio-api.github.io/bloop",
            "https://subasio-api.github.io/bloop/",
            " https://Subasio-API.github.io:443/bloop// ",
        ] {
            assert_eq!(
                phone_app_address(Some(given)).as_deref(),
                Some("https://subasio-api.github.io/bloop/"),
                "{given}"
            );
        }
        // A path is case-sensitive, unlike the host.
        assert_eq!(
            phone_app_address(Some("https://App.example.org:8443/Apps/bloop")).as_deref(),
            Some("https://app.example.org:8443/Apps/bloop/")
        );
    }
    #[test]
    fn a_build_that_names_no_phone_address_uses_the_published_one() -> Result<()> {
        for unset in [None, Some(""), Some("  ")] {
            assert_eq!(phone_app_address(unset).as_deref(), Some(PHONE_WEB_ADDRESS));
        }
        // The QR code holds exactly the address and nothing more: no pairing
        // code, and no path the host would have to rewrite.
        let qr = code(phone_app_address(None).unwrap())?;
        assert_eq!(qr["text"], "https://subasio-api.github.io/bloop/");
        assert!(qr["svg"].as_str().unwrap().contains("<svg"));
        Ok(())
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
    fn modules_start_off_leave_no_trace_and_unfinished_ones_stay_off() -> Result<()> {
        let old: Settings =
            serde_json::from_slice(br#"{"light":true,"offline":false,"trusted":[]}"#)?;
        assert!(old.modules.is_off());
        // All off is saved as 0.6.0 saves it: not even a name.
        assert!(serde_json::to_value(&old)?.get("modules").is_none());
        for m in Module::ALL {
            let ask = |on: bool| json!({"name": m.name(), "on": on}).to_string();
            assert_eq!(switch_module(old.modules, &ask(true)).is_ok(), m.built());
            assert!(switch_module(old.modules, &ask(false))?.is_off());
            // Turned on by a later version, then opened here: the choice is
            // kept for that version, and can be taken back.
            let mut later = old.clone();
            later.modules.set(m, true);
            let back: Settings = serde_json::from_value(serde_json::to_value(&later)?)?;
            assert_eq!(back.modules, later.modules);
            assert!(!back.extra.contains_key("modules"));
            assert!(switch_module(back.modules, &ask(false))?.is_off());
        }
        assert!(switch_module(old.modules, r#"{"name":"else","on":true}"#).is_err());
        assert!(switch_module(old.modules, "message").is_err());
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
        note.state = message::ARRIVED.into();
        assert_eq!(
            notice("Maya", &note),
            Some(("Message from Maya".into(), "Leaving in 5".into()))
        );
        note.state = "Note".into();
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
            "trusted": ["mac"], "saved": {"mac": "Alex's MacBook", "sam": "Studio"},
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
