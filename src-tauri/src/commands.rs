use crate::gamebanana;
use crate::games::{builtin_game_catalog, find_definition_by_gamebanana_id, find_definition_by_id};
use crate::launcher;
use crate::models::{
    AppSettings, DeepLinkInstallPayload, DeployResult, DownloadTaskEvent, GameBananaCategory,
    GameBananaFeedResponse, GameBananaFile, GameBananaModSummary, GameDefinition,
    GameHealthStatus, InstalledGame, LaunchMode, MissingSharedMod, ModConflict, ModItem,
    ModProfile, ModUpdateInfo, ProtocolStatus,
};
use crate::mods::{
    deploy_mods, detect_conflicts, extract_archive_raw, extract_or_import_source,
    inspect_mod_folder, split_category_parts, unique_mod_destination_in, write_mod_metadata_json,
    UnverumModJson,
};
use crate::steam;
use crate::storage::{
    app_data_dir, apply_profile_to_mods, decode_profile_share_code, encode_profile_share_code,
    ensure_default_profile, normalize_game_mod_priorities, prune_deleted_mods_from_profiles,
    resolve_game_mods_dir, resolve_mods_root_dir, save_state_to_disk,
    sync_active_profile_from_mods, AppState, ShareableProfileCode,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tauri::{AppHandle, Emitter, State};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPayload {
    pub app_version: String,
    pub catalog: Vec<GameDefinition>,
    pub games: Vec<InstalledGame>,
    pub mods: Vec<ModItem>,
    pub profiles: Vec<ModProfile>,
    pub settings: AppSettings,
    pub protocol_status: ProtocolStatus,
    pub detected_steam_roots: Vec<String>,
    pub pending_deep_links: Vec<String>,
}

fn merge_scanned_games(existing: &mut Vec<InstalledGame>, scanned: Vec<InstalledGame>) {
    for sc in scanned {
        if let Some(ex) = existing
            .iter_mut()
            .find(|g| g.id == sc.id || g.install_dir == sc.install_dir)
        {
            let moved = ex.install_dir != sc.install_dir;
            ex.install_dir = sc.install_dir;
            ex.paks_dir = sc.paks_dir;
            ex.mods_deploy_dir = sc.mods_deploy_dir;
            ex.content_dir = sc.content_dir;
            if moved
                || ex
                    .binaries_dir
                    .as_ref()
                    .map(|p| !Path::new(p).is_dir())
                    .unwrap_or(true)
            {
                ex.binaries_dir = sc.binaries_dir;
            }
            if moved
                || ex
                    .executable_path
                    .as_ref()
                    .map(|p| !Path::new(p).is_file())
                    .unwrap_or(true)
            {
                ex.executable_path = sc.executable_path;
            }
            ex.uses_sig |= sc.uses_sig;
            ex.uses_utoc |= sc.uses_utoc;
            if ex.steam_app_id.is_none() {
                ex.steam_app_id = sc.steam_app_id;
            }
            if ex.gamebanana_id.is_none() {
                ex.gamebanana_id = sc.gamebanana_id;
            }
            if ex.required_mod_args.is_empty() && !sc.required_mod_args.is_empty() {
                ex.required_mod_args = sc.required_mod_args;
            }
            if ex.required_dll_overrides.is_empty() && !sc.required_dll_overrides.is_empty() {
                ex.required_dll_overrides = sc.required_dll_overrides;
            }
            if ex.proton_launch_hint.is_none() {
                ex.proton_launch_hint = sc.proton_launch_hint;
            }
        } else {
            existing.push(sc);
        }
    }

    // Backfill required_mod_args on previously saved games, and migrate old GGST default
    // (`-fileopenlog` caused Steam optional-parameter prompts & Proton launch issues on Strive).
    for g in existing.iter_mut() {
        if g.definition_id.as_deref() == Some("ggst")
            && g.required_mod_args.len() == 1
            && g.required_mod_args[0].eq_ignore_ascii_case("-fileopenlog")
        {
            g.required_mod_args.clear();
        }
        if g.required_mod_args.is_empty() {
            if let Some(ref def_id) = g.definition_id {
                if let Some(def) = find_definition_by_id(def_id) {
                    g.required_mod_args = def.required_mod_args;
                }
            }
        }
    }

    existing.sort_by(|a, b| {
        let a_off = a.definition_id.is_some();
        let b_off = b.definition_id.is_some();
        b_off.cmp(&a_off).then_with(|| a.name.cmp(&b.name))
    });
}

fn backfill_mod_categories(mods: &mut [ModItem]) {
    for m in mods.iter_mut() {
        if m.root_category.is_none() && m.category.is_some() {
            let (combined, root, sub) = split_category_parts(m.category.as_deref(), None, None);
            m.category = combined;
            m.root_category = root;
            m.sub_category = sub;
        }
    }
}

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
    let (custom_scan_dirs, auto_register) = {
        let data = state.lock();
        (
            data.settings.custom_scan_dirs.clone(),
            data.settings.auto_register_protocol,
        )
    };

    let (scanned, steam_roots, protocol_status) = tauri::async_runtime::spawn_blocking(move || {
        cleanup_stale_downloads(
            &crate::storage::downloads_dir(),
            std::time::Duration::from_secs(3600),
        );
        // Ensure desktop/icon/protocol integration finishes before querying protocol status.
        let _ = launcher::ensure_desktop_integration(auto_register);
        let scanned = steam::scan_all_games(&custom_scan_dirs);
        let steam_roots: Vec<String> = steam::discover_steam_roots()
            .into_iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let protocol_status = launcher::check_protocol_status();
        (scanned, steam_roots, protocol_status)
    })
    .await
    .map_err(|e| format!("Bootstrap scan task failed: {}", e))?;

    let mut data = state.lock();
    merge_scanned_games(&mut data.games, scanned);
    backfill_mod_categories(&mut data.mods);

    let game_ids: Vec<String> = data.games.iter().map(|g| g.id.clone()).collect();
    for gid in &game_ids {
        ensure_default_profile(&mut data, gid);
    }

    if data.settings.selected_game_id.is_none()
        || !data
            .games
            .iter()
            .any(|g| Some(&g.id) == data.settings.selected_game_id.as_ref())
    {
        data.settings.selected_game_id = data.games.first().map(|g| g.id.clone());
    }

    let _ = save_state_to_disk(&data);
    let pending_deep_links = state.take_pending_deep_links();

    Ok(BootstrapPayload {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        catalog: builtin_game_catalog(),
        games: data.games.clone(),
        mods: data.mods.clone(),
        profiles: data.profiles.clone(),
        settings: data.settings.clone(),
        protocol_status,
        detected_steam_roots: steam_roots,
        pending_deep_links,
    })
}

