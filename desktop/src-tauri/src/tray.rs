//! The tray icon, closing to the tray, and the single running copy (item 93).
//!
//! Closing the window hides it; the app keeps running (presence, receiving) until "Quit" in the
//! tray menu. A second launch shows the first copy's window instead of starting another.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WebviewWindow, Window, WindowEvent};

const MAIN: &str = "main";
const OPEN: &str = "open";
const QUIT: &str = "quit";

/// What closing the window does.
#[derive(Debug, PartialEq, Eq)]
pub enum CloseAction {
    /// Keep running, window hidden.
    Hide,
    /// Let the window close (and with it the app).
    Close,
}

/// Closing hides to the tray unless the person chose Quit.
pub fn close_action(quitting: bool) -> CloseAction {
    if quitting { CloseAction::Close } else { CloseAction::Hide }
}

/// Set once "Quit" is chosen, so the close that follows is let through.
#[derive(Default)]
pub struct Quitting(AtomicBool);

impl Quitting {
    pub fn set(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn get(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Shows the main window, restored and focused (tray click, second launch).
pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        reveal(&window);
    }
}

fn reveal(window: &WebviewWindow) {
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
}

/// The window's close button: hide instead of quitting.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        if window.label() != MAIN {
            return;
        }
        let quitting = window.app_handle().state::<Quitting>().get();
        if close_action(quitting) == CloseAction::Hide {
            api.prevent_close();
            let _ = window.hide();
        }
    }
}

/// Builds the tray icon and its menu (Open bloop, Quit).
pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    app.manage(Quitting::default());
    let open = MenuItem::with_id(app, OPEN, "Open bloop", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("bloop")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN => show_main(app),
            QUIT => {
                app.state::<Quitting>().set();
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_hides_to_the_tray() {
        assert_eq!(close_action(false), CloseAction::Hide);
    }

    #[test]
    fn closing_after_quit_goes_through() {
        assert_eq!(close_action(true), CloseAction::Close);
    }

    #[test]
    fn quitting_flag_starts_off_and_sticks() {
        let q = Quitting::default();
        assert!(!q.get());
        q.set();
        assert!(q.get());
    }
}
