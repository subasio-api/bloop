//! The Tauri commands the webview calls. Each one hands straight to [`Native`]; the picker lives
//! here because it needs the app's dialog.

use std::path::PathBuf;
use std::sync::Arc;

use tauri::ipc::Response;
use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tokio::sync::oneshot;

use super::home_relay::{HomeRelaySwitch, HomeRelayView};
use super::nearby::{NearbySwitch, NearbyView};
use super::{Native, OfferView, read};

/// Opens the system picker for files (or folders) and returns the chosen paths, remembering them
/// as offerable; an empty list if the person cancels.
#[tauri::command]
pub async fn native_pick<R: Runtime>(app: AppHandle<R>, native: State<'_, Native>, directory: bool) -> Result<Vec<String>, String> {
    let (tx, rx) = oneshot::channel();
    let dialog = app.dialog().file();
    let done = move |paths: Option<Vec<FilePath>>| {
        let _ = tx.send(paths.unwrap_or_default());
    };
    if directory {
        dialog.pick_folders(done);
    } else {
        dialog.pick_files(done);
    }
    let chosen: Vec<PathBuf> = rx.await.unwrap_or_default().into_iter().filter_map(|path| path.into_path().ok()).collect();
    native.picked().allow(chosen.iter().cloned());
    Ok(chosen.iter().map(|path| path.display().to_string()).collect())
}

/// Offers picked paths; see [`Native::offer`].
#[tauri::command]
pub async fn native_offer(native: State<'_, Native>, paths: Vec<String>) -> Result<OfferView, String> {
    native.offer(paths).await
}

/// Takes back an offer nobody has come for; see [`Native::withdraw`].
#[tauri::command]
pub async fn native_withdraw(native: State<'_, Native>, id: String) -> Result<bool, String> {
    Ok(native.withdraw(&id).await)
}

/// Fetches an accepted offer into the download folder; see [`Native::accept`].
#[tauri::command]
pub async fn native_accept<R: Runtime>(app: AppHandle<R>, native: State<'_, Native>, ticket: String) -> Result<String, String> {
    let folder = app.path().download_dir().map_err(|e| format!("no download folder: {e}"))?;
    native.accept(&ticket, folder).await
}

/// Pauses a receive, keeping what arrived; see [`Native::pause`].
#[tauri::command]
pub fn native_pause(native: State<'_, Native>, id: String) -> bool {
    native.pause(&id)
}

/// Resumes a paused receive; see [`Native::resume`].
#[tauri::command]
pub fn native_resume(native: State<'_, Native>, id: String) -> bool {
    native.resume(&id)
}

/// Cancels a send or a receive, leaving no partial file; see [`Native::cancel`].
#[tauri::command]
pub fn native_cancel(native: State<'_, Native>, id: String) -> bool {
    native.cancel(&id)
}

/// A picked file's BLAKE3 hash, for sending it the old way; see [`read::hash_file`].
#[tauri::command]
pub async fn native_hash(native: State<'_, Native>, path: String) -> Result<String, String> {
    let path = read::picked_file(native.picked(), &path)?;
    tauri::async_runtime::spawn_blocking(move || read::hash_path(&path)).await.map_err(|e| e.to_string())?
}

/// Turns the home relay on (it is off when the app starts); see [`HomeRelaySwitch::start`].
#[tauri::command]
pub async fn home_relay_start(relay: State<'_, HomeRelaySwitch>) -> Result<HomeRelayView, String> {
    relay.start().await
}

/// Turns the home relay off, releasing the router's port; see [`HomeRelaySwitch::stop`].
#[tauri::command]
pub async fn home_relay_stop(relay: State<'_, HomeRelaySwitch>) -> Result<HomeRelayView, String> {
    relay.stop().await
}

/// Whether the home relay runs, and how.
#[tauri::command]
pub async fn home_relay_status(relay: State<'_, HomeRelaySwitch>) -> Result<HomeRelayView, String> {
    Ok(relay.status().await)
}

/// Starts the Nearby network (off when the app starts); see [`NearbySwitch::start`]. Blocking, so
/// it runs off the window's thread.
#[tauri::command]
pub async fn nearby_start(nearby: State<'_, Arc<NearbySwitch>>) -> Result<NearbyView, String> {
    let nearby = nearby.inner().clone();
    tauri::async_runtime::spawn_blocking(move || nearby.start()).await.map_err(|e| e.to_string())?
}

/// Takes the Nearby network down; see [`NearbySwitch::stop`].
#[tauri::command]
pub async fn nearby_stop(nearby: State<'_, Arc<NearbySwitch>>) -> Result<NearbyView, String> {
    let nearby = nearby.inner().clone();
    tauri::async_runtime::spawn_blocking(move || nearby.stop()).await.map_err(|e| e.to_string())?
}

/// Whether the Nearby network is up, and how to join it.
#[tauri::command]
pub fn nearby_status(nearby: State<'_, Arc<NearbySwitch>>) -> NearbyView {
    nearby.status()
}

/// One piece of a picked file, as raw bytes (an `ArrayBuffer` in the webview); see
/// [`read::read_piece`]. Async so the disk read stays off the window's thread.
#[tauri::command]
pub async fn native_read(native: State<'_, Native>, path: String, offset: u64, len: u64) -> Result<Response, String> {
    let path = read::picked_file(native.picked(), &path)?;
    tauri::async_runtime::spawn_blocking(move || read::read_path(&path, offset, len)).await.map_err(|e| e.to_string())?.map(Response::new)
}
