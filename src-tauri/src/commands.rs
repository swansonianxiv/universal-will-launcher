use crate::desktop;
use crate::gamebanana::{self, DownloadReporter, FeedQuery};
use crate::games::{builtin_game_catalog, find_definition_by_gamebanana_id};
use crate::host_env::clean_external_command;
use crate::launcher;
use crate::models::{
    AddedGameResult, AppSettings, BootstrapPayload, CreatedProfileResult, DeepLinkInstallPayload,
    DeepLinkResolved, DeployResult, GameBananaCategory, GameBananaFeedResponse, GameBananaFile,
    GameBananaModSummary, GameHealthStatus, GameLoadoutState, GameSettingsPatch,
    ImportedProfileResult, InstalledGame, InstalledModResult, LibraryStateSnapshot, ModConflict,
    ModItem, ModUpdateInfo, ProtocolStatus,
};
use crate::mods::{
    deploy_mods, detect_conflicts, extract_or_import_source, inspect_mod_folder,
    install_ue4ss_archive_into, is_deploy_up_to_date, preserve_mod_fields_on_replace,
    replace_mod_folder_and_preserve_state, safe_remove_mod_dirs_within, split_category_parts,
    unique_mod_destination_in, update_mod_json_categories, write_mod_metadata_json,
    UnverumModJson,
};
use crate::steam;
use crate::storage::{
    allowed_mods_roots, app_data_dir, compute_all_deploy_slots, resolve_game_mods_dir,
    resolve_mods_root_dir, resolve_mods_root_path, AppState,
};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tauri::{AppHandle, Emitter, State};

fn cleanup_stale_downloads(dir: &Path, max_age: std::time::Duration) {
    let now = std::time::SystemTime::now();
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(meta) = entry.metadata() {
            if let Ok(modified) = meta.modified() {
                if now.duration_since(modified).unwrap_or_default() > max_age {
                    if meta.is_dir() {
                        let _ = fs::remove_dir_all(&path);
                    } else {
                        let _ = fs::remove_file(&path);
                    }
                }
            }
        }
    }
}

#[tauri::command]
pub async fn get_bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapPayload, String> {
    let (custom_scan_dirs, auto_register) = state.read(|data| {
        (
            data.settings.custom_scan_dirs.clone(),
            data.settings.auto_register_protocol,
        )
    });

    let (scanned, steam_roots, protocol_status) = tauri::async_runtime::spawn_blocking(move || {
        cleanup_stale_downloads(
            &crate::storage::downloads_dir(),
            std::time::Duration::from_secs(3600),
        );
        // Ensure desktop/icon/protocol integration finishes before querying protocol status.
        let _ = desktop::ensure_desktop_integration(auto_register);
        let scanned = steam::scan_all_games(&custom_scan_dirs);
        let steam_roots: Vec<String> = steam::discover_steam_roots()
            .into_iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let protocol_status = desktop::check_protocol_status();
        (scanned, steam_roots, protocol_status)
    })
    .await
    .map_err(|e| format!("Bootstrap scan task failed: {}", e))?;

    let (games, mods, profiles, settings) = state.apply_bootstrap(scanned);
    let deploy_slots = compute_all_deploy_slots(&games, &mods);
    let pending_deep_links = state.take_pending_deep_links();

    Ok(BootstrapPayload {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        catalog: builtin_game_catalog(),
        games,
        mods,
        profiles,
        settings,
        deploy_slots,
        protocol_status,
        detected_steam_roots: steam_roots,
        pending_deep_links,
    })
}

#[tauri::command]
pub async fn scan_games(state: State<'_, AppState>) -> Result<LibraryStateSnapshot, String> {
    let custom_scan_dirs = state.read(|data| data.settings.custom_scan_dirs.clone());

    let (scanned, steam_roots) = tauri::async_runtime::spawn_blocking(move || {
        let scanned = steam::scan_all_games(&custom_scan_dirs);
        let steam_roots: Vec<String> = steam::discover_steam_roots()
            .into_iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        (scanned, steam_roots)
    })
    .await
    .map_err(|e| format!("Game scan task failed: {}", e))?;

    state.apply_scanned_games(scanned, steam_roots)
}

