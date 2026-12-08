//! The Tauri commands the webview calls. Each one hands straight to [`Native`]; the picker lives
//! here because it needs the app's dialog.

use std::path::PathBuf;

use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tokio::sync::oneshot;

use super::{Native, OfferView};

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
