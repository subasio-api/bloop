//! The Tauri commands the webview calls. Each one hands straight to [`Native`]; the picker lives
//! here because it needs the app's dialog.

use std::path::PathBuf;
use std::sync::Arc;

use tauri::ipc::Response;
use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tokio::sync::oneshot;

use super::boost::{Boost, BoostOffer, BoostView};
use super::contacts::ContactEntry;
use super::home_relay::{HomeRelaySwitch, HomeRelayView};
use super::nearby::session::{LinkView, Nearby};
use super::save_commands::save_dir;
use super::save_folder::SaveFolder;
use super::shield::HideTor;
use super::capsule_launch::PendingCapsule;
use super::{Native, OfferView, capsule, folder_list, read};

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

/// Offers picked paths to `contact` (their identity key, hex) or to someone in the room who is
/// not a contact; see [`Native::offer_to`].
#[tauri::command]
pub async fn native_offer(native: State<'_, Native>, paths: Vec<String>, contact: Option<String>) -> Result<OfferView, String> {
    native.offer_to(paths, contact.as_deref()).await
}

/// Hands over the person's contacts (on start and after every change); see
/// [`Native::sync_contacts`].
#[tauri::command]
pub fn contacts_sync(native: State<'_, Native>, me: String, contacts: Vec<ContactEntry>) -> Result<(), String> {
    native.sync_contacts(&me, contacts)
}

/// This device's record for `contact`'s slot on `day`, sealed, for the webview to publish (with
/// `knock` while a 1-on-1 waits for them); `None` for someone who is not a contact. See
/// [`Native::seal_record`].
#[tauri::command]
pub fn rendezvous_seal(
    native: State<'_, Native>,
    contact: String,
    day: u32,
    published: u64,
    knock: Option<u64>,
) -> Result<Option<Vec<u8>>, String> {
    native.seal_record(&contact, day, published, knock)
}

/// "Always hide Tor use": read when Tor next starts.
#[tauri::command]
pub fn tor_hide_set(hide: State<'_, Arc<HideTor>>, on: bool) {
    hide.set(on);
}

/// Asks where to save a Capsule of the picked `paths` for `contact`, and makes it there; `None`
/// if the person cancels. See [`capsule::make`].
#[tauri::command]
pub async fn capsule_make<R: Runtime>(
    app: AppHandle<R>,
    native: State<'_, Native>,
    paths: Vec<String>,
    contact: String,
    name: String,
) -> Result<Option<capsule::MadeView>, String> {
    let paths = capsule::checked(native.picked(), paths)?;
    let (tx, rx) = oneshot::channel();
    let suggested = format!("{name}.{}", capsule::EXTENSION);
    app.dialog().file().add_filter("Bloop Capsule", &[capsule::EXTENSION]).set_file_name(suggested).save_file(move |path| {
        let _ = tx.send(path);
    });
    let Some(out) = rx.await.ok().flatten().and_then(|path| path.into_path().ok()) else { return Ok(None) };
    let contacts = native.contacts().clone();
    let made = tauri::async_runtime::spawn_blocking(move || capsule::make(&contacts, &paths, &contact, &out));
    made.await.map_err(|e| e.to_string())?.map(Some)
}

/// Asks for a `.beam` file and opens it into the download folder; `None` if the person cancels.
/// See [`capsule::open`].
#[tauri::command]
pub async fn capsule_open<R: Runtime>(
    app: AppHandle<R>,
    native: State<'_, Native>,
    save: State<'_, SaveFolder>,
) -> Result<Option<capsule::OpenedView>, String> {
    let folder = save_dir(&app, &save)?;
    let (tx, rx) = oneshot::channel();
    app.dialog().file().add_filter("Bloop Capsule", &[capsule::EXTENSION]).pick_file(move |path| {
        let _ = tx.send(path);
    });
    let Some(path) = rx.await.ok().flatten().and_then(|path| path.into_path().ok()) else { return Ok(None) };
    let contacts = native.contacts().clone();
    let opened = tauri::async_runtime::spawn_blocking(move || capsule::open(&contacts, &path, &folder));
    opened.await.map_err(|e| e.to_string())?.map(Some)
}

