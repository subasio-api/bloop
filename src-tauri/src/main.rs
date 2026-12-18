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
struct Desktop {
    node: tokio::sync::RwLock<Option<Arc<Node>>>,
    prefs: Mutex<Settings>,
    bridge: Mutex<Option<web_bridge::Bridge>>,
    args: Mutex<Vec<PathBuf>>,
}
fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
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
    let (n, mut events) = Node::bind(home(), p.folder.unwrap_or_else(downloads), p.offline).await?;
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
        start(&app, d).await?;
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
        "snapshot" => {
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
            let args = std::mem::take(&mut *d.args.lock().unwrap());
            return Ok(
                json!({"name":name(),"key":device_code(&n.endpoint.addr()),"id":fingerprint(n.endpoint.id()),"online":n.online(),"peers":peers,"prefs":*d.prefs.lock().unwrap(),"folder":*n.folder.lock().unwrap(),"jobs":jobs,"args":args}),
            );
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
        "folder" | "theme" | "offline" | "trust" | "save" | "login" | "label" | "pin" | "color" => {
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
                    if p.saved.remove(&id).is_some() {
                        p.routes.remove(&id);
                        p.trusted.retain(|i| i != &id);
                        *n.trusted.lock().unwrap() = p.trusted.clone();
                    } else {
                        p.routes.insert(id.clone(), device_code(&addr));
                        let label = n
                            .peers
                            .lock()
                            .unwrap()
                            .get(&id)
                            .map(|p| p.name.clone())
                            .unwrap_or_else(|| format!("Computer {}", id[..6].to_uppercase()));
                        p.saved.insert(id, label);
                    }
                }
                "theme" => p.light = !p.light,
                "offline" => p.offline = !p.offline,
                "label" | "pin" | "color" => {
                    let data: serde_json::Value = serde_json::from_str(&value)?;
                    let id = data["id"].as_str().context("Missing device ID")?.to_owned();
                    match op.as_str() {
                        "label" => {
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
                    *n.trusted.lock().unwrap() = p.trusted.clone();
                }
            }
            atomic(&home().join("settings.json"), &serde_json::to_vec(&p)?)?;
            *d.prefs.lock().unwrap() = p;
            if op == "offline" {
                start(&app, d).await?;
            }
        }
        "phone" => {
            let folder = n.folder.lock().unwrap().clone();
            let bridge = web_bridge::Bridge::lan(folder, paths).await?;
            let qr = code(bridge.url.clone())?;
            *d.bridge.lock().unwrap() = Some(bridge);
            return Ok(qr);
        }
        "stop" => {
            d.bridge.lock().unwrap().take();
        }
        "receive" => {
            n.pull(Ticket::parse(&value)?)?;
        }
        "send" => {
            let share = tokio::task::spawn_blocking(move || prepare(paths)).await??;
            if value.is_empty() {
                return Ok(json!({"text":n.share(share)?.0}));
            }
            let route = d
                .prefs
                .lock()
                .unwrap()
                .routes
                .get(&value)
                .cloned()
                .unwrap_or(value);
            n.push(parse_device(&route)?, share)?;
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
fn main() {
    let prefs = std::fs::read(home().join("settings.json"))
        .ok()
        .map(|v| serde_json::from_slice(&v).expect("Cannot read Bloop settings"))
        .unwrap_or_default();
    tauri::Builder::default()
        .manage(Desktop {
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
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let login = app.autolaunch().is_enabled().unwrap_or(false);
            app.state::<Desktop>().prefs.lock().unwrap().login = login;
            if !std::env::args().any(|s| s == "--background") {
                show(app.handle());
            }
            let mut pixels =
                image::load_from_memory(include_bytes!("../icons/tray.png"))?.into_rgba8();
            if cfg!(windows) {
                for px in pixels.pixels_mut() {
                    px.0[..3].copy_from_slice(&[42, 184, 170]);
                }
            }
            let menu = MenuBuilder::new(app)
                .text("show", "Open Bloop")
                .text("quit", "Quit Bloop")
                .build()?;
            TrayIconBuilder::new()
                .icon_templated(tauri::image::Image::new_owned(pixels.into_raw(), 64, 64))
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "show" => show(app),
                    "quit" => app.exit(0),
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
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                w.state::<Desktop>().bridge.lock().unwrap().take();
                let _ = w.hide();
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
