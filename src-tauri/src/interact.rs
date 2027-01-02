//! Bloop Interact in the app: calls, and a window shown in one. While the
//! switch is off none of this exists: no task, and nothing that could open the
//! microphone or look at the screen.
use crate::settings::Talking;
use crate::*;
use std::time::Instant;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use transfer_core::{
    call::State as Stand,
    show::{Blind, Up},
};

/// Make what there is of Interact fit the engine that just started.
pub(crate) fn follow(app: &AppHandle, n: &Arc<Node>) {
    let d = app.state::<Desktop>();
    let Some(mut changed) = n.call_changed() else {
        d.talking.stop_test();
        let _ = d.talking.hold_key(app, None);
        return;
    };
    // Both only say how; a call opens them.
    n.set_sound(Arc::new(d.talking.devices.clone()));
    let chosen = d.prefs.lock().unwrap().sound.clone();
    if let Err(e) = d.talking.follow(app, n, &chosen) {
        eprintln!("No key to talk with: {e:#}");
    }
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
            // Whole, because who speaks changes several times a second.
            let now = view(&n);
            drop(n);
            let _ = app.emit_to("main", "call", now);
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
    Some(json!({"now": n.call_now(), "room": n.room_now(), "rooms": n.rooms()}))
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
/// What is done with the voice room of a group. `group` is its key.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
enum InRoom {
    Join {
        group: String,
    },
    /// Out of the one there is, or away with why it ended.
    Leave,
    /// See who is inside.
    Look {
        group: String,
    },
}
/// What there is of talking whether somebody talks or not: the choice of
/// devices, the key, and a test of the microphone.
#[derive(Default)]
pub(crate) struct Talks {
    devices: sound::Devices,
    /// The key that is held to talk, as the system knows it.
    key: Mutex<Option<String>>,
    test: Mutex<Option<Test>>,
}
struct Test {
    table: Arc<voice::Table>,
    /// Closes the microphone and the speakers.
    _open: Box<dyn Send>,
    /// When the window last asked how loud it is.
    asked: Instant,
}
/// A window that is gone cannot end the test, so it ends without one.
const TEST: std::time::Duration = std::time::Duration::from_secs(3);
impl Talks {
    fn follow(&self, app: &AppHandle, n: &Node, chosen: &Talking) -> Result<()> {
        self.devices.choose(sound::Choice {
            mic: chosen.mic.clone(),
            speakers: chosen.speakers.clone(),
            raw: chosen.raw,
        });
        for (device, volume) in &chosen.volumes {
            n.volume_of(device, *volume);
        }
        let held = self.hold_key(app, chosen.key.as_deref());
        // Without its key nobody could talk at all.
        n.push_to_talk(chosen.key.is_some() && held.is_ok());
        held
    }
    fn hold_key(&self, app: &AppHandle, key: Option<&str>) -> Result<()> {
        let mut now = self.key.lock().unwrap();
        if now.as_deref() == key {
            return Ok(());
        }
        if let Some(old) = now.take() {
            let _ = app.global_shortcut().unregister(old.as_str());
        }
        let Some(key) = key else { return Ok(()) };
        app.global_shortcut().on_shortcut(key, |app, _, e| {
            let held = e.state() == ShortcutState::Pressed;
            // Never waited for: while the engine changes nobody talks.
            if let Ok(node) = app.state::<Desktop>().node.try_read()
                && let Some(n) = &*node
            {
                n.talk_key(held);
            }
        })?;
        *now = Some(key.to_owned());
        Ok(())
    }
    fn stop_test(&self) {
        // Closing a device may take a moment.
        let test = self.test.lock().unwrap().take();
        if test.is_some() {
            std::thread::spawn(move || drop(test));
        }
    }
    /// The person hears themselves, a moment later, as others would.
    fn begin_test(&self) -> Result<()> {
        let back: Arc<std::sync::OnceLock<Weak<voice::Voice>>> = Arc::default();
        let to = back.clone();
        let send = move |n, opus: &[u8]| {
            if let Some(voice) = to.get().and_then(Weak::upgrade) {
                voice.take(n, opus);
            }
        };
        let voice = voice::Voice::new(voice::Lane::Quick, Box::new(send))
            .map_err(|_| anyhow::anyhow!("The microphone can’t be tested."))?;
        let _ = back.set(Arc::downgrade(&voice));
        let table = voice::Table::new();
        table.sit("", voice, false, 1.);
        let open = voice::Sound::open(&self.devices, table.clone()).map_err(|_| {
            anyhow::anyhow!(
                "Bloop can’t use the speakers. Check the sound settings of this computer."
            )
        })?;
        *self.test.lock().unwrap() = Some(Test {
            table,
            _open: open,
            asked: Instant::now(),
        });
        Ok(())
    }
}
/// What the window asks about sound.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
enum Asks {
    /// Which devices there are.
    Look,
    /// All of these are chosen from now on.
    Choose {
        mic: Option<String>,
        speakers: Option<String>,
        #[serde(default)]
        raw: bool,
        key: Option<String>,
    },
    /// The devices of one person.
    Volume {
        devices: Vec<String>,
        volume: f32,
    },
    Test {
        on: bool,
    },
    /// How loud the microphone is, in a call or in a test.
    Level,
}
/// A key alone would be gone for every other program, so it needs another one
/// held with it, unless nobody types with it.
fn may_hold(key: &str) -> bool {
    let last = key.rsplit('+').next().unwrap_or_default();
    let special = last
        .strip_prefix('F')
        .is_some_and(|n| n.parse::<u8>().is_ok());
    !last.is_empty() && key.len() < 60 && (special || key.contains('+'))
}
pub(crate) async fn sound(
    app: &AppHandle,
    d: &Desktop,
    n: &Arc<Node>,
    value: &str,
) -> Result<Value> {
    anyhow::ensure!(n.call_changed().is_some(), "Calls are off.");
    match serde_json::from_str(value)? {
        Asks::Look => {
            let (mics, speakers) = tokio::task::spawn_blocking(sound::list).await?;
            let named = |all: Vec<sound::Named>| -> Value {
                (all.iter().map(|x| json!({"id": x.id, "name": x.name}))).collect()
            };
            return Ok(json!({"mics": named(mics), "speakers": named(speakers)}));
        }
        Asks::Choose {
            mic,
            speakers,
            raw,
            key,
        } => {
            anyhow::ensure!(
                key.as_deref().is_none_or(may_hold),
                "Choose a key like F8, or one together with Ctrl, Alt or Shift."
            );
            let _guard = d.mutations.lock().await;
            let mut p = d.prefs.lock().unwrap().clone();
            let volumes = std::mem::take(&mut p.sound.volumes);
            p.sound = Talking {
                mic,
                speakers,
                raw,
                key,
                volumes,
            };
            if d.talking.follow(app, n, &p.sound).is_err() {
                let before = d.prefs.lock().unwrap().sound.clone();
                let _ = d.talking.follow(app, n, &before);
                anyhow::bail!("Another program uses that key. Choose another one.");
            }
            p.persist()?;
            *d.prefs.lock().unwrap() = p;
        }
        Asks::Volume { devices, volume } => {
            anyhow::ensure!((0. ..=2.).contains(&volume), "Choose from 0 to 200 %.");
            let _guard = d.mutations.lock().await;
            let mut p = d.prefs.lock().unwrap().clone();
            for device in devices {
                device.parse::<EndpointId>()?;
                n.volume_of(&device, volume);
                if volume == 1. {
                    p.sound.volumes.remove(&device);
                } else {
                    p.sound.volumes.insert(device, volume);
                }
            }
            p.persist()?;
            *d.prefs.lock().unwrap() = p;
        }
        Asks::Test { on: false } => d.talking.stop_test(),
        Asks::Test { on: true } => {
            anyhow::ensure!(n.mic_level().is_none(), "End the call first.");
            d.talking.stop_test();
            let (app, node) = (app.clone(), Arc::downgrade(n));
            let begun = app.clone();
            tokio::task::spawn_blocking(move || begun.state::<Desktop>().talking.begin_test())
                .await??;
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(TEST / 3).await;
                    let talking = &app.state::<Desktop>().talking;
                    let asked = talking.test.lock().unwrap().as_ref().map(|t| t.asked);
                    let Some(asked) = asked else { return };
                    // A call needs the microphone more.
                    let called = node.upgrade().is_none_or(|n| n.mic_level().is_some());
                    if called || asked.elapsed() > TEST {
                        return talking.stop_test();
                    }
                }
            });
        }
        Asks::Level => {
            let tested = d.talking.test.lock().unwrap().as_mut().map(|t| {
                t.asked = Instant::now();
                (t.table.level(), t.table.mic())
            });
            let level = tested.or_else(|| Some((n.mic_level()?, true)));
            return Ok(level.map_or(
                Value::Null,
                |(level, mic)| json!({"level": level, "mic": mic}),
            ));
        }
    }
    Ok(Value::Null)
}
#[derive(Deserialize)]
struct Pick {
    window: u32,
    /// It is private at first, and the person chose it all the same.
    #[serde(default)]
    private: bool,
}
pub(crate) async fn run(d: &Desktop, n: &Arc<Node>, op: Op, value: String) -> Result<Value> {
    anyhow::ensure!(n.call_changed().is_some(), "Calls are off.");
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
        Op::CallDeafen => n.deafen_call(value == "on"),
        Op::Room => match serde_json::from_str(&value)? {
            InRoom::Join { group } => n.join_room(&group).await?,
            InRoom::Leave => {
                n.leave_room();
                n.forget_call();
            }
            InRoom::Look { group } => n.look_in_room(&group).await?,
        },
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
    #[test]
    fn a_key_to_talk_with_is_not_one_that_people_type_with() {
        for key in ["F8", "F13", "Alt+Backquote", "Control+Shift+Space"] {
            assert!(may_hold(key), "{key}");
        }
        for key in ["", "KeyA", "Space", "Control+", "F", "Fn"] {
            assert!(!may_hold(key), "{key}");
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