#[tauri::command]
pub async fn add_custom_game(
    state: State<'_, AppState>,
    directory: String,
    definition_id: Option<String>,
    custom_name: Option<String>,
    gamebanana_id: Option<u64>,
) -> Result<AddedGameResult, String> {
    let game = tauri::async_runtime::spawn_blocking(move || {
        steam::inspect_single_game_directory(
            &directory,
            definition_id.as_deref(),
            custom_name,
            gamebanana_id,
        )
    })
    .await
    .map_err(|e| format!("Directory inspection failed: {}", e))??;

    state.upsert_custom_game(game)
}

#[tauri::command]
pub fn remove_game(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<LibraryStateSnapshot, String> {
    state.remove_game(&game_id)
}

#[tauri::command]
pub fn update_game_settings(
    state: State<'_, AppState>,
    patch: GameSettingsPatch,
) -> Result<InstalledGame, String> {
    state.patch_game_settings(patch)
}

#[tauri::command]
pub async fn get_game_health(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<GameHealthStatus, String> {
    let (game, game_mods, deploy_mode, mods_root) = state.read(|data| {
        let game = data
            .games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())?;
        let game_mods: Vec<ModItem> = data
            .mods
            .iter()
            .filter(|m| m.game_id == game_id)
            .cloned()
            .collect();
        let mods_root = resolve_mods_root_path(&data.settings);
        Ok::<_, String>((game, game_mods, data.settings.deploy_mode.clone(), mods_root))
    })?;
    tauri::async_runtime::spawn_blocking(move || {
        launcher::inspect_game_health(&game, &game_mods, &deploy_mode, &mods_root)
    })
    .await
    .map_err(|e| format!("Health check failed: {}", e))
}

#[tauri::command]
pub async fn sync_steam_launch_options_cmd(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<String, String> {
    let game = state.read(|data| {
        data.games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())
    })?;
    tauri::async_runtime::spawn_blocking(move || launcher::sync_steam_launch_options(&game))
        .await
        .map_err(|e| format!("Steam sync task failed: {}", e))?
}

#[tauri::command]
pub async fn prepare_dbfz_eac(state: State<'_, AppState>, game_id: String) -> Result<String, String> {
    let game = state.read(|data| {
        data.games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())
    })?;
    tauri::async_runtime::spawn_blocking(move || launcher::prepare_dbfz_eac_bypass(&game))
        .await
        .map_err(|e| format!("EAC setup task failed: {}", e))?
}

#[tauri::command]
pub async fn import_local_mod(
    state: State<'_, AppState>,
    game_id: String,
    source_path: String,
    custom_name: Option<String>,
) -> Result<InstalledModResult, String> {
    let game_mods_base = state.read(|data| resolve_game_mods_dir(&data.settings, &game_id));
    let (folder_name, dest_path, derived_name) = tauri::async_runtime::spawn_blocking(move || {
        let src = PathBuf::from(&source_path);
        if !src.exists() {
            return Err(format!("File or folder does not exist: {}", source_path));
        }

        let derived_name = custom_name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                src.file_stem()
                    .or_else(|| src.file_name())
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Imported Mod".to_string())
            });

        let (folder_name, dest_path) = unique_mod_destination_in(&game_mods_base, &derived_name);
        if let Err(err) = extract_or_import_source(&src, &dest_path) {
            let _ = fs::remove_dir_all(&dest_path);
            return Err(err);
        }
        Ok((folder_name, dest_path, derived_name))
    })
    .await
    .map_err(|e| format!("Import task failed: {}", e))??;

    let game_id_inspect = game_id.clone();
    let item = tauri::async_runtime::spawn_blocking(move || {
        inspect_mod_folder(
            &game_id_inspect,
            &folder_name,
            &dest_path,
            0,
            Some(derived_name),
            None,
        )
    })
    .await
    .map_err(|e| format!("Mod inspection failed: {}", e))?;

    state.add_mod(&game_id, item)
}

