use crate::gamebanana;
use crate::games::{builtin_game_catalog, find_definition_by_gamebanana_id, find_definition_by_id};
use crate::launcher;
use crate::models::{
    AppSettings, DeepLinkInstallPayload, DeployResult, DownloadTaskEvent, GameBananaCategory,
    GameBananaFeedResponse, GameBananaFile, GameBananaModSummary, GameDefinition,
    GameHealthStatus, InstalledGame, LaunchMode, ModConflict, ModItem, ModProfile, ProtocolStatus,
};
use crate::mods::{
    self, clean_deployed_mods, deploy_mods, detect_conflicts, extract_or_import_source,
    inspect_mod_folder, split_category_parts, unique_mod_destination, write_mod_metadata_json,
    UnverumModJson,
};
use crate::steam;
use crate::storage::{
    apply_profile_to_mods, ensure_default_profile, save_state_to_disk,
    sync_active_profile_from_mods, AppState,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use tauri::{AppHandle, Emitter, State};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPayload {
    pub catalog: Vec<GameDefinition>,
    pub games: Vec<InstalledGame>,
    pub mods: Vec<ModItem>,
    pub profiles: Vec<ModProfile>,
    pub settings: AppSettings,
    pub protocol_status: ProtocolStatus,
    pub detected_steam_roots: Vec<String>,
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

    // Backfill required_mod_args on previously saved games that predate this upgrade
    for g in existing.iter_mut() {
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
pub fn get_bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapPayload, String> {
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;

    let scanned = steam::scan_all_games(
        &data.settings.custom_steam_roots,
        &data.settings.custom_scan_dirs,
    );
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

    let steam_roots = steam::discover_steam_roots(&data.settings.custom_steam_roots)
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();

    Ok(BootstrapPayload {
        catalog: builtin_game_catalog(),
        games: data.games.clone(),
        mods: data.mods.clone(),
        profiles: data.profiles.clone(),
        settings: data.settings.clone(),
        protocol_status: launcher::check_protocol_status(),
        detected_steam_roots: steam_roots,
    })
}

#[tauri::command]
pub fn scan_games(state: State<'_, AppState>) -> Result<Vec<InstalledGame>, String> {
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
    let scanned = steam::scan_all_games(
        &data.settings.custom_steam_roots,
        &data.settings.custom_scan_dirs,
    );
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
pub fn add_custom_game(
    state: State<'_, AppState>,
    directory: String,
    definition_id: Option<String>,
    custom_name: Option<String>,
    gamebanana_id: Option<u64>,
) -> Result<InstalledGame, String> {
    let game = steam::inspect_single_game_directory(
        &directory,
        definition_id.as_deref(),
        custom_name,
        gamebanana_id,
    )?;

    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
    data.games.retain(|g| g.id != game_id);
    if data.settings.selected_game_id.as_deref() == Some(&game_id) {
        data.settings.selected_game_id = data.games.first().map(|g| g.id.clone());
    }
    save_state_to_disk(&data)?;
    Ok(data.games.clone())
}

#[tauri::command]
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
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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
pub fn get_game_health(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<GameHealthStatus, String> {
    let data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
    let game = data
        .games
        .iter()
        .find(|g| g.id == game_id)
        .ok_or_else(|| "Game not found".to_string())?;
    Ok(launcher::inspect_game_health(
        game,
        &data.settings.custom_steam_roots,
    ))
}

#[tauri::command]
pub fn sync_steam_launch_options_cmd(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<String, String> {
    let data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
    let game = data
        .games
        .iter()
        .find(|g| g.id == game_id)
        .ok_or_else(|| "Game not found".to_string())?;
    launcher::sync_steam_launch_options(game, &data.settings.custom_steam_roots)
}

#[tauri::command]
pub fn prepare_dbfz_eac(state: State<'_, AppState>, game_id: String) -> Result<String, String> {
    let data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
    let game = data
        .games
        .iter()
        .find(|g| g.id == game_id)
        .ok_or_else(|| "Game not found".to_string())?;
    launcher::prepare_dbfz_eac_bypass(game)
}

#[tauri::command]
pub fn import_local_mod(
    state: State<'_, AppState>,
    game_id: String,
    source_path: String,
    custom_name: Option<String>,
) -> Result<ModItem, String> {
    let src = Path::new(&source_path);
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

    let (folder_name, dest_path) = unique_mod_destination(&game_id, &derived_name);
    extract_or_import_source(src, &dest_path)?;

    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
    let next_priority = data.mods.iter().filter(|m| m.game_id == game_id).count();

    let item = inspect_mod_folder(
        &game_id,
        &folder_name,
        &dest_path,
        next_priority,
        Some(derived_name),
        None,
    );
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
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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

#[tauri::command]
pub fn delete_mod(state: State<'_, AppState>, mod_id: String) -> Result<String, String> {
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
    let pos = data
        .mods
        .iter()
        .position(|m| m.id == mod_id)
        .ok_or_else(|| "Mod not found".to_string())?;
    let removed = data.mods.remove(pos);
    let path = Path::new(&removed.folder_path);
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    }
    sync_active_profile_from_mods(&mut data, &removed.game_id);
    save_state_to_disk(&data)?;
    Ok(removed.game_id)
}

#[tauri::command]
pub fn get_mod_conflicts(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<Vec<ModConflict>, String> {
    let data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
    let game_mods: Vec<ModItem> = data
        .mods
        .iter()
        .filter(|m| m.game_id == game_id)
        .cloned()
        .collect();
    Ok(detect_conflicts(&game_mods))
}

#[tauri::command]
pub fn deploy_game_mods(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<DeployResult, String> {
    let (game, game_mods, mode) = {
        let data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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

    let result = deploy_mods(&game, &game_mods, &mode)?;

    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
    if let Some(g) = data.games.iter_mut().find(|g| g.id == game_id) {
        g.last_deployed_at = Some(Utc::now().to_rfc3339());
    }
    let _ = save_state_to_disk(&data);
    Ok(result)
}

#[tauri::command]
pub fn clean_game_mods(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<Vec<String>, String> {
    let game = {
        let data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
        data.games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or_else(|| "Game not found".to_string())?
    };
    clean_deployed_mods(&game)
}

#[tauri::command]
pub fn launch_game_cmd(
    state: State<'_, AppState>,
    game_id: String,
    modded: bool,
) -> Result<String, String> {
    let (game, game_mods, mode, auto_deploy, steam_roots) = {
        let data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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
            data.settings.custom_steam_roots.clone(),
        )
    };

    let msg = launcher::launch_game(&game, &game_mods, &mode, modded, auto_deploy, &steam_roots)?;

    if modded && auto_deploy {
        let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
        if let Some(g) = data.games.iter_mut().find(|g| g.id == game_id) {
            g.last_deployed_at = Some(Utc::now().to_rfc3339());
        }
        let _ = save_state_to_disk(&data);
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
) -> Result<ModProfile, String> {
    let trimmed = name.trim().to_string();
    if trimmed.is_empty() {
        return Err("Profile name cannot be empty".into());
    }
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
    let now = Utc::now().to_rfc3339();
    let mods_snapshot = if copy_from_current {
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
    Ok(profile)
}

#[tauri::command]
pub fn switch_profile(
    state: State<'_, AppState>,
    game_id: String,
    profile_id: String,
) -> Result<Vec<ModItem>, String> {
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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

#[tauri::command]
pub fn update_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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
    Command::new("xdg-open")
        .arg(&path)
        .spawn()
        .map_err(|e| format!("Failed opening path '{}': {}", path, e))?;
    Ok(())
}

#[tauri::command]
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
pub async fn gb_fetch_mod_details(
    model_type: String,
    mod_id: u64,
) -> Result<GameBananaModSummary, String> {
    gamebanana::fetch_mod_details(&model_type, mod_id).await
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

    let (folder_name, dest_path) = unique_mod_destination(&game_id, &mod_summary.name);
    let extract_res = extract_or_import_source(&archive_path, &dest_path);
    let _ = fs::remove_file(&archive_path);

    if let Err(err) = extract_res {
        let _ = fs::remove_dir_all(&dest_path);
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
    write_mod_metadata_json(&dest_path, &meta);

    let item = {
        let mut data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
        let next_priority = data.mods.iter().filter(|m| m.game_id == game_id).count();
        let item = inspect_mod_folder(
            &game_id,
            &folder_name,
            &dest_path,
            next_priority,
            Some(mod_summary.name.clone()),
            Some(meta),
        );
        data.mods.push(item.clone());
        sync_active_profile_from_mods(&mut data, &game_id);
        save_state_to_disk(&data)?;
        item
    };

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
        let data = state.inner.lock().map_err(|_| "State lock poisoned".to_string())?;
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
pub fn register_protocol() -> Result<ProtocolStatus, String> {
    launcher::register_unverum_protocol()
}

#[tauri::command]
pub fn get_protocol_status() -> ProtocolStatus {
    launcher::check_protocol_status()
}

#[tauri::command]
pub fn get_mods_storage_dir() -> String {
    mods::sanitize_folder_name("");
    crate::storage::mods_root_dir().to_string_lossy().to_string()
}