/// Opens the Capsule a double-click brought (see [`super::capsule_launch`]); `None` if none waits.
#[tauri::command]
pub async fn capsule_open_pending<R: Runtime>(
    app: AppHandle<R>,
    native: State<'_, Native>,
    save: State<'_, SaveFolder>,
    pending: State<'_, PendingCapsule>,
) -> Result<Option<capsule::OpenedView>, String> {
    let Some(path) = pending.take() else { return Ok(None) };
    let folder = save_dir(&app, &save)?;
    let contacts = native.contacts().clone();
    let opened = tauri::async_runtime::spawn_blocking(move || capsule::open(&contacts, &path, &folder));
    opened.await.map_err(|e| e.to_string())?.map(Some)
}

/// Takes back an offer nobody has come for; see [`Native::withdraw`].
#[tauri::command]
pub async fn native_withdraw(native: State<'_, Native>, id: String) -> Result<bool, String> {
    Ok(native.withdraw(&id).await)
}

/// Fetches an accepted offer from `contact` (or someone in the room who is not a contact) into
/// the download folder; see [`Native::accept_from`].
#[tauri::command]
pub async fn native_accept<R: Runtime>(
    app: AppHandle<R>,
    native: State<'_, Native>,
    save: State<'_, SaveFolder>,
    ticket: String,
    contact: Option<String>,
    into: Option<String>,
) -> Result<String, String> {
    let mut folder = save_dir(&app, &save)?;
    // A file from a sent folder keeps its folders (a path that could leave the download folder is refused).
    if let Some(into) = into {
        folder = folder_list::below(&folder, &into)?;
    }
    native.accept_from(&ticket, folder, contact.as_deref()).await
}

/// Pauses a receive, keeping what arrived; see [`Native::pause`].
#[tauri::command]
pub fn native_pause(native: State<'_, Native>, id: String) -> bool {
    native.pause(&id)
}

/// Resumes a paused receive; see [`Native::resume`].
#[tauri::command]
pub fn native_resume(native: State<'_, Native>, id: String) -> bool {
    native.resume(&id)
}

/// Cancels a send or a receive, leaving no partial file; see [`Native::cancel`].
#[tauri::command]
pub fn native_cancel(native: State<'_, Native>, id: String) -> bool {
    native.cancel(&id)
}

/// What a picked or dropped path is (a file's size, or a folder); see [`read::stat_picked`].
#[tauri::command]
pub async fn native_stat(native: State<'_, Native>, path: String) -> Result<read::PickedInfo, String> {
    read::stat_picked(native.picked(), &path)
}

/// The files inside a picked or dropped folder, now allowed like picked ones; see
/// [`folder_list::list_picked`].
#[tauri::command]
pub async fn native_list(native: State<'_, Native>, path: String) -> Result<Vec<folder_list::Listed>, String> {
    folder_list::list_picked(native.picked(), &path)
}

/// A picked file's BLAKE3 hash, for sending it the old way; see [`read::hash_file`].
#[tauri::command]
pub async fn native_hash(native: State<'_, Native>, path: String) -> Result<String, String> {
    let path = read::picked_file(native.picked(), &path)?;
    tauri::async_runtime::spawn_blocking(move || read::hash_path(&path)).await.map_err(|e| e.to_string())?
}

/// Turns the home relay on (it is off when the app starts); see [`HomeRelaySwitch::start`].
#[tauri::command]
pub async fn home_relay_start(relay: State<'_, HomeRelaySwitch>, native: State<'_, Native>) -> Result<HomeRelayView, String> {
    let view = relay.start().await?;
    // Trusted contacts found now are served at once (and again every so often, see `lib.rs`).
    native.admit_found().await;
    Ok(view)
}

/// Turns the home relay off, releasing the router's port; see [`HomeRelaySwitch::stop`].
#[tauri::command]
pub async fn home_relay_stop(relay: State<'_, HomeRelaySwitch>) -> Result<HomeRelayView, String> {
    relay.stop().await
}

/// Whether the home relay runs, and how.
#[tauri::command]
pub async fn home_relay_status(relay: State<'_, HomeRelaySwitch>) -> Result<HomeRelayView, String> {
    Ok(relay.status().await)
}

