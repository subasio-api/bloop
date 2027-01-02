//! Bloop Reach in the app: its switch, the ways to stop it, and the sign that
//! something is allowed. While the switch is off none of this exists: no menu
//! item, no shortcut, no task.
use crate::*;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{menu::MenuItem, tray::TrayIcon};
use transfer_core::reach::{May, Overview, Reach};

/// What the app made for Reach while it is on. Both outlive a restart of the
/// network, so moving to another relay ends nothing.
pub(crate) struct On {
    item: MenuItem<tauri::Wry>,
    /// Whether the system let Bloop have the shortcut.
    shortcut: bool,
    /// The record was changed by somebody, and the person was not asked yet.
    damaged: AtomicBool,
    watching: tauri::async_runtime::JoinHandle<()>,
}
/// The app's own tray icon and its menu, to change while something is allowed.
pub(crate) struct Tray {
    pub(crate) icon: TrayIcon,
    pub(crate) menu: tauri::menu::Menu<tauri::Wry>,
    /// To draw the sign on. The Mac shows words beside the icon instead.
    #[cfg(not(target_os = "macos"))]
    pub(crate) pixels: Vec<u8>,
}

pub(crate) const STOP: &str = "reach-stop";
/// How an agent starts Bloop: as nothing but the way to the one that runs.
pub(crate) const PILOT: &str = "--pilot";
pub(crate) fn carry() -> i32 {
    let done = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(anyhow::Error::from)
        .and_then(|runtime| {
            let (from, to) = (tokio::io::stdin(), tokio::io::stdout());
            let done = runtime.block_on(transfer_core::reach::pilot::carry(&home(), from, to));
            // Reading may still wait for an agent that says nothing more.
            runtime.shutdown_background();
            done
        });
    match done {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
const KEYS: (&str, &str) = if cfg!(target_os = "macos") {
    ("Control+Alt+Super+K", "⌃⌥⌘K")
} else {
    ("Control+Alt+Shift+K", "Ctrl + Alt + Shift + K")
};

/// Make what there is of Reach fit the engine that just started.
pub(crate) fn follow(app: &AppHandle, d: &Desktop, n: &Arc<Node>) {
    if !n.modules().on(Module::Reach) {
        return off(app, d);
    }
    let reach = d.reach.or_begin(|| begin(app, n));
    n.set_reach(reach);
    // What was allowed until the person says otherwise. Reads the disk.
    let n = n.clone();
    tauri::async_runtime::spawn_blocking(move || n.restore_reach());
}
fn begin(app: &AppHandle, n: &Node) -> (Arc<Reach>, On) {
    let reach = Reach::new(&n.endpoint.id(), home(), windows_known().then_some(windows));
    // Only how: the screen, mouse and keyboard are used under a lease alone.
    if let (Some(eyes), Some(hands)) = (screen::eyes(), screen::hands()) {
        reach.set_glass(eyes, hands);
    }
    if let Some(reader) = screen::tree::reader() {
        reach.set_reader(reader);
    }
    if let Some(stage) = glass::stage() {
        reach.set_stage(stage);
    }
    let item = MenuItem::with_id(app, STOP, "Stop Reach now", true, None::<&str>)
        .expect("a menu item can be made");
    if let Some(tray) = app.try_state::<Tray>() {
        // Above "Quit Bloop".
        let _ = tray.menu.insert(&item, 3);
    }
    let shortcut = (app.global_shortcut()).on_shortcut(KEYS.0, |app, _, e| {
        if e.state() == ShortcutState::Pressed {
            stop_now(app);
        }
    });
    if let Err(e) = &shortcut {
        eprintln!("No shortcut to stop Reach: {e}");
    }
    let watching = tauri::async_runtime::spawn(watch(app.clone(), reach.clone()));
    let on = On {
        item,
        shortcut: shortcut.is_ok(),
        damaged: AtomicBool::new(false),
        watching,
    };
    (reach, on)
}
/// Ends everything and takes every trace away. Never asks and never waits for
/// the network. Refusing begins at once, whatever the disk is doing.
pub(crate) fn off(app: &AppHandle, d: &Desktop) {
    let Some(on) = d.reach.end() else {
        return;
    };
    on.watching.abort();
    app.state::<glass::Seeing>().end_all();
    if on.shortcut {
        let _ = app.global_shortcut().unregister(KEYS.0);
    }
    if let Some(tray) = app.try_state::<Tray>() {
        let _ = tray.menu.remove(&on.item);
    }
    sign(app, None);
    let _ = app.emit_to("main", "reach", ());
}
/// The shortcut and the menu item. On a thread of its own, so that nothing
/// else that is busy can delay it.
pub(crate) fn stop_now(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        app.state::<glass::Seeing>().end_all();
        if !app.state::<Desktop>().reach.stop() {
            return;
        }
        let _ = (app.notification().builder())
            .title("Reach stopped")
            .body("Everything it ran was ended. Your devices are allowed nothing until you allow it again.")
            .show();
    });
}
/// Before Bloop ends: a program that was started must not stay behind.
pub(crate) fn before_quit(app: &AppHandle) {
    let d = app.state::<Desktop>();
    d.reach.stop_and_wait(std::time::Duration::from_secs(3));
}

