use crate::models::{
    AddedGameResult, AppSettings, AppStateData, CreatedProfileResult, GameLoadoutState,
    GameSettingsPatch, ImportedProfileResult, InstalledGame, InstalledModResult,
    LibraryStateSnapshot, MissingSharedMod, ModItem, ModProfile, ProfileModState,
};
use crate::mods::{compute_deploy_slots, split_category_parts};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

pub struct AppState {
    inner: Mutex<AppStateData>,
    state_path: PathBuf,
    pub deploy_lock: tokio::sync::Mutex<()>,
    pending_deep_links: Mutex<Vec<String>>,
}

impl AppState {
    pub fn load() -> Self {
        Self::with_path(state_file_path())
    }

    pub fn with_path(state_path: PathBuf) -> Self {
        let data = load_state_from_path_or_backup(&state_path).unwrap_or_default();
        Self {
            inner: Mutex::new(data),
            state_path,
            deploy_lock: tokio::sync::Mutex::new(()),
            pending_deep_links: Mutex::new(Vec::new()),
        }
    }

    /// Acquire the state lock, recovering gracefully if a prior thread panicked.
    fn lock(&self) -> MutexGuard<'_, AppStateData> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn read<R>(&self, f: impl FnOnce(&AppStateData) -> R) -> R {
        let data = self.lock();
        f(&data)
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

    fn save(&self, data: &AppStateData) -> Result<(), String> {
        save_state_to_path(&self.state_path, data)
    }

    pub fn apply_bootstrap(
        &self,
        scanned: Vec<InstalledGame>,
    ) -> (Vec<InstalledGame>, Vec<ModItem>, Vec<ModProfile>, AppSettings) {
        let mut data = self.lock();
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

        let _ = self.save(&data);
        (
            data.games.clone(),
            data.mods.clone(),
            data.profiles.clone(),
            data.settings.clone(),
        )
    }

    pub fn apply_scanned_games(
        &self,
        scanned: Vec<InstalledGame>,
        detected_steam_roots: Vec<String>,
    ) -> Result<LibraryStateSnapshot, String> {
        let mut data = self.lock();
        merge_scanned_games(&mut data.games, scanned);
        let game_ids: Vec<String> = data.games.iter().map(|g| g.id.clone()).collect();
        for gid in &game_ids {
            ensure_default_profile(&mut data, gid);
        }
        if data.settings.selected_game_id.is_none() {
            data.settings.selected_game_id = data.games.first().map(|g| g.id.clone());
        }
        self.save(&data)?;
        Ok(build_library_snapshot(&data, Some(detected_steam_roots)))
    }

    pub fn upsert_custom_game(&self, game: InstalledGame) -> Result<AddedGameResult, String> {
        let mut data = self.lock();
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
        self.save(&data)?;
        Ok(AddedGameResult {
            game,
            library: build_library_snapshot(&data, None),
        })
    }

    pub fn remove_game(&self, game_id: &str) -> Result<LibraryStateSnapshot, String> {
        let mut data = self.lock();
        data.games.retain(|g| g.id != game_id);
        data.mods.retain(|m| m.game_id != game_id);
        data.profiles.retain(|p| p.game_id != game_id);
        data.settings.active_profiles.remove(game_id);
        if data.settings.selected_game_id.as_deref() == Some(game_id) {
            data.settings.selected_game_id = data.games.first().map(|g| g.id.clone());
        }
        self.save(&data)?;
        Ok(build_library_snapshot(&data, None))
    }