#[tauri::command]
pub async fn scan_games(state: State<'_, AppState>) -> Result<Vec<InstalledGame>, String> {
    let custom_scan_dirs = state.lock().settings.custom_scan_dirs.clone();

    let scanned = tauri::async_runtime::spawn_blocking(move || {
        steam::scan_all_games(&custom_scan_dirs)
    })
    .await
    .map_err(|e| format!("Game scan task failed: {}", e))?;

    let mut data = state.lock();
    merge_scanned_games(&mut data.games, scanned);
    let game_ids: Vec<String> = data.games.iter().map(|g| g.id.clone()).collect();
    for gid in &game_ids {
        ensure_default_profile(&mut data, gid);
    }
    if data.settings.selected_game_id.is_none() {
        data.settings.selected_game_id = data.games.first().map(|g| g.id.clone());
    }
    save_state_to_disk(&data)?;
    Ok(data.games.clone())
}

#[tauri::command]
pub async fn add_custom_game(
    state: State<'_, AppState>,
    directory: String,
    definition_id: Option<String>,
    custom_name: Option<String>,
    gamebanana_id: Option<u64>,
) -> Result<InstalledGame, String> {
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

    let mut data = state.lock();
    if let Some(pos) = data
        .games
        .iter()
        .position(|g| g.install_dir == game.install_dir || g.id == game.id)
    {
        data.games[pos] = game.clone();
    } else {
        data.games.push(game.clone());
    }
    ensure_default_profile(&mut data, &game.id);
    data.settings.selected_game_id = Some(game.id.clone());
    save_state_to_disk(&data)?;
    Ok(game)
}

