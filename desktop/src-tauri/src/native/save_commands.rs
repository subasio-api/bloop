//! The commands for the save location: show it, choose another folder, go back to Downloads, and
//! show a saved file in the system file manager.

use std::path::PathBuf;

use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;

use super::save_folder::{self, SaveFolder, SaveView};

fn downloads<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path().download_dir().map_err(|e| format!("no download folder: {e}"))
}

/// The folder received files go to now: the chosen one, else Downloads.
pub fn save_dir<R: Runtime>(app: &AppHandle<R>, save: &SaveFolder) -> Result<PathBuf, String> {
    Ok(save.resolve(downloads(app)?))
}

#[tauri::command]
pub fn save_folder_get<R: Runtime>(app: AppHandle<R>, save: State<'_, SaveFolder>) -> Result<SaveView, String> {
    Ok(save.view(downloads(&app)?))
}

/// Asks for a folder and keeps it as the save location; `None` if the person cancels.
#[tauri::command]
pub async fn save_folder_choose<R: Runtime>(app: AppHandle<R>, save: State<'_, SaveFolder>) -> Result<Option<SaveView>, String> {
    let (tx, rx) = oneshot::channel();
    app.dialog().file().pick_folder(move |path| {
        let _ = tx.send(path);
    });
    let Some(folder) = rx.await.ok().flatten().and_then(|p| p.into_path().ok()) else { return Ok(None) };
    save.set(Some(folder))?;
    Ok(Some(save.view(downloads(&app)?)))
}

/// Back to Downloads.
#[tauri::command]
pub fn save_folder_reset<R: Runtime>(app: AppHandle<R>, save: State<'_, SaveFolder>) -> Result<SaveView, String> {
    save.set(None)?;
    Ok(save.view(downloads(&app)?))
}

/// Shows a saved file (or the save folder itself, with an empty path) in Explorer or Finder.
#[tauri::command]
pub fn reveal_saved<R: Runtime>(app: AppHandle<R>, save: State<'_, SaveFolder>, path: Option<String>) -> Result<(), String> {
    let dl = downloads(&app)?;
    let target = match path {
        Some(p) => save.revealable(dl, &p)?,
        None => save.resolve(dl),
    };
    save_folder::reveal(&target)
}