    pub fn patch_game_settings(&self, patch: GameSettingsPatch) -> Result<InstalledGame, String> {
        let mut data = self.lock();
        let game = data
            .games
            .iter_mut()
            .find(|g| g.id == patch.game_id)
            .ok_or_else(|| "Game not found".to_string())?;

        if let Some(cmd_opt) = patch.custom_launch_command {
            game.custom_launch_command = cmd_opt.filter(|s| !s.trim().is_empty());
        }
        if let Some(args) = patch.launch_args {
            game.launch_args = args;
        }
        if let Some(gb_opt) = patch.gamebanana_id {
            game.gamebanana_id = gb_opt;
        }
        if let Some(mode) = patch.launch_mode {
            game.launch_mode = mode;
        }
        if let Some(force) = patch.force_mod_launch_options {
            game.force_mod_launch_options = force;
        }
        if let Some(req_args) = patch.required_mod_args {
            game.required_mod_args = req_args
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        if let Some(req_dlls) = patch.required_dll_overrides {
            game.required_dll_overrides = req_dlls
                .into_iter()
                .map(|s| s.trim().trim_end_matches(".dll").to_lowercase())
                .filter(|s| !s.is_empty())
                .collect();
        }
        if let Some(proton_opt) = patch.proton_override {
            game.proton_override = proton_opt
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
        if let Some(gm) = patch.use_gamemode {
            game.use_gamemode = gm;
        }
        if let Some(mh) = patch.use_mangohud {
            game.use_mangohud = mh;
        }
        if let Some(env) = patch.extra_env {
            game.extra_env = env.trim().to_string();
        }

        let updated = game.clone();
        self.save(&data)?;
        Ok(updated)
    }

    pub fn mark_game_deployed(&self, game_id: &str) {
        let mut data = self.lock();
        if let Some(g) = data.games.iter_mut().find(|g| g.id == game_id) {
            g.last_deployed_at = Some(Utc::now().to_rfc3339());
        }
        let _ = self.save(&data);
    }

    pub fn add_mod(&self, game_id: &str, mut item: ModItem) -> Result<InstalledModResult, String> {
        let mut data = self.lock();
        normalize_game_mod_priorities(&mut data, game_id);
        item.priority = data.mods.iter().filter(|m| m.game_id == game_id).count();
        data.mods.push(item.clone());
        sync_active_profile_from_mods(&mut data, game_id);
        self.save(&data)?;
        Ok(InstalledModResult {
            mod_item: item,
            loadout: build_loadout_state(&data, game_id),
        })
    }

    pub fn replace_or_add_mod(
        &self,
        game_id: &str,
        mut item: ModItem,
        replace_mod_id: Option<&str>,
        preserve: impl FnOnce(&ModItem, ModItem) -> ModItem,
    ) -> Result<InstalledModResult, String> {
        let mut data = self.lock();
        if let Some(pos) = replace_mod_id
            .and_then(|tid| data.mods.iter().position(|m| m.id == tid && m.game_id == game_id))
        {
            let preserved = preserve(&data.mods[pos], item);
            data.mods[pos] = preserved.clone();
            item = preserved;
        } else {
            normalize_game_mod_priorities(&mut data, game_id);
            item.priority = data.mods.iter().filter(|m| m.game_id == game_id).count();
            data.mods.push(item.clone());
        }
        sync_active_profile_from_mods(&mut data, game_id);
        self.save(&data)?;
        Ok(InstalledModResult {
            mod_item: item,
            loadout: build_loadout_state(&data, game_id),
        })
    }

    pub fn toggle_mod(&self, mod_id: &str, enabled: bool) -> Result<GameLoadoutState, String> {
        let mut data = self.lock();
        let game_id = {
            let m = data
                .mods
                .iter_mut()
                .find(|m| m.id == mod_id)
                .ok_or_else(|| "Mod not found".to_string())?;
            m.enabled = enabled;
            m.game_id.clone()
        };
        sync_active_profile_from_mods(&mut data, &game_id);
        self.save(&data)?;
        Ok(build_loadout_state(&data, &game_id))
    }

    pub fn toggle_mod_pak(
        &self,
        mod_id: &str,
        relative_path: &str,
        enabled: bool,
    ) -> Result<GameLoadoutState, String> {
        let mut data = self.lock();
        let game_id = {
            let m = data
                .mods
                .iter_mut()
                .find(|m| m.id == mod_id)
                .ok_or_else(|| "Mod not found".to_string())?;
            if let Some(pak) = m.paks.iter_mut().find(|p| p.relative_path == relative_path) {
                pak.enabled = enabled;
            }
            m.game_id.clone()
        };
        sync_active_profile_from_mods(&mut data, &game_id);
        self.save(&data)?;
        Ok(build_loadout_state(&data, &game_id))
    }

    pub fn reorder_mods(
        &self,
        game_id: &str,
        ordered_mod_ids: &[String],
    ) -> Result<GameLoadoutState, String> {
        let mut data = self.lock();
        let rank: HashMap<&str, usize> = ordered_mod_ids
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();
        let offset = ordered_mod_ids.len();
        let mut indices: Vec<usize> = data
            .mods
            .iter()
            .enumerate()
            .filter(|(_, m)| m.game_id == game_id)
            .map(|(i, _)| i)
            .collect();
        indices.sort_by_key(|&i| {
            let m = &data.mods[i];
            match rank.get(m.id.as_str()) {
                Some(&pos) => (0usize, pos),
                None => (1usize, offset.saturating_add(m.priority)),
            }
        });
        for (pos, idx) in indices.into_iter().enumerate() {
            data.mods[idx].priority = pos;
        }
        sync_active_profile_from_mods(&mut data, game_id);
        self.save(&data)?;
        Ok(build_loadout_state(&data, game_id))
    }

    pub fn rename_mod(&self, mod_id: &str, new_name: &str) -> Result<GameLoadoutState, String> {
        let trimmed = new_name.trim().to_string();
        if trimmed.is_empty() {
            return Err("Mod name cannot be empty".into());
        }
        let mut data = self.lock();
        let game_id = {
            let m = data
                .mods
                .iter_mut()
                .find(|m| m.id == mod_id)
                .ok_or_else(|| "Mod not found".to_string())?;
            m.name = trimmed;
            m.game_id.clone()
        };
        self.save(&data)?;
        Ok(build_loadout_state(&data, &game_id))
    }

    pub fn update_mod_categories(
        &self,
        mod_id: &str,
        combined: Option<String>,
        root: Option<String>,
        sub: Option<String>,
    ) -> Result<(PathBuf, GameLoadoutState), String> {
        let mut data = self.lock();
        let (folder_path, game_id) = {
            let m = data
                .mods
                .iter_mut()
                .find(|m| m.id == mod_id)
                .ok_or_else(|| "Mod not found".to_string())?;
            m.category = combined;
            m.root_category = root;
            m.sub_category = sub;
            (PathBuf::from(&m.folder_path), m.game_id.clone())
        };
        self.save(&data)?;
        Ok((folder_path, build_loadout_state(&data, &game_id)))
    }

    pub fn delete_single_mod(
        &self,
        mod_id: &str,
    ) -> Result<(PathBuf, Vec<PathBuf>, GameLoadoutState), String> {
        let mut data = self.lock();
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
        self.save(&data)?;
        let allowed_roots = allowed_mods_roots(&data.settings);
        let loadout = build_loadout_state(&data, &removed.game_id);
        Ok((PathBuf::from(removed.folder_path), allowed_roots, loadout))
    }

    pub fn bulk_set_mods_enabled(
        &self,
        game_id: &str,
        mod_ids: &[String],
        enabled: bool,
    ) -> Result<GameLoadoutState, String> {
        let id_set: HashSet<&str> = mod_ids.iter().map(String::as_str).collect();
        let mut data = self.lock();
        for m in data
            .mods
            .iter_mut()
            .filter(|m| m.game_id == game_id && id_set.contains(m.id.as_str()))
        {
            m.enabled = enabled;
        }
        sync_active_profile_from_mods(&mut data, game_id);
        self.save(&data)?;
        Ok(build_loadout_state(&data, game_id))
    }

    pub fn bulk_delete_mods(
        &self,
        game_id: &str,
        mod_ids: &[String],
    ) -> Result<(Vec<PathBuf>, Vec<PathBuf>, GameLoadoutState), String> {
        let id_set: HashSet<String> = mod_ids.iter().cloned().collect();
        let mut data = self.lock();
        let mut paths = Vec::new();
        data.mods.retain(|m| {
            if m.game_id == game_id && id_set.contains(&m.id) {
                paths.push(PathBuf::from(&m.folder_path));
                false
            } else {
                true
            }
        });
        prune_deleted_mods_from_profiles(&mut data, game_id, &id_set);
        normalize_game_mod_priorities(&mut data, game_id);
        sync_active_profile_from_mods(&mut data, game_id);
        self.save(&data)?;
        let allowed_roots = allowed_mods_roots(&data.settings);
        let loadout = build_loadout_state(&data, game_id);
        Ok((paths, allowed_roots, loadout))
    }

    pub fn create_profile(
        &self,
        game_id: &str,
        name: &str,
        description: String,
        copy_from_current: bool,
        source_profile_id: Option<&str>,
    ) -> Result<CreatedProfileResult, String> {
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() {
            return Err("Profile name cannot be empty".into());
        }
        let mut data = self.lock();
        sync_active_profile_from_mods(&mut data, game_id);
        let now = Utc::now().to_rfc3339();
        let mods_snapshot = if let Some(src_id) = source_profile_id {
            data.profiles
                .iter()
                .find(|p| p.id == src_id && p.game_id == game_id)
                .map(|p| p.mods.clone())
                .ok_or_else(|| "Source profile not found".to_string())?
        } else if copy_from_current {
            snapshot_game_mods(&data.mods, game_id)
        } else {
            data.mods
                .iter()
                .filter(|m| m.game_id == game_id)
                .map(|m| ProfileModState {
                    mod_id: m.id.clone(),
                    enabled: false,
                    priority: m.priority,
                    disabled_paks: Vec::new(),
                })
                .collect()
        };

        let profile = ModProfile {
            id: format!("profile-{}", &uuid::Uuid::new_v4().to_string()[..8]),
            game_id: game_id.to_string(),
            name: trimmed,
            description,
            created_at: now.clone(),
            updated_at: now,
            mods: mods_snapshot,
        };
        data.profiles.push(profile.clone());
        apply_profile_to_mods(&mut data, game_id, &profile.id)?;
        self.save(&data)?;
        Ok(CreatedProfileResult {
            profile,
            loadout: build_loadout_state(&data, game_id),
        })
    }

    pub fn switch_profile(
        &self,
        game_id: &str,
        profile_id: &str,
    ) -> Result<GameLoadoutState, String> {
        let mut data = self.lock();
        sync_active_profile_from_mods(&mut data, game_id);
        apply_profile_to_mods(&mut data, game_id, profile_id)?;
        self.save(&data)?;
        Ok(build_loadout_state(&data, game_id))
    }

    pub fn rename_profile(
        &self,
        profile_id: &str,
        name: &str,
        description: String,
    ) -> Result<GameLoadoutState, String> {
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() {
            return Err("Profile name cannot be empty".into());
        }
        let mut data = self.lock();
        let game_id = {
            let p = data
                .profiles
                .iter_mut()
                .find(|p| p.id == profile_id)
                .ok_or_else(|| "Profile not found".to_string())?;
            p.name = trimmed;
            p.description = description;
            p.updated_at = Utc::now().to_rfc3339();
            p.game_id.clone()
        };
        self.save(&data)?;
        Ok(build_loadout_state(&data, &game_id))
    }

    pub fn delete_profile(
        &self,
        game_id: &str,
        profile_id: &str,
    ) -> Result<GameLoadoutState, String> {
        let mut data = self.lock();
        let count = data.profiles.iter().filter(|p| p.game_id == game_id).count();
        if count <= 1 {
            return Err("Cannot delete the last remaining profile for a game.".into());
        }
        data.profiles.retain(|p| p.id != profile_id);
        let next_active = ensure_default_profile(&mut data, game_id);
        apply_profile_to_mods(&mut data, game_id, &next_active)?;
        self.save(&data)?;
        Ok(build_loadout_state(&data, game_id))
    }

    pub fn export_profile_code(&self, game_id: &str, profile_id: &str) -> Result<String, String> {
        let data = self.lock();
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

    pub fn import_profile_code(
        &self,
        game_id: &str,
        code: &str,
    ) -> Result<ImportedProfileResult, String> {
        let decoded = decode_profile_share_code(code)?;
        let mut data = self.lock();
        // Preserve edits made to the currently active profile before switching to the imported one.
        sync_active_profile_from_mods(&mut data, game_id);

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
            game_id: game_id.to_string(),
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
        apply_profile_to_mods(&mut data, game_id, &profile.id)?;
        self.save(&data)?;

        Ok(ImportedProfileResult {
            profile,
            loadout: build_loadout_state(&data, game_id),
            matched_count,
            missing_mods,
            missing_mod_details,
            source_game_id,
            game_mismatch,
        })
    }

    pub fn update_settings(&self, settings: AppSettings) -> Result<AppSettings, String> {
        let mut data = self.lock();
        data.settings = settings.clone();
        self.save(&data)?;
        Ok(settings)
    }
}

fn build_library_snapshot(
    data: &AppStateData,
    detected_steam_roots: Option<Vec<String>>,
) -> LibraryStateSnapshot {
    LibraryStateSnapshot {
        games: data.games.clone(),
        mods: data.mods.clone(),
        profiles: data.profiles.clone(),
        settings: data.settings.clone(),
        detected_steam_roots,
    }
}

fn build_loadout_state(data: &AppStateData, game_id: &str) -> GameLoadoutState {
    let mut mods: Vec<ModItem> = data
        .mods
        .iter()
        .filter(|m| m.game_id == game_id)
        .cloned()
        .collect();
    mods.sort_by_key(|m| m.priority);
    let profiles: Vec<ModProfile> = data
        .profiles
        .iter()
        .filter(|p| p.game_id == game_id)
        .cloned()
        .collect();
    let active_profile_id = data
        .settings
        .active_profiles
        .get(game_id)
        .cloned()
        .or_else(|| profiles.first().map(|p| p.id.clone()));
    let deploy_slots = compute_deploy_slots(&mods);

    GameLoadoutState {
        game_id: game_id.to_string(),
        mods,
        profiles,
        active_profile_id,
        deploy_slots,
    }
}

pub fn compute_all_deploy_slots(games: &[InstalledGame], mods: &[ModItem]) -> HashMap<String, String> {
    let mut all = HashMap::new();
    for g in games {
        let game_mods: Vec<ModItem> = mods
            .iter()
            .filter(|m| m.game_id == g.id)
            .cloned()
            .collect();
        all.extend(compute_deploy_slots(&game_mods));
    }
    all
}

fn snapshot_game_mods(mods: &[ModItem], game_id: &str) -> Vec<ProfileModState> {
    mods.iter()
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
        .collect()
}

pub fn merge_scanned_games(existing: &mut Vec<InstalledGame>, scanned: Vec<InstalledGame>) {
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
            if ex.proton_launch_hint.is_none() {
                ex.proton_launch_hint = sc.proton_launch_hint;
            }
        } else {
            existing.push(sc);
        }
    }

    // Migrate old GGST default (`-fileopenlog` caused Steam optional-parameter prompts & Proton
    // launch issues on Strive) without restoring intentionally cleared args/overrides.
    for g in existing.iter_mut() {
        if g.definition_id.as_deref() == Some("ggst")
            && g.required_mod_args.len() == 1
            && g.required_mod_args[0].eq_ignore_ascii_case("-fileopenlog")
        {
            g.required_mod_args.clear();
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

pub fn app_data_dir() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("unverum-linux");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn mods_root_path() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("unverum-linux").join("mods")
}

/// Resolve the configured mods root path without creating directories on disk.
pub fn resolve_mods_root_path(settings: &AppSettings) -> PathBuf {
    if let Some(ref custom) = settings.custom_mods_dir {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    mods_root_path()
}

/// Return deduplicated candidate mods roots (active configured root and default root)
/// so older mods remain removable and replaceable after `custom_mods_dir` changes.
pub fn allowed_mods_roots(settings: &AppSettings) -> Vec<PathBuf> {
    let mut roots = vec![resolve_mods_root_path(settings)];
    let default_root = mods_root_path();
    if !roots.contains(&default_root) {
        roots.push(default_root);
    }
    roots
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
    let dir = mods_root_path();
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn resolve_game_mods_dir(settings: &AppSettings, game_id: &str) -> Result<PathBuf, String> {
    if Path::new(game_id).file_name() != Some(game_id.as_ref()) {
        return Err("Invalid game directory name".into());
    }
    let dir = resolve_mods_root_dir(settings).join(game_id);
    match fs::create_dir(&dir) {
        Ok(()) => Ok(dir),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists
            && dir.symlink_metadata().is_ok_and(|m| m.is_dir()) => Ok(dir),
        Err(e) => Err(format!("Cannot use game mods directory: {e}")),
    }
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

fn save_state_to_path(path: &Path, data: &AppStateData) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating state dir: {}", e))?;
    }
    let tmp = path.with_extension("json.tmp");
    let bak = path.with_extension("json.bak");
    let json = serde_json::to_string_pretty(data)
        .map_err(|e| format!("Failed serializing state: {}", e))?;
    fs::write(&tmp, json).map_err(|e| format!("Failed writing state temp file: {}", e))?;
    if path.is_file() {
        let _ = fs::copy(path, &bak);
    }
    fs::rename(&tmp, path).map_err(|e| format!("Failed finalizing state file: {}", e))?;
    Ok(())
}

/// Ensure a game has at least one profile ("Default") and an active profile ID in settings.
fn ensure_default_profile(state: &mut AppStateData, game_id: &str) -> String {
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
    let mod_states = snapshot_game_mods(&state.mods, game_id);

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
fn sync_active_profile_from_mods(state: &mut AppStateData, game_id: &str) {
    let active_id = ensure_default_profile(state, game_id);
    let snapshot = snapshot_game_mods(&state.mods, game_id);

    if let Some(profile) = state.profiles.iter_mut().find(|p| p.id == active_id) {
        profile.mods = snapshot;
        profile.updated_at = Utc::now().to_rfc3339();
    }
}

/// Re-number a game's mods sequentially (`0..n`) in their current priority order.
fn normalize_game_mod_priorities(state: &mut AppStateData, game_id: &str) {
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
fn prune_deleted_mods_from_profiles(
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
fn apply_profile_to_mods(
    state: &mut AppStateData,
    game_id: &str,
    profile_id: &str,
) -> Result<(), String> {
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

pub fn match_shared_profile_mods(
    decoded: &ShareableProfileCode,
    game_mods: &[ModItem],
) -> (Vec<ProfileModState>, Vec<String>, Vec<MissingSharedMod>) {
    let mut mod_states: Vec<ProfileModState> = Vec::new();
    let mut matched_ids = HashSet::new();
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
            mod_states.push(ProfileModState {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{GameSource, LaunchMode};

    #[test]
    fn game_mods_directory_requires_a_real_child_directory() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let settings = AppSettings {
            custom_mods_dir: Some(root.to_string_lossy().into_owned()),
            ..Default::default()
        };
        for invalid in ["", ".", "..", "../game", "/game", "game/sub"] {
            assert!(resolve_game_mods_dir(&settings, invalid).is_err());
        }
        for _ in 0..2 {
            assert_eq!(resolve_game_mods_dir(&settings, "game").unwrap(), root.join("game"));
        }
        std::os::unix::fs::symlink(root.join("game"), root.join("alias")).unwrap();
        assert!(resolve_game_mods_dir(&settings, "alias").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    fn sample_game(id: &str, root: &str) -> InstalledGame {
        InstalledGame {
            id: id.into(),
            definition_id: Some(id.into()),
            name: "Guilty Gear -Strive-".into(),
            short_name: "GGST".into(),
            engine: "UE4".into(),
            install_dir: root.into(),
            paks_dir: format!("{}/RED/Content/Paks", root),
            mods_deploy_dir: format!("{}/RED/Content/Paks/~mods", root),
            content_dir: format!("{}/RED/Content", root),
            binaries_dir: Some(format!("{}/RED/Binaries/Win64", root)),
            executable_path: Some(format!("{}/GGST.exe", root)),
            steam_app_id: Some("1384160".into()),
            gamebanana_id: Some(11534),
            source: GameSource::Steam,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: true,
            has_eac: false,
            proton_launch_hint: None,
            notes: None,
            last_deployed_at: None,
            proton_override: Some("GE-Proton9-20".into()),
            use_gamemode: false,
            use_mangohud: false,
            extra_env: String::new(),
        }
    }

    fn sample_mod(id: &str, game_id: &str, name: &str, prio: usize) -> ModItem {
        ModItem {
            id: id.into(),
            game_id: game_id.into(),
            name: name.into(),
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
        }
    }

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
        let mut mod_item = sample_mod("mod-1", "ggst", "Bridget Retro", 0);
        mod_item.gamebanana_mod_id = Some(543210);
        mod_item.gamebanana_model_type = Some("Mod".into());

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
    fn patch_game_settings_preserves_omitted_proton_override_and_clears_explicit_null() {
        let tmp = std::env::temp_dir().join(format!("unverum-patch-test-{}", uuid::Uuid::new_v4()));
        let store = AppState::with_path(tmp.join("state.json"));
        store.upsert_custom_game(sample_game("ggst", "/games/GGST")).unwrap();

        // JSON omitting protonOverride must NOT clear it.
        let partial: GameSettingsPatch =
            serde_json::from_str(r#"{"gameId":"ggst","launchMode":"directProton"}"#).unwrap();
        let updated = store.patch_game_settings(partial).unwrap();
        assert_eq!(updated.launch_mode, LaunchMode::DirectProton);
        assert_eq!(updated.proton_override.as_deref(), Some("GE-Proton9-20"));

        // JSON with explicit null MUST clear it.
        let clear: GameSettingsPatch =
            serde_json::from_str(r#"{"gameId":"ggst","protonOverride":null}"#).unwrap();
        let cleared = store.patch_game_settings(clear).unwrap();
        assert_eq!(cleared.proton_override, None);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn reorder_mods_handles_partial_id_list_without_priority_collisions() {
        let tmp = std::env::temp_dir().join(format!("unverum-reorder-{}", uuid::Uuid::new_v4()));
        let store = AppState::with_path(tmp.join("state.json"));
        store.upsert_custom_game(sample_game("ggst", "/games/GGST")).unwrap();
        store.add_mod("ggst", sample_mod("m1", "ggst", "A", 0)).unwrap();
        store.add_mod("ggst", sample_mod("m2", "ggst", "B", 1)).unwrap();
        store.add_mod("ggst", sample_mod("m3", "ggst", "C", 2)).unwrap();

        // Only pass m3 and m1; m2 must end up at priority 2 without colliding with m1/m3.
        let loadout = store
            .reorder_mods("ggst", &["m3".into(), "m1".into()])
            .unwrap();
        let ids: Vec<&str> = loadout.mods.iter().map(|m| m.id.as_str()).collect();
        let prios: Vec<usize> = loadout.mods.iter().map(|m| m.priority).collect();
        assert_eq!(ids, vec!["m3", "m1", "m2"]);
        assert_eq!(prios, vec![0, 1, 2]);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn import_profile_code_syncs_active_profile_before_switching() {
        let tmp = std::env::temp_dir().join(format!("unverum-import-sync-{}", uuid::Uuid::new_v4()));
        let store = AppState::with_path(tmp.join("state.json"));
        store.upsert_custom_game(sample_game("ggst", "/games/GGST")).unwrap();
        store.add_mod("ggst", sample_mod("m1", "ggst", "Skin A", 0)).unwrap();
        let default_id = store
            .read(|d| d.settings.active_profiles.get("ggst").cloned())
            .unwrap();

        // Disable m1 in the default profile, then import a share code that enables m1.
        store.toggle_mod("m1", false).unwrap();
        let code = encode_profile_share_code(
            &ModProfile {
                id: "ext".into(),
                game_id: "ggst".into(),
                name: "Shared".into(),
                description: String::new(),
                created_at: String::new(),
                updated_at: String::new(),
                mods: vec![ProfileModState {
                    mod_id: "m1".into(),
                    enabled: true,
                    priority: 0,
                    disabled_paks: vec![],
                }],
            },
            &[sample_mod("m1", "ggst", "Skin A", 0)],
        )
        .unwrap();

        let imported = store.import_profile_code("ggst", &code).unwrap();
        assert!(imported.loadout.mods[0].enabled);

        // Switching back to Default must preserve that m1 was disabled.
        let back = store.switch_profile("ggst", &default_id).unwrap();
        assert!(!back.mods[0].enabled);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn delete_profile_and_remove_game_leave_consistent_state_on_disk() {
        let tmp = std::env::temp_dir().join(format!("unverum-del-state-{}", uuid::Uuid::new_v4()));
        let state_path = tmp.join("state.json");
        let store = AppState::with_path(state_path.clone());
        store.upsert_custom_game(sample_game("ggst", "/games/GGST")).unwrap();
        store.add_mod("ggst", sample_mod("m1", "ggst", "Skin A", 0)).unwrap();

        let created = store
            .create_profile("ggst", "Empty", String::new(), false, None)
            .unwrap();
        assert!(!created.loadout.mods[0].enabled);

        // Deleting the active Empty profile restores Default and enables m1 in one call.
        let after_del = store.delete_profile("ggst", &created.profile.id).unwrap();
        assert_eq!(after_del.profiles.len(), 1);
        assert!(after_del.mods[0].enabled);

        // Removing the game cleans up orphaned mods, profiles, and active_profiles.
        let lib = store.remove_game("ggst").unwrap();
        assert!(lib.games.is_empty());
        assert!(lib.mods.is_empty());
        assert!(lib.profiles.is_empty());
        assert!(!lib.settings.active_profiles.contains_key("ggst"));

        // Reloading from disk confirms persistence.
        let reloaded = AppState::with_path(state_path);
        assert!(reloaded.read(|d| d.games.is_empty() && d.mods.is_empty() && d.profiles.is_empty()));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn normalize_game_mod_priorities_closes_gaps_after_deletion() {
        let mut state = AppStateData::default();
        for (id, prio) in [("m1", 1), ("m2", 4), ("m3", 9)] {
            state.mods.push(sample_mod(id, "ggst", id, prio));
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
        for (id, game_id, mods) in [
            (
                "p-active",
                "ggst",
                vec![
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
            ),
            (
                "p-inactive",
                "ggst",
                vec![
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
            ),
            (
                "p-other-game",
                "dbfz",
                vec![ProfileModState {
                    mod_id: "m1".into(),
                    enabled: true,
                    priority: 0,
                    disabled_paks: vec![],
                }],
            ),
        ] {
            state.profiles.push(ModProfile {
                id: id.into(),
                game_id: game_id.into(),
                name: id.into(),
                description: String::new(),
                created_at: "2026-01-01T00:00:00Z".into(),
                updated_at: "2026-01-01T00:00:00Z".into(),
                mods,
            });
        }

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
        assert_eq!(resolve_mods_root_dir(&settings), mods_root_path());

        settings.custom_mods_dir = Some("   ".into());
        assert_eq!(resolve_mods_root_dir(&settings), mods_root_path());

        settings.custom_mods_dir = Some(format!("  {}  ", custom.display()));
        let resolved = resolve_mods_root_dir(&settings);
        assert_eq!(resolved, custom);
        assert!(resolved.is_dir());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn matches_shared_profile_by_gb_id_then_name_and_lists_missing() {
        let mut m1 = sample_mod("m1", "ggst", "Renamed Locally", 0);
        m1.gamebanana_mod_id = Some(543210);
        m1.gamebanana_model_type = Some("Mod".into());
        let m2 = sample_mod("m2", "ggst", "Clean HUD", 1);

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

        let (matched, missing, missing_details) = match_shared_profile_mods(&shared, &[m1, m2]);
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
    fn merge_scanned_games_updates_moved_game_paths() {
        let mut old_game = sample_game("ggst", "/old/library/GGST");
        old_game.uses_sig = false;
        old_game.uses_utoc = false;
        let mut new_game = sample_game("ggst", "/new/ssd/GGST");
        new_game.uses_sig = true;
        new_game.uses_utoc = true;

        let mut existing = vec![old_game];
        merge_scanned_games(&mut existing, vec![new_game]);
        assert_eq!(existing.len(), 1);
        let g = &existing[0];
        assert_eq!(g.install_dir, "/new/ssd/GGST");
        assert_eq!(g.paks_dir, "/new/ssd/GGST/RED/Content/Paks");
        assert_eq!(g.mods_deploy_dir, "/new/ssd/GGST/RED/Content/Paks/~mods");
        assert_eq!(
            g.binaries_dir.as_deref(),
            Some("/new/ssd/GGST/RED/Binaries/Win64")
        );
        assert_eq!(g.executable_path.as_deref(), Some("/new/ssd/GGST/GGST.exe"));
        assert!(g.uses_sig);
        assert!(g.uses_utoc);
    }

    #[test]
    fn merge_scanned_games_preserves_cleared_required_mod_args_and_overrides() {
        let mut saved = sample_game("ggst", "/games/GGST");
        saved.required_mod_args.clear();
        saved.required_dll_overrides.clear();

        let mut scanned_existing = sample_game("ggst", "/games/GGST");
        scanned_existing.required_mod_args = vec!["-fileopenlog".into()];
        scanned_existing.required_dll_overrides = vec!["dwmapi".into()];

        let mut scanned_new = sample_game("tekken8", "/games/TEKKEN 8");
        scanned_new.required_mod_args = vec!["-fileopenlog".into()];
        scanned_new.required_dll_overrides = vec!["dwmapi".into()];

        let mut existing = vec![saved];
        merge_scanned_games(&mut existing, vec![scanned_existing, scanned_new]);

        let ggst = existing.iter().find(|g| g.id == "ggst").unwrap();
        assert!(ggst.required_mod_args.is_empty());
        assert!(ggst.required_dll_overrides.is_empty());

        let tekken = existing.iter().find(|g| g.id == "tekken8").unwrap();
        assert_eq!(tekken.required_mod_args, vec!["-fileopenlog"]);
        assert_eq!(tekken.required_dll_overrides, vec!["dwmapi"]);
    }

    #[test]
    fn allowed_mods_roots_deduplicates_and_delete_returns_both_roots() {
        let tmp = std::env::temp_dir().join(format!("unverum-roots-{}", uuid::Uuid::new_v4()));
        let custom = tmp.join("custom_mods");

        let mut settings = AppSettings::default();
        assert_eq!(allowed_mods_roots(&settings), vec![mods_root_path()]);

        settings.custom_mods_dir = Some(custom.to_string_lossy().into());
        assert_eq!(
            allowed_mods_roots(&settings),
            vec![custom.clone(), mods_root_path()]
        );

        let store = AppState::with_path(tmp.join("state.json"));
        store.update_settings(settings).unwrap();
        store.upsert_custom_game(sample_game("ggst", "/games/GGST")).unwrap();
        store.add_mod("ggst", sample_mod("m1", "ggst", "M1", 0)).unwrap();
        store.add_mod("ggst", sample_mod("m2", "ggst", "M2", 1)).unwrap();

        let (_, single_roots, _) = store.delete_single_mod("m1").unwrap();
        assert_eq!(single_roots, vec![custom.clone(), mods_root_path()]);

        let (_, bulk_roots, _) = store.bulk_delete_mods("ggst", &["m2".into()]).unwrap();
        assert_eq!(bulk_roots, vec![custom, mods_root_path()]);

        let _ = fs::remove_dir_all(&tmp);
    }
}
