//! The conversation with a computer in Bloop Reach, for the window: this computer
//! itself, or another one of the person's. The page speaks the same words to both.
use crate::*;
use std::{
    collections::HashMap,
    sync::atomic::{AtomicU32, Ordering},
};
use tauri::ipc::{Channel, InvokeResponseBody};
use tokio::sync::{mpsc, oneshot};
use transfer_core::{EndpointAddr, reach::Reach, show::Up};

/// What the page listens to now, by the number it gave it.
#[derive(Default)]
pub(crate) struct Open {
    ends: Mutex<HashMap<u32, (u32, oneshot::Sender<()>)>>,
    windows: Mutex<HashMap<u32, mpsc::Sender<Up>>>,
    next: AtomicU32,
}
/// Ready once the page wants no more of this.
struct Until<'a> {
    open: &'a Open,
    id: u32,
    mine: u32,
    left: oneshot::Receiver<()>,
}
impl Open {
    fn begin(&self, id: u32) -> Until<'_> {
        let (end, left) = oneshot::channel();
        let mine = self.next.fetch_add(1, Ordering::Relaxed);
        self.ends.lock().unwrap().insert(id, (mine, end));
        Until {
            open: self,
            id,
            mine,
            left,
        }
    }
    fn leave(&self, id: u32) {
        self.ends.lock().unwrap().remove(&id);
        self.windows.lock().unwrap().remove(&id);
    }
    /// The page is new: nobody listens to what the last one asked.
    fn leave_all(&self) {
        self.ends.lock().unwrap().clear();
        self.windows.lock().unwrap().clear();
    }
}
impl Drop for Until<'_> {
    fn drop(&mut self) {
        let mut ends = self.open.ends.lock().unwrap_or_else(|e| e.into_inner());
        if ends.get(&self.id).is_some_and(|(n, _)| *n == self.mine) {
            ends.remove(&self.id);
        }
    }
}

