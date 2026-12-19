mod commands;
mod desktop;
mod gamebanana;
mod games;
mod host_env;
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
            // Ensure X11/XWayland window icon is set. Desktop/icon/protocol integration runs
            // inside get_bootstrap_state before checking protocol status so first launch never races.
            if let (Some(window), Some(icon)) =
                (app.get_webview_window("main"), app.default_window_icon().cloned())
            {
                let _ = window.set_icon(icon);
            }

            // Queue cold-start unverum: deep links so the frontend drains them after bootstrap completes.
            let state = app.state::<AppState>();
            for arg in std::env::args().skip(1) {
                if arg.starts_with("unverum:") {
                    state.push_pending_deep_link(arg);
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
            commands::check_deploy_up_to_date,
            commands::deploy_game_mods,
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
            commands::check_mod_updates,
            commands::gb_download_and_install,
            commands::resolve_unverum_uri,
            commands::register_protocol,
            commands::get_mods_storage_dir,
            commands::get_last_launch_log,
            commands::list_available_protons,
            commands::fix_paks_mods_casing,
            commands::install_ue4ss_from_archive,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Universal Will Launcher");
}