#[tauri::command]
pub fn toggle_mod(
    state: State<'_, AppState>,
    mod_id: String,
    enabled: bool,
) -> Result<GameLoadoutState, String> {
    state.toggle_mod(&mod_id, enabled)
}

#[tauri::command]
pub fn toggle_mod_pak(
    state: State<'_, AppState>,
    mod_id: String,
    relative_path: String,
    enabled: bool,
) -> Result<GameLoadoutState, String> {
    state.toggle_mod_pak(&mod_id, &relative_path, enabled)
}

#[tauri::command]
pub fn reorder_mods(
    state: State<'_, AppState>,
    game_id: String,
    ordered_mod_ids: Vec<String>,
) -> Result<GameLoadoutState, String> {
    state.reorder_mods(&game_id, &ordered_mod_ids)
}

#[tauri::command]
pub fn rename_mod(
    state: State<'_, AppState>,
    mod_id: String,
    new_name: String,
) -> Result<GameLoadoutState, String> {
    state.rename_mod(&mod_id, &new_name)
}

#[tauri::command]
pub fn update_mod_categories(
    state: State<'_, AppState>,
    mod_id: String,
    root_category: Option<String>,
    sub_category: Option<String>,
) -> Result<GameLoadoutState, String> {
    let (combined, root, sub) =
        split_category_parts(None, root_category.as_deref(), sub_category.as_deref());
    let (folder_path, loadout) =
        state.update_mod_categories(&mod_id, combined.clone(), root.clone(), sub.clone())?;
    update_mod_json_categories(&folder_path, combined, root, sub);
    Ok(loadout)
}

#[tauri::command]
pub async fn delete_mod(
    state: State<'_, AppState>,
    mod_id: String,
) -> Result<GameLoadoutState, String> {
    let (path_to_remove, allowed_roots, loadout) = state.delete_single_mod(&mod_id)?;

    let _ = tauri::async_runtime::spawn_blocking(move || {
        safe_remove_mod_dirs_within(&[path_to_remove], &allowed_roots);
    })
    .await;

    Ok(loadout)
}

#[tauri::command]
pub fn bulk_set_mods_enabled(
    state: State<'_, AppState>,
    game_id: String,
    mod_ids: Vec<String>,
    enabled: bool,
) -> Result<GameLoadoutState, String> {
    state.bulk_set_mods_enabled(&game_id, &mod_ids, enabled)
}

#[tauri::command]
pub async fn bulk_delete_mods(
    state: State<'_, AppState>,
    game_id: String,
    mod_ids: Vec<String>,
) -> Result<GameLoadoutState, String> {
    let (paths_to_remove, allowed_roots, loadout) = state.bulk_delete_mods(&game_id, &mod_ids)?;

    let _ = tauri::async_runtime::spawn_blocking(move || {
        safe_remove_mod_dirs_within(&paths_to_remove, &allowed_roots);
    })
    .await;

    Ok(loadout)
}