async fn node(d: &Desktop) -> Result<Arc<Node>, String> {
    let n = d.node.read().await.clone();
    n.ok_or_else(|| "away".to_owned())
}
fn to(d: &Desktop, n: &Node, id: &str) -> Result<EndpointAddr, String> {
    commands::transfer::address(d, n, id).map_err(|_| "away".to_owned())
}
/// The engine, and the way to another computer.
pub(crate) async fn found(d: &Desktop, id: &str) -> Result<(Arc<Node>, EndpointAddr), String> {
    let n = node(d).await?;
    let to = to(d, &n, id)?;
    Ok((n, to))
}
async fn here(reach: Arc<Reach>, ask: Value, on: &Channel<Value>) -> &'static str {
    if ask["ask"] != "events" {
        let answer = tokio::task::spawn_blocking(move || reach.ask_here(ask)).await;
        let Ok(answer) = answer else { return "away" };
        let _ = on.send(json!(answer));
        return "done";
    }
    let book = ask["book"].as_str().unwrap_or("").to_owned();
    let after = ask["after"].as_u64().unwrap_or(0);
    let (tell, mut told) = mpsc::channel(8);
    let pass = async {
        while let Some(answer) = told.recv().await {
            if on.send(json!(answer)).is_err() {
                return;
            }
        }
    };
    tokio::select! {
        _ = reach.tell_here(book, after, tell) => {}
        () = pass => {}
    }
    "away"
}
/// Ask a computer: this one if `id` is empty. Tells how it ended: `done`, `away`, or
/// `off`. `stream` is a number of the page's own, to end it with [`reach_leave`].
#[tauri::command]
pub(crate) async fn reach_ask(
    d: State<'_, Desktop>,
    open: State<'_, Open>,
    id: String,
    ask: Value,
    stream: u32,
    on: Channel<Value>,
) -> Result<&'static str, String> {
    let mut until = open.begin(stream);
    let asked = async {
        if id.is_empty() {
            return match d.reach.reach() {
                Some(reach) => here(reach, ask, &on).await,
                None => "off",
            };
        }
        let Ok(n) = node(&d).await else { return "away" };
        let Ok(to) = to(&d, &n, &id) else {
            return "away";
        };
        let ongoing = ["hello", "look", "events"].contains(&ask["ask"].as_str().unwrap_or(""));
        let on = |answer| on.send(answer).is_ok() && ongoing;
        n.ask_far(&to, &ask, on).await.word()
    };
    Ok(tokio::select! {
        how = asked => how,
        _ = &mut until.left => "done",
    })
}
#[tauri::command]
pub(crate) fn reach_leave(open: State<'_, Open>, stream: Option<u32>) {
    match stream {
        Some(id) => open.leave(id),
        None => open.leave_all(),
    }
}
/// Hang up on a computer.
#[tauri::command]
pub(crate) async fn reach_end(d: State<'_, Desktop>, id: String) -> Result<(), String> {
    if let (Ok(n), Ok(id)) = (node(&d).await, id.parse()) {
        n.leave_far(&id);
    }
    Ok(())
}
/// The key this computer says yes with, to offer to another one.
#[tauri::command]
pub(crate) async fn reach_key(d: State<'_, Desktop>) -> Result<Value, String> {
    let n = node(&d).await?;
    let key = tokio::task::spawn_blocking(move || n.far_key()).await;
    match key {
        Ok(Ok(key)) => Ok(json!(key)),
        _ => Err("This computer can’t keep a key. Free some disk space, then try again.".into()),
    }
}
/// Says yes to a card of another computer, once the system here made sure that it is
/// the person.
#[tauri::command]
pub(crate) async fn reach_sign(
    app: AppHandle,
    d: State<'_, Desktop>,
    id: String,
    card: Value,
) -> Result<Value, String> {
    const CHANGED: &str = "The command changed on the way. Review it again.";
    let n = node(&d).await?;
    let to = id.parse().map_err(|_| CHANGED.to_owned())?;
    let name = who(&app, &Arc::downgrade(&n), &id);
    let what = match card["opens"].as_str() {
        Some("terminal") => format!("open a terminal on {name}"),
        Some(_) => format!("unlock {name}"),
        None => format!("run the command you just saw on {name}"),
    };
    #[cfg(windows)]
    let window = (app.get_webview_window("main"))
        .and_then(|w| w.hwnd().ok())
        .map_or(0, |h| h.0 as isize);
    #[cfg(not(windows))]
    let window = 0;
    let sign = move || {
        person::is_here(&what, window)?;
        n.sign_far(&to, &card).map_err(|_| CHANGED.to_owned())
    };
    (tokio::task::spawn_blocking(sign).await).map_err(|_| CHANGED.to_owned())?
}
/// See a window of another computer. The error is the reason it gave.
#[tauri::command]
pub(crate) async fn reach_glass(
    d: State<'_, Desktop>,
    open: State<'_, Open>,
    id: String,
    lease: String,
    window: u32,
    stream: u32,
    on: Channel<InvokeResponseBody>,
) -> Result<(), String> {
    let n = node(&d).await?;
    let to = to(&d, &n, &id)?;
    let (say, ups) = mpsc::channel(64);
    let page = move |bytes| {
        let _ = on.send(InvokeResponseBody::Raw(bytes));
    };
    n.glass_far(&to, &lease, window, ups, page).await?;
    open.windows.lock().unwrap().insert(stream, say);
    Ok(())
}
#[tauri::command]
pub(crate) async fn reach_touch(
    open: State<'_, Open>,
    stream: u32,
    up: Value,
) -> Result<(), String> {
    let say = open.windows.lock().unwrap().get(&stream).cloned();
    if let (Some(say), Ok(up)) = (say, serde_json::from_value(up)) {
        let _ = say.send(up).await;
    }
    Ok(())
}
