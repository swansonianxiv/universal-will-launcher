mod commands;
mod gamebanana;
mod games;
mod launcher;
mod models;
mod mods;
mod steam;
mod storage;

use storage::AppState;
use tauri::{Emitter, Manager};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_state = AppState::load();

    tauri::Builder::default()
        .manage(app_state)
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            for arg in argv.iter().skip(1) {
                if arg.starts_with("unverum:") {
                    let _ = app.emit("unverum-deep-link", arg.clone());
                }
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .setup(|app| {
            // Ensure X11/XWayland window icon is set and KDE Plasma Wayland desktop/icon files exist.
            if let (Some(window), Some(icon)) =
                (app.get_webview_window("main"), app.default_window_icon().cloned())
            {
                let _ = window.set_icon(icon);
            }
            let auto_register = app
                .state::<AppState>()
                .lock()
                .settings
                .auto_register_protocol;
            tauri::async_runtime::spawn_blocking(move || {
                let _ = launcher::ensure_desktop_integration(auto_register);
            });

            let args: Vec<String> = std::env::args().collect();
            for arg in args.iter().skip(1) {
                if arg.starts_with("unverum:") {
                    let uri = arg.clone();
                    let handle = app.handle().clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(900)).await;
                        let _ = handle.emit("unverum-deep-link", uri);
                    });
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap_state,
            commands::scan_games,
            commands::add_custom_game,
            commands::remove_game,
            commands::update_game_settings,
            commands::get_game_health,
            commands::sync_steam_launch_options_cmd,
            commands::prepare_dbfz_eac,
            commands::import_local_mod,
            commands::toggle_mod,
            commands::toggle_mod_pak,
            commands::reorder_mods,
            commands::rename_mod,
            commands::update_mod_categories,
            commands::delete_mod,
            commands::bulk_set_mods_enabled,
            commands::bulk_delete_mods,
            commands::get_mod_conflicts,
            commands::deploy_game_mods,
            commands::clean_game_mods,
            commands::launch_game_cmd,
            commands::create_profile,
            commands::switch_profile,
            commands::rename_profile,
            commands::delete_profile,
            commands::export_profile_code,
            commands::import_profile_code,
            commands::update_settings,
            commands::open_path_in_file_manager,
            commands::gb_fetch_feed,
            commands::gb_fetch_categories,
            commands::gb_fetch_subcategory_counts,
            commands::gb_clear_cache,
            commands::gb_fetch_mod_details,
            commands::gb_download_and_install,
            commands::resolve_unverum_uri,
            commands::register_protocol,
            commands::get_protocol_status,
            commands::get_mods_storage_dir,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Universal Will Launcher");
}