/// Keeps the window, the tray icon and the notices in step.
async fn watch(app: AppHandle, reach: Arc<Reach>) {
    let mut changed = reach.changed();
    let mut asked: Vec<String> = vec![];
    let mut used: Option<String> = None;
    loop {
        changed.borrow_and_update();
        let look = reach.clone();
        let Ok(now) = tokio::task::spawn_blocking(move || look.overview()).await else {
            return;
        };
        let live = live(&app, &now);
        let on = live.is_some();
        sign(&app, live);
        let offers: Vec<String> = (now.devices.iter())
            .filter_map(|x| Some(x.offer.as_ref()?.id.clone()))
            .collect();
        for x in &now.devices {
            let new = (x.offer.as_ref()).is_some_and(|o| !asked.contains(&o.id));
            let looking =
                (app.get_webview_window("main")).is_some_and(|w| w.is_focused().unwrap_or(false));
            if new && !looking {
                let who = who(&app, &Weak::new(), &x.key);
                let _ = (app.notification().builder())
                    .title(format!("{who} wants to say yes for you here"))
                    .body("Open Bloop to allow it.")
                    .show();
            }
        }
        // Whoever sits here has to know, also when Bloop's window is closed.
        let uses = (now.devices.iter().find(|x| x.uses)).map(|x| x.key.clone());
        if let Some(key) = uses.as_ref().filter(|_| uses != used) {
            let who = who(&app, &Weak::new(), key);
            let place = &app.state::<Desktop>().reach;
            // Another program can have the shortcut.
            let how = match place.view(|on| on.shortcut) {
                Some((_, true)) => format!("Move the mouse to take over. {} ends it.", KEYS.1),
                _ => "Move the mouse to take over. Stop Reach now, in Bloop's menu beside the clock, ends it.".into(),
            };
            let _ = (app.notification().builder())
                .title(format!("{who} sees and uses this whole computer now"))
                .body(how)
                .show();
        }
        used = uses;
        asked = offers;
        let _ = app.emit_to("main", "reach", ());
        // It locks itself after a while, which nobody tells.
        let next = std::time::Duration::from_secs(if on { 30 } else { 24 * 3600 });
        if let Ok(Err(_)) = tokio::time::timeout(next, changed.changed()).await {
            return;
        }
        // Many at once are one look.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}
fn live(app: &AppHandle, now: &Overview) -> Option<String> {
    if let Some(x) = now.devices.iter().find(|x| x.uses) {
        let who = who(app, &Weak::new(), &x.key);
        return Some(format!("{who} sees and uses this whole computer now"));
    }
    let names: Vec<String> = (now.live())
        .map(|x| who(app, &Weak::new(), &x.key))
        .collect();
    (!names.is_empty()).then(|| format!("Reach is live: {}", names.join(", ")))
}
/// The sign beside the clock that a device can do something here now. It stays as
/// long as one can, also while the window is closed.
fn sign(app: &AppHandle, live: Option<String>) {
    let Some(tray) = app.try_state::<Tray>() else {
        return;
    };
    let _ = tray.icon.set_tooltip(live.as_deref().or(Some("Bloop")));
    #[cfg(target_os = "macos")]
    let _ = tray.icon.set_title(live.as_ref().map(|_| "● Reach"));
    #[cfg(not(target_os = "macos"))]
    {
        let mut pixels = tray.pixels.clone();
        if live.is_some() {
            dot(&mut pixels);
        }
        let _ = (tray.icon).set_icon(Some(tauri::image::Image::new_owned(pixels, 64, 64)));
    }
}
/// A red dot in the corner of a 64 by 64 picture.
#[cfg(any(test, not(target_os = "macos")))]
fn dot(pixels: &mut [u8]) {
    for (i, px) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % 64) as i32 - 47, (i / 64) as i32 - 47);
        if x * x + y * y <= 15 * 15 {
            px.copy_from_slice(&[229, 72, 77, 255]);
        }
    }
}

