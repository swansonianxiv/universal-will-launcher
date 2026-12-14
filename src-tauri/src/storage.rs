use crate::models::{AppSettings, AppStateData, ModItem, ModProfile, ProfileModState};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

pub struct AppState {
    pub inner: Mutex<AppStateData>,
    pub deploy_lock: tokio::sync::Mutex<()>,
    pub pending_deep_links: Mutex<Vec<String>>,
}

impl AppState {
    pub fn load() -> Self {
        let data = load_state_from_disk().unwrap_or_default();
        Self {
            inner: Mutex::new(data),
            deploy_lock: tokio::sync::Mutex::new(()),
            pending_deep_links: Mutex::new(Vec::new()),
        }
    }

    /// Acquire the state lock, recovering gracefully if a prior thread panicked.
    pub fn lock(&self) -> MutexGuard<'_, AppStateData> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn push_pending_deep_link(&self, uri: String) {
        self.pending_deep_links
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(uri);
    }

    pub fn take_pending_deep_links(&self) -> Vec<String> {
        let mut queue = self
            .pending_deep_links
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *queue)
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

pub fn resolve_mods_root_dir(settings: &AppSettings) -> PathBuf {
    if let Some(ref custom) = settings.custom_mods_dir {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            let dir = PathBuf::from(trimmed);
            if fs::create_dir_all(&dir).is_ok() {
                return dir;
            }
        }
    }
    mods_root_dir()
}

pub fn resolve_game_mods_dir(settings: &AppSettings, game_id: &str) -> PathBuf {
    let dir = resolve_mods_root_dir(settings).join(game_id);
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

pub fn load_state_from_path_or_backup(path: &Path) -> Option<AppStateData> {
    if let Ok(content) = fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str::<AppStateData>(&content) {
            return Some(parsed);
        }
    }
    let bak = path.with_extension("json.bak");
    if let Ok(content) = fs::read_to_string(&bak) {
        if let Ok(parsed) = serde_json::from_str::<AppStateData>(&content) {
            return Some(parsed);
        }
    }
    None
}

pub fn load_state_from_disk() -> Option<AppStateData> {
    load_state_from_path_or_backup(&state_file_path())
}

pub fn save_state_to_disk(data: &AppStateData) -> Result<(), String> {
    let path = state_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating state dir: {}", e))?;
    }
    let tmp = path.with_extension("json.tmp");
    let bak = path.with_extension("json.bak");
    let json = serde_json::to_string_pretty(data)
        .map_err(|e| format!("Failed serializing state: {}", e))?;
    fs::write(&tmp, json).map_err(|e| format!("Failed writing state temp file: {}", e))?;
    if path.is_file() {
        let _ = fs::copy(&path, &bak);
    }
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

/// Re-number a game's mods sequentially (`0..n`) in their current priority order.
pub fn normalize_game_mod_priorities(state: &mut AppStateData, game_id: &str) {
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
}

/// Remove deleted mod IDs from all profiles (active and inactive) for `game_id`.
pub fn prune_deleted_mods_from_profiles(
    state: &mut AppStateData,
    game_id: &str,
    removed_ids: &HashSet<String>,
) {
    if removed_ids.is_empty() {
        return;
    }
    let now = Utc::now().to_rfc3339();
    for profile in state.profiles.iter_mut().filter(|p| p.game_id == game_id) {
        let before = profile.mods.len();
        profile.mods.retain(|ms| !removed_ids.contains(&ms.mod_id));
        if profile.mods.len() != before {
            profile.updated_at = now.clone();
        }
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

    normalize_game_mod_priorities(state, game_id);

    state
        .settings
        .active_profiles
        .insert(game_id.to_string(), profile_id.to_string());
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareableModRef {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gb_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_type: Option<String>,
    pub priority: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_paks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareableProfileCode {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub game_id: String,
    pub mods: Vec<ShareableModRef>,
}

fn b64url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((input.len() * 4).div_ceil(3));
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        }
    }
    out
}

