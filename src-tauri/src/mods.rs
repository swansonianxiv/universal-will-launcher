mod archives;
mod pak_index;

pub use archives::{extract_archive_raw, extract_or_import_source};
pub use pak_index::detect_conflicts;

use archives::find_companion_file;
#[cfg(test)]
use archives::{find_7z_binary, verify_staged_tree};
#[cfg(test)]
use crate::host_env::find_bundled_or_path;
#[cfg(test)]
use pak_index::read_pak_asset_paths;
use crate::models::{DeployMode, DeployResult, InstalledGame, ModItem, PakFileEntry};
use chrono::Utc;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UnverumModJson {
    pub submitter: Option<String>,
    pub description: Option<String>,
    pub filedescription: Option<String>,
    pub preview: Option<String>,
    pub homepage: Option<String>,
    pub cat: Option<String>,
    pub root_cat: Option<String>,
    pub sub_cat: Option<String>,
    pub version: Option<String>,
    pub gamebanana_mod_id: Option<u64>,
    pub gamebanana_model_type: Option<String>,
    #[serde(default)]
    pub gamebanana_date_updated: Option<u64>,
}

pub fn split_category_parts(
    cat: Option<&str>,
    root_cat: Option<&str>,
    sub_cat: Option<&str>,
) -> (Option<String>, Option<String>, Option<String>) {
    if let Some(r) = root_cat.map(str::trim).filter(|s| !s.is_empty()) {
        let s = sub_cat
            .map(str::trim)
            .filter(|x| !x.is_empty() && !x.eq_ignore_ascii_case(r));
        let combined = match s {
            Some(sub) => format!("{} / {}", r, sub),
            None => r.to_string(),
        };
        return (Some(combined), Some(r.to_string()), s.map(str::to_string));
    }
    if let Some(c) = cat.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((left, right)) = c.split_once('/') {
            let l = left.trim();
            let r = right.trim();
            if !l.is_empty() && !r.is_empty() {
                return (Some(c.to_string()), Some(l.to_string()), Some(r.to_string()));
            }
        }
        return (Some(c.to_string()), Some(c.to_string()), None);
    }
    (None, None, None)
}

pub fn sanitize_folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_string();
    if trimmed.is_empty() {
        format!("Mod_{}", &uuid::Uuid::new_v4().to_string()[..6])
    } else {
        trimmed
    }
}

/// Reserve the directory atomically so concurrent imports cannot share a cleanup target.
pub fn reserve_mod_destination_in(base_dir: &Path, preferred_name: &str) -> Result<(String, PathBuf), String> {
    let base_name = sanitize_folder_name(preferred_name);
    let mut name = base_name.clone();
    let mut counter = 2usize;
    loop {
        let path = base_dir.join(&name);
        match fs::create_dir(&path) {
            Ok(()) => return Ok((name, path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                name = format!("{base_name} ({counter})");
                counter += 1;
            }
            Err(e) => return Err(format!("Failed reserving mod directory: {e}")),
        }
    }
}

pub fn write_mod_metadata_json(dest_dir: &Path, meta: &UnverumModJson) {
    let path = dest_dir.join("mod.json");
    if let Ok(json) = serde_json::to_string_pretty(meta) {
        let _ = fs::write(path, json);
    }
}

/// Update only the category fields in a mod folder's `mod.json` on disk.
pub fn update_mod_json_categories(
    folder_path: &Path,
    combined: Option<String>,
    root: Option<String>,
    sub: Option<String>,
) {
    let mod_json_path = folder_path.join("mod.json");
    let mut disk_meta: UnverumModJson = fs::read_to_string(&mod_json_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    disk_meta.cat = combined;
    disk_meta.root_cat = root;
    disk_meta.sub_cat = sub;
    write_mod_metadata_json(folder_path, &disk_meta);
}

pub(crate) fn is_ue4ss_dir_name(name: &str) -> bool {
    matches!(name.to_ascii_lowercase().as_str(), "ue4ss" | "~ue4ss")
}

pub(crate) fn is_logic_mods_dir_name(name: &str) -> bool {
    matches!(name.to_ascii_lowercase().as_str(), "logicmods" | "~logicmods")
}

/// Safely remove mod directories only if their canonical path resides strictly inside one of `allowed_roots`.
pub fn safe_remove_mod_dirs_within(paths: &[PathBuf], allowed_roots: &[PathBuf]) {
    let canon_roots: Vec<PathBuf> = allowed_roots
        .iter()
        .filter_map(|root| fs::canonicalize(root).ok())
        .collect();
    if canon_roots.is_empty() {
        return;
    }
    for p in paths {
        if !p.is_dir() {
            continue;
        }
        if let Ok(canon_target) = fs::canonicalize(p) {
            if canon_roots
                .iter()
                .any(|canon_root| canon_target != *canon_root && canon_target.starts_with(canon_root))
            {
                let _ = fs::remove_dir_all(&canon_target);
            }
        }
    }
}

/// Preserve user-managed fields (name, priority, enabled, custom categories, disabled paks)
/// when replacing an installed mod in place with an updated archive.
pub fn preserve_mod_fields_on_replace(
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

/// Atomically swap a staged update directory into an existing mod's folder, preserving both
/// on-disk `mod.json` custom categories and `ModItem` user state.
pub fn replace_mod_folder_and_preserve_state(
    existing: &ModItem,
    staged_dir: &Path,
    allowed_roots: &[PathBuf],
    fallback_mods_root: &Path,
    mut meta: UnverumModJson,
    date_updated: u64,
) -> Result<ModItem, String> {
    // Keep user's custom categories in mod.json on disk too so re-inspection matches state.json.
    if existing
        .root_category
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
    {
        meta.root_cat = existing.root_category.clone();
        meta.sub_cat = existing.sub_category.clone();
        meta.cat = existing.category.clone();
    } else if existing
        .sub_category
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
    {
        meta.sub_cat = existing.sub_category.clone();
    }
    write_mod_metadata_json(staged_dir, &meta);

    let canon_roots: Vec<PathBuf> = allowed_roots
        .iter()
        .filter_map(|r| fs::canonicalize(r).ok())
        .collect();
    let target_path = PathBuf::from(&existing.folder_path);
    let (final_folder_name, final_dest) = if target_path.is_dir() {
        let canon_target = fs::canonicalize(&target_path)
            .map_err(|e| format!("Failed resolving existing mod dir: {}", e))?;
        let allowed = canon_roots
            .iter()
            .any(|canon_root| canon_target != *canon_root && canon_target.starts_with(canon_root));
        if !allowed {
            let _ = fs::remove_dir_all(staged_dir);
            return Err("Refusing to replace mod directory outside mods storage root".into());
        }
        let backup_path = canon_target.with_file_name(format!(
            ".replace-bak-{}",
            &uuid::Uuid::new_v4().to_string()[..8]
        ));
        fs::rename(&canon_target, &backup_path)
            .map_err(|e| format!("Failed backing up existing mod folder: {}", e))?;
        if let Err(rename_err) = fs::rename(staged_dir, &canon_target) {
            if let Err(copy_err) = archives::copy_dir_recursive(staged_dir, &canon_target) {
                let _ = fs::remove_dir_all(&canon_target);
                let _ = fs::rename(&backup_path, &canon_target);
                let _ = fs::remove_dir_all(staged_dir);
                return Err(format!(
                    "Failed moving updated mod into place ({}; copy fallback failed: {})",
                    rename_err, copy_err
                ));
            }
            let _ = fs::remove_dir_all(staged_dir);
        }
        let _ = fs::remove_dir_all(&backup_path);
        (existing.folder_name.clone(), canon_target)
    } else {
        let game_dir = fallback_mods_root.join(&existing.game_id);
        fs::create_dir_all(&game_dir).map_err(|e| e.to_string())?;
        let (fname, dest) = reserve_mod_destination_in(&game_dir, &existing.name)?;
        if let Err(e) = fs::rename(staged_dir, &dest) {
            let _ = fs::remove_dir(&dest);
            return Err(format!("Failed placing updated mod folder: {e}"));
        }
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
    for entry in WalkDir::new(src).into_iter().filter_map(|e| e.ok()) {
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

/// Extract a UE4SS / ASI loader archive into a game's `Binaries/Win64` folder while
/// preserving any existing `UE4SS-settings.ini`.
pub fn install_ue4ss_archive_into(archive_path: &Path, bin_dir: &Path) -> Result<(), String> {
    if !archive_path.is_file() {
        return Err(format!("Archive does not exist: {}", archive_path.display()));
    }
    let stage = std::env::temp_dir().join(format!(
        "unverum-ue4ss-install-{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir(&stage).map_err(|e| format!("Failed creating UE4SS staging directory: {e}"))?;
    let res = (|| {
        extract_archive_raw(archive_path, &stage)?;
        let src_root = unwrap_ue4ss_staging_root(&stage);
        copy_ue4ss_tree_preserving_ini(&src_root, bin_dir)
    })();
    let _ = fs::remove_dir_all(&stage);
    res
}

/// Inspect an extracted mod folder on disk and construct a `ModItem`.
pub fn inspect_mod_folder(
    game_id: &str,
    folder_name: &str,
    folder_path: &Path,
    priority: usize,
    override_name: Option<String>,
    override_meta: Option<UnverumModJson>,
) -> ModItem {
    let mut paks: Vec<PakFileEntry> = Vec::new();
    let mut total_size: u64 = 0;
    let mut file_count: usize = 0;
    let mut has_ue4ss = false;
    let mut has_logic_mods = false;
    let mut has_sz_modlib = false;
    let mut has_asset_replacements = false;

    let sz_plugin_dirs: Vec<PathBuf> = WalkDir::new(folder_path)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_type().is_file()
                && e.path()
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("uplugin"))
                    .unwrap_or(false)
        })
        .filter_map(|e| e.path().parent().map(Path::to_path_buf))
        .collect();

    for entry in WalkDir::new(folder_path)
        .min_depth(1)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if entry.file_type().is_dir() {
            let dname = entry.file_name().to_string_lossy();
            if is_ue4ss_dir_name(&dname) {
                has_ue4ss = true;
            }
            if is_logic_mods_dir_name(&dname) {
                has_logic_mods = true;
            }
            continue;
        }
        file_count += 1;
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        total_size += size;

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();

        match ext.as_str() {
            "pak" => {
                if sz_plugin_dirs.iter().any(|d| path.starts_with(d)) {
                    continue;
                }
                let rel = path
                    .strip_prefix(folder_path)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .to_string();
                let has_utoc = find_companion_file(path, "utoc").is_some();
                let has_ucas = find_companion_file(path, "ucas").is_some();
                let has_sig = find_companion_file(path, "sig").is_some();
                paks.push(PakFileEntry {
                    relative_path: rel,
                    enabled: true,
                    has_utoc,
                    has_ucas,
                    has_sig,
                    size_bytes: size,
                });
            }
            "uplugin" => {
                has_sz_modlib = true;
            }
            "usm" | "mp4" | "bmp" | "awb" => {
                has_asset_replacements = true;
            }
            "json" => {
                let fname = entry.file_name().to_string_lossy().to_lowercase();
                if fname != "mod.json" {
                    if let Ok(text) = fs::read_to_string(path) {
                        if text.contains("ZeroSparkVersion") || text.contains("presetName") {
                            has_sz_modlib = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    paks.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));

    let disk_meta: Option<UnverumModJson> = fs::read_to_string(folder_path.join("mod.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());

    let meta = override_meta.or(disk_meta).unwrap_or_default();
    let name = override_name.unwrap_or_else(|| folder_name.to_string());
    let (category, root_category, sub_category) = split_category_parts(
        meta.cat.as_deref(),
        meta.root_cat.as_deref(),
        meta.sub_cat.as_deref(),
    );

    ModItem {
        id: format!("mod-{}", &uuid::Uuid::new_v4().to_string()[..10]),
        game_id: game_id.to_string(),
        name,
        folder_name: folder_name.to_string(),
        folder_path: folder_path.to_string_lossy().to_string(),
        enabled: true,
        priority,
        author: meta.submitter,
        description: meta.description.or(meta.filedescription),
        category,
        root_category,
        sub_category,
        version: meta.version,
        preview_url: meta.preview,
        homepage_url: meta.homepage,
        gamebanana_mod_id: meta.gamebanana_mod_id,
        gamebanana_model_type: meta.gamebanana_model_type,
        gamebanana_date_updated: meta.gamebanana_date_updated,
        installed_at: Utc::now().to_rfc3339(),
        updated_at: None,
        size_bytes: total_size,
        paks,
        has_ue4ss,
        has_logic_mods,
        has_sz_modlib,
        has_asset_replacements,
        file_count,
    }
}

/// Format Unverum's alphabetical priority prefix (`a`..`z`, `~a`..`~z`, `~~a`...).
pub fn format_priority_prefix(index: usize) -> String {
    let tildes = index / 26;
    let letter = (b'a' + (index % 26) as u8) as char;
    format!("{}{}", "~".repeat(tildes), letter)
}

/// Compute the `~mods` alphabetical folder prefix each enabled mod will occupy on deploy,
/// using the exact same reverse-priority and `LogicMods` exclusion rules as `deploy_mods`.
pub fn compute_deploy_slots(mods: &[ModItem]) -> HashMap<String, String> {
    let mut enabled_mods: Vec<&ModItem> = mods.iter().filter(|m| m.enabled).collect();
    enabled_mods.sort_by_key(|m| m.priority);
    enabled_mods.reverse();

    let mut slots = HashMap::new();
    let mut slot_index = 0usize;
    for m in enabled_mods {
        let has_tilde_mods_pak = m
            .paks
            .iter()
            .any(|p| p.enabled && !is_inside_logic_mods(Path::new(&p.relative_path)));
        if has_tilde_mods_pak {
            slots.insert(m.id.clone(), format_priority_prefix(slot_index));
            slot_index += 1;
        }
    }
    slots
}

fn place_file(src: &Path, dst: &Path, mode: &DeployMode) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating parent dir {}: {}", parent.display(), e))?;
    }
    if dst.exists() || dst.symlink_metadata().is_ok() {
        let _ = fs::remove_file(dst);
    }
    match mode {
        DeployMode::Copy => {
            fs::copy(src, dst)
                .map(|_| ())
                .map_err(|e| format!("Copy failed {} -> {}: {}", src.display(), dst.display(), e))
        }
        DeployMode::Hardlink => {
            if fs::hard_link(src, dst).is_ok() {
                Ok(())
            } else {
                // Cross-filesystem fallback
                fs::copy(src, dst)
                    .map(|_| ())
                    .map_err(|e| format!("Fallback copy failed: {}", e))
            }
        }
        DeployMode::Symlink => {
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(src, dst)
                    .map_err(|e| format!("Symlink failed: {}", e))
            }
            #[cfg(not(unix))]
            {
                fs::copy(src, dst).map(|_| ()).map_err(|e| format!("Copy failed: {}", e))
            }
        }
    }
}

pub fn find_default_sig(paks_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(paks_dir).ok()?;
    let mut fallback: Option<PathBuf> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("sig"))
                .unwrap_or(false)
            && path.metadata().map(|m| m.len() > 0).unwrap_or(false)
        {
            let fname = entry.file_name().to_string_lossy().to_lowercase();
            if fname.starts_with("pakchunk0") {
                return Some(path);
            }
            if fallback.is_none() {
                fallback = Some(path);
            }
        }
    }
    fallback
}

fn restore_backups_in_dir(dir: &Path) -> usize {
    let mut restored = 0;
    if !dir.is_dir() {
        return 0;
    }
    for entry in WalkDir::new(dir).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.is_file() {
            if let Some(s) = path.to_str() {
                if let Some(orig) = s.strip_suffix(".bak") {
                    let orig_path = PathBuf::from(orig);
                    if fs::rename(path, &orig_path).is_ok() {
                        restored += 1;
                    }
                }
            }
        }
    }
    restored
}

fn replace_matching_assets(src_file: &Path, target_dir: &Path) -> Result<usize, String> {
    if !target_dir.is_dir() {
        return Ok(0);
    }
    let Some(target_name) = src_file.file_name().and_then(|n| n.to_str()) else {
        return Ok(0);
    };
    let mut count = 0;
    for entry in WalkDir::new(target_dir).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        if entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(target_name)
        {
            let existing = entry.path();
            let bak = PathBuf::from(format!("{}.bak", existing.to_string_lossy()));
            if !bak.is_file() {
                if let Err(err) = fs::copy(existing, &bak) {
                    if bak.is_file() {
                        let _ = fs::remove_file(&bak);
                    }
                    return Err(format!(
                        "Failed backing up original asset {} to {}: {}",
                        existing.display(),
                        bak.display(),
                        err
                    ));
                }
            }
            fs::copy(src_file, existing).map_err(|err| {
                format!(
                    "Failed replacing asset {} with {}: {}",
                    existing.display(),
                    src_file.display(),
                    err
                )
            })?;
            count += 1;
        }
    }
    Ok(count)
}

fn color_file_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(.*Color)(\d+)\.json$").expect("valid color regex"))
}

fn next_unique_color_path(dest_file: &Path) -> PathBuf {
    let fname = dest_file
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let Some(caps) = color_file_regex().captures(&fname) else {
        return dest_file.to_path_buf();
    };
    let base = &caps[1];
    let mut num: u32 = caps[2].parse().unwrap_or(1);
    let parent = dest_file.parent().unwrap_or_else(|| Path::new("."));
    let mut candidate = dest_file.to_path_buf();
    while candidate.exists() {
        num += 1;
        candidate = parent.join(format!("{}{}.json", base, num));
    }
    candidate
}

fn copy_dir_with_color_rename(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating {}: {}", dst.display(), e))?;
    for entry in fs::read_dir(src).map_err(|e| format!("Read dir error: {}", e))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let p = entry.path();
        let name = entry.file_name();
        let mut target = dst.join(&name);
        if p.is_dir() {
            copy_dir_with_color_rename(&p, &target)?;
        } else {
            let fname_str = name.to_string_lossy();
            if color_file_regex().is_match(&fname_str) {
                target = next_unique_color_path(&target);
            }
            fs::copy(&p, &target).map_err(|e| format!("Failed copying {}: {}", p.display(), e))?;
        }
    }
    Ok(())
}

const DEPLOY_MANIFEST_FILE: &str = ".uwl_manifest.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct DeployManifest {
    fingerprint: String,
    expected_paks: usize,
    #[serde(default)]
    ue4ss_mod_dirs: Vec<String>,
}

