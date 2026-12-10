//! Launch at login (item 94): on by default, explained once, and a toggle in Settings and the tray.
//!
//! Whether it is on lives with the system (the plugin's login entry), so the toggle persists
//! without us saving it. Two small marker files in the app's folder remember that the default was
//! applied (so turning it off is never undone by the next start) and that the explanation was seen.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;

/// The argument the login entry starts the app with: it goes straight to the tray.
pub const HIDDEN_ARG: &str = "--hidden";

const DEFAULTED: &str = "autostart-defaulted";
const EXPLAINED: &str = "autostart-explained";

/// True when the app was started to sit in the tray (by the login entry).
pub fn start_hidden<I: IntoIterator<Item = S>, S: AsRef<str>>(args: I) -> bool {
    args.into_iter().any(|a| a.as_ref() == HIDDEN_ARG)
}

/// What Settings shows.
#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Status {
    pub enabled: bool,
    /// The first-run explanation hasn't been seen yet.
    pub explain: bool,
}

/// The two markers, in a folder.
pub struct Markers(PathBuf);

impl Markers {
    pub fn new(dir: &Path) -> Self {
        Markers(dir.to_path_buf())
    }
    fn has(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }
    fn put(&self, name: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.0)?;
        std::fs::write(self.0.join(name), b"")
    }
    /// First start ever: runs `enable` once. A failure is tried again next start; success (or the
    /// person's later "off") is never overridden.
    pub fn apply_default(&self, enable: impl FnOnce() -> Result<(), String>) -> bool {
        if self.has(DEFAULTED) {
            return false;
        }
        if enable().is_err() {
            return false;
        }
        let _ = self.put(DEFAULTED);
        true
    }
    pub fn explain(&self) -> bool {
        !self.has(EXPLAINED)
    }
    pub fn mark_explained(&self) {
        let _ = self.put(EXPLAINED);
    }
}

fn markers(app: &AppHandle) -> Result<Markers, String> {
    Ok(Markers::new(&app.path().app_data_dir().map_err(|e| e.to_string())?))
}

/// At start: turn launch at login on, the first time only.
pub fn apply_default(app: &AppHandle) {
    if let Ok(m) = markers(app) {
        let launch = app.autolaunch();
        m.apply_default(|| launch.enable().map_err(|e| e.to_string()));
    }
}

pub fn status(app: &AppHandle) -> Result<Status, String> {
    let enabled = app.autolaunch().is_enabled().map_err(|e| e.to_string())?;
    Ok(Status { enabled, explain: markers(app)?.explain() })
}

pub fn set(app: &AppHandle, on: bool) -> Result<(), String> {
    let launch = app.autolaunch();
    let result = if on { launch.enable() } else { launch.disable() };
    result.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn autostart_status(app: AppHandle) -> Result<Status, String> {
    status(&app)
}

#[tauri::command]
pub fn autostart_set(app: AppHandle, on: bool) -> Result<(), String> {
    set(&app, on)?;
    crate::tray::refresh_autostart(&app);
    Ok(())
}

/// The first-run note was shown: don't show it again.
#[tauri::command]
pub fn autostart_explained(app: AppHandle) -> Result<(), String> {
    markers(&app)?.mark_explained();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bloop-autostart-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn hidden_only_with_the_login_argument() {
        assert!(start_hidden(["bloop.exe", "--hidden"]));
        assert!(!start_hidden(["bloop.exe"]));
        assert!(!start_hidden(["bloop.exe", "--hidden-not"]));
    }

    #[test]
    fn the_default_is_applied_once_so_turning_it_off_sticks() {
        let dir = temp("once");
        let m = Markers::new(&dir);
        let mut calls = 0;
        assert!(m.apply_default(|| { calls += 1; Ok(()) }));
        // A later start (a new `Markers` on the same folder), after the person turned it off.
        let again = Markers::new(&dir);
        assert!(!again.apply_default(|| { calls += 1; Ok(()) }));
        assert_eq!(calls, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_default_is_tried_again_next_start() {
        let dir = temp("retry");
        let m = Markers::new(&dir);
        assert!(!m.apply_default(|| Err("denied".into())));
        assert!(m.apply_default(|| Ok(())));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_explanation_shows_until_marked_seen() {
        let dir = temp("explain");
        let m = Markers::new(&dir);
        assert!(m.explain());
        m.mark_explained();
        assert!(!Markers::new(&dir).explain());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