fn b64url_decode(input: &str) -> Result<Vec<u8>, String> {
    let val = |c: u8| -> Result<u32, String> {
        match c {
            b'A'..=b'Z' => Ok((c - b'A') as u32),
            b'a'..=b'z' => Ok((c - b'a' + 26) as u32),
            b'0'..=b'9' => Ok((c - b'0' + 52) as u32),
            b'-' | b'+' => Ok(62),
            b'_' | b'/' => Ok(63),
            _ => Err("Invalid character in share code".into()),
        }
    };
    let clean: Vec<u8> = input
        .bytes()
        .filter(|&b| !b.is_ascii_whitespace() && b != b'=')
        .collect();
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut i = 0;
    while i < clean.len() {
        let rem = clean.len() - i;
        if rem == 1 {
            return Err("Truncated share code".into());
        }
        let v0 = val(clean[i])?;
        let v1 = val(clean[i + 1])?;
        out.push(((v0 << 2) | (v1 >> 4)) as u8);
        if rem > 2 {
            let v2 = val(clean[i + 2])?;
            out.push((((v1 & 0x0F) << 4) | (v2 >> 2)) as u8);
            if rem > 3 {
                let v3 = val(clean[i + 3])?;
                out.push((((v2 & 0x03) << 6) | v3) as u8);
            }
        }
        i += 4;
    }
    Ok(out)
}

/// Encode a profile into a compact Grimoire-style shareable code (`uwl1:<base64url>`).
pub fn encode_profile_share_code(
    profile: &ModProfile,
    game_mods: &[ModItem],
) -> Result<String, String> {
    let mut enabled_refs: Vec<ShareableModRef> = profile
        .mods
        .iter()
        .filter(|ms| ms.enabled)
        .filter_map(|ms| {
            let m = game_mods.iter().find(|gm| gm.id == ms.mod_id)?;
            Some(ShareableModRef {
                name: m.name.clone(),
                gb_id: m.gamebanana_mod_id,
                model_type: m.gamebanana_model_type.clone(),
                priority: ms.priority,
                disabled_paks: ms.disabled_paks.clone(),
            })
        })
        .collect();
    enabled_refs.sort_by_key(|m| m.priority);

    let payload = ShareableProfileCode {
        name: profile.name.clone(),
        description: profile.description.clone(),
        game_id: profile.game_id.clone(),
        mods: enabled_refs,
    };
    let json = serde_json::to_vec(&payload)
        .map_err(|e| format!("Failed encoding share code: {}", e))?;
    Ok(format!("uwl1:{}", b64url_encode(&json)))
}

