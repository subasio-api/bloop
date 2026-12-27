//! Bloop Interact in the app: calls, and a window shown in one. While the
//! switch is off none of this exists: no task, and nothing that could open the
//! microphone or look at the screen.
use crate::*;
use tauri::ipc::{Channel, InvokeResponseBody};
use transfer_core::{
    call::State as Stand,
    show::{Blind, Up},
};

/// Make what there is of Interact fit the engine that just started.
pub(crate) fn follow(app: &AppHandle, n: &Arc<Node>) {
    let Some(mut changed) = n.call_changed() else {
        return;
    };
    // Both only say how; a call opens them.
    n.set_sound(Arc::new(sound::Devices::default()));
    if let Some(eyes) = screen::eyes() {
        n.set_eyes(eyes);
    }
    let (app, node) = (app.clone(), Arc::downgrade(n));
    // Ends with this engine.
    tokio::spawn(async move {
        let mut rang = false;
        while changed.changed().await.is_ok() {
            let Some(n) = node.upgrade() else { return };
            let rings = (n.call_now()).filter(|c| c.incoming && c.state == Stand::Ringing);
            if let Some(call) = rings.as_ref().filter(|_| !rang) {
                ring(&app, &node, &call.peer);
            }
            rang = rings.is_some();
            drop(n);
            let _ = app.emit_to("main", "call", ());
            // Many at once are one look.
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
    });
}
fn ring(app: &AppHandle, node: &Weak<Node>, peer: &str) {
    let looking = (app.get_webview_window("main")).is_some_and(|w| w.is_focused().unwrap_or(false));
    let d = app.state::<Desktop>();
    let quiet = d.prefs.lock().unwrap().people().quiet(peer);
    if !looking && !quiet {
        let _ = (app.notification().builder())
            .title(format!("{} is calling", who(app, node, peer)))
            .body("Open Bloop to answer.")
            .show();
    }
}
/// What the window shows, or nothing while Interact is off.
pub(crate) fn view(n: &Node) -> Option<Value> {
    n.call_changed()?;
    Some(json!({"now": n.call_now()}))
}

/// Why a window cannot be shown, and what to do.
fn sentence(why: Blind) -> &'static str {
    match why {
        Blind::NotAllowed if cfg!(target_os = "macos") => {
            "Your Mac doesn’t let Bloop see windows yet. Allow Bloop in System Settings, Privacy & Security, Screen Recording, then open Bloop again."
        }
        Blind::NotAllowed => {
            "This computer doesn’t let Bloop see windows. Allow it in its settings."
        }
        Blind::Gone => "That window was closed. Choose another one.",
        Blind::Private => "That window is private. Choose another one.",
        Blind::Failed => "That window can’t be shown. Choose another one.",
    }
}
#[derive(Deserialize)]
struct Pick {
    window: u32,
    /// It is private at first, and the person chose it all the same.
    #[serde(default)]
    private: bool,
}
pub(crate) async fn run(d: &Desktop, n: &Arc<Node>, op: Op, value: String) -> Result<Value> {
    anyhow::ensure!(n.call_changed().is_some(), "Bloop Interact is off.");
    let blind = |why| anyhow::anyhow!(sentence(why));
    match op {
        Op::Call => n.call(commands::transfer::address(d, n, &value)?)?,
        Op::CallAnswer => n.answer_call(),
        Op::CallEnd => {
            n.end_call();
            // Of one that is over, only the last word is left.
            n.forget_call();
        }
        Op::CallMute => n.mute_call(value == "on"),
        Op::CallWindows => {
            let node = n.clone();
            let all = tokio::task::spawn_blocking(move || node.windows_to_share()).await?;
            let all = all.map_err(blind)?;
            let view = |(w, private): &(screen::Window, bool)| json!({"id": w.id, "app": w.app, "title": w.title, "private": private});
            return Ok(all.iter().map(view).collect());
        }
        Op::CallShare => {
            let pick: Pick = serde_json::from_str(&value)?;
            let node = n.clone();
            // Finding the window may wait for the system.
            let on = tokio::runtime::Handle::current();
            let shared = tokio::task::spawn_blocking(move || {
                let _on = on.enter();
                node.share_window(pick.window, pick.private)
            });
            shared.await?.map_err(blind)?;
        }
        Op::CallUnshare => n.stop_sharing(),
        // Pointing, and asking for the picture again. Nothing else is said
        // for the window.
        Op::CallPoint => match serde_json::from_str(&value)? {
            up @ (Up::Mark(_) | Up::Anew { .. }) => n.on_window(up),
            _ => anyhow::bail!("Only pointing works here"),
        },
        _ => n.set_page(None),
    }
    Ok(Value::Null)
}

/// The page where windows are drawn is open. It gets every message as bytes:
/// as words they would cost more than decoding them does.
#[tauri::command]
pub(crate) async fn look(
    d: State<'_, Desktop>,
    to: Channel<InvokeResponseBody>,
) -> Result<(), String> {
    let n = d.node.read().await.clone();
    if let Some(n) = n.filter(|n| n.call_changed().is_some()) {
        n.set_page(Some(Arc::new(move |bytes| {
            let _ = to.send(InvokeResponseBody::Raw(bytes));
        })));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_failure_is_a_sentence_with_something_to_do() {
        for why in [
            Blind::NotAllowed,
            Blind::Gone,
            Blind::Private,
            Blind::Failed,
        ] {
            let said = sentence(why);
            assert!(
                said.matches(". ").count() >= 1 && said.ends_with('.'),
                "{said}"
            );
        }
    }
    /// macOS ends an app that opens the microphone without saying why, and
    /// gives a signed one only silence without the entitlement.
    #[test]
    fn the_mac_is_told_why_bloop_listens() {
        let info = include_str!("../Info.plist");
        assert!(info.contains("NSMicrophoneUsageDescription"));
        let rights = include_str!("../Entitlements.plist");
        assert!(rights.contains("com.apple.security.device.audio-input"));
        let conf: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(
            conf["bundle"]["macOS"]["entitlements"],
            "Entitlements.plist"
        );
    }
}
