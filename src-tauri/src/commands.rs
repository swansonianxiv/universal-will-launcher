use crate::gamebanana;
use crate::games::{builtin_game_catalog, find_definition_by_gamebanana_id, find_definition_by_id};
use crate::launcher;
use crate::models::{
    AppSettings, DeepLinkInstallPayload, DeployResult, DownloadTaskEvent, GameBananaCategory,
    GameBananaFeedResponse, GameBananaFile, GameBananaModSummary, GameDefinition,
    GameHealthStatus, InstalledGame, LaunchMode, ModConflict, ModItem, ModProfile, ProtocolStatus,
};
use crate::mods::{
    deploy_mods, detect_conflicts, extract_or_import_source, inspect_mod_folder,
    split_category_parts, unique_mod_destination, write_mod_metadata_json, UnverumModJson,
};
use crate::steam;
use crate::storage::{
    apply_profile_to_mods, decode_profile_share_code, encode_profile_share_code,
    ensure_default_profile, mods_root_dir, normalize_game_mod_priorities, save_state_to_disk,
    sync_active_profile_from_mods, AppState, ShareableProfileCode,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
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
            ex.paks_dir = sc.paks_dir;
            ex.mods_deploy_dir = sc.mods_deploy_dir;
            ex.content_dir = sc.content_dir;
            if ex.binaries_dir.is_none() {
                ex.binaries_dir = sc.binaries_dir;
            }
            if ex.executable_path.is_none() {
                ex.executable_path = sc.executable_path;
            }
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
    let updated = game.clone();
    save_state_to_disk(&data)?;
    Ok(updated)
}

#[tauri::command]
pub async fn get_game_health(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<GameHealthStatus, String> {
    let game = {
        let data = state.lock();
        data.games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())?
    };
    tauri::async_runtime::spawn_blocking(move || launcher::inspect_game_health(&game))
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
    let game_id_bg = game_id.clone();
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

        let (folder_name, dest_path) = unique_mod_destination(&game_id_bg, &derived_name);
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
    let (path_to_remove, remaining_mods) = {
        let mut data = state.lock();
        let pos = data
            .mods
            .iter()
            .position(|m| m.id == mod_id)
            .ok_or_else(|| "Mod not found".to_string())?;
        let removed = data.mods.remove(pos);
        normalize_game_mod_priorities(&mut data, &removed.game_id);
        sync_active_profile_from_mods(&mut data, &removed.game_id);
        save_state_to_disk(&data)?;
        let mut game_mods: Vec<ModItem> = data
            .mods
            .iter()
            .filter(|m| m.game_id == removed.game_id)
            .cloned()
            .collect();
        game_mods.sort_by_key(|m| m.priority);
        (PathBuf::from(removed.folder_path), game_mods)
    };

    let _ = tauri::async_runtime::spawn_blocking(move || {
        safe_remove_mod_dirs_within(&[path_to_remove], &mods_root_dir());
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
    let (paths_to_remove, remaining_mods) = {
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
        normalize_game_mod_priorities(&mut data, &game_id);
        sync_active_profile_from_mods(&mut data, &game_id);
        save_state_to_disk(&data)?;
        let mut game_mods: Vec<ModItem> = data
            .mods
            .iter()
            .filter(|m| m.game_id == game_id)
            .cloned()
            .collect();
        game_mods.sort_by_key(|m| m.priority);
        (paths, game_mods)
    };

    let _ = tauri::async_runtime::spawn_blocking(move || {
        safe_remove_mod_dirs_within(&paths_to_remove, &mods_root_dir());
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
) -> (Vec<crate::models::ProfileModState>, Vec<String>) {
    let mut mod_states: Vec<crate::models::ProfileModState> = Vec::new();
    let mut matched_ids = std::collections::HashSet::new();
    let mut missing_mods = Vec::new();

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
        }
    }

    (mod_states, missing_mods)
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

    let (mod_states, missing_mods) = match_shared_profile_mods(&decoded, &game_mods);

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

#[tauri::command]
pub async fn gb_download_and_install(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    mod_summary: GameBananaModSummary,
    file: GameBananaFile,
) -> Result<ModItem, String> {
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
    };

    let game_id_bg = game_id.clone();
    let mod_name_bg = mod_summary.name.clone();
    let extract_and_inspect = tauri::async_runtime::spawn_blocking(move || {
        let (folder_name, dest_path) = unique_mod_destination(&game_id_bg, &mod_name_bg);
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
        normalize_game_mod_priorities(&mut data, &game_id);
        item.priority = data.mods.iter().filter(|m| m.game_id == game_id).count();
        data.mods.push(item.clone());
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

#[tauri::command]
pub async fn resolve_unverum_uri(
    state: State<'_, AppState>,
    raw_uri: String,
) -> Result<DeepLinkResolved, String> {
    let payload = gamebanana::parse_unverum_uri(&raw_uri)?;
    let mod_summary = gamebanana::fetch_mod_details(&payload.model_type, payload.mod_id).await?;

    let matched_file = payload
        .file_id
        .and_then(|fid| mod_summary.files.iter().find(|f| f.id == fid).cloned())
        .or_else(|| mod_summary.files.first().cloned());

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
pub fn get_mods_storage_dir() -> String {
    crate::storage::mods_root_dir().to_string_lossy().to_string()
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
                    priority: 0,
                    disabled_paks: vec!["alt.pak".into()],
                },
                ShareableModRef {
                    name: "clean hud".into(),
                    gb_id: None,
                    priority: 1,
                    disabled_paks: vec![],
                },
                ShareableModRef {
                    name: "Not Installed Skin".into(),
                    gb_id: Some(999999),
                    priority: 2,
                    disabled_paks: vec![],
                },
            ],
        };

        let (matched, missing) = match_shared_profile_mods(&shared, &installed);
        assert_eq!(matched.len(), 2);
        assert_eq!(matched[0].mod_id, "m1");
        assert_eq!(matched[0].disabled_paks, vec!["alt.pak"]);
        assert_eq!(matched[1].mod_id, "m2");
        assert_eq!(missing, vec!["Not Installed Skin"]);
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
}