#[tauri::command]
pub fn remove_game(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<Vec<InstalledGame>, String> {
    let mut data = state.lock();
    data.games.retain(|g| g.id != game_id);
    if data.settings.selected_game_id.as_deref() == Some(&game_id) {
        data.settings.selected_game_id = data.games.first().map(|g| g.id.clone());
    }
    save_state_to_disk(&data)?;
    Ok(data.games.clone())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn update_game_settings(
    state: State<'_, AppState>,
    game_id: String,
    custom_launch_command: Option<String>,
    launch_args: String,
    gamebanana_id: Option<u64>,
    launch_mode: Option<LaunchMode>,
    force_mod_launch_options: Option<bool>,
    required_mod_args: Option<Vec<String>>,
    required_dll_overrides: Option<Vec<String>>,
    proton_override: Option<String>,
    use_gamemode: Option<bool>,
    use_mangohud: Option<bool>,
    extra_env: Option<String>,
) -> Result<InstalledGame, String> {
    let mut data = state.lock();
    let game = data
        .games
        .iter_mut()
        .find(|g| g.id == game_id)
        .ok_or_else(|| "Game not found".to_string())?;
    game.custom_launch_command = custom_launch_command.filter(|s| !s.trim().is_empty());
    game.launch_args = launch_args;
    game.gamebanana_id = gamebanana_id;
    if let Some(mode) = launch_mode {
        game.launch_mode = mode;
    }
    if let Some(force) = force_mod_launch_options {
        game.force_mod_launch_options = force;
    }
    if let Some(req_args) = required_mod_args {
        game.required_mod_args = req_args
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(req_dlls) = required_dll_overrides {
        game.required_dll_overrides = req_dlls
            .into_iter()
            .map(|s| s.trim().trim_end_matches(".dll").to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
    }
    game.proton_override = proton_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(gm) = use_gamemode {
        game.use_gamemode = gm;
    }
    if let Some(mh) = use_mangohud {
        game.use_mangohud = mh;
    }
    if let Some(env) = extra_env {
        game.extra_env = env.trim().to_string();
    }
    let updated = game.clone();
    save_state_to_disk(&data)?;
    Ok(updated)
}

#[tauri::command]
pub async fn get_game_health(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<GameHealthStatus, String> {
    let (game, game_mods, deploy_mode, mods_root) = {
        let data = state.lock();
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
        let mods_root = resolve_mods_root_dir(&data.settings);
        (game, game_mods, data.settings.deploy_mode.clone(), mods_root)
    };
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
    let game = {
        let data = state.lock();
        data.games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())?
    };
    tauri::async_runtime::spawn_blocking(move || launcher::sync_steam_launch_options(&game))
        .await
        .map_err(|e| format!("Steam sync task failed: {}", e))?
}

#[tauri::command]
pub async fn prepare_dbfz_eac(state: State<'_, AppState>, game_id: String) -> Result<String, String> {
    let game = {
        let data = state.lock();
        data.games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())?
    };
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
) -> Result<ModItem, String> {
    let game_mods_base = {
        let data = state.lock();
        resolve_game_mods_dir(&data.settings, &game_id)
    };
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
    let mut item = tauri::async_runtime::spawn_blocking(move || {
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

    let mut data = state.lock();
    normalize_game_mod_priorities(&mut data, &game_id);
    item.priority = data.mods.iter().filter(|m| m.game_id == game_id).count();
    data.mods.push(item.clone());
    sync_active_profile_from_mods(&mut data, &game_id);
    save_state_to_disk(&data)?;
    Ok(item)
}

#[tauri::command]
pub fn toggle_mod(
    state: State<'_, AppState>,
    mod_id: String,
    enabled: bool,
) -> Result<ModItem, String> {
    let mut data = state.lock();
    let m = data
        .mods
        .iter_mut()
        .find(|m| m.id == mod_id)
        .ok_or_else(|| "Mod not found".to_string())?;
    m.enabled = enabled;
    let game_id = m.game_id.clone();
    let updated = m.clone();
    sync_active_profile_from_mods(&mut data, &game_id);
    save_state_to_disk(&data)?;
    Ok(updated)
}

#[tauri::command]
pub fn toggle_mod_pak(
    state: State<'_, AppState>,
    mod_id: String,
    relative_path: String,
    enabled: bool,
) -> Result<ModItem, String> {
    let mut data = state.lock();
    let m = data
        .mods
        .iter_mut()
        .find(|m| m.id == mod_id)
        .ok_or_else(|| "Mod not found".to_string())?;
    if let Some(pak) = m.paks.iter_mut().find(|p| p.relative_path == relative_path) {
        pak.enabled = enabled;
    }
    let game_id = m.game_id.clone();
    let updated = m.clone();
    sync_active_profile_from_mods(&mut data, &game_id);
    save_state_to_disk(&data)?;
    Ok(updated)
}

#[tauri::command]
pub fn reorder_mods(
    state: State<'_, AppState>,
    game_id: String,
    ordered_mod_ids: Vec<String>,
) -> Result<Vec<ModItem>, String> {
    let mut data = state.lock();
    for (idx, id) in ordered_mod_ids.iter().enumerate() {
        if let Some(m) = data
            .mods
            .iter_mut()
            .find(|m| m.game_id == game_id && &m.id == id)
        {
            m.priority = idx;
        }
    }
    sync_active_profile_from_mods(&mut data, &game_id);
    save_state_to_disk(&data)?;
    let mut game_mods: Vec<ModItem> = data
        .mods
        .iter()
        .filter(|m| m.game_id == game_id)
        .cloned()
        .collect();
    game_mods.sort_by_key(|m| m.priority);
    Ok(game_mods)
}

#[tauri::command]
pub fn rename_mod(
    state: State<'_, AppState>,
    mod_id: String,
    new_name: String,
) -> Result<ModItem, String> {
    let trimmed = new_name.trim().to_string();
    if trimmed.is_empty() {
        return Err("Mod name cannot be empty".into());
    }
    let mut data = state.lock();
    let m = data
        .mods
        .iter_mut()
        .find(|m| m.id == mod_id)
        .ok_or_else(|| "Mod not found".to_string())?;
    m.name = trimmed;
    let updated = m.clone();
    save_state_to_disk(&data)?;
    Ok(updated)
}

#[tauri::command]
pub fn update_mod_categories(
    state: State<'_, AppState>,
    mod_id: String,
    root_category: Option<String>,
    sub_category: Option<String>,
) -> Result<ModItem, String> {
    let mut data = state.lock();
    let m = data
        .mods
        .iter_mut()
        .find(|m| m.id == mod_id)
        .ok_or_else(|| "Mod not found".to_string())?;
    let (combined, root, sub) = split_category_parts(
        None,
        root_category.as_deref(),
        sub_category.as_deref(),
    );
    m.category = combined.clone();
    m.root_category = root.clone();
    m.sub_category = sub.clone();

    // Update mod.json on disk as well
    let mod_json_path = Path::new(&m.folder_path).join("mod.json");
    let mut disk_meta: UnverumModJson = fs::read_to_string(&mod_json_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    disk_meta.cat = combined;
    disk_meta.root_cat = root;
    disk_meta.sub_cat = sub;
    write_mod_metadata_json(Path::new(&m.folder_path), &disk_meta);

    let updated = m.clone();
    save_state_to_disk(&data)?;
    Ok(updated)
}

/// Safely remove mod directories only if their canonical path resides strictly inside `base_root`.
fn safe_remove_mod_dirs_within(paths: &[PathBuf], base_root: &Path) {
    let Ok(canon_root) = fs::canonicalize(base_root) else {
        return;
    };
    for p in paths {
        if !p.is_dir() {
            continue;
        }
        if let Ok(canon_target) = fs::canonicalize(p) {
            if canon_target != canon_root && canon_target.starts_with(&canon_root) {
                let _ = fs::remove_dir_all(&canon_target);
            }
        }
    }
}

#[tauri::command]
pub async fn delete_mod(state: State<'_, AppState>, mod_id: String) -> Result<Vec<ModItem>, String> {
    let (path_to_remove, mods_root, remaining_mods) = {
        let mut data = state.lock();
        let pos = data
            .mods
            .iter()
            .position(|m| m.id == mod_id)
            .ok_or_else(|| "Mod not found".to_string())?;
        let removed = data.mods.remove(pos);
        let removed_ids = HashSet::from([removed.id.clone()]);
        prune_deleted_mods_from_profiles(&mut data, &removed.game_id, &removed_ids);
        normalize_game_mod_priorities(&mut data, &removed.game_id);
        sync_active_profile_from_mods(&mut data, &removed.game_id);
        save_state_to_disk(&data)?;
        let mods_root = resolve_mods_root_dir(&data.settings);
        let mut game_mods: Vec<ModItem> = data
            .mods
            .iter()
            .filter(|m| m.game_id == removed.game_id)
            .cloned()
            .collect();
        game_mods.sort_by_key(|m| m.priority);
        (PathBuf::from(removed.folder_path), mods_root, game_mods)
    };

    let _ = tauri::async_runtime::spawn_blocking(move || {
        safe_remove_mod_dirs_within(&[path_to_remove], &mods_root);
    })
    .await;

    Ok(remaining_mods)
}

#[tauri::command]
pub fn bulk_set_mods_enabled(
    state: State<'_, AppState>,
    game_id: String,
    mod_ids: Vec<String>,
    enabled: bool,
) -> Result<Vec<ModItem>, String> {
    let id_set: std::collections::HashSet<&str> = mod_ids.iter().map(String::as_str).collect();
    let mut data = state.lock();
    for m in data
        .mods
        .iter_mut()
        .filter(|m| m.game_id == game_id && id_set.contains(m.id.as_str()))
    {
        m.enabled = enabled;
    }
    sync_active_profile_from_mods(&mut data, &game_id);
    save_state_to_disk(&data)?;
    let mut game_mods: Vec<ModItem> = data
        .mods
        .iter()
        .filter(|m| m.game_id == game_id)
        .cloned()
        .collect();
    game_mods.sort_by_key(|m| m.priority);
    Ok(game_mods)
}

#[tauri::command]
pub async fn bulk_delete_mods(
    state: State<'_, AppState>,
    game_id: String,
    mod_ids: Vec<String>,
) -> Result<Vec<ModItem>, String> {
    let id_set: std::collections::HashSet<String> = mod_ids.into_iter().collect();
    let (paths_to_remove, mods_root, remaining_mods) = {
        let mut data = state.lock();
        let mut paths = Vec::new();
        data.mods.retain(|m| {
            if m.game_id == game_id && id_set.contains(&m.id) {
                paths.push(PathBuf::from(&m.folder_path));
                false
            } else {
                true
            }
        });
        prune_deleted_mods_from_profiles(&mut data, &game_id, &id_set);
        normalize_game_mod_priorities(&mut data, &game_id);
        sync_active_profile_from_mods(&mut data, &game_id);
        save_state_to_disk(&data)?;
        let mods_root = resolve_mods_root_dir(&data.settings);
        let mut game_mods: Vec<ModItem> = data
            .mods
            .iter()
            .filter(|m| m.game_id == game_id)
            .cloned()
            .collect();
        game_mods.sort_by_key(|m| m.priority);
        (paths, mods_root, game_mods)
    };

    let _ = tauri::async_runtime::spawn_blocking(move || {
        safe_remove_mod_dirs_within(&paths_to_remove, &mods_root);
    })
    .await;

    Ok(remaining_mods)
}

#[tauri::command]
pub async fn get_mod_conflicts(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<Vec<ModConflict>, String> {
    let game_mods: Vec<ModItem> = {
        let data = state.lock();
        data.mods
            .iter()
            .filter(|m| m.game_id == game_id)
            .cloned()
            .collect()
    };
    tauri::async_runtime::spawn_blocking(move || detect_conflicts(&game_mods))
        .await
        .map_err(|e| format!("Conflict scan failed: {}", e))
}

#[tauri::command]
pub async fn deploy_game_mods(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<DeployResult, String> {
    let _deploy_guard = state.deploy_lock.lock().await;
    let (game, game_mods, mode) = {
        let data = state.lock();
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
        (game, game_mods, data.settings.deploy_mode.clone())
    };

    let result = tauri::async_runtime::spawn_blocking(move || deploy_mods(&game, &game_mods, &mode))
        .await
        .map_err(|e| format!("Deploy task failed: {}", e))??;

    let mut data = state.lock();
    if let Some(g) = data.games.iter_mut().find(|g| g.id == game_id) {
        g.last_deployed_at = Some(Utc::now().to_rfc3339());
    }
    let _ = save_state_to_disk(&data);
    Ok(result)
}

#[tauri::command]
pub async fn launch_game_cmd(
    state: State<'_, AppState>,
    game_id: String,
    modded: bool,
) -> Result<String, String> {
    let _deploy_guard = state.deploy_lock.lock().await;
    let (game, game_mods, mode, auto_deploy) = {
        let data = state.lock();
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
        (
            game,
            game_mods,
            data.settings.deploy_mode.clone(),
            data.settings.auto_deploy_on_launch,
        )
    };

    let msg = tauri::async_runtime::spawn_blocking(move || {
        launcher::launch_game(&game, &game_mods, &mode, modded, auto_deploy)
    })
    .await
    .map_err(|e| format!("Launch task failed: {}", e))??;

    if modded && auto_deploy {
        let mut data = state.lock();
        if let Some(g) = data.games.iter_mut().find(|g| g.id == game_id) {
            g.last_deployed_at = Some(Utc::now().to_rfc3339());
        }
        let _ = save_state_to_disk(&data);
    }
    Ok(msg)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedProfileResult {
    pub profile: ModProfile,
    pub mods: Vec<ModItem>,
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
    let trimmed = name.trim().to_string();
    if trimmed.is_empty() {
        return Err("Profile name cannot be empty".into());
    }
    let mut data = state.lock();
    sync_active_profile_from_mods(&mut data, &game_id);
    let now = Utc::now().to_rfc3339();
    let mods_snapshot = if let Some(ref src_id) = source_profile_id {
        data.profiles
            .iter()
            .find(|p| p.id == *src_id && p.game_id == game_id)
            .map(|p| p.mods.clone())
            .ok_or_else(|| "Source profile not found".to_string())?
    } else if copy_from_current {
        data.mods
            .iter()
            .filter(|m| m.game_id == game_id)
            .map(|m| crate::models::ProfileModState {
                mod_id: m.id.clone(),
                enabled: m.enabled,
                priority: m.priority,
                disabled_paks: m
                    .paks
                    .iter()
                    .filter(|p| !p.enabled)
                    .map(|p| p.relative_path.clone())
                    .collect(),
            })
            .collect()
    } else {
        data.mods
            .iter()
            .filter(|m| m.game_id == game_id)
            .map(|m| crate::models::ProfileModState {
                mod_id: m.id.clone(),
                enabled: false,
                priority: m.priority,
                disabled_paks: Vec::new(),
            })
            .collect()
    };

    let profile = ModProfile {
        id: format!("profile-{}", &uuid::Uuid::new_v4().to_string()[..8]),
        game_id: game_id.clone(),
        name: trimmed,
        description,
        created_at: now.clone(),
        updated_at: now,
        mods: mods_snapshot,
    };
    data.profiles.push(profile.clone());
    apply_profile_to_mods(&mut data, &game_id, &profile.id)?;
    save_state_to_disk(&data)?;
    let mut updated_mods: Vec<ModItem> = data
        .mods
        .iter()
        .filter(|m| m.game_id == game_id)
        .cloned()
        .collect();
    updated_mods.sort_by_key(|m| m.priority);
    Ok(CreatedProfileResult {
        profile,
        mods: updated_mods,
    })
}

#[tauri::command]
pub fn switch_profile(
    state: State<'_, AppState>,
    game_id: String,
    profile_id: String,
) -> Result<Vec<ModItem>, String> {
    let mut data = state.lock();
    sync_active_profile_from_mods(&mut data, &game_id);
    apply_profile_to_mods(&mut data, &game_id, &profile_id)?;
    save_state_to_disk(&data)?;
    let mut game_mods: Vec<ModItem> = data
        .mods
        .iter()
        .filter(|m| m.game_id == game_id)
        .cloned()
        .collect();
    game_mods.sort_by_key(|m| m.priority);
    Ok(game_mods)
}

#[tauri::command]
pub fn rename_profile(
    state: State<'_, AppState>,
    profile_id: String,
    name: String,
    description: String,
) -> Result<ModProfile, String> {
    let trimmed = name.trim().to_string();
    if trimmed.is_empty() {
        return Err("Profile name cannot be empty".into());
    }
    let mut data = state.lock();
    let p = data
        .profiles
        .iter_mut()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| "Profile not found".to_string())?;
    p.name = trimmed;
    p.description = description;
    p.updated_at = Utc::now().to_rfc3339();
    let updated = p.clone();
    save_state_to_disk(&data)?;
    Ok(updated)
}

#[tauri::command]
pub fn delete_profile(
    state: State<'_, AppState>,
    game_id: String,
    profile_id: String,
) -> Result<String, String> {
    let mut data = state.lock();
    let count = data.profiles.iter().filter(|p| p.game_id == game_id).count();
    if count <= 1 {
        return Err("Cannot delete the last remaining profile for a game.".into());
    }
    data.profiles.retain(|p| p.id != profile_id);
    let next_active = ensure_default_profile(&mut data, &game_id);
    apply_profile_to_mods(&mut data, &game_id, &next_active)?;
    save_state_to_disk(&data)?;
    Ok(next_active)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedProfileResult {
    pub profile: ModProfile,
    pub mods: Vec<ModItem>,
    pub matched_count: usize,
    pub missing_mods: Vec<String>,
    pub missing_mod_details: Vec<MissingSharedMod>,
    pub source_game_id: String,
    pub game_mismatch: bool,
}

#[tauri::command]
pub fn export_profile_code(
    state: State<'_, AppState>,
    game_id: String,
    profile_id: String,
) -> Result<String, String> {
    let data = state.lock();
    let profile = data
        .profiles
        .iter()
        .find(|p| p.id == profile_id && p.game_id == game_id)
        .ok_or_else(|| "Profile not found".to_string())?;
    let game_mods: Vec<ModItem> = data
        .mods
        .iter()
        .filter(|m| m.game_id == game_id)
        .cloned()
        .collect();
    encode_profile_share_code(profile, &game_mods)
}

fn match_shared_profile_mods(
    decoded: &ShareableProfileCode,
    game_mods: &[ModItem],
) -> (
    Vec<crate::models::ProfileModState>,
    Vec<String>,
    Vec<MissingSharedMod>,
) {
    let mut mod_states: Vec<crate::models::ProfileModState> = Vec::new();
    let mut matched_ids = std::collections::HashSet::new();
    let mut missing_mods = Vec::new();
    let mut missing_mod_details = Vec::new();

    for (idx, shared) in decoded.mods.iter().enumerate() {
        let matched = shared
            .gb_id
            .and_then(|gid| {
                game_mods
                    .iter()
                    .find(|m| m.gamebanana_mod_id == Some(gid) && !matched_ids.contains(&m.id))
            })
            .or_else(|| {
                game_mods.iter().find(|m| {
                    m.name.eq_ignore_ascii_case(&shared.name) && !matched_ids.contains(&m.id)
                })
            });

        if let Some(m) = matched {
            matched_ids.insert(m.id.clone());
            mod_states.push(crate::models::ProfileModState {
                mod_id: m.id.clone(),
                enabled: true,
                priority: idx,
                disabled_paks: shared.disabled_paks.clone(),
            });
        } else {
            missing_mods.push(shared.name.clone());
            missing_mod_details.push(MissingSharedMod {
                name: shared.name.clone(),
                gb_id: shared.gb_id,
                model_type: shared
                    .model_type
                    .clone()
                    .unwrap_or_else(|| "Mod".to_string()),
            });
        }
    }

    (mod_states, missing_mods, missing_mod_details)
}

#[tauri::command]
pub fn import_profile_code(
    state: State<'_, AppState>,
    game_id: String,
    code: String,
) -> Result<ImportedProfileResult, String> {
    let decoded = decode_profile_share_code(&code)?;
    let mut data = state.lock();
    let game_mods: Vec<ModItem> = data
        .mods
        .iter()
        .filter(|m| m.game_id == game_id)
        .cloned()
        .collect();

    let (mod_states, missing_mods, missing_mod_details) =
        match_shared_profile_mods(&decoded, &game_mods);
    let source_game_id = decoded.game_id;
    let game_mismatch = !source_game_id.trim().is_empty() && source_game_id != game_id;

    let matched_count = mod_states.len();
    let now = Utc::now().to_rfc3339();
    let profile = ModProfile {
        id: format!("profile-{}", &uuid::Uuid::new_v4().to_string()[..8]),
        game_id: game_id.clone(),
        name: if decoded.name.trim().is_empty() {
            "Imported Loadout".to_string()
        } else {
            decoded.name.trim().to_string()
        },
        description: decoded.description,
        created_at: now.clone(),
        updated_at: now,
        mods: mod_states,
    };

    data.profiles.push(profile.clone());
    apply_profile_to_mods(&mut data, &game_id, &profile.id)?;
    save_state_to_disk(&data)?;

    let mut updated_mods: Vec<ModItem> = data
        .mods
        .iter()
        .filter(|m| m.game_id == game_id)
        .cloned()
        .collect();
    updated_mods.sort_by_key(|m| m.priority);

    Ok(ImportedProfileResult {
        profile,
        mods: updated_mods,
        matched_count,
        missing_mods,
        missing_mod_details,
        source_game_id,
        game_mismatch,
    })
}

#[tauri::command]
pub fn update_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let mut data = state.lock();
    data.settings = settings.clone();
    save_state_to_disk(&data)?;
    Ok(settings)
}

#[tauri::command]
pub fn open_path_in_file_manager(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.exists() {
        fs::create_dir_all(p)
            .map_err(|e| format!("Path does not exist and could not be created: {}", e))?;
    }
    launcher::clean_external_command("xdg-open")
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
    gamebanana::fetch_feed(
        gamebanana_id,
        &model_type,
        &sort,
        page,
        per_page,
        search.as_deref(),
        category_id,
        sub_category_id,
        include_nsfw,
        hide_zerospark.unwrap_or(false),
        hide_colorz.unwrap_or(false),
    )
    .await
}

#[tauri::command]
pub async fn gb_fetch_categories(
    gamebanana_id: u64,
    model_type: String,
) -> Result<Vec<GameBananaCategory>, String> {
    gamebanana::fetch_categories(gamebanana_id, &model_type).await
}

#[tauri::command]
pub async fn gb_fetch_subcategory_counts(
    model_type: String,
    parent_category_id: u64,
) -> Result<HashMap<u64, u64>, String> {
    gamebanana::fetch_subcategory_counts(&model_type, parent_category_id).await
}

#[tauri::command]
pub fn gb_clear_cache() {
    gamebanana::clear_category_cache();
}

fn preserve_mod_fields_on_replace(
    existing: &ModItem,
    mut replaced: ModItem,
    date_updated: u64,
) -> ModItem {
    replaced.id = existing.id.clone();
    replaced.priority = existing.priority;
    replaced.enabled = existing.enabled;
    replaced.name = existing.name.clone();
    if existing
        .root_category
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
    {
        replaced.root_category = existing.root_category.clone();
        replaced.sub_category = existing.sub_category.clone();
        replaced.category = existing.category.clone();
    } else if existing
        .sub_category
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
    {
        replaced.sub_category = existing.sub_category.clone();
    }
    replaced.installed_at = existing.installed_at.clone();
    replaced.updated_at = Some(Utc::now().to_rfc3339());
    replaced.gamebanana_date_updated = Some(date_updated);

    let disabled_paks: HashSet<&str> = existing
        .paks
        .iter()
        .filter(|p| !p.enabled)
        .map(|p| p.relative_path.as_str())
        .collect();
    for pak in &mut replaced.paks {
        if disabled_paks.contains(pak.relative_path.as_str()) {
            pak.enabled = false;
        }
    }
    replaced
}

fn replace_mod_folder_and_preserve_state(
    existing: &ModItem,
    staged_dir: &Path,
    mods_root: &Path,
    meta: UnverumModJson,
    date_updated: u64,
) -> Result<ModItem, String> {
    write_mod_metadata_json(staged_dir, &meta);

    let canon_root = fs::canonicalize(mods_root)
        .map_err(|e| format!("Failed resolving mods root {}: {}", mods_root.display(), e))?;
    let target_path = PathBuf::from(&existing.folder_path);
    let (final_folder_name, final_dest) = if target_path.is_dir() {
        let canon_target = fs::canonicalize(&target_path)
            .map_err(|e| format!("Failed resolving existing mod dir: {}", e))?;
        if canon_target == canon_root || !canon_target.starts_with(&canon_root) {
            let _ = fs::remove_dir_all(staged_dir);
            return Err("Refusing to replace mod directory outside mods storage root".into());
        }
        let backup_path = target_path.with_file_name(format!(
            ".replace-bak-{}",
            &uuid::Uuid::new_v4().to_string()[..8]
        ));
        fs::rename(&canon_target, &backup_path)
            .map_err(|e| format!("Failed backing up existing mod folder: {}", e))?;
        if let Err(err) = fs::rename(staged_dir, &canon_target) {
            let _ = fs::rename(&backup_path, &canon_target);
            let _ = fs::remove_dir_all(staged_dir);
            return Err(format!("Failed moving updated mod into place: {}", err));
        }
        let _ = fs::remove_dir_all(&backup_path);
        (existing.folder_name.clone(), canon_target)
    } else {
        let (fname, dest) = unique_mod_destination_in(&mods_root.join(&existing.game_id), &existing.name);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).ok();
        }
        fs::rename(staged_dir, &dest)
            .map_err(|e| format!("Failed placing updated mod folder: {}", e))?;
        (fname, dest)
    };

    let replaced = inspect_mod_folder(
        &existing.game_id,
        &final_folder_name,
        &final_dest,
        existing.priority,
        Some(existing.name.clone()),
        Some(meta),
    );
    Ok(preserve_mod_fields_on_replace(
        existing,
        replaced,
        date_updated,
    ))
}

#[tauri::command]
pub async fn check_mod_updates(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<Vec<ModUpdateInfo>, String> {
    let targets: Vec<(String, u64, String, String, u64)> = {
        let data = state.lock();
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
    };

    let mut updates = Vec::new();
    for chunk in targets.chunks(6) {
        let futs = chunk
            .iter()
            .map(|(mod_id, gb_id, model_type, mod_name, local_ts)| async move {
                let remote = gamebanana::fetch_mod_details(model_type, *gb_id).await.ok()?;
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
) -> Result<ModItem, String> {
    let (existing_target, mods_root, game_mods_base) = {
        let data = state.lock();
        let mods_root = resolve_mods_root_dir(&data.settings);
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
        (existing_target, mods_root, game_mods_base)
    };

    let task_id = format!("dl-{}", &uuid::Uuid::new_v4().to_string()[..8]);

    let archive_path = match gamebanana::download_archive_with_progress(
        &app,
        &task_id,
        &game_id,
        &mod_summary.name,
        &file.download_url,
        &file.file_name,
    )
    .await
    {
        Ok(p) => p,
        Err(err) => {
            let _ = app.emit(
                "download-progress",
                DownloadTaskEvent {
                    task_id: task_id.clone(),
                    game_id: game_id.clone(),
                    mod_name: mod_summary.name.clone(),
                    file_name: file.file_name.clone(),
                    downloaded_bytes: 0,
                    total_bytes: file.file_size,
                    status: "failed".to_string(),
                    error: Some(err.clone()),
                },
            );
            return Err(err);
        }
    };

    let _ = app.emit(
        "download-progress",
        DownloadTaskEvent {
            task_id: task_id.clone(),
            game_id: game_id.clone(),
            mod_name: mod_summary.name.clone(),
            file_name: file.file_name.clone(),
            downloaded_bytes: file.file_size,
            total_bytes: file.file_size,
            status: "extracting".to_string(),
            error: None,
        },
    );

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
            let staging_dir = game_mods_base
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

    let mut item = match extract_and_inspect {
        Ok(item) => item,
        Err(err) => {
            let _ = app.emit(
                "download-progress",
                DownloadTaskEvent {
                    task_id: task_id.clone(),
                    game_id: game_id.clone(),
                    mod_name: mod_summary.name.clone(),
                    file_name: file.file_name.clone(),
                    downloaded_bytes: file.file_size,
                    total_bytes: file.file_size,
                    status: "failed".to_string(),
                    error: Some(err.clone()),
                },
            );
            return Err(err);
        }
    };

    {
        let mut data = state.lock();
        if let Some(pos) = replace_mod_id
            .as_deref()
            .and_then(|tid| data.mods.iter().position(|m| m.id == tid && m.game_id == game_id))
        {
            let preserved = preserve_mod_fields_on_replace(&data.mods[pos], item, date_updated);
            data.mods[pos] = preserved.clone();
            item = preserved;
        } else {
            normalize_game_mod_priorities(&mut data, &game_id);
            item.priority = data.mods.iter().filter(|m| m.game_id == game_id).count();
            data.mods.push(item.clone());
        }
        sync_active_profile_from_mods(&mut data, &game_id);
        save_state_to_disk(&data)?;
    }

    let _ = app.emit(
        "download-progress",
        DownloadTaskEvent {
            task_id,
            game_id,
            mod_name: mod_summary.name,
            file_name: file.file_name,
            downloaded_bytes: file.file_size,
            total_bytes: file.file_size,
            status: "completed".to_string(),
            error: None,
        },
    );

    Ok(item)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeepLinkResolved {
    pub payload: DeepLinkInstallPayload,
    pub mod_summary: GameBananaModSummary,
    pub matched_game_id: Option<String>,
    pub matched_file: Option<GameBananaFile>,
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
    let mod_summary = gamebanana::fetch_mod_details(&payload.model_type, payload.mod_id).await?;

    let matched_file = resolve_deep_link_file(&payload, &mod_summary);

    let matched_game_id = {
        let data = state.lock();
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
    };

    Ok(DeepLinkResolved {
        payload,
        mod_summary,
        matched_game_id,
        matched_file,
    })
}

#[tauri::command]
pub async fn register_protocol() -> Result<ProtocolStatus, String> {
    tauri::async_runtime::spawn_blocking(launcher::register_unverum_protocol)
        .await
        .map_err(|e| format!("Protocol registration task failed: {}", e))?
}

#[tauri::command]
pub fn get_mods_storage_dir(state: State<'_, AppState>) -> String {
    let data = state.lock();
    resolve_mods_root_dir(&data.settings)
        .to_string_lossy()
        .to_string()
}

#[tauri::command]
pub async fn list_available_protons() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(launcher::list_available_protons)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn fix_paks_mods_casing(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<String, String> {
    let game = {
        let data = state.lock();
        data.games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())?
    };
    tauri::async_runtime::spawn_blocking(move || launcher::fix_paks_mods_casing(&game))
        .await
        .map_err(|e| format!("Case-fix task failed: {}", e))?
}

fn unwrap_ue4ss_staging_root(staging_dir: &Path) -> PathBuf {
    let entries: Vec<PathBuf> = fs::read_dir(staging_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    if entries.len() == 1 && entries[0].is_dir() {
        let candidate = &entries[0];
        let has_marker = fs::read_dir(candidate)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                let n = e.file_name().to_string_lossy().to_lowercase();
                matches!(
                    n.as_str(),
                    "ue4ss" | "dwmapi.dll" | "ue4ss.dll" | "dsound.dll" | "dinput8.dll"
                )
            });
        if has_marker {
            return candidate.clone();
        }
    }
    staging_dir.to_path_buf()
}

fn copy_ue4ss_tree_preserving_ini(src: &Path, dst: &Path) -> Result<(), String> {
    for entry in walkdir::WalkDir::new(src).into_iter().filter_map(|e| e.ok()) {
        let Ok(rel) = entry.path().strip_prefix(src) else {
            continue;
        };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target)
                .map_err(|e| format!("Failed creating {}: {}", target.display(), e))?;
        } else {
            if entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("UE4SS-settings.ini")
                && target.is_file()
            {
                continue;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed creating {}: {}", parent.display(), e))?;
            }
            fs::copy(entry.path(), &target)
                .map_err(|e| format!("Failed copying {}: {}", target.display(), e))?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn install_ue4ss_from_archive(
    state: State<'_, AppState>,
    game_id: String,
    archive_path: String,
) -> Result<String, String> {
    let game = {
        let data = state.lock();
        data.games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())?
    };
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
        let src_archive = PathBuf::from(&archive_path);
        if !src_archive.is_file() {
            return Err(format!("Archive does not exist: {}", archive_path));
        }
        let stage = std::env::temp_dir()
            .join(format!("unverum-ue4ss-install-{}", &uuid::Uuid::new_v4().to_string()[..8]));
        let res = (|| {
            extract_archive_raw(&src_archive, &stage)?;
            let src_root = unwrap_ue4ss_staging_root(&stage);
            copy_ue4ss_tree_preserving_ini(&src_root, Path::new(&bin_dir))?;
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
        })();
        let _ = fs::remove_dir_all(&stage);
        res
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
    use crate::storage::ShareableModRef;

    fn sample_mod(id: &str, name: &str, gb_id: Option<u64>) -> ModItem {
        ModItem {
            id: id.into(),
            game_id: "ggst".into(),
            name: name.into(),
            folder_name: name.into(),
            folder_path: format!("/tmp/{}", id),
            enabled: true,
            priority: 0,
            author: None,
            description: None,
            category: None,
            root_category: None,
            sub_category: None,
            version: None,
            preview_url: None,
            homepage_url: None,
            gamebanana_mod_id: gb_id,
            gamebanana_model_type: Some("Mod".into()),
            gamebanana_date_updated: None,
            installed_at: "2026-01-01T00:00:00Z".into(),
            updated_at: None,
            size_bytes: 10,
            paks: vec![],
            has_ue4ss: false,
            has_logic_mods: false,
            has_sz_modlib: false,
            has_asset_replacements: false,
            file_count: 1,
        }
    }

    #[test]
    fn matches_shared_profile_by_gb_id_then_name_and_lists_missing() {
        let installed = vec![
            sample_mod("m1", "Renamed Locally", Some(543210)),
            sample_mod("m2", "Clean HUD", None),
        ];
        let shared = ShareableProfileCode {
            name: "Imported".into(),
            description: String::new(),
            game_id: "ggst".into(),
            mods: vec![
                ShareableModRef {
                    name: "Original Name".into(),
                    gb_id: Some(543210),
                    model_type: Some("Mod".into()),
                    priority: 0,
                    disabled_paks: vec!["alt.pak".into()],
                },
                ShareableModRef {
                    name: "clean hud".into(),
                    gb_id: None,
                    model_type: None,
                    priority: 1,
                    disabled_paks: vec![],
                },
                ShareableModRef {
                    name: "Not Installed Skin".into(),
                    gb_id: Some(999999),
                    model_type: Some("Wip".into()),
                    priority: 2,
                    disabled_paks: vec![],
                },
            ],
        };

        let (matched, missing, missing_details) = match_shared_profile_mods(&shared, &installed);
        assert_eq!(matched.len(), 2);
        assert_eq!(matched[0].mod_id, "m1");
        assert_eq!(matched[0].disabled_paks, vec!["alt.pak"]);
        assert_eq!(matched[1].mod_id, "m2");
        assert_eq!(missing, vec!["Not Installed Skin"]);
        assert_eq!(missing_details.len(), 1);
        assert_eq!(missing_details[0].gb_id, Some(999999));
        assert_eq!(missing_details[0].model_type, "Wip");
    }

    #[test]
    fn safe_remove_mod_dirs_refuses_paths_outside_mods_root() {
        let tmp = std::env::temp_dir().join(format!("unverum-del-test-{}", uuid::Uuid::new_v4()));
        let mods_root = tmp.join("mods");
        let inside = mods_root.join("ggst/MyMod");
        let outside = tmp.join("important_user_dir");
        fs::create_dir_all(&inside).unwrap();
        fs::create_dir_all(&outside).unwrap();

        safe_remove_mod_dirs_within(&[inside.clone(), outside.clone()], &mods_root);
        assert!(!inside.exists());
        assert!(outside.is_dir());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn merge_scanned_games_updates_moved_game_paths() {
        use crate::models::GameSource;

        let make_game = |root: &str, bin: &str, exe: &str, sig: bool, utoc: bool| InstalledGame {
            id: "ggst".into(),
            definition_id: Some("ggst".into()),
            name: "Guilty Gear -Strive-".into(),
            short_name: "GGST".into(),
            engine: "UE4".into(),
            install_dir: root.into(),
            paks_dir: format!("{}/RED/Content/Paks", root),
            mods_deploy_dir: format!("{}/RED/Content/Paks/~mods", root),
            content_dir: format!("{}/RED/Content", root),
            binaries_dir: Some(bin.into()),
            executable_path: Some(exe.into()),
            steam_app_id: Some("1384160".into()),
            gamebanana_id: Some(11534),
            source: GameSource::Steam,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: sig,
            uses_utoc: utoc,
            supports_sz_modlib: false,
            supports_ue4ss: true,
            has_eac: false,
            proton_launch_hint: None,
            notes: None,
            last_deployed_at: None,
            proton_override: None,
            use_gamemode: false,
            use_mangohud: false,
            extra_env: String::new(),
        };

        let mut existing = vec![make_game(
            "/old/library/GGST",
            "/old/library/GGST/RED/Binaries/Win64",
            "/old/library/GGST/GGST.exe",
            false,
            false,
        )];
        let scanned = vec![make_game(
            "/new/ssd/GGST",
            "/new/ssd/GGST/RED/Binaries/Win64",
            "/new/ssd/GGST/GGST.exe",
            true,
            true,
        )];

        merge_scanned_games(&mut existing, scanned);
        assert_eq!(existing.len(), 1);
        let g = &existing[0];
        assert_eq!(g.install_dir, "/new/ssd/GGST");
        assert_eq!(g.paks_dir, "/new/ssd/GGST/RED/Content/Paks");
        assert_eq!(g.mods_deploy_dir, "/new/ssd/GGST/RED/Content/Paks/~mods");
        assert_eq!(g.content_dir, "/new/ssd/GGST/RED/Content");
        assert_eq!(
            g.binaries_dir.as_deref(),
            Some("/new/ssd/GGST/RED/Binaries/Win64")
        );
        assert_eq!(
            g.executable_path.as_deref(),
            Some("/new/ssd/GGST/GGST.exe")
        );
        assert!(g.uses_sig);
        assert!(g.uses_utoc);
    }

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

    #[test]
    fn in_place_mod_replacement_preserves_state_and_disabled_paks() {
        let tmp = std::env::temp_dir().join(format!("unverum-replace-test-{}", uuid::Uuid::new_v4()));
        let mods_root = tmp.join("mods");
        let existing_dir = mods_root.join("ggst/MyCustomFolder");
        let staged_dir = mods_root.join("ggst/.staging-123");
        fs::create_dir_all(&existing_dir).unwrap();
        fs::create_dir_all(&staged_dir).unwrap();
        fs::write(existing_dir.join("Old.pak"), b"OLD").unwrap();
        fs::write(staged_dir.join("Main.pak"), b"NEW_MAIN").unwrap();
        fs::write(staged_dir.join("Alt.pak"), b"NEW_ALT").unwrap();

        let existing = ModItem {
            id: "mod-keep-id".into(),
            game_id: "ggst".into(),
            name: "Custom User Name".into(),
            folder_name: "MyCustomFolder".into(),
            folder_path: existing_dir.to_string_lossy().into(),
            enabled: false,
            priority: 7,
            author: Some("Author".into()),
            description: None,
            category: Some("Custom / Sub".into()),
            root_category: Some("Custom".into()),
            sub_category: Some("Sub".into()),
            version: None,
            preview_url: None,
            homepage_url: None,
            gamebanana_mod_id: Some(12345),
            gamebanana_model_type: Some("Mod".into()),
            gamebanana_date_updated: Some(1000),
            installed_at: "2026-01-01T00:00:00Z".into(),
            updated_at: None,
            size_bytes: 3,
            paks: vec![crate::models::PakFileEntry {
                relative_path: "Alt.pak".into(),
                enabled: false,
                has_utoc: false,
                has_ucas: false,
                has_sig: false,
                size_bytes: 3,
            }],
            has_ue4ss: false,
            has_logic_mods: false,
            has_sz_modlib: false,
            has_asset_replacements: false,
            file_count: 1,
        };

        let meta = UnverumModJson {
            submitter: Some("Author".into()),
            cat: Some("Skins / Sol".into()),
            root_cat: Some("Skins".into()),
            sub_cat: Some("Sol".into()),
            gamebanana_mod_id: Some(12345),
            gamebanana_model_type: Some("Mod".into()),
            gamebanana_date_updated: Some(2000),
            ..Default::default()
        };

        let replaced =
            replace_mod_folder_and_preserve_state(&existing, &staged_dir, &mods_root, meta, 2000)
                .unwrap();

        assert_eq!(replaced.id, "mod-keep-id");
        assert_eq!(replaced.priority, 7);
        assert!(!replaced.enabled);
        assert_eq!(replaced.name, "Custom User Name");
        assert_eq!(replaced.root_category.as_deref(), Some("Custom"));
        assert_eq!(replaced.sub_category.as_deref(), Some("Sub"));
        assert_eq!(replaced.category.as_deref(), Some("Custom / Sub"));
        assert_eq!(replaced.installed_at, "2026-01-01T00:00:00Z");
        assert!(replaced.updated_at.is_some());
        assert_eq!(replaced.gamebanana_date_updated, Some(2000));
        assert!(!existing_dir.join("Old.pak").exists());
        assert!(existing_dir.join("Main.pak").is_file());
        assert!(!staged_dir.exists());
        let alt = replaced.paks.iter().find(|p| p.relative_path == "Alt.pak").unwrap();
        assert!(!alt.enabled);
        let main = replaced.paks.iter().find(|p| p.relative_path == "Main.pak").unwrap();
        assert!(main.enabled);
        let _ = fs::remove_dir_all(&tmp);
    }
}