const UE4SS_BUILTIN_DIRS: &[&str] = &[
    "cheatmanagerenablermod",
    "actordumpermod",
    "consolecommandsmod",
    "consoleenablermod",
    "splitscreenmod",
    "linetracemod",
    "bpmodloadermod",
    "bpml_genericfunctions",
    "jsbluaprofilermod",
    "shared",
    "keybinds",
];

/// Resolve the game's UE4SS Mods directory, supporting both UE4SS v3 (`Binaries/Win64/ue4ss/Mods`)
/// and legacy UE4SS v2 (`Binaries/Win64/Mods`).
pub fn resolve_ue4ss_mods_dir(binaries_dir: &Path) -> PathBuf {
    let v3_root = binaries_dir.join("ue4ss");
    if v3_root.is_dir() {
        v3_root.join("Mods")
    } else {
        binaries_dir.join("Mods")
    }
}

/// If a mod's `ue4ss/` folder wraps its Lua mods inside an inner `Mods/` folder (standard UE4SS v3
/// packaging: `ue4ss/Mods/<ModName>/Scripts/main.lua`), unwrap that inner `Mods/` directory.
fn resolve_mod_ue4ss_source_root(ue4ss_dir: &Path) -> PathBuf {
    if let Ok(entries) = fs::read_dir(ue4ss_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() && entry.file_name().to_string_lossy().eq_ignore_ascii_case("mods") {
                return p;
            }
        }
    }
    ue4ss_dir.to_path_buf()
}

fn is_inside_logic_mods(rel_path: &Path) -> bool {
    rel_path
        .parent()
        .map(|parent| {
            parent
                .components()
                .any(|c| is_logic_mods_dir_name(&c.as_os_str().to_string_lossy()))
        })
        .unwrap_or(false)
}

fn update_ue4ss_mods_txt(ue4ss_mods_dir: &Path, add_dirs: &[String], remove_dirs: &[String]) {
    let mods_txt = ue4ss_mods_dir.join("mods.txt");
    let Ok(content) = fs::read_to_string(&mods_txt) else {
        return;
    };
    let mut lines: Vec<String> = content.lines().map(str::to_string).collect();

    if !remove_dirs.is_empty() {
        lines.retain(|line| {
            let key = line.split(':').next().unwrap_or("").trim();
            !remove_dirs.iter().any(|r| r.eq_ignore_ascii_case(key))
        });
    }

    for dir in add_dirs {
        let already = lines.iter().any(|line| {
            let key = line.split(':').next().unwrap_or("").trim();
            key.eq_ignore_ascii_case(dir)
        });
        if !already {
            let insert_at = lines
                .iter()
                .position(|l| l.trim_start().to_lowercase().starts_with("keybinds"))
                .unwrap_or(lines.len());
            lines.insert(insert_at, format!("{} : 1", dir));
        }
    }

    let mut out = lines.join("\n");
    out.push('\n');
    let _ = fs::write(&mods_txt, out);
}

/// Clean all deployed files for a game (used before deploying or when launching Vanilla).
pub fn clean_deployed_mods(game: &InstalledGame) -> Result<Vec<String>, String> {
    let mut logs = Vec::new();
    let mods_dir = Path::new(&game.mods_deploy_dir);

    // Read previously deployed UE4SS subfolders before removing ~mods
    let prev_ue4ss_dirs: Vec<String> = fs::read_to_string(mods_dir.join(DEPLOY_MANIFEST_FILE))
        .ok()
        .and_then(|s| serde_json::from_str::<DeployManifest>(&s).ok())
        .map(|m| m.ue4ss_mod_dirs)
        .unwrap_or_default();

    if mods_dir.exists() {
        fs::remove_dir_all(mods_dir)
            .map_err(|e| format!("Failed cleaning ~mods folder: {}", e))?;
        logs.push(format!("Cleaned {}", mods_dir.display()));
    }
    fs::create_dir_all(mods_dir)
        .map_err(|e| format!("Failed recreating ~mods folder: {}", e))?;

    let paks_dir = Path::new(&game.paks_dir);
    let logic_mods = paks_dir.join("LogicMods");
    if logic_mods.is_dir() {
        let _ = fs::remove_dir_all(&logic_mods);
        logs.push("Cleaned Paks/LogicMods".into());
    }

    // Clean previously deployed UE4SS script mod subfolders and their mods.txt entries
    if !prev_ue4ss_dirs.is_empty() {
        if let Some(ref bin) = game.binaries_dir {
            let ue4ss_mods_dir = resolve_ue4ss_mods_dir(Path::new(bin));
            if ue4ss_mods_dir.is_dir() {
                for name in &prev_ue4ss_dirs {
                    if UE4SS_BUILTIN_DIRS.contains(&name.to_lowercase().as_str()) {
                        continue;
                    }
                    let target = ue4ss_mods_dir.join(name);
                    if target.is_dir() {
                        let _ = fs::remove_dir_all(&target);
                    }
                }
                update_ue4ss_mods_txt(&ue4ss_mods_dir, &[], &prev_ue4ss_dirs);
                logs.push(format!(
                    "Cleaned {} deployed UE4SS mod(s)",
                    prev_ue4ss_dirs.len()
                ));
            }
        }
    }

    // Clean SZModLib Mods folder for Sparking! ZERO
    if game.supports_sz_modlib {
        if let Some(project_root) = Path::new(&game.content_dir).parent() {
            let sz_mods = project_root.join("Mods");
            if sz_mods.is_dir() {
                let _ = fs::remove_dir_all(&sz_mods);
                logs.push(format!("Cleaned SZModLib folder {}", sz_mods.display()));
            }
        }
    }

    // Restore .bak files in Movies, Splash, Sound, CriWareData
    let content_dir = Path::new(&game.content_dir);
    for sub in ["Movies", "Movie", "Splash", "Sound", "CriWareData"] {
        let count = restore_backups_in_dir(&content_dir.join(sub));
        if count > 0 {
            logs.push(format!("Restored {} original file(s) in Content/{}", count, sub));
        }
    }

    Ok(logs)
}

