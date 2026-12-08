pub mod bluetooth;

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
        .run(tauri::generate_context!())
        .expect("error while running Bloop");
}