#[tauri::command]
pub async fn get_mod_conflicts(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<Vec<ModConflict>, String> {
    let game_mods: Vec<ModItem> = state.read(|data| {
        data.mods
            .iter()
            .filter(|m| m.game_id == game_id)
            .cloned()
            .collect()
    });
    tauri::async_runtime::spawn_blocking(move || detect_conflicts(&game_mods))
        .await
        .map_err(|e| format!("Conflict scan failed: {}", e))
}

#[tauri::command]
pub async fn check_deploy_up_to_date(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<bool, String> {
    let (game, game_mods, deploy_mode) = state.read(|data| {
        let game = data
            .games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())?;
        let game_mods: Vec<ModItem> = data
            .mods
            .iter()
            .filter(|m| m.game_id == game_id)
            .cloned()
            .collect();
        Ok::<_, String>((game, game_mods, data.settings.deploy_mode.clone()))
    })?;
    tauri::async_runtime::spawn_blocking(move || {
        is_deploy_up_to_date(&game, &game_mods, &deploy_mode)
    })
    .await
    .map_err(|e| format!("Deploy status check failed: {}", e))
}

#[tauri::command]
pub async fn deploy_game_mods(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<DeployResult, String> {
    let _deploy_guard = state.deploy_lock.lock().await;
    let (game, game_mods, mode) = state.read(|data| {
        let game = data
            .games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())?;
        let game_mods: Vec<ModItem> = data
            .mods
            .iter()
            .filter(|m| m.game_id == game_id)
            .cloned()
            .collect();
        Ok::<_, String>((game, game_mods, data.settings.deploy_mode.clone()))
    })?;

    let result = tauri::async_runtime::spawn_blocking(move || deploy_mods(&game, &game_mods, &mode))
        .await
        .map_err(|e| format!("Deploy task failed: {}", e))??;

    state.mark_game_deployed(&game_id);
    Ok(result)
}

#[tauri::command]
pub async fn launch_game_cmd(
    state: State<'_, AppState>,
    game_id: String,
    modded: bool,
) -> Result<String, String> {
    let _deploy_guard = state.deploy_lock.lock().await;
    let (game, game_mods, mode, auto_deploy) = state.read(|data| {
        let game = data
            .games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())?;
        let game_mods: Vec<ModItem> = data
            .mods
            .iter()
            .filter(|m| m.game_id == game_id)
            .cloned()
            .collect();
        Ok::<_, String>((
            game,
            game_mods,
            data.settings.deploy_mode.clone(),
            data.settings.auto_deploy_on_launch,
        ))
    })?;

    let msg = tauri::async_runtime::spawn_blocking(move || {
        launcher::launch_game(&game, &game_mods, &mode, modded, auto_deploy)
    })
    .await
    .map_err(|e| format!("Launch task failed: {}", e))??;

    if modded && auto_deploy {
        state.mark_game_deployed(&game_id);
    }
    Ok(msg)
}

#[tauri::command]
pub fn create_profile(
    state: State<'_, AppState>,
    game_id: String,
    name: String,
    description: String,
    copy_from_current: bool,
    source_profile_id: Option<String>,
) -> Result<CreatedProfileResult, String> {
    state.create_profile(
        &game_id,
        &name,
        description,
        copy_from_current,
        source_profile_id.as_deref(),
    )
}

#[tauri::command]
pub fn switch_profile(
    state: State<'_, AppState>,
    game_id: String,
    profile_id: String,
) -> Result<GameLoadoutState, String> {
    state.switch_profile(&game_id, &profile_id)
}

#[tauri::command]
pub fn rename_profile(
    state: State<'_, AppState>,
    profile_id: String,
    name: String,
    description: String,
) -> Result<GameLoadoutState, String> {
    state.rename_profile(&profile_id, &name, description)
}

#[tauri::command]
pub fn delete_profile(
    state: State<'_, AppState>,
    game_id: String,
    profile_id: String,
) -> Result<GameLoadoutState, String> {
    state.delete_profile(&game_id, &profile_id)
}

#[tauri::command]
pub fn export_profile_code(
    state: State<'_, AppState>,
    game_id: String,
    profile_id: String,
) -> Result<String, String> {
    state.export_profile_code(&game_id, &profile_id)
}

#[tauri::command]
pub fn import_profile_code(
    state: State<'_, AppState>,
    game_id: String,
    code: String,
) -> Result<ImportedProfileResult, String> {
    state.import_profile_code(&game_id, &code)
}

#[tauri::command]
pub fn update_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    state.update_settings(settings)
}