/// Decode a `uwl1:<base64url>` profile share code.
pub fn decode_profile_share_code(raw: &str) -> Result<ShareableProfileCode, String> {
    let trimmed = raw.trim();
    let body = trimmed
        .strip_prefix("uwl1:")
        .ok_or_else(|| "Invalid share code (expected a code starting with `uwl1:`).".to_string())?;
    let bytes = b64url_decode(body)?;
    serde_json::from_slice::<ShareableProfileCode>(&bytes)
        .map_err(|e| format!("Corrupted share code payload: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovers_state_from_backup_when_primary_is_corrupted() {
        let tmp = std::env::temp_dir().join(format!("unverum-state-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let primary = tmp.join("state.json");
        let backup = tmp.join("state.json.bak");

        let mut valid = AppStateData::default();
        valid.settings.theme = "carbon-ice".to_string();
        fs::write(&backup, serde_json::to_string(&valid).unwrap()).unwrap();
        fs::write(&primary, "{ truncated corrupt json").unwrap();

        let loaded = load_state_from_path_or_backup(&primary).expect("should recover from backup");
        assert_eq!(loaded.settings.theme, "carbon-ice");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn roundtrips_uwl1_profile_share_codes() {
        let profile = ModProfile {
            id: "profile-1".into(),
            game_id: "ggst".into(),
            name: "Tournament Safe".into(),
            description: "Clean HUD + skins".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            mods: vec![ProfileModState {
                mod_id: "mod-1".into(),
                enabled: true,
                priority: 0,
                disabled_paks: vec!["alt.pak".into()],
            }],
        };
        let mod_item = ModItem {
            id: "mod-1".into(),
            game_id: "ggst".into(),
            name: "Bridget Retro".into(),
            folder_name: "BridgetRetro".into(),
            folder_path: "/tmp/m".into(),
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
            gamebanana_mod_id: Some(543210),
            gamebanana_model_type: Some("Mod".into()),
            gamebanana_date_updated: None,
            installed_at: "2026-01-01T00:00:00Z".into(),
            updated_at: None,
            size_bytes: 123,
            paks: vec![],
            has_ue4ss: false,
            has_logic_mods: false,
            has_sz_modlib: false,
            has_asset_replacements: false,
            file_count: 1,
        };

        let code = encode_profile_share_code(&profile, &[mod_item]).unwrap();
        assert!(code.starts_with("uwl1:"));
        let decoded = decode_profile_share_code(&code).unwrap();
        assert_eq!(decoded.name, "Tournament Safe");
        assert_eq!(decoded.game_id, "ggst");
        assert_eq!(decoded.mods.len(), 1);
        assert_eq!(decoded.mods[0].gb_id, Some(543210));
        assert_eq!(decoded.mods[0].model_type.as_deref(), Some("Mod"));
        assert_eq!(decoded.mods[0].disabled_paks, vec!["alt.pak"]);
    }

    #[test]
    fn normalize_game_mod_priorities_closes_gaps_after_deletion() {
        let mut state = AppStateData::default();
        for (id, prio) in [("m1", 1), ("m2", 4), ("m3", 9)] {
            state.mods.push(ModItem {
                id: id.into(),
                game_id: "ggst".into(),
                name: id.into(),
                folder_name: id.into(),
                folder_path: format!("/tmp/{}", id),
                enabled: true,
                priority: prio,
                author: None,
                description: None,
                category: None,
                root_category: None,
                sub_category: None,
                version: None,
                preview_url: None,
                homepage_url: None,
                gamebanana_mod_id: None,
                gamebanana_model_type: None,
                gamebanana_date_updated: None,
                installed_at: "2026-01-01T00:00:00Z".into(),
                updated_at: None,
                size_bytes: 0,
                paks: vec![],
                has_ue4ss: false,
                has_logic_mods: false,
                has_sz_modlib: false,
                has_asset_replacements: false,
                file_count: 0,
            });
        }
        normalize_game_mod_priorities(&mut state, "ggst");
        let priorities: Vec<usize> = state.mods.iter().map(|m| m.priority).collect();
        assert_eq!(priorities, vec![0, 1, 2]);
    }

    #[test]
    fn prune_deleted_mods_from_profiles_drops_ids_from_inactive_profiles() {
        let mut state = AppStateData::default();
        state
            .settings
            .active_profiles
            .insert("ggst".into(), "p-active".into());
        state.profiles.push(ModProfile {
            id: "p-active".into(),
            game_id: "ggst".into(),
            name: "Active".into(),
            description: String::new(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            mods: vec![
                ProfileModState {
                    mod_id: "m1".into(),
                    enabled: true,
                    priority: 0,
                    disabled_paks: vec![],
                },
                ProfileModState {
                    mod_id: "m2".into(),
                    enabled: true,
                    priority: 1,
                    disabled_paks: vec![],
                },
            ],
        });
        state.profiles.push(ModProfile {
            id: "p-inactive".into(),
            game_id: "ggst".into(),
            name: "Inactive".into(),
            description: String::new(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            mods: vec![
                ProfileModState {
                    mod_id: "m1".into(),
                    enabled: true,
                    priority: 0,
                    disabled_paks: vec![],
                },
                ProfileModState {
                    mod_id: "m2".into(),
                    enabled: false,
                    priority: 1,
                    disabled_paks: vec![],
                },
            ],
        });
        state.profiles.push(ModProfile {
            id: "p-other-game".into(),
            game_id: "dbfz".into(),
            name: "DBFZ".into(),
            description: String::new(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            mods: vec![ProfileModState {
                mod_id: "m1".into(),
                enabled: true,
                priority: 0,
                disabled_paks: vec![],
            }],
        });

        let removed = HashSet::from(["m1".to_string()]);
        prune_deleted_mods_from_profiles(&mut state, "ggst", &removed);

        assert_eq!(state.profiles[0].mods.len(), 1);
        assert_eq!(state.profiles[0].mods[0].mod_id, "m2");
        assert_eq!(state.profiles[1].mods.len(), 1);
        assert_eq!(state.profiles[1].mods[0].mod_id, "m2");
        assert_eq!(state.profiles[2].mods.len(), 1);
        assert_eq!(state.profiles[2].mods[0].mod_id, "m1");
    }

    #[test]
    fn resolve_mods_root_dir_uses_custom_dir_and_falls_back_when_empty() {
        let tmp = std::env::temp_dir().join(format!("unverum-modsroot-{}", uuid::Uuid::new_v4()));
        let custom = tmp.join("custom_mods");

        let mut settings = AppSettings::default();
        assert_eq!(resolve_mods_root_dir(&settings), mods_root_dir());

        settings.custom_mods_dir = Some("   ".into());
        assert_eq!(resolve_mods_root_dir(&settings), mods_root_dir());

        settings.custom_mods_dir = Some(format!("  {}  ", custom.display()));
        let resolved = resolve_mods_root_dir(&settings);
        assert_eq!(resolved, custom);
        assert!(resolved.is_dir());

        let _ = fs::remove_dir_all(&tmp);
    }
}