/// What the window shows, or nothing while Reach is off.
pub(crate) fn view(d: &Desktop) -> Option<Value> {
    let look = |on: &On| (on.shortcut, on.damaged.load(Ordering::Relaxed));
    let (now, (shortcut, damaged)) = d.reach.view(look)?;
    let mut view = json!(now);
    view["shortcut"] = json!(shortcut.then_some(KEYS.1));
    view["damaged"] = json!(damaged);
    view["sees"] = json!(glass::SEES);
    if view["agent"].is_object() {
        // What an agent has to start. Shown to copy.
        view["agent"]["program"] = json!(std::env::current_exe().ok());
    }
    Some(view)
}

#[derive(Deserialize)]
struct Ask {
    id: String,
    /// `all`, or for an agent `run` with a folder.
    #[serde(default)]
    may: String,
    #[serde(default)]
    folder: Option<PathBuf>,
    #[serde(default)]
    minutes: u64,
    /// The key the person was asked about, and what they said.
    #[serde(default)]
    key: String,
    #[serde(default)]
    yes: bool,
}
/// What the person here says about an agent: `allow`, `end`, `pause`, `resume`.
#[derive(Deserialize)]
struct AskAgent {
    #[serde(rename = "do")]
    what: String,
    #[serde(default)]
    id: String,
}
async fn agent(n: &Node, reach: Arc<Reach>, ask: AskAgent) -> Result<()> {
    match ask.what.as_str() {
        "allow" => {
            anyhow::ensure!(
                n.people.lock().unwrap().own(&ask.id),
                "Reach is only for your own devices. Mark this one as yours first."
            );
            let done = tokio::task::spawn_blocking(move || reach.allow_agent(&ask.id)).await?;
            done.map_err(|e| {
                eprintln!("No agent was allowed: {e:#}");
                anyhow::anyhow!(
                    "Your phone can’t approve for an agent yet. Allow it to run commands and set up approving there, then try again."
                )
            })
        }
        "end" => Ok(tokio::task::spawn_blocking(move || reach.end_agent()).await?),
        "pause" | "resume" => {
            let on = ask.what == "pause";
            Ok(tokio::task::spawn_blocking(move || reach.pause_agent(on)).await?)
        }
        _ => anyhow::bail!("Choose what the agent may do"),
    }
}
pub(crate) async fn run(d: &Desktop, n: &Arc<Node>, op: Op, value: String) -> Result<()> {
    let reach = d.reach.reach().context("Reach is off.")?;
    match op {
        Op::ReachStop => tokio::task::spawn_blocking(move || reach.stop()).await?,
        Op::ReachRecord => {
            tokio::task::spawn_blocking(move || reach.new_record())
                .await?
                .context(
                    "A new record could not be started. Free some disk space, then try again",
                )?;
            mark(d, false);
        }
        Op::ReachRunStop => {
            // It may have ended by itself just now.
            let _ = reach.stop_run(&value);
        }
        Op::ReachEnd => tokio::task::spawn_blocking(move || reach.end(&value)).await??,
        Op::ReachScreen => {
            let ask: Ask = serde_json::from_str(&value)?;
            let computer = {
                let people = n.people.lock().unwrap();
                let kind = people.device(&ask.id).map(|(_, x)| x.kind);
                people.own(&ask.id) && kind == Some(transfer_core::people::Kind::Computer)
            };
            anyhow::ensure!(
                computer || !ask.yes,
                "The whole screen is only for your own computers."
            );
            let done = tokio::task::spawn_blocking(move || reach.allow_screen(&ask.id, ask.yes));
            done.await?.map_err(|e| {
                eprintln!("The whole screen was not allowed: {e:#}");
                anyhow::anyhow!(
                    "That could not be saved. Allow this computer again, then try once more."
                )
            })?;
        }
        Op::ReachAgent => agent(n, reach, serde_json::from_str(&value)?).await?,
        Op::ReachAnswer => {
            let ask: Ask = serde_json::from_str(&value)?;
            let done =
                tokio::task::spawn_blocking(move || reach.answer_offer(&ask.id, &ask.key, ask.yes));
            (done.await?).map_err(|_| {
                anyhow::anyhow!("That request is over. Open Reach on that device again.")
            })?;
        }
        _ => {
            let ask: Ask = serde_json::from_str(&value)?;
            anyhow::ensure!(
                n.people.lock().unwrap().own(&ask.id),
                "Reach is only for your own devices. Mark this one as yours first."
            );
            let may = match (ask.may.as_str(), ask.folder) {
                ("all", None) => May::All,
                ("run", Some(folder)) => May::Run(folder),
                _ => anyhow::bail!("Choose what to allow"),
            };
            let folder = matches!(may, May::Run(_));
            let lasts = std::time::Duration::from_secs(ask.minutes.saturating_mul(60));
            let allow = reach.clone();
            let done = tokio::task::spawn_blocking(move || allow.allow(&ask.id, may, lasts));
            if let Err(e) = done.await? {
                eprintln!("Not allowed: {e:#}");
                anyhow::ensure!(
                    !Reach::was_stopped(&e),
                    "Reach was stopped just now. Allow it again if you still want to."
                );
                let damaged = tokio::task::spawn_blocking(move || reach.record_damaged()).await?;
                mark(d, damaged);
                anyhow::ensure!(
                    !damaged,
                    "Reach’s record on this computer was changed or damaged. Start a new record to go on."
                );
                anyhow::ensure!(
                    !folder,
                    "That folder can’t be used. Choose a folder with one project in it."
                );
                anyhow::bail!("Reach can’t keep its record. Free some disk space, then try again.");
            }
            mark(d, false);
        }
    }
    Ok(())
}
fn mark(d: &Desktop, damaged: bool) {
    (d.reach).with(|on| on.damaged.store(damaged, Ordering::Relaxed));
}