/// Compute a deterministic fingerprint of the exact active mod loadout so repeated launches
/// with unchanged pure-pak mods can skip redundant clean + multi-GB re-copying.
pub fn compute_deploy_fingerprint(
    game: &InstalledGame,
    mods: &[ModItem],
    mode: &DeployMode,
) -> String {
    let mut enabled: Vec<&ModItem> = mods.iter().filter(|m| m.enabled).collect();
    enabled.sort_by_key(|m| m.priority);

    let mut lines = Vec::with_capacity(enabled.len() + 2);
    lines.push(format!(
        "v2|mode={:?}|sig={}|utoc={}|sz={}",
        mode, game.uses_sig, game.uses_utoc, game.supports_sz_modlib
    ));

    for m in enabled {
        let root = Path::new(&m.folder_path);
        let pak_sig: Vec<String> = m
            .paks
            .iter()
            .filter(|p| p.enabled)
            .map(|p| {
                let file_stamp = |path: &Path| -> (u64, u128) {
                    let meta = fs::metadata(path).ok();
                    let len = meta.as_ref().map(|md| md.len()).unwrap_or(0);
                    let mtime = meta
                        .and_then(|md| md.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_nanos())
                        .unwrap_or(0);
                    (len, mtime)
                };
                let pak_path = root.join(&p.relative_path);
                let (len, mtime) = file_stamp(&pak_path);
                let mut parts = vec![format!("{}:{}:{}", p.relative_path, len, mtime)];
                for ext in ["utoc", "ucas", "sig"] {
                    if let Some(comp) = find_companion_file(&pak_path, ext) {
                        let (clen, cmtime) = file_stamp(&comp);
                        parts.push(format!("{}:{}:{}", ext, clen, cmtime));
                    }
                }
                parts.join(";")
            })
            .collect();
        lines.push(format!(
            "{}|{}|{}|ue4ss={}|logic={}|sz={}|assets={}|paks=[{}]",
            m.id,
            m.folder_name,
            m.priority,
            m.has_ue4ss,
            m.has_logic_mods,
            m.has_sz_modlib,
            m.has_asset_replacements,
            pak_sig.join(",")
        ));
    }
    lines.join("\n")
}

/// Returns `true` when `~mods/.uwl_manifest.json` matches the current pure-pak loadout and
/// the exact expected number of `.pak` files are still present on disk.
pub fn is_deploy_up_to_date(
    game: &InstalledGame,
    mods: &[ModItem],
    mode: &DeployMode,
) -> bool {
    // Non-pak mods (UE4SS scripts, LogicMods, SZModLib plugins, loose Movies/Sound) always rebuild
    // cleanly so edits or deletions outside `~mods` are never skipped.
    if mods.iter().any(|m| {
        m.enabled && (m.has_ue4ss || m.has_logic_mods || m.has_sz_modlib || m.has_asset_replacements)
    }) {
        return false;
    }

    let mods_dir = Path::new(&game.mods_deploy_dir);
    let manifest_path = mods_dir.join(DEPLOY_MANIFEST_FILE);
    let Ok(saved_raw) = fs::read_to_string(&manifest_path) else {
        return false;
    };
    let Ok(manifest) = serde_json::from_str::<DeployManifest>(&saved_raw) else {
        return false;
    };
    if manifest.fingerprint != compute_deploy_fingerprint(game, mods, mode) {
        return false;
    }

    count_deployed_paks(mods_dir) == manifest.expected_paks
}

pub fn count_deployed_paks(mods_dir: &Path) -> usize {
    if !mods_dir.is_dir() {
        return 0;
    }
    WalkDir::new(mods_dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_type().is_file()
                && e.path()
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("pak"))
                    .unwrap_or(false)
        })
        .count()
}

pub fn is_ue4ss_installed_in(bin_path: &Path) -> bool {
    bin_path.join("dwmapi.dll").is_file()
        || bin_path.join("ue4ss.dll").is_file()
        || bin_path.join("UE4SS-settings.ini").is_file()
        || bin_path.join("ue4ss").join("UE4SS.dll").is_file()
        || bin_path.join("ue4ss").join("UE4SS-settings.ini").is_file()
}

struct DeployContext<'a> {
    game: &'a InstalledGame,
    mods_deploy_dir: &'a Path,
    content_dir: &'a Path,
    logic_mods_dir: &'a Path,
    sz_modlib_dir: &'a Path,
    zs_json_dir: &'a Path,
    sz_color_dir: &'a Path,
    ue4ss_mods_dir: Option<&'a Path>,
    default_sig: Option<&'a Path>,
    mode: &'a DeployMode,
}

struct DeployAccum {
    logs: Vec<String>,
    warnings: Vec<String>,
    deployed_mods: usize,
    deployed_paks: usize,
    copied_sigs: usize,
    ue4ss_mods: usize,
    sz_mods: usize,
    replaced_assets: usize,
    zs_json_files: Vec<String>,
    deployed_ue4ss_dirs: Vec<String>,
    used_sz_modlib: bool,
    used_dbcolorz: bool,
}

fn deploy_sz_modlib_plugins(
    game: &InstalledGame,
    mod_root: &Path,
    sz_modlib_dir: &Path,
    logs: &mut Vec<String>,
) -> Result<(Vec<PathBuf>, usize), String> {
    let mut sz_plugin_dirs: Vec<PathBuf> = Vec::new();
    let mut deployed = 0usize;
    if !game.supports_sz_modlib {
        return Ok((sz_plugin_dirs, deployed));
    }
    for entry in WalkDir::new(mod_root).into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file()
            && entry
                .path()
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("uplugin"))
                .unwrap_or(false)
        {
            if let Some(parent) = entry.path().parent() {
                sz_plugin_dirs.push(parent.to_path_buf());
            }
        }
    }
    for sz_dir in &sz_plugin_dirs {
        if let Some(plugin_name) = sz_dir.file_name() {
            let target = sz_modlib_dir.join(plugin_name);
            copy_dir_with_color_rename(sz_dir, &target)?;
            logs.push(format!(
                "Deployed SZModLib plugin: {}",
                plugin_name.to_string_lossy()
            ));
            deployed += 1;
        }
    }
    Ok((sz_plugin_dirs, deployed))
}

fn deploy_mod_paks(
    m: &ModItem,
    mod_root: &Path,
    mod_target_folder: &Path,
    sz_plugin_dirs: &[PathBuf],
    default_sig: Option<&Path>,
    mode: &DeployMode,
) -> Result<(usize, usize), String> {
    let mut paks_for_this_mod = 0usize;
    let mut copied_sigs = 0usize;
    for pak_entry in &m.paks {
        if !pak_entry.enabled {
            continue;
        }
        let src_pak = mod_root.join(&pak_entry.relative_path);
        if !src_pak.is_file() {
            continue;
        }
        let rel_path = Path::new(&pak_entry.relative_path);
        // Skip paks inside SZModLib plugin directories or UE4SS LogicMods directories
        // (LogicMods must only be deployed to Paks/LogicMods/, not auto-mounted in ~mods).
        if sz_plugin_dirs.iter().any(|d| src_pak.starts_with(d)) || is_inside_logic_mods(rel_path) {
            continue;
        }
        let stem = rel_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("mod");
        let new_stem = if stem.ends_with("_9_P") || stem.ends_with("_9_p") {
            stem.to_string()
        } else {
            let base = stem
                .strip_suffix("_P")
                .or_else(|| stem.strip_suffix("_p"))
                .unwrap_or(stem);
            format!("{}_9_P", base)
        };

        let target_parent = match rel_path.parent() {
            Some(p) if !p.as_os_str().is_empty() => mod_target_folder.join(p),
            _ => mod_target_folder.to_path_buf(),
        };
        let dst_pak = target_parent.join(format!("{}.pak", new_stem));
        place_file(&src_pak, &dst_pak, mode)?;
        paks_for_this_mod += 1;

        // Companion .sig (mod's own non-empty .sig or auto-copied default game .sig)
        let src_sig = find_companion_file(&src_pak, "sig")
            .filter(|p| p.metadata().map(|m| m.len() > 0).unwrap_or(false));
        let dst_sig = target_parent.join(format!("{}.sig", new_stem));
        if let Some(ref mod_sig) = src_sig {
            place_file(mod_sig, &dst_sig, mode)?;
            copied_sigs += 1;
        } else if let Some(game_sig) = default_sig {
            place_file(game_sig, &dst_sig, &DeployMode::Copy)?;
            copied_sigs += 1;
        }

        // Companion .utoc & .ucas (IO Store UE4.26+ / UE5, case-insensitive)
        if let (Some(src_utoc), Some(src_ucas)) = (
            find_companion_file(&src_pak, "utoc"),
            find_companion_file(&src_pak, "ucas"),
        ) {
            let dst_utoc = target_parent.join(format!("{}.utoc", new_stem));
            let dst_ucas = target_parent.join(format!("{}.ucas", new_stem));
            place_file(&src_utoc, &dst_utoc, mode)?;
            place_file(&src_ucas, &dst_ucas, mode)?;
        }
    }
    Ok((paks_for_this_mod, copied_sigs))
}

fn deploy_ue4ss_and_logic_mods(
    ctx: &DeployContext<'_>,
    m: &ModItem,
    mod_root: &Path,
    acc: &mut DeployAccum,
) -> Result<(), String> {
    if !m.has_ue4ss && !m.has_logic_mods {
        return Ok(());
    }
    let disabled_paks: HashSet<PathBuf> = m
        .paks
        .iter()
        .filter(|p| !p.enabled)
        .map(|p| PathBuf::from(&p.relative_path))
        .collect();
    let mut it = WalkDir::new(mod_root).min_depth(1).into_iter();
    while let Some(entry_res) = it.next() {
        let Ok(entry) = entry_res else {
            continue;
        };
        if !entry.file_type().is_dir() {
            continue;
        }
        let dname = entry.file_name().to_string_lossy();
        if is_ue4ss_dir_name(&dname) {
            if let Some(target_ue4ss) = ctx.ue4ss_mods_dir {
                let src_root = resolve_mod_ue4ss_source_root(entry.path());
                if let Ok(top_entries) = fs::read_dir(&src_root) {
                    for top in top_entries.flatten() {
                        if top.path().is_dir() {
                            let sub_name = top.file_name().to_string_lossy().to_string();
                            if !UE4SS_BUILTIN_DIRS.contains(&sub_name.to_lowercase().as_str())
                                && !acc.deployed_ue4ss_dirs.contains(&sub_name)
                            {
                                acc.deployed_ue4ss_dirs.push(sub_name);
                            }
                        }
                    }
                }
                for f in WalkDir::new(&src_root).into_iter().filter_map(|e| e.ok()) {
                    if !f.file_type().is_file() {
                        continue;
                    }
                    if f.file_name().to_string_lossy().eq_ignore_ascii_case("mods.txt") {
                        continue;
                    }
                    if let Ok(rel) = f.path().strip_prefix(&src_root) {
                        place_file(f.path(), &target_ue4ss.join(rel), &DeployMode::Copy)?;
                    }
                }
                acc.ue4ss_mods += 1;
                acc.logs.push(format!("Deployed UE4SS files from '{}'", m.name));
            }
            it.skip_current_dir();
        } else if is_logic_mods_dir_name(&dname) {
            let mut enabled_logic_paks: Vec<PathBuf> = Vec::new();
            for f in WalkDir::new(entry.path()).into_iter().filter_map(|e| e.ok()) {
                if !f.file_type().is_file() {
                    continue;
                }
                let ext_lower = f
                    .path()
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_lowercase())
                    .unwrap_or_default();
                let is_disabled = if ext_lower == "pak" {
                    f.path()
                        .strip_prefix(mod_root)
                        .map(|r| disabled_paks.contains(r))
                        .unwrap_or(false)
                } else if matches!(ext_lower.as_str(), "sig" | "utoc" | "ucas") {
                    find_companion_file(f.path(), "pak")
                        .and_then(|pak_path| {
                            pak_path.strip_prefix(mod_root).ok().map(Path::to_path_buf)
                        })
                        .map(|r| disabled_paks.contains(&r))
                        .unwrap_or_else(|| {
                            f.path()
                                .strip_prefix(mod_root)
                                .map(|r| disabled_paks.contains(&r.with_extension("pak")))
                                .unwrap_or(false)
                        })
                } else {
                    false
                };
                if is_disabled {
                    continue;
                }
                if ext_lower == "sig"
                    && f.path().metadata().map(|md| md.len() == 0).unwrap_or(false)
                    && ctx.game.uses_sig
                    && ctx.default_sig.is_some()
                {
                    continue;
                }
                if let Ok(rel) = f.path().strip_prefix(entry.path()) {
                    place_file(f.path(), &ctx.logic_mods_dir.join(rel), ctx.mode)?;
                    if ext_lower == "pak" {
                        enabled_logic_paks.push(rel.to_path_buf());
                    }
                }
            }
            if ctx.game.uses_sig {
                if let Some(game_sig) = ctx.default_sig {
                    for rel in enabled_logic_paks {
                        let dst_pak = ctx.logic_mods_dir.join(&rel);
                        let has_deployed_sig = find_companion_file(&dst_pak, "sig")
                            .and_then(|p| p.metadata().ok())
                            .map(|md| md.len() > 0)
                            .unwrap_or(false);
                        if !has_deployed_sig {
                            let dst_sig = dst_pak.with_extension("sig");
                            place_file(game_sig, &dst_sig, &DeployMode::Copy)?;
                            acc.copied_sigs += 1;
                        }
                    }
                }
            }
            acc.ue4ss_mods += 1;
            acc.logs.push(format!("Deployed LogicMods from '{}'", m.name));
            it.skip_current_dir();
        }
    }
    Ok(())
}

