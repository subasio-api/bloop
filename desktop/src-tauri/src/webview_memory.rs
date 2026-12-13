//! While the window is hidden in the tray, WebView2 is asked to keep its memory low.
//!
//! WebView2's memory target (`MemoryUsageTargetLevel`, runtime 114 and later) lets it trim the
//! working set of a page nobody sees while its scripts keep running, so presence and receiving go on
//! as before. Showing the window sets it back to normal. Older runtimes lack it; nothing changes there.
//! Other systems have their own web views and nothing to do here.

use tauri::WebviewWindow;

/// The memory target that fits a window that is (or is not) on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Normal,
    Low,
}

pub fn target_for(visible: bool) -> Target {
    if visible { Target::Normal } else { Target::Low }
}

/// Tells the window's web view whether it is on screen, so it can use less memory while not.
pub fn set_visible(window: &WebviewWindow, visible: bool) {
    let target = target_for(visible);
    #[cfg(windows)]
    {
        let result = window.with_webview(move |webview| {
            if let Err(e) = win::apply(&webview.controller(), target) {
                eprintln!("bloop: WebView2 memory target not set: {e}");
            }
        });
        if let Err(e) = result {
            eprintln!("bloop: WebView2 memory target not set: {e}");
        }
    }
    #[cfg(not(windows))]
    let _ = (window, target);
}

#[cfg(windows)]
mod win {
    use super::Target;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        ICoreWebView2_19, ICoreWebView2Controller,
    };
    use windows_core::Interface;

    pub fn apply(controller: &ICoreWebView2Controller, target: Target) -> windows_core::Result<()> {
        let level = match target {
            Target::Normal => COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
            Target::Low => COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        };
        // SAFETY: COM calls on the web view's own thread (`with_webview` runs there), on interfaces
        // that live as long as the controller.
        unsafe {
            let Ok(newer) = controller.CoreWebView2()?.cast::<ICoreWebView2_19>() else {
                // A runtime older than 114: it has no memory target, and that is all.
                return Ok(());
            };
            newer.SetMemoryUsageTargetLevel(level)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_asks_for_low_memory() {
        assert_eq!(target_for(false), Target::Low);
    }

    #[test]
    fn shown_goes_back_to_normal() {
        assert_eq!(target_for(true), Target::Normal);
    }
}