/// Runs the connection test (UDP, IPv6, NAT type, relays, Tor), keeps the answers in a file in the
/// app's folder (nowhere else) and returns them as text with no address in it.
#[tauri::command]
pub async fn connection_test<R: Runtime>(app: AppHandle<R>) -> Result<String, String> {
    let report = bloop_net::run_connection_test(&bloop_net::Targets::public()).await;
    if let Ok(dir) = app.path().app_data_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = report.save(&dir.join("connection-test.txt"));
    }
    Ok(report.text())
}

/// Hosts a Nearby link (off when the app starts): the access point and the join code; see
/// [`Nearby::host`].
#[tauri::command]
pub async fn nearby_start(nearby: State<'_, Arc<Nearby>>) -> Result<LinkView, String> {
    nearby.host().await
}

/// Joins the Nearby link in a scanned or pasted code; see [`Nearby::join`].
#[tauri::command]
pub async fn nearby_join(nearby: State<'_, Arc<Nearby>>, code: String) -> Result<LinkView, String> {
    nearby.join(&code).await
}

/// Ends the Nearby link: the access point goes down, or the old network comes back.
#[tauri::command]
pub async fn nearby_stop(nearby: State<'_, Arc<Nearby>>) -> Result<LinkView, String> {
    nearby.end().await
}

/// Whether a Nearby link is open, and how to join it.
#[tauri::command]
pub fn nearby_status(nearby: State<'_, Arc<Nearby>>) -> LinkView {
    nearby.view()
}

/// Offers picked paths to the linked device over the Nearby link; progress comes as for
/// [`native_offer`].
#[tauri::command]
pub async fn nearby_offer(native: State<'_, Native>, nearby: State<'_, Arc<Nearby>>, paths: Vec<String>) -> Result<OfferView, String> {
    let (outbox, link) = nearby.offer_parts().ok_or("no Nearby link")?;
    let (view, ticket) = native.offer_from(&outbox, paths)?;
    if let Err(e) = link.send_offer(&ticket).await {
        native.withdraw(&view.id).await;
        return Err(e.to_string());
    }
    Ok(view)
}

/// Fetches an accepted offer from the linked device into the download folder.
#[tauri::command]
pub async fn nearby_accept<R: Runtime>(
    app: AppHandle<R>,
    native: State<'_, Native>,
    nearby: State<'_, Arc<Nearby>>,
    save: State<'_, SaveFolder>,
    ticket: String,
) -> Result<String, String> {
    let folder = save_dir(&app, &save)?;
    let endpoint = nearby.endpoint().ok_or("no Nearby link")?;
    native.accept_on(endpoint, &ticket, folder)
}

/// Starts LAN Boost (the access point and the micro-app's server); see [`Boost::start`].
#[tauri::command]
pub async fn boost_start(boost: State<'_, Arc<Boost>>) -> Result<BoostView, String> {
    boost.start().await
}

/// Stops LAN Boost; unfinished uploads are deleted.
#[tauri::command]
pub async fn boost_stop(boost: State<'_, Arc<Boost>>) -> Result<BoostView, String> {
    boost.stop().await
}

#[tauri::command]
pub async fn boost_status(boost: State<'_, Arc<Boost>>) -> Result<BoostView, String> {
    Ok(boost.view().await)
}

/// Offers paths the person picked (only those) to the phone on the Boost page.
#[tauri::command]
pub async fn boost_offer(native: State<'_, Native>, boost: State<'_, Arc<Boost>>, paths: Vec<String>) -> Result<BoostOffer, String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    if paths.is_empty() || !paths.iter().all(|p| native.picked().contains(p)) {
        return Err("only picked files can be offered".into());
    }
    boost.offer(paths).await
}

/// One piece of a picked file, as raw bytes (an `ArrayBuffer` in the webview); see
/// [`read::read_piece`]. Async so the disk read stays off the window's thread.
#[tauri::command]
pub async fn native_read(native: State<'_, Native>, path: String, offset: u64, len: u64) -> Result<Response, String> {
    let path = read::picked_file(native.picked(), &path)?;
    tauri::async_runtime::spawn_blocking(move || read::read_path(&path, offset, len)).await.map_err(|e| e.to_string())?.map(Response::new)
}