#[tauri::command]
pub fn open_path_in_file_manager(
    state: State<'_, AppState>,
    path: String,
) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.exists() {
        let configured_mods_root = state.read(|data| resolve_mods_root_path(&data.settings));
        let is_configured_root = p == configured_mods_root;
        let is_tilde_mods_in_existing_parent = p.file_name() == Some(std::ffi::OsStr::new("~mods"))
            && p.parent().is_some_and(Path::is_dir);
        if is_configured_root || is_tilde_mods_in_existing_parent {
            fs::create_dir_all(p)
                .map_err(|e| format!("Path does not exist and could not be created: {}", e))?;
        } else {
            return Err(format!("Folder does not exist: {}", path));
        }
    }
    clean_external_command("xdg-open")
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed opening path '{}': {}", path, e))?;
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn gb_fetch_feed(
    gamebanana_id: u64,
    model_type: String,
    sort: String,
    page: u32,
    per_page: u32,
    search: Option<String>,
    category_id: Option<u64>,
    sub_category_id: Option<u64>,
    include_nsfw: bool,
    hide_zerospark: Option<bool>,
    hide_colorz: Option<bool>,
) -> Result<GameBananaFeedResponse, String> {
    let query = FeedQuery {
        gamebanana_id,
        model_type,
        sort,
        page,
        per_page,
        search,
        category_id,
        sub_category_id,
        include_nsfw,
        hide_zerospark: hide_zerospark.unwrap_or(false),
        hide_colorz: hide_colorz.unwrap_or(false),
    };
    gamebanana::default_client().fetch_feed(&query).await
}

#[tauri::command]
pub async fn gb_fetch_categories(
    gamebanana_id: u64,
    model_type: String,
) -> Result<Vec<GameBananaCategory>, String> {
    gamebanana::default_client()
        .fetch_categories(gamebanana_id, &model_type)
        .await
}

#[tauri::command]
pub async fn gb_fetch_subcategory_counts(
    model_type: String,
    parent_category_id: u64,
) -> Result<HashMap<u64, u64>, String> {
    gamebanana::default_client()
        .fetch_subcategory_counts(&model_type, parent_category_id)
        .await
}

#[tauri::command]
pub fn gb_clear_cache() {
    gamebanana::default_client().clear_cache();
}

