#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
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
    #[serde(default)]
    colors: std::collections::BTreeMap<String, String>,
}
impl Settings {
    fn display_name(&self) -> String {
        if self.alias.is_empty() {
            name()
        } else {
            self.alias.clone()
        }
    }
    fn forget(&mut self, id: &str) {
        self.saved.remove(id);
        self.routes.remove(id);
        self.labels.remove(id);
        self.colors.remove(id);
        self.groups.remove(id);
        self.pinned.retain(|v| v != id);
        self.trusted.retain(|v| v != id);
        if self.last.as_deref() == Some(id) {
            self.last = None
        }
    }
    fn persist(&self) -> Result<()> {
        atomic(&home().join("settings.json"), &serde_json::to_vec(self)?)
    }
}
struct Desktop {
    mutations: tokio::sync::Mutex<()>,
    update: Mutex<Option<(tauri_plugin_updater::Update, Vec<u8>)>>,

    node: tokio::sync::RwLock<Option<Arc<Node>>>,
    prefs: Mutex<Settings>,
    bridge: Mutex<Option<web_bridge::Bridge>>,
    args: Mutex<Vec<PathBuf>>,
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
    let mut current = d.node.write().await;
    if let Some(node) = current.take() {
        node.endpoint.close().await;
    }
    let p = d.prefs.lock().unwrap().clone();
    let (n, mut events) = Node::bind_named(
        home(),
        p.folder.clone().unwrap_or_else(downloads),
        p.offline,
        p.display_name(),
    )
    .await?;
    *n.trusted.lock().unwrap() = p.trusted;
    let handle = app.clone();
    tokio::spawn(async move {
        while let Some(info) = events.recv().await {
            let title = match info.state.as_str() {
                "Request" => "Incoming transfer",
                "Complete" => "Transfer verified",
                _ => continue,
            };
            let _ = handle
                .notification()
                .builder()
                .title(title)
                .body(info.file)
                .show();
        }
    });
    n.restore()?;
    *current = Some(n);
    Ok(())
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
                .map(|j| j.snapshot())
                .collect();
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
            return Ok(
                json!({"sharing":sharing,"version":app.package_info().version.to_string(),"name":prefs.display_name(),"key":device_code(&n.endpoint.addr()),"id":fingerprint(n.endpoint.id()),"online":n.online(),"relayStatus":n.relay_diagnostic(),"discovery":n.discovery_available,"presence":presence,"warnings":*n.restore_warnings.lock().unwrap(),"peers":peers,"prefs":prefs,"folder":*n.folder.lock().unwrap(),"jobs":jobs,"args":args}),
            );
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
        | "login" | "label" | "pin" | "color" => {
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
                    p.saved.entry(id).or_insert(label);
                }
                "forget" => p.forget(&value),
                "alias" => {
                    anyhow::ensure!(value.len() <= 120, "Name too long");
                    p.alias = value.trim().to_owned();
                }
                "beam" => {
                    set_beam(&app, !p.beam)?;
                    p.beam = !p.beam;
                }
                "theme" => p.light = !p.light,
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
                "label" | "pin" | "color" => {
                    let data: serde_json::Value = serde_json::from_str(&value)?;
                    let id = data["id"].as_str().context("Missing device ID")?.to_owned();
                    match op.as_str() {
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
                    if p.trusted.contains(&id) {
                        p.trusted.retain(|i| i != &id)
                    } else {
                        p.trusted.push(id)
                    }
                }
            }
            if let Err(e) = p.persist() {
                if op == "beam" {
                    set_beam(&app, !p.beam)?;
                }
                return Err(e);
            }
            *n.trusted.lock().unwrap() = p.trusted.clone();
            *d.prefs.lock().unwrap() = p;
            if op == "offline" {
                start(&app, d).await?;
            }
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
        "receive" => {
            n.pull(Ticket::parse(&value)?)?;
        }
        "send" => {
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
            let share = tokio::task::spawn_blocking(move || prepare(paths)).await??;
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
        "copy" => {
            arboard::Clipboard::new()?.set_text(value)?;
        }
        _ => {
            let j = n
                .jobs
                .lock()
                .unwrap()
                .get(&value)
                .context("Transfer ended")?
                .clone();
            if op == "reveal" {
                app.opener()
                    .reveal_item_in_dir(j.snapshot().path.context("No saved file")?)?;
            } else if op == "copy-text" {
                let info = j.snapshot();
                anyhow::ensure!(
                    !info.sending && info.state == "Complete" && info.count == 1,
                    "Text is not ready to copy"
                );
                let path = info.path.context("No saved file")?;
                anyhow::ensure!(
                    path.extension()
                        .and_then(|x| x.to_str())
                        .is_some_and(|x| x.eq_ignore_ascii_case("txt")),
                    "Only text files can be copied"
                );
                let text = std::fs::read_to_string(path)?;
                anyhow::ensure!(text.len() <= 1_000_000, "Text is too large to copy");
                arboard::Clipboard::new()?.set_text(text)?;
            } else {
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
fn load_settings(dir: &std::path::Path) -> Result<Settings> {
    let path = dir.join("settings.json");
    match std::fs::read(&path) {
        Ok(bytes) => {
            let mut p: Settings = serde_json::from_slice(&bytes)?;
            anyhow::ensure!(p.schema <= 1, "This settings file requires a newer Bloop");
            if p.schema == 0 {
                let backup = dir.join("settings-v0.backup.json");
                if !backup.try_exists()? {
                    atomic(&backup, &bytes)?;
                }
                p.schema = 1;
                atomic(&path, &serde_json::to_vec(&p)?)?;
            }
            Ok(p)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings {
            schema: 1,
            ..Default::default()
        }),
        Err(e) => Err(e.into()),
    }
}
fn main() {
    let prefs = load_settings(&home()).expect("Unable to load settings. Original data preserved.");
    tauri::Builder::default()
        .manage(Desktop {
            mutations: Default::default(),
            update: Default::default(),
            node: Default::default(),
            prefs: Mutex::new(prefs),
            bridge: Default::default(),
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
async fn check_update(app: AppHandle) {
    loop {
        let offline = app.state::<Desktop>().prefs.lock().unwrap().offline;
        if !offline && download_update(&app).await.is_err() {
            eprintln!("Signed update unavailable. Retrying later.");
        }
        tokio::time::sleep(std::time::Duration::from_secs(6 * 3600)).await;
    }
}
async fn download_update(app: &AppHandle) -> Result<()> {
    let updater = app
        .updater_builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()?;
    if let Some(update) = updater.check().await? {
        anyhow::ensure!(
            update
                .download_url
                .as_str()
                .starts_with("https://github.com/subasio-api/bloop/releases/download/"),
            "Unexpected release source"
        );
        let d = app.state::<Desktop>();
        if d.update
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|(pending, _)| pending.version == update.version)
        {
            return Ok(());
        }
        if !d.prefs.lock().unwrap().offline {
            let bytes = update.download(|_, _| {}, || {}).await?;
            *d.update.lock().unwrap() = Some((update, bytes));
        }
    }
    Ok(())
}
fn quit(app: &AppHandle) {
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
    fn groups_are_bounded() {
        assert_eq!(group_names(" Film, ,film, Lab ").unwrap(), ["Film", "Lab"]);
        assert!(group_names(&"a".repeat(33)).is_err());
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
