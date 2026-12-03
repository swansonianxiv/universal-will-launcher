use crate::models::{AppStateData, ModProfile, ProfileModState};
use chrono::Utc;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

pub struct AppState {
    pub inner: Mutex<AppStateData>,
}

impl AppState {
    pub fn load() -> Self {
        let data = load_state_from_disk().unwrap_or_default();
        Self {
            inner: Mutex::new(data),
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("unverum-linux");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn mods_root_dir() -> PathBuf {
    let dir = app_data_dir().join("mods");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn game_mods_dir(game_id: &str) -> PathBuf {
    let dir = mods_root_dir().join(game_id);
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn downloads_dir() -> PathBuf {
    let dir = app_data_dir().join("downloads");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn state_file_path() -> PathBuf {
    app_data_dir().join("state.json")
}

pub fn load_state_from_disk() -> Option<AppStateData> {
    let path = state_file_path();
    let content = fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}

pub fn save_state_to_disk(data: &AppStateData) -> Result<(), String> {
    let path = state_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating state dir: {}", e))?;
    }
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(data)
        .map_err(|e| format!("Failed serializing state: {}", e))?;
    fs::write(&tmp, json).map_err(|e| format!("Failed writing state temp file: {}", e))?;
    fs::rename(&tmp, &path).map_err(|e| format!("Failed finalizing state file: {}", e))?;
    Ok(())
}

/// Ensure a game has at least one profile ("Default") and an active profile ID in settings.
pub fn ensure_default_profile(state: &mut AppStateData, game_id: &str) -> String {
    let existing = state
        .profiles
        .iter()
        .find(|p| p.game_id == game_id)
        .map(|p| p.id.clone());

    if let Some(active) = state.settings.active_profiles.get(game_id).cloned() {
        if state
            .profiles
            .iter()
            .any(|p| p.id == active && p.game_id == game_id)
        {
            return active;
        }
    }

    if let Some(id) = existing {
        state
            .settings
            .active_profiles
            .insert(game_id.to_string(), id.clone());
        return id;
    }

    let now = Utc::now().to_rfc3339();
    let id = format!("profile-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    let mod_states: Vec<ProfileModState> = state
        .mods
        .iter()
        .filter(|m| m.game_id == game_id)
        .map(|m| ProfileModState {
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
        .collect();

    state.profiles.push(ModProfile {
        id: id.clone(),
        game_id: game_id.to_string(),
        name: "Default".to_string(),
        description: "Default mod loadout".to_string(),
        created_at: now.clone(),
        updated_at: now,
        mods: mod_states,
    });
    state
        .settings
        .active_profiles
        .insert(game_id.to_string(), id.clone());
    id
}

/// Snapshot current mod enabled/priority/pak state into the game's active profile.
pub fn sync_active_profile_from_mods(state: &mut AppStateData, game_id: &str) {
    let active_id = ensure_default_profile(state, game_id);
    let snapshot: Vec<ProfileModState> = state
        .mods
        .iter()
        .filter(|m| m.game_id == game_id)
        .map(|m| ProfileModState {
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
        .collect();

    if let Some(profile) = state.profiles.iter_mut().find(|p| p.id == active_id) {
        profile.mods = snapshot;
        profile.updated_at = Utc::now().to_rfc3339();
    }
}

/// Apply a profile's saved mod enabled/priority/pak state to the current mod list.
pub fn apply_profile_to_mods(state: &mut AppStateData, game_id: &str, profile_id: &str) -> Result<(), String> {
    let profile = state
        .profiles
        .iter()
        .find(|p| p.id == profile_id && p.game_id == game_id)
        .cloned()
        .ok_or_else(|| "Profile not found".to_string())?;

    let mut max_priority = profile.mods.iter().map(|m| m.priority).max().unwrap_or(0);

    for m in state.mods.iter_mut().filter(|m| m.game_id == game_id) {
        if let Some(saved) = profile.mods.iter().find(|s| s.mod_id == m.id) {
            m.enabled = saved.enabled;
            m.priority = saved.priority;
            for pak in &mut m.paks {
                pak.enabled = !saved.disabled_paks.contains(&pak.relative_path);
            }
        } else {
            m.enabled = false;
            max_priority += 1;
            m.priority = max_priority;
        }
    }

    // Normalize priorities sequentially
    let mut indices: Vec<usize> = state
        .mods
        .iter()
        .enumerate()
        .filter(|(_, m)| m.game_id == game_id)
        .map(|(i, _)| i)
        .collect();
    indices.sort_by_key(|&i| state.mods[i].priority);
    for (pos, idx) in indices.into_iter().enumerate() {
        state.mods[idx].priority = pos;
    }

    state
        .settings
        .active_profiles
        .insert(game_id.to_string(), profile_id.to_string());
    Ok(())
}
