//! The tray icon, closing to the tray, and the single running copy (item 93).
//!
//! Closing the window hides it; the app keeps running (presence, receiving) until "Quit" in the
//! tray menu. A second launch shows the first copy's window instead of starting another.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, Window, WindowEvent, Wry};

use crate::autostart;
use crate::tray_state::{TrayState, with_mark};
use crate::webview_memory;

const MAIN: &str = "main";
const OPEN: &str = "open";
const LOGIN: &str = "login";
const DND: &str = "dnd";
const QUIT: &str = "quit";
const TRAY: &str = "main";

/// Events the window hears: whether it is on screen (so decoration can stop while hidden), and
/// Do not disturb changing in the tray menu.
pub const WINDOW_VISIBLE: &str = "window-visible";
pub const DND_CHANGED: &str = "tray-dnd";

/// What the tray shows now, and the plain icon the marks are drawn on.
struct Shown {
    state: Mutex<TrayState>,
    base: Image<'static>,
}

struct DndItem(CheckMenuItem<Wry>);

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
    let _ = window.emit(WINDOW_VISIBLE, true);
    webview_memory::set_visible(window, true);
}

/// Hides the main window to the tray: decoration stops and the web view keeps its memory low.
pub fn hide_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.hide();
        let _ = window.emit(WINDOW_VISIBLE, false);
        webview_memory::set_visible(&window, false);
    }
}

/// Draws the current state on the tray: the icon's dot and the tooltip.
fn apply(app: &AppHandle) {
    let (Some(shown), Some(tray)) = (app.try_state::<Shown>(), app.tray_by_id(TRAY)) else { return };
    let state = *shown.state.lock().unwrap_or_else(|e| e.into_inner());
    let (w, h) = (shown.base.width(), shown.base.height());
    let rgba = with_mark(shown.base.rgba(), w, h, state.mark());
    let _ = tray.set_icon(Some(Image::new_owned(rgba, w, h)));
    let _ = tray.set_tooltip(Some(state.tooltip()));
}

fn change(app: &AppHandle, f: impl FnOnce(&mut TrayState)) {
    if let Some(shown) = app.try_state::<Shown>() {
        f(&mut shown.state.lock().unwrap_or_else(|e| e.into_inner()));
    }
    apply(app);
}

/// The window says what it sees: something unread, and how far the files coming in are.
pub fn report(app: &AppHandle, unread: bool, receiving: Option<u8>) {
    change(app, |s| {
        s.unread = unread;
        s.receiving = receiving;
    });
}

#[tauri::command]
pub fn tray_report(app: AppHandle, unread: bool, receiving: Option<u8>) {
    report(&app, unread, receiving);
}

/// Whether Do not disturb is on.
#[tauri::command]
pub fn tray_dnd(app: AppHandle) -> bool {
    app.try_state::<Shown>().map(|s| s.state.lock().unwrap_or_else(|e| e.into_inner()).dnd).unwrap_or(false)
}

fn toggle_dnd(app: &AppHandle) {
    let mut now = false;
    change(app, |s| {
        s.dnd = !s.dnd;
        now = s.dnd;
    });
    if let Some(item) = app.try_state::<DndItem>() {
        let _ = item.0.set_checked(now);
    }
    let _ = app.emit(DND_CHANGED, now);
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
            hide_main(window.app_handle());
        }
    }
}

/// The "Launch at login" check in the tray menu, kept to show what the system has.
struct LoginItem(CheckMenuItem<Wry>);

/// Re-reads the system's answer into the tray's check (after Settings changed it).
pub fn refresh_autostart(app: &AppHandle) {
    if let (Some(item), Ok(status)) = (app.try_state::<LoginItem>(), autostart::status(app)) {
        let _ = item.0.set_checked(status.enabled);
    }
}

/// Builds the tray icon and its menu (Open bloop, Launch at login, Quit).
pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    app.manage(Quitting::default());
    let open = MenuItem::with_id(app, OPEN, "Open bloop", true, None::<&str>)?;
    let enabled = autostart::status(app).map(|s| s.enabled).unwrap_or(false);
    let login = CheckMenuItem::with_id(app, LOGIN, "Launch at login", true, enabled, None::<&str>)?;
    let dnd = CheckMenuItem::with_id(app, DND, "Do not disturb", true, false, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &dnd, &login, &quit])?;
    app.manage(LoginItem(login));
    app.manage(DndItem(dnd));
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("bloop")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN => show_main(app),
            DND => toggle_dnd(app),
            LOGIN => {
                // The check flips itself first; set the system to match, and re-read it after.
                let on = autostart::status(app).map(|s| !s.enabled).unwrap_or(true);
                let _ = autostart::set(app, on);
                refresh_autostart(app);
            }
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
        app.manage(Shown { state: Mutex::default(), base: icon.clone().to_owned() });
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
