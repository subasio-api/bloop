pub mod bluetooth;
pub mod native;

use std::sync::Arc;

use tauri::{DragDropEvent, Emitter, Manager, WindowEvent};

use bloop_net::Vault;
use native::home_relay::HomeRelaySwitch;
use native::nearby::{self, NearbySwitch};
use native::{Listen, Native, commands, event};

pub fn run() {
    // First, before any plugin can use TLS: the updater would otherwise choose ring, and two
    // providers are compiled in. This one prefers the post-quantum key exchange.
    assert!(
        bloop_net::install_crypto_provider(),
        "a TLS provider was already chosen"
    );
    tauri::Builder::default()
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
            app.manage(Native::new(Listen::Network, emit));
            // Off until the person turns it on; on any free port, forwarded by the router.
            let vault = Vault::open(&app.path().app_data_dir()?);
            app.manage(HomeRelaySwitch::new(vault, ([0, 0, 0, 0], 0).into(), true));
            // Off until the person starts it; dropped (and so taken down) when the app quits.
            app.manage(Arc::new(NearbySwitch::new(nearby::system_access_point())));
            Ok(())
        })
        // Files dropped on the window may be offered, like picked ones.
        .on_window_event(|window, event| {
            if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
                window.state::<Native>().picked().allow(paths.iter().cloned());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::native_pick,
            commands::native_offer,
            commands::native_withdraw,
            commands::native_accept,
            commands::native_pause,
            commands::native_resume,
            commands::native_cancel,
            commands::native_hash,
            commands::native_read,
            commands::home_relay_start,
            commands::home_relay_stop,
            commands::home_relay_status,
            commands::nearby_start,
            commands::nearby_stop,
            commands::nearby_status
        ])
        .run(tauri::generate_context!())
        .expect("error while running Bloop");
}