#[tauri::command]
pub async fn check_mod_updates(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<Vec<ModUpdateInfo>, String> {
    let targets: Vec<(String, u64, String, String, u64)> = state.read(|data| {
        data.mods
            .iter()
            .filter(|m| m.game_id == game_id)
            .filter_map(|m| {
                let gb_id = m.gamebanana_mod_id?;
                let model_type = m
                    .gamebanana_model_type
                    .clone()
                    .unwrap_or_else(|| "Mod".to_string());
                let local_ts = m.gamebanana_date_updated.unwrap_or_else(|| {
                    m.updated_at
                        .as_deref()
                        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                        .or_else(|| chrono::DateTime::parse_from_rfc3339(&m.installed_at).ok())
                        .map(|d| d.timestamp().max(0) as u64)
                        .unwrap_or(0)
                });
                Some((m.id.clone(), gb_id, model_type, m.name.clone(), local_ts))
            })
            .collect()
    });

    let mut updates = Vec::new();
    for chunk in targets.chunks(6) {
        let futs = chunk
            .iter()
            .map(|(mod_id, gb_id, model_type, mod_name, local_ts)| async move {
                let remote = gamebanana::default_client()
                    .fetch_mod_details(model_type, *gb_id)
                    .await
                    .ok()?;
                if remote.date_updated > *local_ts {
                    Some(ModUpdateInfo {
                        mod_id: mod_id.clone(),
                        gamebanana_mod_id: *gb_id,
                        model_type: model_type.clone(),
                        mod_name: mod_name.clone(),
                        latest_date_updated: remote.date_updated,
                        mod_summary: remote,
                    })
                } else {
                    None
                }
            });
        updates.extend(
            futures_util::future::join_all(futs)
                .await
                .into_iter()
                .flatten(),
        );
    }
    Ok(updates)
}

#[tauri::command]
pub async fn gb_download_and_install(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    mod_summary: GameBananaModSummary,
    file: GameBananaFile,
    replace_mod_id: Option<String>,
) -> Result<InstalledModResult, String> {
    let (existing_target, mods_root, allowed_roots, game_mods_base) = state.read(|data| {
        let mods_root = resolve_mods_root_dir(&data.settings);
        let allowed_roots = allowed_mods_roots(&data.settings);
        let game_mods_base = resolve_game_mods_dir(&data.settings, &game_id);
        let existing_target = if let Some(ref target_id) = replace_mod_id {
            let found = data
                .mods
                .iter()
                .find(|m| m.id == *target_id && m.game_id == game_id)
                .cloned()
                .ok_or_else(|| "Target mod to replace was not found".to_string())?;
            Some(found)
        } else {
            None
        };
        Ok::<_, String>((existing_target, mods_root, allowed_roots, game_mods_base))
    })?;

    let task_id = format!("dl-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    let reporter = DownloadReporter::new(
        task_id.clone(),
        game_id.clone(),
        mod_summary.name.clone(),
        file.file_name.clone(),
        file.file_size,
        |event| {
            let _ = app.emit("download-progress", event);
        },
    );

    let dl_dir = crate::storage::downloads_dir();
    let archive_path = match gamebanana::default_client()
        .download_archive(
            &dl_dir,
            &task_id,
            &file.download_url,
            &file.file_name,
            |downloaded, total| reporter.downloading(downloaded, total),
        )
        .await
    {
        Ok(p) => p,
        Err(err) => {
            reporter.failed(0, err.clone());
            return Err(err);
        }
    };

    reporter.extracting();

    let meta = UnverumModJson {
        submitter: Some(mod_summary.author.clone()),
        description: Some(mod_summary.description.clone()),
        filedescription: if file.description.is_empty() {
            None
        } else {
            Some(file.description.clone())
        },
        preview: mod_summary.preview_image.clone(),
        homepage: Some(mod_summary.profile_url.clone()),
        cat: Some(mod_summary.category.clone()),
        root_cat: mod_summary.root_category.clone(),
        sub_cat: mod_summary.sub_category.clone(),
        version: None,
        gamebanana_mod_id: Some(mod_summary.id),
        gamebanana_model_type: Some(mod_summary.model_type.clone()),
        gamebanana_date_updated: Some(mod_summary.date_updated),
    };

    let game_id_bg = game_id.clone();
    let mod_name_bg = mod_summary.name.clone();
    let date_updated = mod_summary.date_updated;
    let extract_and_inspect = tauri::async_runtime::spawn_blocking(move || {
        if let Some(existing) = existing_target {
            let existing_path = Path::new(&existing.folder_path);
            let staging_parent = if existing_path.is_dir() {
                existing_path
                    .parent()
                    .filter(|parent| {
                        let Ok(canon_parent) = fs::canonicalize(parent) else {
                            return false;
                        };
                        allowed_roots.iter().any(|root| {
                            fs::canonicalize(root)
                                .map(|canon_root| canon_parent.starts_with(canon_root))
                                .unwrap_or(false)
                        })
                    })
                    .unwrap_or(&game_mods_base)
            } else {
                &game_mods_base
            };
            let staging_dir = staging_parent
                .join(format!(".staging-{}", &uuid::Uuid::new_v4().to_string()[..8]));
            let extract_res = extract_or_import_source(&archive_path, &staging_dir);
            let _ = fs::remove_file(&archive_path);
            if let Err(err) = extract_res {
                let _ = fs::remove_dir_all(&staging_dir);
                return Err(err);
            }
            replace_mod_folder_and_preserve_state(
                &existing,
                &staging_dir,
                &allowed_roots,
                &mods_root,
                meta,
                date_updated,
            )
        } else {
            let (folder_name, dest_path) = unique_mod_destination_in(&game_mods_base, &mod_name_bg);
            let extract_res = extract_or_import_source(&archive_path, &dest_path);
            let _ = fs::remove_file(&archive_path);
            if let Err(err) = extract_res {
                let _ = fs::remove_dir_all(&dest_path);
                return Err(err);
            }
            write_mod_metadata_json(&dest_path, &meta);
            let item = inspect_mod_folder(
                &game_id_bg,
                &folder_name,
                &dest_path,
                0,
                Some(mod_name_bg),
                Some(meta),
            );
            Ok(item)
        }
    })
    .await
    .map_err(|e| format!("Extraction task failed: {}", e))?;

    let item = match extract_and_inspect {
        Ok(item) => item,
        Err(err) => {
            reporter.failed(file.file_size, err.clone());
            return Err(err);
        }
    };

    let result = match state.replace_or_add_mod(
        &game_id,
        item,
        replace_mod_id.as_deref(),
        |existing, replaced| preserve_mod_fields_on_replace(existing, replaced, date_updated),
    ) {
        Ok(res) => res,
        Err(err) => {
            reporter.failed(file.file_size, err.clone());
            return Err(err);
        }
    };

    reporter.completed();

    Ok(result)
}

fn resolve_deep_link_file(
    payload: &DeepLinkInstallPayload,
    mod_summary: &GameBananaModSummary,
) -> Option<GameBananaFile> {
    payload
        .file_id
        .and_then(|fid| mod_summary.files.iter().find(|f| f.id == fid).cloned())
        .or_else(|| {
            payload.file_id.and_then(|fid| {
                let valid_host = payload.download_url.starts_with("https://gamebanana.com/")
                    || payload.download_url.starts_with("https://files.gamebanana.com/");
                if valid_host {
                    Some(GameBananaFile {
                        id: fid,
                        file_name: format!("mod_{}_file_{}.zip", payload.mod_id, fid),
                        file_size: 0,
                        description: String::new(),
                        download_url: payload.download_url.clone(),
                        download_count: 0,
                        date_added: 0,
                    })
                } else {
                    None
                }
            })
        })
        .or_else(|| mod_summary.files.first().cloned())
}

#[tauri::command]
pub async fn resolve_unverum_uri(
    state: State<'_, AppState>,
    raw_uri: String,
) -> Result<DeepLinkResolved, String> {
    let payload = gamebanana::parse_unverum_uri(&raw_uri)?;
    let mod_summary = gamebanana::default_client()
        .fetch_mod_details(&payload.model_type, payload.mod_id)
        .await?;

    let matched_file = resolve_deep_link_file(&payload, &mod_summary);

    let matched_game_id = state.read(|data| {
        if let Some(gb_gid) = mod_summary.game_id {
            data.games
                .iter()
                .find(|g| g.gamebanana_id == Some(gb_gid))
                .map(|g| g.id.clone())
                .or_else(|| {
                    find_definition_by_gamebanana_id(gb_gid).and_then(|def| {
                        data.games
                            .iter()
                            .find(|g| g.definition_id.as_deref() == Some(def.id.as_str()))
                            .map(|g| g.id.clone())
                    })
                })
        } else {
            data.settings.selected_game_id.clone()
        }
    });

    Ok(DeepLinkResolved {
        payload,
        mod_summary,
        matched_game_id,
        matched_file,
    })
}

#[tauri::command]
pub async fn register_protocol() -> Result<ProtocolStatus, String> {
    tauri::async_runtime::spawn_blocking(desktop::register_unverum_protocol)
        .await
        .map_err(|e| format!("Protocol registration task failed: {}", e))?
}

#[tauri::command]
pub fn get_mods_storage_dir(state: State<'_, AppState>) -> String {
    state.read(|data| {
        resolve_mods_root_path(&data.settings)
            .to_string_lossy()
            .to_string()
    })
}

#[tauri::command]
pub async fn list_available_protons() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(steam::list_available_protons)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn fix_paks_mods_casing(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<String, String> {
    let _deploy_guard = state.deploy_lock.lock().await;
    let game = state.read(|data| {
        data.games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())
    })?;
    tauri::async_runtime::spawn_blocking(move || launcher::fix_paks_mods_casing(&game))
        .await
        .map_err(|e| format!("Case-fix task failed: {}", e))?
}

#[tauri::command]
pub async fn install_ue4ss_from_archive(
    state: State<'_, AppState>,
    game_id: String,
    archive_path: String,
) -> Result<String, String> {
    let _deploy_guard = state.deploy_lock.lock().await;
    let game = state.read(|data| {
        data.games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())
    })?;
    let bin_dir = game
        .binaries_dir
        .as_deref()
        .filter(|b| Path::new(b).is_dir())
        .ok_or_else(|| {
            "Binaries/Win64 folder not found for this game. Set or rescan the game path first."
                .to_string()
        })?
        .to_string();

    tauri::async_runtime::spawn_blocking(move || {
        install_ue4ss_archive_into(Path::new(&archive_path), Path::new(&bin_dir))?;
        let dlls = launcher::detect_hook_dlls(&game);
        if dlls.is_empty() {
            Ok(format!(
                "Extracted UE4SS / hook files to {} (no known hook DLLs detected).",
                bin_dir
            ))
        } else {
            Ok(format!(
                "Installed UE4SS / hook files to {} (detected hook DLLs: {}).",
                bin_dir,
                dlls.join(", ")
            ))
        }
    })
    .await
    .map_err(|e| format!("UE4SS install task failed: {}", e))?
}