fn deploy_media_and_json(
    ctx: &DeployContext<'_>,
    m: &ModItem,
    mod_root: &Path,
    sz_plugin_dirs: &[PathBuf],
    acc: &mut DeployAccum,
) -> Result<(), String> {
    if !m.has_asset_replacements && !(ctx.game.supports_sz_modlib && m.has_sz_modlib) {
        return Ok(());
    }
    for entry in WalkDir::new(mod_root).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if sz_plugin_dirs.iter().any(|d| path.starts_with(d)) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();

        match ext.as_str() {
            "usm" | "mp4" => {
                for sub in ["Movies", "Movie"] {
                    acc.replaced_assets +=
                        replace_matching_assets(path, &ctx.content_dir.join(sub))?;
                }
            }
            "bmp" => {
                acc.replaced_assets +=
                    replace_matching_assets(path, &ctx.content_dir.join("Splash"))?;
            }
            "awb" => {
                for sub in ["Sound", "CriWareData"] {
                    acc.replaced_assets +=
                        replace_matching_assets(path, &ctx.content_dir.join(sub))?;
                }
            }
            "json" if ctx.game.supports_sz_modlib => {
                let fname = entry.file_name().to_string_lossy();
                if fname.eq_ignore_ascii_case("mod.json") {
                    continue;
                }
                if let Ok(text) = fs::read_to_string(path) {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                        if val.get("ZeroSparkVersion").is_some() {
                            fs::create_dir_all(ctx.zs_json_dir).ok();
                            let dst = ctx.zs_json_dir.join(fname.as_ref());
                            if fs::copy(path, &dst).is_ok() {
                                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                                    acc.zs_json_files.push(stem.to_string());
                                }
                                acc.sz_mods += 1;
                            }
                        } else if val.get("presetName").is_some() {
                            fs::create_dir_all(ctx.sz_color_dir).ok();
                            let dst = next_unique_color_path(&ctx.sz_color_dir.join(fname.as_ref()));
                            if fs::copy(path, &dst).is_ok() {
                                acc.used_dbcolorz = true;
                                acc.sz_mods += 1;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn finalize_deploy_sidecars(ctx: &DeployContext<'_>, mods: &[ModItem], acc: &mut DeployAccum) {
    // Update ZeroSpark JsonFiles.json if needed
    if !acc.zs_json_files.is_empty() {
        let json_files_path = ctx.zs_json_dir.join("JsonFiles.json");
        if json_files_path.is_file() {
            if let Ok(text) = fs::read_to_string(&json_files_path) {
                if let Ok(mut root) = serde_json::from_str::<serde_json::Value>(&text) {
                    if let Some(obj) = root.as_object_mut() {
                        obj.insert(
                            "Unverum".to_string(),
                            serde_json::Value::Array(
                                acc.zs_json_files
                                    .drain(..)
                                    .map(serde_json::Value::String)
                                    .collect(),
                            ),
                        );
                        let _ = fs::write(
                            &json_files_path,
                            serde_json::to_string_pretty(&root).unwrap_or_default(),
                        );
                        acc.logs.push("Updated ZeroSpark JsonFiles.json".into());
                    }
                }
            }
        } else {
            acc.warnings.push(
                "ZeroSpark JSON mods detected, but SparkingZERO Mod Loader (ZeroSpark) is not in your enabled loadout.".into(),
            );
        }
    }

    if acc.used_sz_modlib && !ctx.sz_modlib_dir.join("SZModLib").join("SZModLib.uplugin").is_file() {
        acc.warnings.push(
            "SZModLib .uplugin mod detected — make sure SparkingZERO Mod Loader (SZModLib) is enabled in your loadout.".into(),
        );
    }
    if acc.used_dbcolorz && !ctx.sz_modlib_dir.join("DBColorZ").join("DBColorZ.uplugin").is_file() {
        acc.warnings.push(
            "DBColorZ color preset detected — make sure DBColorZ is enabled in your loadout.".into(),
        );
    }

    if acc.ue4ss_mods > 0 {
        if let Some(ref bin) = ctx.game.binaries_dir {
            if !is_ue4ss_installed_in(Path::new(bin)) {
                acc.warnings.push(
                    "UE4SS / LogicMods detected, but UE4SS is not yet installed in Binaries/Win64. Remember to add WINEDLLOVERRIDES=\"dwmapi=n,b\" %command% in Steam Launch Options once UE4SS is installed.".into(),
                );
            }
        }
    }

    if !acc.deployed_ue4ss_dirs.is_empty() {
        if let Some(target_ue4ss) = ctx.ue4ss_mods_dir {
            for dir in &acc.deployed_ue4ss_dirs {
                let mod_dir = target_ue4ss.join(dir);
                let enabled_txt = mod_dir.join("enabled.txt");
                if mod_dir.is_dir() && !enabled_txt.exists() {
                    let _ = fs::write(&enabled_txt, "");
                }
            }
            update_ue4ss_mods_txt(target_ue4ss, &acc.deployed_ue4ss_dirs, &[]);
            acc.logs.push(format!(
                "Registered {} UE4SS mod(s) in mods.txt",
                acc.deployed_ue4ss_dirs.len()
            ));
        }
    }

    let manifest = DeployManifest {
        fingerprint: compute_deploy_fingerprint(ctx.game, mods, ctx.mode),
        expected_paks: acc.deployed_paks,
        ue4ss_mod_dirs: std::mem::take(&mut acc.deployed_ue4ss_dirs),
    };
    if let Ok(json) = serde_json::to_string(&manifest) {
        let _ = fs::write(ctx.mods_deploy_dir.join(DEPLOY_MANIFEST_FILE), json);
    }

    acc.logs.push(format!(
        "Build finished: {} mod(s), {} pak(s), {} sig(s).",
        acc.deployed_mods, acc.deployed_paks, acc.copied_sigs
    ));
}

/// Build/deploy all enabled mods in priority order into the game directory —
/// faithfully mirroring TekkaGB/Unverum's ModLoader.Build behavior natively on Linux!
pub fn deploy_mods(
    game: &InstalledGame,
    mods: &[ModItem],
    mode: &DeployMode,
) -> Result<DeployResult, String> {
    let paks_dir = Path::new(&game.paks_dir);
    if !paks_dir.is_dir() {
        return Err(format!("Game Paks directory not found: {}", paks_dir.display()));
    }

    let logs = clean_deployed_mods(game)?;
    let mods_deploy_dir = Path::new(&game.mods_deploy_dir);
    let content_dir = Path::new(&game.content_dir);
    let project_root = content_dir.parent().unwrap_or(content_dir);
    let logic_mods_dir = paks_dir.join("LogicMods");
    let sz_modlib_dir = project_root.join("Mods");
    let zs_json_dir = sz_modlib_dir.join("ZeroSpark").join("Json");
    let sz_color_dir = sz_modlib_dir.join("DBColorZ").join("Colors");
    let ue4ss_mods_dir = game
        .binaries_dir
        .as_ref()
        .map(|b| resolve_ue4ss_mods_dir(Path::new(b)));
    let default_sig = find_default_sig(paks_dir);

    let ctx = DeployContext {
        game,
        mods_deploy_dir,
        content_dir,
        logic_mods_dir: &logic_mods_dir,
        sz_modlib_dir: &sz_modlib_dir,
        zs_json_dir: &zs_json_dir,
        sz_color_dir: &sz_color_dir,
        ue4ss_mods_dir: ue4ss_mods_dir.as_deref(),
        default_sig: default_sig.as_deref(),
        mode,
    };
    let mut acc = DeployAccum {
        logs,
        warnings: Vec::new(),
        deployed_mods: 0,
        deployed_paks: 0,
        copied_sigs: 0,
        ue4ss_mods: 0,
        sz_mods: 0,
        replaced_assets: 0,
        zs_json_files: Vec::new(),
        deployed_ue4ss_dirs: Vec::new(),
        used_sz_modlib: false,
        used_dbcolorz: false,
    };

    if game.uses_sig && ctx.default_sig.is_none() {
        acc.warnings.push(
            "No base .sig file found in game's Paks directory; mods without their own .sig may not load if signature checking is active.".into(),
        );
    }
    if matches!(mode, DeployMode::Symlink)
        && game.install_dir.contains(".var/app/com.valvesoftware.Steam")
    {
        acc.warnings.push(
            "Symlink deploy mode with Flatpak Steam may fail to load mods inside Steam's sandbox. Switch Deploy Mode to Copy or Hardlink in Settings.".into(),
        );
    }

    // In UE4/UE5 ~mods, later alphabetical folders override earlier ones (b/ beats a/),
    // so reverse the priority-sorted list so #01 at the top gets the highest-precedence prefix.
    let mut enabled_mods: Vec<&ModItem> = mods.iter().filter(|m| m.enabled).collect();
    enabled_mods.sort_by_key(|m| m.priority);
    enabled_mods.reverse();

    let mut slot_index: usize = 0;

    for m in enabled_mods {
        let mod_root = Path::new(&m.folder_path);
        if !mod_root.is_dir() {
            acc.warnings
                .push(format!("Mod folder missing on disk for '{}', skipping.", m.name));
            continue;
        }

        let priority_prefix = format_priority_prefix(slot_index);
        let mod_target_folder = ctx.mods_deploy_dir.join(&priority_prefix).join(&m.folder_name);

        let (sz_plugin_dirs, sz_count) =
            deploy_sz_modlib_plugins(ctx.game, mod_root, ctx.sz_modlib_dir, &mut acc.logs)?;
        if sz_count > 0 {
            acc.sz_mods += sz_count;
            acc.used_sz_modlib = true;
        }

        let (paks_for_this_mod, sigs_for_this_mod) = deploy_mod_paks(
            m,
            mod_root,
            &mod_target_folder,
            &sz_plugin_dirs,
            ctx.default_sig,
            ctx.mode,
        )?;
        acc.deployed_paks += paks_for_this_mod;
        acc.copied_sigs += sigs_for_this_mod;
        if paks_for_this_mod > 0 {
            acc.logs.push(format!(
                "[{}] Deployed {} pak(s) from '{}'",
                priority_prefix, paks_for_this_mod, m.name
            ));
            slot_index += 1;
        }

        deploy_ue4ss_and_logic_mods(&ctx, m, mod_root, &mut acc)?;
        deploy_media_and_json(&ctx, m, mod_root, &sz_plugin_dirs, &mut acc)?;
        acc.deployed_mods += 1;
    }

    finalize_deploy_sidecars(&ctx, mods, &mut acc);

    Ok(DeployResult {
        game_id: game.id.clone(),
        deployed_mods: acc.deployed_mods,
        deployed_paks: acc.deployed_paks,
        copied_sigs: acc.copied_sigs,
        ue4ss_mods: acc.ue4ss_mods,
        sz_mods: acc.sz_mods,
        replaced_assets: acc.replaced_assets,
        warnings: acc.warnings,
        logs: acc.logs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{GameSource, LaunchMode};

    #[test]
    fn compute_deploy_slots_excludes_logicmods_only_mods() {
        let make = |id: &str, prio: usize, rel: &str| ModItem {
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
            size_bytes: 1,
            paks: vec![PakFileEntry {
                relative_path: rel.into(),
                enabled: true,
                has_utoc: false,
                has_ucas: false,
                has_sig: false,
                size_bytes: 1,
            }],
            has_ue4ss: false,
            has_logic_mods: rel.contains("LogicMods"),
            has_sz_modlib: false,
            has_asset_replacements: false,
            file_count: 1,
        };

        let m_top = make("m1", 0, "TopSkin.pak");
        let m_logic = make("m2", 1, "LogicMods/LogicHelper.pak");
        let m_low = make("m3", 2, "LowSkin.pak");

        let slots = compute_deploy_slots(&[m_top, m_logic, m_low]);
        // Only m3 ("a") and m1 ("b") occupy ~mods slots; m2 (LogicMods-only) must NOT shift m1 to "c".
        assert_eq!(slots.get("m3").map(String::as_str), Some("a"));
        assert_eq!(slots.get("m1").map(String::as_str), Some("b"));
        assert!(!slots.contains_key("m2"));
    }

    #[test]
    fn safe_remove_mod_dirs_refuses_paths_outside_mods_root() {
        let tmp = std::env::temp_dir().join(format!("unverum-del-test-{}", uuid::Uuid::new_v4()));
        let mods_root = tmp.join("mods");
        let inside = mods_root.join("ggst/MyMod");
        let outside = tmp.join("important_user_dir");
        fs::create_dir_all(&inside).unwrap();
        fs::create_dir_all(&outside).unwrap();

        safe_remove_mod_dirs_within(&[inside.clone(), outside.clone()], &[mods_root]);
        assert!(!inside.exists());
        assert!(outside.is_dir());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn in_place_mod_replacement_preserves_state_and_on_disk_mod_json_categories() {
        let tmp =
            std::env::temp_dir().join(format!("unverum-replace-test-{}", uuid::Uuid::new_v4()));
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
            paks: vec![PakFileEntry {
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

        let replaced = replace_mod_folder_and_preserve_state(
            &existing,
            &staged_dir,
            std::slice::from_ref(&mods_root),
            &mods_root,
            meta,
            2000,
        )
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
        // Verify on-disk mod.json also kept the user's custom categories!
        let disk_meta: UnverumModJson =
            serde_json::from_str(&fs::read_to_string(existing_dir.join("mod.json")).unwrap())
                .unwrap();
        assert_eq!(disk_meta.root_cat.as_deref(), Some("Custom"));
        assert_eq!(disk_meta.sub_cat.as_deref(), Some("Sub"));
        let alt = replaced
            .paks
            .iter()
            .find(|p| p.relative_path == "Alt.pak")
            .unwrap();
        assert!(!alt.enabled);
        let main = replaced
            .paks
            .iter()
            .find(|p| p.relative_path == "Main.pak")
            .unwrap();
        assert!(main.enabled);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn deploys_paks_with_priority_sig_and_utoc_and_detects_conflicts() {
        let tmp = std::env::temp_dir().join(format!("unverum-test-{}", uuid::Uuid::new_v4()));
        let game_dir = tmp.join("Game");
        let paks_dir = game_dir.join("RED/Content/Paks");
        let mods_deploy_dir = paks_dir.join("~mods");
        fs::create_dir_all(&paks_dir).unwrap();
        fs::write(paks_dir.join("pakchunk0-WindowsNoEditor.sig"), b"BASE_SIG").unwrap();

        let mod1_dir = tmp.join("mods/ModOne");
        let mod2_dir = tmp.join("mods/ModTwo");
        fs::create_dir_all(&mod1_dir).unwrap();
        fs::create_dir_all(&mod2_dir).unwrap();
        fs::write(mod1_dir.join("GokuSkin.pak"), b"PAK1").unwrap();
        fs::write(mod1_dir.join("GokuSkin.utoc"), b"UTOC1").unwrap();
        fs::write(mod1_dir.join("GokuSkin.ucas"), b"UCAS1").unwrap();
        fs::write(mod2_dir.join("GokuSkin_P.pak"), b"PAK2").unwrap();

        let m1 = inspect_mod_folder("ggst", "ModOne", &mod1_dir, 0, Some("Mod One".into()), None);
        let m2 = inspect_mod_folder("ggst", "ModTwo", &mod2_dir, 1, Some("Mod Two".into()), None);

        let conflicts = detect_conflicts(&[m1.clone(), m2.clone()]);
        assert_eq!(conflicts.len(), 1);
        assert!(conflicts[0].conflicting_files[0].contains("gokuskin"));

        let game = InstalledGame {
            id: "ggst".into(),
            definition_id: Some("ggst".into()),
            name: "Test Game".into(),
            short_name: "Test".into(),
            engine: "UE4".into(),
            install_dir: game_dir.to_string_lossy().into(),
            paks_dir: paks_dir.to_string_lossy().into(),
            mods_deploy_dir: mods_deploy_dir.to_string_lossy().into(),
            content_dir: game_dir.join("RED/Content").to_string_lossy().into(),
            binaries_dir: None,
            executable_path: None,
            steam_app_id: Some("1384160".into()),
            gamebanana_id: Some(11534),
            source: GameSource::Steam,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: vec!["-fileopenlog".into()],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: true,
            uses_utoc: true,
            supports_sz_modlib: false,
            supports_ue4ss: false,
            has_eac: false,
            proton_launch_hint: None,
            notes: None,
            last_deployed_at: None,
            proton_override: None,
            use_gamemode: false,
            use_mangohud: false,
            extra_env: String::new(),
        };

        let res = deploy_mods(&game, &[m1, m2], &DeployMode::Copy).unwrap();
        assert_eq!(res.deployed_mods, 2);
        assert_eq!(res.deployed_paks, 2);
        assert_eq!(res.copied_sigs, 2);
        // Priority 0 (ModOne, #01 at top) gets `b/` so it overrides priority 1 (ModTwo, `a/`) in UE4/UE5.
        assert!(mods_deploy_dir.join("b/ModOne/GokuSkin_9_P.pak").is_file());
        assert!(mods_deploy_dir.join("b/ModOne/GokuSkin_9_P.sig").is_file());
        assert!(mods_deploy_dir.join("b/ModOne/GokuSkin_9_P.utoc").is_file());
        assert!(mods_deploy_dir.join("b/ModOne/GokuSkin_9_P.ucas").is_file());
        assert!(mods_deploy_dir.join("a/ModTwo/GokuSkin_9_P.pak").is_file());

        clean_deployed_mods(&game).unwrap();
        assert!(!mods_deploy_dir.join("a").exists());
        assert!(!mods_deploy_dir.join("b").exists());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn splits_legacy_and_explicit_category_parts() {
        let (c, r, s) = split_category_parts(Some("Skins / Bridget"), None, None);
        assert_eq!(c.as_deref(), Some("Skins / Bridget"));
        assert_eq!(r.as_deref(), Some("Skins"));
        assert_eq!(s.as_deref(), Some("Bridget"));

        let (c2, r2, s2) = split_category_parts(None, Some("GUIs"), Some("GUIs"));
        assert_eq!(c2.as_deref(), Some("GUIs"));
        assert_eq!(r2.as_deref(), Some("GUIs"));
        assert_eq!(s2, None);
    }

    #[test]
    fn handles_uppercase_companions_and_empty_sig_fallback() {
        let tmp = std::env::temp_dir().join(format!("unverum-case-test-{}", uuid::Uuid::new_v4()));
        let game_dir = tmp.join("Game");
        let paks_dir = game_dir.join("RED/Content/Paks");
        let mods_deploy_dir = paks_dir.join("~mods");
        fs::create_dir_all(&paks_dir).unwrap();
        fs::write(paks_dir.join("pakchunk0-WindowsNoEditor.sig"), b"VALID_GAME_SIG").unwrap();

        let mod_dir = tmp.join("mods/UpperMod");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(mod_dir.join("SolBadguy.PAK"), b"PAKDATA").unwrap();
        fs::write(mod_dir.join("SolBadguy.SIG"), b"").unwrap(); // 0-byte broken sig -> must fall back
        fs::write(mod_dir.join("SolBadguy.UTOC"), b"UTOC").unwrap();
        fs::write(mod_dir.join("SolBadguy.UCAS"), b"UCAS").unwrap();

        let item = inspect_mod_folder("ggst", "UpperMod", &mod_dir, 0, None, None);
        assert_eq!(item.paks.len(), 1);
        assert!(item.paks[0].has_utoc);
        assert!(item.paks[0].has_ucas);
        assert!(item.paks[0].has_sig);

        let game = InstalledGame {
            id: "ggst".into(),
            definition_id: Some("ggst".into()),
            name: "Guilty Gear -Strive-".into(),
            short_name: "GG Strive".into(),
            engine: "UE4".into(),
            install_dir: game_dir.to_string_lossy().into(),
            paks_dir: paks_dir.to_string_lossy().into(),
            mods_deploy_dir: mods_deploy_dir.to_string_lossy().into(),
            content_dir: game_dir.join("RED/Content").to_string_lossy().into(),
            binaries_dir: None,
            executable_path: None,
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
            uses_utoc: true,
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

        let res = deploy_mods(&game, std::slice::from_ref(&item), &DeployMode::Copy).unwrap();
        assert_eq!(res.deployed_paks, 1);
        assert_eq!(res.copied_sigs, 1);
        assert!(is_deploy_up_to_date(&game, std::slice::from_ref(&item), &DeployMode::Copy));
        assert!(!is_deploy_up_to_date(&game, std::slice::from_ref(&item), &DeployMode::Hardlink));
        let mut disabled = item.clone();
        disabled.enabled = false;
        assert!(!is_deploy_up_to_date(&game, &[disabled], &DeployMode::Copy));
        let deployed_sig = mods_deploy_dir.join("a/UpperMod/SolBadguy_9_P.sig");
        assert_eq!(fs::read(&deployed_sig).unwrap(), b"VALID_GAME_SIG");
        assert!(mods_deploy_dir.join("a/UpperMod/SolBadguy_9_P.utoc").is_file());
        assert!(mods_deploy_dir.join("a/UpperMod/SolBadguy_9_P.ucas").is_file());
        // Updating companion .utoc must invalidate the deploy fingerprint
        fs::write(mod_dir.join("SolBadguy.UTOC"), b"UTOC_UPDATED").unwrap();
        assert!(!is_deploy_up_to_date(&game, std::slice::from_ref(&item), &DeployMode::Copy));
        // Deleting a deployed pak must invalidate the smart deploy cache
        fs::remove_file(mods_deploy_dir.join("a/UpperMod/SolBadguy_9_P.pak")).unwrap();
        assert!(!is_deploy_up_to_date(&game, &[item], &DeployMode::Copy));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn concurrent_imports_reserve_distinct_directories() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&root).unwrap();
        let (_, first) = reserve_mod_destination_in(&root, "Skin").unwrap();
        let (_, second) = reserve_mod_destination_in(&root, "Skin").unwrap();
        assert!(first.is_dir() && second.is_dir());
        assert_ne!(first, second);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn staging_verification_rejects_symlinks() {
        let tmp = std::env::temp_dir().join(format!("unverum-stage-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        #[cfg(unix)]
        {
            let file = tmp.join("test.pak");
            fs::write(&file, b"fixture").unwrap();
            fs::hard_link(&file, tmp.join("alias.pak")).unwrap();
            assert!(verify_staged_tree(&tmp).is_err());
            fs::remove_file(tmp.join("alias.pak")).unwrap();
            std::os::unix::fs::symlink(&file, tmp.join("evil.pak")).unwrap();
            assert!(verify_staged_tree(&tmp).is_err());
        }
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn registers_and_cleans_ue4ss_mods_in_mods_txt() {
        let tmp = std::env::temp_dir().join(format!("unverum-ue4ss-test-{}", uuid::Uuid::new_v4()));
        let game_dir = tmp.join("Game");
        let paks_dir = game_dir.join("RED/Content/Paks");
        let bin_dir = game_dir.join("RED/Binaries/Win64");
        let ue4ss_mods = bin_dir.join("Mods");
        fs::create_dir_all(&paks_dir).unwrap();
        fs::create_dir_all(&ue4ss_mods).unwrap();
        fs::write(ue4ss_mods.join("mods.txt"), "ConsoleEnablerMod : 1\nKeybinds : 1\n").unwrap();

        let mod_dir = tmp.join("mods/FrameData");
        fs::create_dir_all(mod_dir.join("ue4ss/FrameDataMod/Scripts")).unwrap();
        fs::write(mod_dir.join("ue4ss/FrameDataMod/Scripts/main.lua"), b"-- lua").unwrap();

        let item = inspect_mod_folder("ggst", "FrameData", &mod_dir, 0, None, None);
        assert!(item.has_ue4ss);

        let game = InstalledGame {
            id: "ggst".into(),
            definition_id: Some("ggst".into()),
            name: "Guilty Gear -Strive-".into(),
            short_name: "GG Strive".into(),
            engine: "UE4".into(),
            install_dir: game_dir.to_string_lossy().into(),
            paks_dir: paks_dir.to_string_lossy().into(),
            mods_deploy_dir: paks_dir.join("~mods").to_string_lossy().into(),
            content_dir: game_dir.join("RED/Content").to_string_lossy().into(),
            binaries_dir: Some(bin_dir.to_string_lossy().into()),
            executable_path: None,
            steam_app_id: Some("1384160".into()),
            gamebanana_id: Some(11534),
            source: GameSource::Steam,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: false,
            uses_utoc: false,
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

        deploy_mods(&game, &[item], &DeployMode::Copy).unwrap();
        assert!(ue4ss_mods.join("FrameDataMod/Scripts/main.lua").is_file());
        let txt_after_deploy = fs::read_to_string(ue4ss_mods.join("mods.txt")).unwrap();
        assert!(txt_after_deploy.contains("FrameDataMod : 1"));

        clean_deployed_mods(&game).unwrap();
        assert!(!ue4ss_mods.join("FrameDataMod").exists());
        let txt_after_clean = fs::read_to_string(ue4ss_mods.join("mods.txt")).unwrap();
        assert!(!txt_after_clean.contains("FrameDataMod"));
        assert!(txt_after_clean.contains("ConsoleEnablerMod : 1"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn deploys_ue4ss_v3_and_keeps_logicmods_out_of_tilde_mods() {
        let tmp = std::env::temp_dir().join(format!("unverum-ue4ssv3-test-{}", uuid::Uuid::new_v4()));
        let game_dir = tmp.join("Game");
        let paks_dir = game_dir.join("RED/Content/Paks");
        let bin_dir = game_dir.join("RED/Binaries/Win64");
        let ue4ss_v3_mods = bin_dir.join("ue4ss/Mods");
        fs::create_dir_all(&paks_dir).unwrap();
        fs::create_dir_all(&ue4ss_v3_mods).unwrap();
        fs::write(ue4ss_v3_mods.join("mods.txt"), "ConsoleEnablerMod : 1\nKeybinds : 1\n").unwrap();

        let mod_dir = tmp.join("mods/ComboMod");
        fs::create_dir_all(mod_dir.join("ue4ss/Mods/HitboxMod/Scripts")).unwrap();
        fs::write(mod_dir.join("ue4ss/Mods/HitboxMod/Scripts/main.lua"), b"-- v3").unwrap();
        fs::create_dir_all(mod_dir.join("LogicMods")).unwrap();
        fs::write(mod_dir.join("LogicMods/HitboxBP.pak"), b"LOGIC").unwrap();
        fs::write(mod_dir.join("Skin.pak"), b"SKIN").unwrap();

        let item = inspect_mod_folder("ggst", "ComboMod", &mod_dir, 0, None, None);
        assert!(item.has_ue4ss);
        assert!(item.has_logic_mods);

        let game = InstalledGame {
            id: "ggst".into(),
            definition_id: Some("ggst".into()),
            name: "Guilty Gear -Strive-".into(),
            short_name: "GG Strive".into(),
            engine: "UE4".into(),
            install_dir: game_dir.to_string_lossy().into(),
            paks_dir: paks_dir.to_string_lossy().into(),
            mods_deploy_dir: paks_dir.join("~mods").to_string_lossy().into(),
            content_dir: game_dir.join("RED/Content").to_string_lossy().into(),
            binaries_dir: Some(bin_dir.to_string_lossy().into()),
            executable_path: None,
            steam_app_id: Some("1384160".into()),
            gamebanana_id: Some(11534),
            source: GameSource::Steam,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: false,
            uses_utoc: false,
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

        let res = deploy_mods(&game, std::slice::from_ref(&item), &DeployMode::Copy).unwrap();
        assert_eq!(res.deployed_paks, 1);
        assert!(paks_dir.join("~mods/a/ComboMod/Skin_9_P.pak").is_file());
        assert!(!paks_dir.join("~mods/a/ComboMod/LogicMods/HitboxBP_9_P.pak").exists());
        assert!(paks_dir.join("LogicMods/HitboxBP.pak").is_file());
        assert!(ue4ss_v3_mods.join("HitboxMod/Scripts/main.lua").is_file());
        assert!(!ue4ss_v3_mods.join("Mods").exists());

        let txt = fs::read_to_string(ue4ss_v3_mods.join("mods.txt")).unwrap();
        assert!(txt.contains("HitboxMod : 1"));
        assert!(!txt.contains("Mods : 1"));
        assert!(!is_deploy_up_to_date(&game, std::slice::from_ref(&item), &DeployMode::Copy));

        clean_deployed_mods(&game).unwrap();
        assert!(!ue4ss_v3_mods.join("HitboxMod").exists());
        assert!(!paks_dir.join("LogicMods").exists());
        let txt_after = fs::read_to_string(ue4ss_v3_mods.join("mods.txt")).unwrap();
        assert!(!txt_after.contains("HitboxMod"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn deploys_sz_modlib_zerospark_and_dbcolorz_incrementally() {
        let tmp = std::env::temp_dir().join(format!("unverum-sz-test-{}", uuid::Uuid::new_v4()));
        let game_dir = tmp.join("Game");
        let paks_dir = game_dir.join("SparkingZERO/Content/Paks");
        fs::create_dir_all(&paks_dir).unwrap();

        let loader_dir = tmp.join("mods/ZeroSparkLoader");
        fs::create_dir_all(loader_dir.join("ZeroSpark/Json")).unwrap();
        fs::write(loader_dir.join("ZeroSpark/ZeroSpark.uplugin"), b"{}").unwrap();
        fs::write(loader_dir.join("ZeroSpark/Json/JsonFiles.json"), b"{}").unwrap();

        let preset_a = tmp.join("mods/PresetA");
        fs::create_dir_all(&preset_a).unwrap();
        fs::write(preset_a.join("GokuZS.json"), r#"{"ZeroSparkVersion":"1.0"}"#).unwrap();
        fs::write(preset_a.join("GokuColor1.json"), r#"{"presetName":"Blue"}"#).unwrap();

        let preset_b = tmp.join("mods/PresetB");
        fs::create_dir_all(&preset_b).unwrap();
        fs::write(preset_b.join("GokuColor1.json"), r#"{"presetName":"Gold"}"#).unwrap();

        let m0 = inspect_mod_folder("dbsz", "ZeroSparkLoader", &loader_dir, 0, None, None);
        let m1 = inspect_mod_folder("dbsz", "PresetA", &preset_a, 1, None, None);
        let m2 = inspect_mod_folder("dbsz", "PresetB", &preset_b, 2, None, None);

        let game = InstalledGame {
            id: "dbsz".into(),
            definition_id: Some("dbsz".into()),
            name: "Sparking! ZERO".into(),
            short_name: "SZ".into(),
            engine: "UE5".into(),
            install_dir: game_dir.to_string_lossy().into(),
            paks_dir: paks_dir.to_string_lossy().into(),
            mods_deploy_dir: paks_dir.join("~mods").to_string_lossy().into(),
            content_dir: game_dir.join("SparkingZERO/Content").to_string_lossy().into(),
            binaries_dir: None,
            executable_path: None,
            steam_app_id: Some("1790600".into()),
            gamebanana_id: Some(21179),
            source: GameSource::Steam,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: vec!["-fileopenlog".into()],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: false,
            uses_utoc: true,
            supports_sz_modlib: true,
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

        deploy_mods(&game, &[m0, m1, m2], &DeployMode::Copy).unwrap();
        let sz_mods = game_dir.join("SparkingZERO/Mods");
        assert!(sz_mods.join("ZeroSpark/Json/GokuZS.json").is_file());
        let json_files = fs::read_to_string(sz_mods.join("ZeroSpark/Json/JsonFiles.json")).unwrap();
        assert!(json_files.contains("GokuZS"));
        assert!(sz_mods.join("DBColorZ/Colors/GokuColor1.json").is_file());
        assert!(sz_mods.join("DBColorZ/Colors/GokuColor2.json").is_file());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn extracts_zip_safely_and_preserves_corrupt_rar_error() {
        use std::io::Write;
        let tmp = std::env::temp_dir().join(format!("unverum-arc-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();

        let zip_path = tmp.join("sample.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("MyMod/test.pak", opts).unwrap();
            zw.write_all(b"PAKDATA").unwrap();
            zw.start_file("../escape.txt", opts).unwrap();
            zw.write_all(b"NOPE").unwrap();
            zw.finish().unwrap();
        }
        let out_dir = tmp.join("out");
        extract_or_import_source(&zip_path, &out_dir).unwrap();
        assert!(out_dir.join("MyMod/test.pak").is_file());
        assert!(!tmp.join("escape.txt").exists());

        // Corrupt .rar should report an extractor failure (not "not found") whenever any tool exists
        if find_bundled_or_path("unrar").is_some()
            || find_7z_binary().is_some()
            || find_bundled_or_path("bsdtar").is_some()
        {
            let bad_rar = tmp.join("corrupt.rar");
            fs::write(&bad_rar, b"not a valid rar file").unwrap();
            let err = extract_or_import_source(&bad_rar, &tmp.join("rar_out")).unwrap_err();
            assert!(!err.contains("was found on PATH"), "unexpected error: {}", err);
        }
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn logicmods_skips_disabled_paks_copies_sig_and_excludes_uplugin_paks() {
        let tmp = std::env::temp_dir().join(format!("unverum-logic-test-{}", uuid::Uuid::new_v4()));
        let game_dir = tmp.join("Game");
        let paks_dir = game_dir.join("SparkingZERO/Content/Paks");
        fs::create_dir_all(&paks_dir).unwrap();
        fs::write(paks_dir.join("pakchunk0-Windows.sig"), b"BASE_SIG").unwrap();

        let mod_dir = tmp.join("mods/MixedMod");
        fs::create_dir_all(mod_dir.join("LogicMods")).unwrap();
        fs::write(mod_dir.join("LogicMods/EnabledLogic.pak"), b"EN_PAK").unwrap();
        fs::write(mod_dir.join("LogicMods/DisabledLogic.pak"), b"DIS_PAK").unwrap();
        fs::write(mod_dir.join("LogicMods/DisabledLogic.sig"), b"DIS_SIG").unwrap();
        fs::write(mod_dir.join("LogicMods/DisabledLogic.utoc"), b"DIS_UTOC").unwrap();
        fs::write(mod_dir.join("LogicMods/DisabledLogic.ucas"), b"DIS_UCAS").unwrap();
        fs::create_dir_all(mod_dir.join("MyPlugin/Content/Paks")).unwrap();
        fs::write(mod_dir.join("MyPlugin/MyPlugin.uplugin"), b"{}").unwrap();
        fs::write(mod_dir.join("MyPlugin/Content/Paks/Internal.pak"), b"PLUGIN_PAK").unwrap();

        let mut item = inspect_mod_folder("dbsz", "MixedMod", &mod_dir, 0, None, None);
        assert!(item.has_logic_mods);
        assert!(item.has_sz_modlib);
        assert_eq!(item.paks.len(), 2);
        assert!(item.paks.iter().all(|p| !p.relative_path.contains("Internal.pak")));

        for p in &mut item.paks {
            if p.relative_path.ends_with("DisabledLogic.pak") {
                p.enabled = false;
            }
        }

        let game = InstalledGame {
            id: "dbsz".into(),
            definition_id: Some("dbsz".into()),
            name: "Sparking! ZERO".into(),
            short_name: "SZ".into(),
            engine: "UE5".into(),
            install_dir: game_dir.to_string_lossy().into(),
            paks_dir: paks_dir.to_string_lossy().into(),
            mods_deploy_dir: paks_dir.join("~mods").to_string_lossy().into(),
            content_dir: game_dir.join("SparkingZERO/Content").to_string_lossy().into(),
            binaries_dir: None,
            executable_path: None,
            steam_app_id: Some("1790600".into()),
            gamebanana_id: Some(21179),
            source: GameSource::Steam,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: true,
            uses_utoc: true,
            supports_sz_modlib: true,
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

        let res = deploy_mods(&game, &[item], &DeployMode::Copy).unwrap();
        assert_eq!(res.copied_sigs, 1);
        assert!(paks_dir.join("LogicMods/EnabledLogic.pak").is_file());
        assert_eq!(
            fs::read(paks_dir.join("LogicMods/EnabledLogic.sig")).unwrap(),
            b"BASE_SIG"
        );
        assert!(!paks_dir.join("LogicMods/DisabledLogic.pak").exists());
        assert!(!paks_dir.join("LogicMods/DisabledLogic.sig").exists());
        assert!(!paks_dir.join("LogicMods/DisabledLogic.utoc").exists());
        assert!(!paks_dir.join("LogicMods/DisabledLogic.ucas").exists());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn creates_ue4ss_enabled_txt_when_mods_txt_is_absent() {
        let tmp = std::env::temp_dir().join(format!("unverum-ue4ss-notxt-{}", uuid::Uuid::new_v4()));
        let game_dir = tmp.join("Game");
        let paks_dir = game_dir.join("RED/Content/Paks");
        let bin_dir = game_dir.join("RED/Binaries/Win64");
        let ue4ss_v3_mods = bin_dir.join("ue4ss/Mods");
        fs::create_dir_all(&paks_dir).unwrap();
        fs::create_dir_all(&ue4ss_v3_mods).unwrap();

        let mod_dir = tmp.join("mods/ScriptOnly");
        fs::create_dir_all(mod_dir.join("ue4ss/Mods/MyLuaMod/Scripts")).unwrap();
        fs::write(mod_dir.join("ue4ss/Mods/MyLuaMod/Scripts/main.lua"), b"-- lua").unwrap();

        let item = inspect_mod_folder("ggst", "ScriptOnly", &mod_dir, 0, None, None);
        let game = InstalledGame {
            id: "ggst".into(),
            definition_id: Some("ggst".into()),
            name: "Guilty Gear -Strive-".into(),
            short_name: "GGST".into(),
            engine: "UE4".into(),
            install_dir: game_dir.to_string_lossy().into(),
            paks_dir: paks_dir.to_string_lossy().into(),
            mods_deploy_dir: paks_dir.join("~mods").to_string_lossy().into(),
            content_dir: game_dir.join("RED/Content").to_string_lossy().into(),
            binaries_dir: Some(bin_dir.to_string_lossy().into()),
            executable_path: None,
            steam_app_id: Some("1384160".into()),
            gamebanana_id: Some(11534),
            source: GameSource::Steam,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: false,
            uses_utoc: false,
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

        deploy_mods(&game, &[item], &DeployMode::Copy).unwrap();
        assert!(ue4ss_v3_mods.join("MyLuaMod/Scripts/main.lua").is_file());
        assert!(ue4ss_v3_mods.join("MyLuaMod/enabled.txt").is_file());
        assert!(!ue4ss_v3_mods.join("mods.txt").exists());
        let _ = fs::remove_dir_all(&tmp);
    }

    fn write_fstring(buf: &mut Vec<u8>, s: &str) {
        let bytes = s.as_bytes();
        let len = (bytes.len() + 1) as i32;
        buf.extend_from_slice(&len.to_le_bytes());
        buf.extend_from_slice(bytes);
        buf.push(0);
    }

    fn write_synthetic_pak_v8(path: &Path, mount_point: &str, entries: &[&str]) {
        let mut buf = vec![0u8; 16]; // dummy payload
        let index_offset = buf.len() as i64;
        write_fstring(&mut buf, mount_point);
        buf.extend_from_slice(&(entries.len() as i32).to_le_bytes());
        for entry in entries {
            write_fstring(&mut buf, entry);
            buf.extend_from_slice(&0i64.to_le_bytes()); // offset
            buf.extend_from_slice(&4i64.to_le_bytes()); // size
            buf.extend_from_slice(&4i64.to_le_bytes()); // uncompressed_size
            buf.extend_from_slice(&0i32.to_le_bytes()); // compression_method = 0
            buf.extend_from_slice(&[0u8; 20]); // hash
            buf.push(0); // encrypted
            buf.extend_from_slice(&0u32.to_le_bytes()); // compression_block_size
        }
        let index_size = (buf.len() as i64) - index_offset;
        buf.extend_from_slice(&[0u8; 17]); // EncryptionKeyGuid(16) + bEncryptedIndex(1) = 0
        buf.extend_from_slice(&0x5A6F12E1u32.to_le_bytes());
        buf.extend_from_slice(&8i32.to_le_bytes());
        buf.extend_from_slice(&index_offset.to_le_bytes());
        buf.extend_from_slice(&index_size.to_le_bytes());
        buf.extend_from_slice(&[0u8; 20]); // index hash
        buf.push(0); // bFrozenIndex
        buf.extend_from_slice(&[0u8; 160]); // CompressionMethods[5 * 32]
        fs::write(path, buf).unwrap();
    }

    fn write_synthetic_pak_v11(path: &Path, mount_point: &str, dirs: &[(&str, &[&str])]) {
        let mut buf = vec![0u8; 16]; // dummy payload
        let total_files: usize = dirs.iter().map(|(_, files)| files.len()).sum();
        let index_offset = buf.len() as i64;
        write_fstring(&mut buf, mount_point);
        buf.extend_from_slice(&(total_files as i32).to_le_bytes());
        buf.extend_from_slice(&0u64.to_le_bytes()); // path_hash_seed
        buf.push(0); // has_path_hash_index = 0
        buf.push(1); // has_full_directory_index = 1
        let full_dir_offset_pos = buf.len();
        buf.extend_from_slice(&0i64.to_le_bytes()); // placeholder full_dir_offset
        buf.extend_from_slice(&0i64.to_le_bytes()); // full_dir_size
        buf.extend_from_slice(&[0u8; 20]); // full_dir_hash

        let full_dir_offset = buf.len() as i64;
        buf[full_dir_offset_pos..full_dir_offset_pos + 8]
            .copy_from_slice(&full_dir_offset.to_le_bytes());
        buf.extend_from_slice(&(dirs.len() as i32).to_le_bytes());
        for (dir_name, files) in dirs {
            write_fstring(&mut buf, dir_name);
            buf.extend_from_slice(&(files.len() as i32).to_le_bytes());
            for f in *files {
                write_fstring(&mut buf, f);
                buf.extend_from_slice(&0i32.to_le_bytes()); // encoded offset
            }
        }
        let index_size = (buf.len() as i64) - index_offset;
        buf.extend_from_slice(&[0u8; 17]); // EncryptionKeyGuid(16) + bEncryptedIndex(1) = 0
        buf.extend_from_slice(&0x5A6F12E1u32.to_le_bytes());
        buf.extend_from_slice(&11i32.to_le_bytes());
        buf.extend_from_slice(&index_offset.to_le_bytes());
        buf.extend_from_slice(&index_size.to_le_bytes());
        buf.extend_from_slice(&[0u8; 20]); // index hash
        buf.extend_from_slice(&[0u8; 160]); // CompressionMethods[5 * 32]
        fs::write(path, buf).unwrap();
    }

    #[test]
    fn detects_real_pak_asset_conflicts_across_differently_named_paks() {
        let tmp = std::env::temp_dir().join(format!("unverum-pakidx-test-{}", uuid::Uuid::new_v4()));
        let mod_a_dir = tmp.join("ModA");
        let mod_b_dir = tmp.join("ModB");
        let mod_c_dir = tmp.join("ModC");
        fs::create_dir_all(&mod_a_dir).unwrap();
        fs::create_dir_all(&mod_b_dir).unwrap();
        fs::create_dir_all(&mod_c_dir).unwrap();

        let pak_a = mod_a_dir.join("AlphaSkin.pak");
        let pak_b = mod_b_dir.join("CompletelyDifferentName.pak");
        let pak_c = mod_c_dir.join("DisjointSound.pak");

        write_synthetic_pak_v11(
            &pak_a,
            "../../../",
            &[("RED/Content/Chara/Sol/", &["Mesh.uasset", "Tex.uexp"])],
        );
        write_synthetic_pak_v8(
            &pak_b,
            "../../../RED/Content/",
            &["Chara/Sol/Mesh.uasset"],
        );
        write_synthetic_pak_v11(
            &pak_c,
            "../../../",
            &[("RED/Content/Audio/", &["Voice.uasset"])],
        );

        assert_eq!(
            read_pak_asset_paths(&pak_a).unwrap(),
            vec![
                "red/content/chara/sol/mesh.uasset",
                "red/content/chara/sol/tex.uexp"
            ]
        );
        assert_eq!(
            read_pak_asset_paths(&pak_b).unwrap(),
            vec!["red/content/chara/sol/mesh.uasset"]
        );

        let m_a = inspect_mod_folder("ggst", "ModA", &mod_a_dir, 0, Some("Mod A".into()), None);
        let m_b = inspect_mod_folder("ggst", "ModB", &mod_b_dir, 1, Some("Mod B".into()), None);
        let m_c = inspect_mod_folder("ggst", "ModC", &mod_c_dir, 2, Some("Mod C".into()), None);

        let conflicts = detect_conflicts(&[m_a, m_b, m_c]);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].severity, "high");
        assert_eq!(
            conflicts[0].conflicting_files,
            vec!["asset:red/content/chara/sol/mesh.uasset"]
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn extract_or_import_source_unwraps_nested_zip_and_rejects_empty_non_mod_archive() {
        use std::io::Write;
        let tmp = std::env::temp_dir().join(format!("unverum-nested-zip-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();

        let inner_zip_path = tmp.join("inner.zip");
        {
            let file = fs::File::create(&inner_zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("NestedMod/Skin.pak", opts).unwrap();
            zw.write_all(b"PAKDATA").unwrap();
            zw.finish().unwrap();
        }
        let inner_bytes = fs::read(&inner_zip_path).unwrap();

        let outer_zip_path = tmp.join("outer.zip");
        {
            let file = fs::File::create(&outer_zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("bundle/inner.zip", opts).unwrap();
            zw.write_all(&inner_bytes).unwrap();
            zw.finish().unwrap();
        }

        let out_dir = tmp.join("out_nested");
        extract_or_import_source(&outer_zip_path, &out_dir).unwrap();
        assert!(out_dir.join("NestedMod/Skin.pak").is_file());
        assert!(!out_dir.join("bundle/inner.zip").exists());

        let non_mod_zip = tmp.join("readme_only.zip");
        {
            let file = fs::File::create(&non_mod_zip).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("README.txt", opts).unwrap();
            zw.write_all(b"just text").unwrap();
            zw.finish().unwrap();
        }
        let err = extract_or_import_source(&non_mod_zip, &tmp.join("out_empty")).unwrap_err();
        assert!(err.contains("no recognizable UE mod files"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn delete_and_replace_allow_default_root_when_custom_mods_dir_changes() {
        let tmp = std::env::temp_dir().join(format!("unverum-multiroots-{}", uuid::Uuid::new_v4()));
        let default_root = tmp.join("default_mods");
        let custom_root = tmp.join("custom_mods");
        let old_mod_dir = default_root.join("ggst/OldMod");
        let del_mod_dir = default_root.join("ggst/DeleteMe");
        let outside_dir = tmp.join("outside_mod");
        let staged_dir = default_root.join("ggst/.staging-upd");
        fs::create_dir_all(&custom_root).unwrap();
        fs::create_dir_all(&old_mod_dir).unwrap();
        fs::create_dir_all(&del_mod_dir).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();
        fs::create_dir_all(&staged_dir).unwrap();
        fs::write(old_mod_dir.join("Old.pak"), b"OLD").unwrap();
        fs::write(staged_dir.join("New.pak"), b"NEW").unwrap();

        let allowed_roots = vec![custom_root.clone(), default_root.clone()];

        safe_remove_mod_dirs_within(&[del_mod_dir.clone(), outside_dir.clone()], &allowed_roots);
        assert!(!del_mod_dir.exists());
        assert!(outside_dir.is_dir());

        let existing = ModItem {
            id: "mod-default".into(),
            game_id: "ggst".into(),
            name: "OldMod".into(),
            folder_name: "OldMod".into(),
            folder_path: old_mod_dir.to_string_lossy().into(),
            enabled: true,
            priority: 2,
            author: None,
            description: None,
            category: None,
            root_category: None,
            sub_category: None,
            version: None,
            preview_url: None,
            homepage_url: None,
            gamebanana_mod_id: Some(777),
            gamebanana_model_type: Some("Mod".into()),
            gamebanana_date_updated: Some(100),
            installed_at: "2026-01-01T00:00:00Z".into(),
            updated_at: None,
            size_bytes: 3,
            paks: vec![],
            has_ue4ss: false,
            has_logic_mods: false,
            has_sz_modlib: false,
            has_asset_replacements: false,
            file_count: 1,
        };

        let replaced = replace_mod_folder_and_preserve_state(
            &existing,
            &staged_dir,
            &allowed_roots,
            &custom_root,
            UnverumModJson::default(),
            200,
        )
        .unwrap();
        assert_eq!(replaced.folder_path, fs::canonicalize(&old_mod_dir).unwrap().to_string_lossy());
        assert!(!old_mod_dir.join("Old.pak").exists());
        assert!(old_mod_dir.join("New.pak").is_file());
        assert!(!staged_dir.exists());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn non_exact_ue4ss_folder_names_do_not_pollute_and_nested_ue4ss_does_not_double_deploy() {
        let tmp =
            std::env::temp_dir().join(format!("unverum-ue4ss-exact-{}", uuid::Uuid::new_v4()));
        let game_dir = tmp.join("Game");
        let paks_dir = game_dir.join("RED/Content/Paks");
        let bin_dir = game_dir.join("RED/Binaries/Win64");
        let ue4ss_v3_mods = bin_dir.join("ue4ss/Mods");
        fs::create_dir_all(&paks_dir).unwrap();
        fs::create_dir_all(&ue4ss_v3_mods).unwrap();
        fs::write(ue4ss_v3_mods.join("mods.txt"), "Keybinds : 1\n").unwrap();

        let wrapper_mod = tmp.join("mods/CameraFix_UE4SS");
        fs::create_dir_all(wrapper_mod.join("CameraFix_UE4SS")).unwrap();
        fs::write(wrapper_mod.join("Skin.pak"), b"SKIN").unwrap();
        fs::write(wrapper_mod.join("CameraFix_UE4SS/Nested.pak"), b"NESTED").unwrap();

        let cam_item = inspect_mod_folder("ggst", "CameraFix_UE4SS", &wrapper_mod, 0, None, None);
        assert!(!cam_item.has_ue4ss);
        assert!(!cam_item.has_logic_mods);
        assert_eq!(cam_item.paks.len(), 2);

        let nested_ue4ss_mod = tmp.join("mods/BetterMod");
        fs::create_dir_all(nested_ue4ss_mod.join("ue4ss/Mods/BetterUE4SS/Scripts")).unwrap();
        fs::write(
            nested_ue4ss_mod.join("ue4ss/Mods/BetterUE4SS/Scripts/main.lua"),
            b"-- better",
        )
        .unwrap();
        fs::create_dir_all(nested_ue4ss_mod.join("ue4ss/Mods/ue4ss")).unwrap();
        fs::write(nested_ue4ss_mod.join("ue4ss/Mods/ue4ss/inner.lua"), b"-- inner").unwrap();

        let better_item =
            inspect_mod_folder("ggst", "BetterMod", &nested_ue4ss_mod, 1, None, None);
        assert!(better_item.has_ue4ss);

        let game = InstalledGame {
            id: "ggst".into(),
            definition_id: Some("ggst".into()),
            name: "Guilty Gear -Strive-".into(),
            short_name: "GGST".into(),
            engine: "UE4".into(),
            install_dir: game_dir.to_string_lossy().into(),
            paks_dir: paks_dir.to_string_lossy().into(),
            mods_deploy_dir: paks_dir.join("~mods").to_string_lossy().into(),
            content_dir: game_dir.join("RED/Content").to_string_lossy().into(),
            binaries_dir: Some(bin_dir.to_string_lossy().into()),
            executable_path: None,
            steam_app_id: Some("1384160".into()),
            gamebanana_id: Some(11534),
            source: GameSource::Steam,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: false,
            uses_utoc: false,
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

        let res = deploy_mods(&game, &[cam_item, better_item], &DeployMode::Copy).unwrap();
        assert_eq!(res.ue4ss_mods, 1);
        assert!(ue4ss_v3_mods.join("BetterUE4SS/Scripts/main.lua").is_file());
        assert!(!ue4ss_v3_mods.join("Scripts/main.lua").exists());
        assert!(!ue4ss_v3_mods.join("inner.lua").exists());
        assert!(!ue4ss_v3_mods.join("Skin.pak").exists());
        assert!(!ue4ss_v3_mods.join("CameraFix_UE4SS").exists());
        let mods_txt = fs::read_to_string(ue4ss_v3_mods.join("mods.txt")).unwrap();
        assert!(mods_txt.contains("BetterUE4SS : 1"));
        assert!(!mods_txt.contains("CameraFix_UE4SS"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn install_ue4ss_archive_unwraps_top_level_and_preserves_existing_ini() {
        use std::io::Write;
        let tmp =
            std::env::temp_dir().join(format!("unverum-ue4ss-inst-{}", uuid::Uuid::new_v4()));
        let bin_dir = tmp.join("Binaries/Win64");
        fs::create_dir_all(bin_dir.join("ue4ss")).unwrap();
        fs::write(bin_dir.join("ue4ss/UE4SS-settings.ini"), b"USER_CUSTOM=1\n").unwrap();

        let zip_path = tmp.join("ue4ss.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("UE4SS_v3.0.1/dwmapi.dll", opts).unwrap();
            zw.write_all(b"DWMAPI").unwrap();
            zw.start_file("UE4SS_v3.0.1/ue4ss/UE4SS.dll", opts).unwrap();
            zw.write_all(b"UE4SS").unwrap();
            zw.start_file("UE4SS_v3.0.1/ue4ss/UE4SS-settings.ini", opts)
                .unwrap();
            zw.write_all(b"DEFAULT=0\n").unwrap();
            zw.finish().unwrap();
        }

        install_ue4ss_archive_into(&zip_path, &bin_dir).unwrap();
        assert_eq!(fs::read(bin_dir.join("dwmapi.dll")).unwrap(), b"DWMAPI");
        assert_eq!(fs::read(bin_dir.join("ue4ss/UE4SS.dll")).unwrap(), b"UE4SS");
        assert_eq!(
            fs::read(bin_dir.join("ue4ss/UE4SS-settings.ini")).unwrap(),
            b"USER_CUSTOM=1\n"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn replace_matching_assets_backs_up_restores_and_refuses_overwrite_on_bak_failure() {
        let tmp = std::env::temp_dir().join(format!("unverum-media-bak-{}", uuid::Uuid::new_v4()));
        let game_dir = tmp.join("Game");
        let content_dir = game_dir.join("RED/Content");
        let movies_dir = content_dir.join("Movies");
        let paks_dir = content_dir.join("Paks");
        fs::create_dir_all(&movies_dir).unwrap();
        fs::create_dir_all(&paks_dir).unwrap();

        let vanilla_movie = movies_dir.join("intro.usm");
        let bak_path = movies_dir.join("intro.usm.bak");
        fs::write(&vanilla_movie, b"VANILLA").unwrap();

        let mod_movie = tmp.join("mods/CustomIntro/intro.usm");
        fs::create_dir_all(mod_movie.parent().unwrap()).unwrap();
        fs::write(&mod_movie, b"MODDED").unwrap();

        // Pre-create a directory at the .bak path so fs::copy(existing, &bak) fails cleanly.
        fs::create_dir_all(&bak_path).unwrap();
        let err = replace_matching_assets(&mod_movie, &movies_dir).unwrap_err();
        assert!(err.contains("Failed backing up original asset"));
        assert_eq!(fs::read(&vanilla_movie).unwrap(), b"VANILLA");
        assert!(bak_path.is_dir());

        // Once the blocking directory is gone, backup + replace + clean restore all succeed.
        fs::remove_dir(&bak_path).unwrap();
        assert_eq!(replace_matching_assets(&mod_movie, &movies_dir).unwrap(), 1);
        assert_eq!(fs::read(&bak_path).unwrap(), b"VANILLA");
        assert_eq!(fs::read(&vanilla_movie).unwrap(), b"MODDED");

        let game = InstalledGame {
            id: "ggst".into(),
            definition_id: Some("ggst".into()),
            name: "Test".into(),
            short_name: "Test".into(),
            engine: "UE4".into(),
            install_dir: game_dir.to_string_lossy().into(),
            paks_dir: paks_dir.to_string_lossy().into(),
            mods_deploy_dir: paks_dir.join("~mods").to_string_lossy().into(),
            content_dir: content_dir.to_string_lossy().into(),
            binaries_dir: None,
            executable_path: None,
            steam_app_id: Some("1384160".into()),
            gamebanana_id: Some(11534),
            source: GameSource::Steam,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: false,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: false,
            has_eac: false,
            proton_launch_hint: None,
            notes: None,
            last_deployed_at: None,
            proton_override: None,
            use_gamemode: false,
            use_mangohud: false,
            extra_env: String::new(),
        };

        clean_deployed_mods(&game).unwrap();
        assert_eq!(fs::read(&vanilla_movie).unwrap(), b"VANILLA");
        assert!(!bak_path.exists());
        let _ = fs::remove_dir_all(&tmp);
    }
}

