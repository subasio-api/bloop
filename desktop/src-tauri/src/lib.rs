pub mod autostart;
pub mod native;
pub mod tray;
pub mod tray_state;
pub mod webview_memory;

use std::sync::Arc;

use tauri::{DragDropEvent, Emitter, Manager, WindowEvent};

use bloop_net::{Admitted, IdentityKey, Vault};
use native::capsule_launch::{self, PendingCapsule};
use native::contacts::Contacts;
use native::home_relay::HomeRelaySwitch;
use native::shield::{self, HideTor};
use native::nearby::session::{self, Nearby, NearbyEmit};
use native::nearby::{self, NearbySwitch};
use native::boost::{Boost, server};
use native::save_commands::save_dir;
use native::save_folder::SaveFolder;
use native::{Listen, Native, commands, event};

/// How often Trusted contacts' records are read while the home relay runs.
const ADMIT_EVERY: std::time::Duration = std::time::Duration::from_secs(10 * 60);

pub fn run() {
    // First, before any plugin can use TLS: the updater would otherwise choose ring, and two
    // providers are compiled in. This one prefers the post-quantum key exchange.
    assert!(
        bloop_net::install_crypto_provider(),
        "a TLS provider was already chosen"
    );
    tauri::Builder::default()
        // Registered first (its docs say so): a second launch shows the first copy's window.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // A Capsule double-clicked while the app runs: the page opens it.
            if let Some(path) = capsule_launch::path_in(&args) {
                if let Some(pending) = app.try_state::<PendingCapsule>() {
                    pending.set(path);
                    let _ = app.emit(capsule_launch::EVENT, ());
                }
            }
            tray::show_main(app)
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![autostart::HIDDEN_ARG]),
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let handle = app.handle().clone();
            let emit: event::Emit = Arc::new(move |update| {
                let _ = handle.emit(event::EVENT, update);
            });
            let data = app.path().app_data_dir()?;
            // Contacts decide which endpoint deals with whom, and whom the home relay serves.
            let contacts = Arc::new(Contacts::new(Admitted::default()));
            let hide = Arc::new(HideTor::default());
            let shield = shield::over_tor(data.clone(), hide.clone());
            // Off until the person turns it on; on any free port, forwarded by the router.
            let admitted = contacts.admitted().clone();
            let relay = HomeRelaySwitch::new(Vault::open(&data), ([0, 0, 0, 0], 0).into(), true, admitted);
            let native = Native::new(Listen::Network, emit).with_shield(contacts.clone(), shield);
            app.manage(native.with_home(relay.at(), native::home::public_boards()));
            app.manage(relay);
            app.manage(hide);
            // Started by a double-clicked Capsule: it opens once the page has handed over contacts.
            let pending = PendingCapsule::default();
            if let Some(path) = capsule_launch::path_in(std::env::args()) {
                pending.set(path);
            }
            app.manage(pending);
            // Where received files go: the folder the person chose, else Downloads.
            app.manage(native::save_folder::SaveFolder::load(&data));
            // While the home relay runs, Trusted contacts' records are read again every so often
            // (their endpoints change daily), so it keeps serving them.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(ADMIT_EVERY).await;
                    handle.state::<Native>().admit_found().await;
                }
            });
            // Off until the person starts or joins one; dropped (so the access point goes down,
            // or the old network comes back) when the app quits.
            let handle = app.handle().clone();
            let emit: NearbyEmit = Arc::new(move |update| {
                let _ = handle.emit(session::EVENT, update);
            });
            let identity = Box::new(move || IdentityKey::load_or_create(&Vault::open(&data)).map_err(|e| e.to_string()));
            let switch = Arc::new(NearbySwitch::new(nearby::system_access_point()));
            let station = Box::new(nearby::station::system_station);
            app.manage(Nearby::new(switch.clone(), station, identity, Listen::Network, emit));
            // LAN Boost shares the access point with Nearby; off until the person starts it.
            app.manage(Arc::new(boost(app.handle(), switch)));
            autostart::apply_default(app.handle());
            tray::setup(app.handle())?;
            // Started by the login entry: sit in the tray; the window opens from there.
            if autostart::start_hidden(std::env::args()) {
                tray::hide_main(app.handle());
            } else {
                tray::show_main(app.handle());
            }
            Ok(())
        })
        // Files dropped on the window may be offered, like picked ones.
        .on_window_event(|window, event| {
            tray::on_window_event(window, event);
            if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
                window.state::<Native>().picked().allow(paths.iter().cloned());
            }
        })
        .invoke_handler(tauri::generate_handler![
            tray::tray_report,
            tray::tray_dnd,
            autostart::autostart_status,
            autostart::autostart_set,
            autostart::autostart_explained,
            commands::native_pick,
            commands::native_offer,
            commands::native_withdraw,
            commands::native_accept,
            commands::native_pause,
            commands::native_resume,
            commands::native_cancel,
            commands::native_stat,
            commands::native_list,
            commands::native_hash,
            commands::native_read,
            commands::contacts_sync,
            commands::rendezvous_seal,
            commands::tor_hide_set,
            commands::capsule_make,
            commands::capsule_open,
            commands::capsule_open_pending,
            commands::home_relay_start,
            commands::home_relay_stop,
            commands::home_relay_status,
            commands::connection_test,
            commands::nearby_start,
            commands::nearby_join,
            commands::nearby_stop,
            commands::nearby_status,
            commands::nearby_offer,
            commands::nearby_accept,
            commands::boost_start,
            commands::boost_stop,
            commands::boost_status,
            commands::boost_offer,
            native::save_commands::save_folder_get,
            native::save_commands::save_folder_choose,
            native::save_commands::save_folder_reset,
            native::save_commands::reveal_saved
        ])
        .run(tauri::generate_context!())
        .expect("error while running Bloop");
}

/// LAN Boost: serves the micro-app from the app's own bundle (`web/boost.html`, built into the
/// frontend) and saves uploads to the person's save folder.
fn boost(app: &tauri::AppHandle, switch: Arc<NearbySwitch>) -> Boost {
    let (assets_app, save_app, emit_app, nearby_app) = (app.clone(), app.clone(), app.clone(), app.clone());
    let assets: server::Assets = Arc::new(move |name| assets_app.asset_resolver().get(name.to_owned()).map(|asset| asset.bytes));
    let save_dir: server::SaveDir = Arc::new(move || save_dir(&save_app, &save_app.state::<SaveFolder>()));
    let emit: server::BoostEmit = Arc::new(move |update| {
        let _ = emit_app.emit(server::EVENT, update);
    });
    let in_use = Box::new(move || nearby_app.state::<Arc<Nearby>>().view().role == "hosting");
    Boost::new(switch, in_use, assets, save_dir, emit, Listen::Network)
}