#[tauri::command]
pub fn get_last_launch_log() -> Result<String, String> {
    let path = app_data_dir().join("last_launch.log");
    if !path.is_file() {
        return Ok(String::new());
    }
    fs::read_to_string(&path).map_err(|e| format!("Failed reading launch log: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_deep_link_file_synthesizes_fallback_only_for_gamebanana_hosts() {
        let summary = GameBananaModSummary {
            id: 42,
            model_type: "Mod".into(),
            name: "Test Mod".into(),
            description: String::new(),
            text_html: None,
            profile_url: "https://gamebanana.com/mods/42".into(),
            author: "Author".into(),
            author_avatar: None,
            category: "Skins".into(),
            root_category: None,
            sub_category: None,
            category_id: None,
            root_category_id: None,
            category_icon: None,
            preview_image: None,
            screenshots: vec![],
            likes: 0,
            views: 0,
            downloads: 0,
            date_added: 0,
            date_updated: 0,
            is_nsfw: false,
            game_id: Some(11534),
            game_name: None,
            files: vec![GameBananaFile {
                id: 100,
                file_name: "primary.zip".into(),
                file_size: 1024,
                description: String::new(),
                download_url: "https://gamebanana.com/dl/100".into(),
                download_count: 1,
                date_added: 0,
            }],
        };

        let valid_payload = DeepLinkInstallPayload {
            raw_uri: "unverum://https://gamebanana.com/mmdl/999,Mod,42".into(),
            download_url: "https://gamebanana.com/mmdl/999".into(),
            model_type: "Mod".into(),
            mod_id: 42,
            file_id: Some(999),
        };
        let fallback = resolve_deep_link_file(&valid_payload, &summary).unwrap();
        assert_eq!(fallback.id, 999);
        assert_eq!(fallback.file_name, "mod_42_file_999.zip");
        assert_eq!(fallback.download_url, "https://gamebanana.com/mmdl/999");

        let untrusted_payload = DeepLinkInstallPayload {
            raw_uri: "unverum://https://evil.example/mmdl/999,Mod,42".into(),
            download_url: "https://evil.example/mmdl/999".into(),
            model_type: "Mod".into(),
            mod_id: 42,
            file_id: Some(999),
        };
        let rejected = resolve_deep_link_file(&untrusted_payload, &summary).unwrap();
        assert_eq!(rejected.id, 100);
        assert_eq!(rejected.file_name, "primary.zip");
    }
}