/// Whether this system says which programs have windows.
const fn windows_known() -> bool {
    cfg!(any(target_os = "macos", windows))
}
/// The programs with a window on the screen, the front one first. Only whose
/// they are: neither what they are called nor what they show.
#[cfg(target_os = "macos")]
fn windows() -> Vec<u32> {
    use std::ffi::{c_long, c_void};
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        static kCGWindowOwnerPID: *const c_void;
        static kCGWindowLayer: *const c_void;
        fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFArrayGetCount(array: *const c_void) -> c_long;
        fn CFArrayGetValueAtIndex(array: *const c_void, at: c_long) -> *const c_void;
        fn CFDictionaryGetValue(all: *const c_void, key: *const c_void) -> *const c_void;
        fn CFNumberGetValue(number: *const c_void, kind: c_long, to: *mut c_void) -> u8;
        fn CFRelease(what: *const c_void);
    }
    /// On the screen, without the desktop itself.
    const SHOWN: u32 = 1 | 1 << 4;
    const INT32: c_long = 3;
    let mut found = vec![];
    // SAFETY: the list is ours until released below, and is only read in between.
    // Its entries are dictionaries with these two keys, both numbers.
    unsafe {
        let all = CGWindowListCopyWindowInfo(SHOWN, 0);
        if all.is_null() {
            return found;
        }
        let number = |window, key| {
            let (value, mut n) = (CFDictionaryGetValue(window, key), 0i32);
            let read = !value.is_null() && CFNumberGetValue(value, INT32, (&raw mut n).cast()) != 0;
            read.then_some(n)
        };
        for i in 0..CFArrayGetCount(all) {
            let window = CFArrayGetValueAtIndex(all, i);
            // Others are menus, the clock and the like.
            if number(window, kCGWindowLayer) == Some(0)
                && let Some(pid) = number(window, kCGWindowOwnerPID)
            {
                found.push(pid as u32);
            }
        }
        CFRelease(all);
    }
    found
}
#[cfg(windows)]
fn windows() -> Vec<u32> {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(each: extern "system" fn(*mut c_void, isize) -> i32, to: isize) -> i32;
        fn IsWindowVisible(window: *mut c_void) -> i32;
        fn GetWindowTextLengthW(window: *mut c_void) -> i32;
        fn GetWindowThreadProcessId(window: *mut c_void, pid: *mut u32) -> u32;
    }
    extern "system" fn each(window: *mut c_void, to: isize) -> i32 {
        // SAFETY: `to` is the list below, which outlives the call that uses it
        // on this same thread. The window is the system's own handle.
        unsafe {
            // Windows without any title are helpers nobody sees.
            if IsWindowVisible(window) != 0 && GetWindowTextLengthW(window) > 0 {
                let mut pid = 0;
                GetWindowThreadProcessId(window, &mut pid);
                (*(to as *mut Vec<u32>)).push(pid);
            }
        }
        1
    }
    let mut found: Vec<u32> = vec![];
    // SAFETY: see above.
    unsafe { EnumWindows(each, (&raw mut found) as isize) };
    found
}
#[cfg(not(any(target_os = "macos", windows)))]
fn windows() -> Vec<u32> {
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_is_a_dot_in_the_corner() {
        let mut pixels = vec![0; 64 * 64 * 4];
        dot(&mut pixels);
        let at = |x: usize, y: usize| pixels[(y * 64 + x) * 4 + 3];
        assert_eq!((at(47, 47), at(0, 0), at(30, 47)), (255, 0, 0));
    }

    /// Where nobody is logged in there are no windows, which is no failure.
    #[test]
    fn windows_belong_to_programs() {
        assert!(windows().iter().all(|pid| *pid > 0));
    }
}
