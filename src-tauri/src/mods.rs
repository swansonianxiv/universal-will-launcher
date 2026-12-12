use crate::launcher::{clean_external_command, find_in_path};
use crate::models::{
    DeployMode, DeployResult, InstalledGame, ModConflict, ModItem, PakFileEntry,
};
use crate::storage::game_mods_dir;
use chrono::Utc;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use walkdir::WalkDir;

/// Find a companion file (e.g. `.sig`, `.utoc`, `.ucas`) with the same stem,
/// checking exact lowercase first and then case-insensitively on Linux filesystems.
fn find_companion_file(base_file: &Path, target_ext: &str) -> Option<PathBuf> {
    let direct = base_file.with_extension(target_ext);
    if direct.is_file() {
        return Some(direct);
    }
    let parent = base_file.parent()?;
    let stem = base_file.file_stem()?.to_string_lossy();
    let entries = fs::read_dir(parent).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext_ok = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case(target_ext))
            .unwrap_or(false);
        if !ext_ok {
            continue;
        }
        let stem_ok = p
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case(&stem))
            .unwrap_or(false);
        if stem_ok {
            return Some(p);
        }
    }
    None
}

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

pub fn unique_mod_destination(game_id: &str, preferred_name: &str) -> (String, PathBuf) {
    let base_dir = game_mods_dir(game_id);
    let base_name = sanitize_folder_name(preferred_name);
    let mut candidate_name = base_name.clone();
    let mut candidate_path = base_dir.join(&candidate_name);
    let mut counter = 2usize;
    while candidate_path.exists() {
        candidate_name = format!("{} ({})", base_name, counter);
        candidate_path = base_dir.join(&candidate_name);
        counter += 1;
    }
    (candidate_name, candidate_path)
}

/// Extract an archive (.zip, .7z, .rar) or import a raw .pak file / directory into `dest_dir`.
pub fn extract_or_import_source(source: &Path, dest_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed creating mod destination directory: {}", e))?;

    if source.is_dir() {
        copy_dir_recursive(source, dest_dir)?;
        return Ok(());
    }

    let fname_lower = source
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if fname_lower.ends_with(".tar.gz")
        || fname_lower.ends_with(".tgz")
        || fname_lower.ends_with(".tar.xz")
        || fname_lower.ends_with(".tar.zst")
        || fname_lower.ends_with(".tar.bz2")
        || fname_lower.ends_with(".tar")
    {
        return extract_with_tar(source, dest_dir);
    }

    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "zip" => extract_zip(source, dest_dir),
        "7z" => extract_with_7z(source, dest_dir),
        "rar" => extract_rar(source, dest_dir),
        "pak" | "utoc" | "ucas" | "sig" => {
            // Copy the file plus any companion pak/utoc/ucas/sig with the same stem (case-insensitive)
            for companion_ext in ["pak", "utoc", "ucas", "sig"] {
                if let Some(companion) = find_companion_file(source, companion_ext) {
                    if let Some(fname) = companion.file_name() {
                        fs::copy(&companion, dest_dir.join(fname))
                            .map_err(|e| format!("Failed copying {}: {}", fname.to_string_lossy(), e))?;
                    }
                }
            }
            Ok(())
        }
        _ => Err(format!(
            "Unsupported mod format '.{}'. Supported formats: .zip, .7z, .rar, .tar.*, .pak, or a mod folder.",
            ext
        )),
    }
}

fn extract_zip(archive_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let file = fs::File::open(archive_path)
        .map_err(|e| format!("Failed opening zip archive: {}", e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Invalid zip archive: {}", e))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading zip entry: {}", e))?;
        let Some(enclosed) = entry.enclosed_name() else {
            continue;
        };
        let out_path = dest_dir.join(enclosed);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("Failed creating dir during extraction: {}", e))?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed creating parent dir: {}", e))?;
            }
            let mut outfile = fs::File::create(&out_path)
                .map_err(|e| format!("Failed creating extracted file: {}", e))?;
            io::copy(&mut entry, &mut outfile)
                .map_err(|e| format!("Failed writing extracted file: {}", e))?;
        }
    }
    Ok(())
}

/// Validate an extracted staging tree so malicious archives cannot escape via symlinks or `..`.
fn verify_staged_tree(staging_dir: &Path) -> Result<(), String> {
    let canon_root = fs::canonicalize(staging_dir)
        .map_err(|e| format!("Failed resolving staging dir: {}", e))?;
    for entry in WalkDir::new(staging_dir).follow_links(false) {
        let entry = entry.map_err(|e| format!("Failed inspecting extracted files: {}", e))?;
        if entry.path_is_symlink() {
            return Err(format!(
                "Archive rejected: contains unsafe symbolic link '{}'",
                entry.file_name().to_string_lossy()
            ));
        }
        let canon = fs::canonicalize(entry.path())
            .map_err(|e| format!("Failed verifying extracted path: {}", e))?;
        if !canon.starts_with(&canon_root) {
            return Err("Archive rejected: entry escapes destination directory".to_string());
        }
    }
    Ok(())
}

/// Run an external archive extractor inside a clean sibling staging folder, verify no
/// symlinks or path-traversal entries escaped, then move verified contents into `dest_dir`.
fn extract_safely_via_staging<F>(dest_dir: &Path, extract_fn: F) -> Result<(), String>
where
    F: FnOnce(&Path) -> Result<(), String>,
{
    let parent = dest_dir.parent().unwrap_or_else(|| Path::new("."));
    let stage = parent.join(format!(".uwl-stage-{}", &uuid::Uuid::new_v4().to_string()[..8]));
    fs::create_dir_all(&stage)
        .map_err(|e| format!("Failed creating staging directory: {}", e))?;

    let result = (|| {
        extract_fn(&stage)?;
        verify_staged_tree(&stage)?;
        fs::create_dir_all(dest_dir)
            .map_err(|e| format!("Failed creating destination directory: {}", e))?;
        for entry in fs::read_dir(&stage).map_err(|e| format!("Failed reading staging dir: {}", e))? {
            let entry = entry.map_err(|e| e.to_string())?;
            let dst = dest_dir.join(entry.file_name());
            if fs::rename(entry.path(), &dst).is_err() {
                if entry.path().is_dir() {
                    copy_dir_recursive(&entry.path(), &dst)?;
                } else {
                    fs::copy(entry.path(), &dst)
                        .map_err(|e| format!("Failed moving extracted file: {}", e))?;
                }
            }
        }
        Ok(())
    })();

    let _ = fs::remove_dir_all(&stage);
    result
}

fn extract_with_tar(archive_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let bin = find_in_path("bsdtar")
        .or_else(|| find_in_path("tar"))
        .ok_or_else(|| "Neither `bsdtar` nor `tar` was found on PATH.".to_string())?;
    extract_safely_via_staging(dest_dir, |stage| {
        let output = clean_external_command(&bin)
            .arg("--no-same-owner")
            .arg("--no-same-permissions")
            .arg("-xf")
            .arg(archive_path)
            .arg("-C")
            .arg(stage)
            .output()
            .map_err(|e| format!("Failed running {}: {}", bin.display(), e))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("{} extraction failed: {}", bin.display(), stderr));
        }
        Ok(())
    })
}

fn find_7z_binary() -> Option<PathBuf> {
    for bin in ["7z", "7zz", "7za"] {
        if let Some(path) = find_in_path(bin) {
            return Some(path);
        }
    }
    None
}

fn extract_with_7z(archive_path: &Path, dest_dir: &Path) -> Result<(), String> {
    if let Some(bin) = find_7z_binary() {
        return extract_safely_via_staging(dest_dir, |stage| {
            let output = clean_external_command(&bin)
                .arg("x")
                .arg("-y")
                .arg("-snl")
                .arg(format!("-o{}", stage.to_string_lossy()))
                .arg(archive_path)
                .output()
                .map_err(|e| format!("Failed running {}: {}", bin.display(), e))?;

            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(format!("{} extraction failed: {}", bin.display(), stderr));
            }
            Ok(())
        });
    }
    if find_in_path("bsdtar").is_some() {
        return extract_with_tar(archive_path, dest_dir);
    }
    Err("7-Zip (7z / 7zz / 7za) or bsdtar was not found on PATH. Install `7zip` or `libarchive` to extract .7z archives.".to_string())
}

fn extract_rar(archive_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let mut last_err: Option<String> = None;

    if let Some(unrar_bin) = find_in_path("unrar") {
        let res = extract_safely_via_staging(dest_dir, |stage| {
            // `unrar x` requires a trailing slash on the destination directory path.
            let stage_with_slash = format!("{}/", stage.to_string_lossy().trim_end_matches('/'));
            let output = clean_external_command(&unrar_bin)
                .arg("x")
                .arg("-o+")
                .arg("-y")
                .arg(archive_path)
                .arg(&stage_with_slash)
                .output()
                .map_err(|e| format!("Failed running unrar: {}", e))?;
            if output.status.success() {
                Ok(())
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
                let detail = if !stderr.is_empty() { stderr } else { stdout };
                Err(format!("unrar extraction failed: {}", detail))
            }
        });
        match res {
            Ok(()) => return Ok(()),
            Err(e) if e.starts_with("Archive rejected:") => return Err(e),
            Err(e) => last_err = Some(e),
        }
    }
    if find_7z_binary().is_some() {
        match extract_with_7z(archive_path, dest_dir) {
            Ok(()) => return Ok(()),
            Err(e) if e.starts_with("Archive rejected:") => return Err(e),
            Err(e) => last_err = Some(e),
        }
    }
    if find_in_path("bsdtar").is_some() {
        match extract_with_tar(archive_path, dest_dir) {
            Ok(()) => return Ok(()),
            Err(e) if e.starts_with("Archive rejected:") => return Err(e),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| {
        "Neither `unrar`, `7z`, nor `bsdtar` was found on PATH. Install `unrar` to extract .rar archives."
            .to_string()
    }))
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    for entry in WalkDir::new(src).into_iter().filter_map(|e| e.ok()) {
        let rel = entry
            .path()
            .strip_prefix(src)
            .map_err(|e| format!("Path strip error: {}", e))?;
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target)
                .map_err(|e| format!("Failed creating dir {}: {}", target.display(), e))?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).ok();
            }
            fs::copy(entry.path(), &target)
                .map_err(|e| format!("Failed copying {}: {}", target.display(), e))?;
        }
    }
    Ok(())
}

pub fn write_mod_metadata_json(dest_dir: &Path, meta: &UnverumModJson) {
    let path = dest_dir.join("mod.json");
    if let Ok(json) = serde_json::to_string_pretty(meta) {
        let _ = fs::write(path, json);
    }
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

    for entry in WalkDir::new(folder_path).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path();
        if entry.file_type().is_dir() {
            let dname = entry.file_name().to_string_lossy().to_lowercase();
            if dname.ends_with("ue4ss") {
                has_ue4ss = true;
            }
            if dname.ends_with("logicmods") {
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

/// Detect potential asset/pak/plugin conflicts between enabled mods for a game.
pub fn detect_conflicts(mods: &[ModItem]) -> Vec<ModConflict> {
    let enabled_mods: Vec<&ModItem> = mods.iter().filter(|m| m.enabled).collect();
    let mut file_owners: HashMap<String, Vec<(&str, &str)>> = HashMap::new();

    for m in &enabled_mods {
        let mut keys_for_mod: HashSet<String> = HashSet::new();
        for pak in &m.paks {
            if !pak.enabled {
                continue;
            }
            if let Some(fname) = Path::new(&pak.relative_path)
                .file_name()
                .and_then(|n| n.to_str())
            {
                let norm = normalize_pak_stem(fname);
                keys_for_mod.insert(format!("pak:{}", norm));
            }
        }

        // Only walk disk for loose asset/plugin conflicts when the mod actually contains them
        if m.has_asset_replacements || m.has_sz_modlib {
            let root = Path::new(&m.folder_path);
            if root.is_dir() {
                for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
                    if !entry.file_type().is_file() {
                        continue;
                    }
                    let ext = entry
                        .path()
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_lowercase())
                        .unwrap_or_default();
                    if matches!(ext.as_str(), "usm" | "mp4" | "bmp" | "awb" | "uplugin") {
                        let fname = entry.file_name().to_string_lossy().to_lowercase();
                        keys_for_mod.insert(format!("{}:{}", ext, fname));
                    }
                }
            }
        }

        for key in keys_for_mod {
            file_owners
                .entry(key)
                .or_default()
                .push((m.id.as_str(), m.name.as_str()));
        }
    }

    // Group pairwise conflicts
    let mut pair_map: HashMap<(String, String), (String, String, Vec<String>)> = HashMap::new();
    for (file_key, owners) in file_owners {
        if owners.len() < 2 {
            continue;
        }
        for i in 0..owners.len() {
            for j in (i + 1)..owners.len() {
                let (id_a, name_a) = owners[i];
                let (id_b, name_b) = owners[j];
                let key = if id_a < id_b {
                    (id_a.to_string(), id_b.to_string())
                } else {
                    (id_b.to_string(), id_a.to_string())
                };
                let entry = pair_map.entry(key).or_insert_with(|| {
                    if id_a < id_b {
                        (name_a.to_string(), name_b.to_string(), Vec::new())
                    } else {
                        (name_b.to_string(), name_a.to_string(), Vec::new())
                    }
                });
                entry.2.push(file_key.clone());
            }
        }
    }

    let mut conflicts: Vec<ModConflict> = pair_map
        .into_iter()
        .map(|((id_a, id_b), (name_a, name_b, mut files))| {
            files.sort();
            let high = files.iter().any(|f| f.starts_with("uplugin:") || f.starts_with("awb:") || f.starts_with("usm:"));
            ModConflict {
                mod_a_id: id_a,
                mod_a_name: name_a,
                mod_b_id: id_b,
                mod_b_name: name_b,
                conflicting_files: files,
                severity: if high { "high".into() } else { "warning".into() },
            }
        })
        .collect();
    conflicts.sort_by(|a, b| a.mod_a_name.cmp(&b.mod_a_name));
    conflicts
}

fn normalize_pak_stem(filename: &str) -> String {
    let lower = filename.to_lowercase();
    let stem = lower.strip_suffix(".pak").unwrap_or(&lower);
    let stem = stem.strip_suffix("_9_p").unwrap_or(stem);
    let stem = stem.strip_suffix("_p").unwrap_or(stem);
    stem.to_string()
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

fn find_default_sig(paks_dir: &Path) -> Option<PathBuf> {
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

fn replace_matching_assets(src_file: &Path, target_dir: &Path) -> usize {
    if !target_dir.is_dir() {
        return 0;
    }
    let Some(target_name) = src_file.file_name().and_then(|n| n.to_str()) else {
        return 0;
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
            if !bak.exists() {
                let _ = fs::copy(existing, &bak);
            }
            if fs::copy(src_file, existing).is_ok() {
                count += 1;
            }
        }
    }
    count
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
            parent.components().any(|c| {
                c.as_os_str()
                    .to_string_lossy()
                    .to_lowercase()
                    .ends_with("logicmods")
            })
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
                let meta = fs::metadata(root.join(&p.relative_path)).ok();
                let len = meta.as_ref().map(|md| md.len()).unwrap_or(0);
                let mtime = meta
                    .and_then(|md| md.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                format!("{}:{}:{}", p.relative_path, len, mtime)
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

    let deployed_pak_count = WalkDir::new(mods_dir)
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
        .count();

    deployed_pak_count == manifest.expected_paks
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

    let mut logs = clean_deployed_mods(game)?;
    let mut warnings: Vec<String> = Vec::new();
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
    if game.uses_sig && default_sig.is_none() {
        warnings.push(
            "No base .sig file found in game's Paks directory; mods without their own .sig may not load if signature checking is active.".into(),
        );
    }
    if matches!(mode, DeployMode::Symlink)
        && game.install_dir.contains(".var/app/com.valvesoftware.Steam")
    {
        warnings.push(
            "Symlink deploy mode with Flatpak Steam may fail to load mods inside Steam's sandbox. Switch Deploy Mode to Copy or Hardlink in Settings.".into(),
        );
    }

    // In UE4/UE5 ~mods, later alphabetical folders override earlier ones (b/ beats a/),
    // so reverse the priority-sorted list so #01 at the top gets the highest-precedence prefix.
    let mut enabled_mods: Vec<&ModItem> = mods.iter().filter(|m| m.enabled).collect();
    enabled_mods.sort_by_key(|m| m.priority);
    enabled_mods.reverse();

    let mut folder_letter: u8 = b'a';
    let mut tildes: usize = 0;

    let mut deployed_mods = 0usize;
    let mut deployed_paks = 0usize;
    let mut copied_sigs = 0usize;
    let mut ue4ss_mods = 0usize;
    let mut sz_mods = 0usize;
    let mut replaced_assets = 0usize;
    let mut zs_json_files: Vec<String> = Vec::new();
    let mut deployed_ue4ss_dirs: Vec<String> = Vec::new();
    let mut used_sz_modlib = false;
    let mut used_dbcolorz = false;

    for m in enabled_mods {
        let mod_root = Path::new(&m.folder_path);
        if !mod_root.is_dir() {
            warnings.push(format!("Mod folder missing on disk for '{}', skipping.", m.name));
            continue;
        }

        let priority_prefix = format!("{}{}", "~".repeat(tildes), folder_letter as char);
        let mod_target_folder = mods_deploy_dir.join(&priority_prefix).join(&m.folder_name);

        // 1. Check for SZModLib (.uplugin) directories
        let mut sz_plugin_dirs: Vec<PathBuf> = Vec::new();
        if game.supports_sz_modlib {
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
                    logs.push(format!("Deployed SZModLib plugin: {}", plugin_name.to_string_lossy()));
                    sz_mods += 1;
                    used_sz_modlib = true;
                }
            }
        }

        // 2. Deploy enabled .pak files (plus .sig, .utoc, .ucas) with Unverum _9_P suffix
        let mut paks_for_this_mod = 0usize;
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
            if sz_plugin_dirs.iter().any(|d| src_pak.starts_with(d))
                || is_inside_logic_mods(rel_path)
            {
                continue;
            }
            let stem = rel_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("mod");
            let new_stem = if stem.ends_with("_9_P") || stem.ends_with("_9_p") {
                stem.to_string()
            } else {
                format!("{}_9_P", stem)
            };

            let target_parent = match rel_path.parent() {
                Some(p) if !p.as_os_str().is_empty() => mod_target_folder.join(p),
                _ => mod_target_folder.clone(),
            };
            let dst_pak = target_parent.join(format!("{}.pak", new_stem));
            place_file(&src_pak, &dst_pak, mode)?;
            paks_for_this_mod += 1;
            deployed_paks += 1;

            // Companion .sig (mod's own non-empty .sig or auto-copied default game .sig)
            let src_sig = find_companion_file(&src_pak, "sig")
                .filter(|p| p.metadata().map(|m| m.len() > 0).unwrap_or(false));
            let dst_sig = target_parent.join(format!("{}.sig", new_stem));
            if let Some(ref mod_sig) = src_sig {
                place_file(mod_sig, &dst_sig, mode)?;
                copied_sigs += 1;
            } else if let Some(ref game_sig) = default_sig {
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

        if paks_for_this_mod > 0 {
            logs.push(format!(
                "[{}] Deployed {} pak(s) from '{}'",
                priority_prefix, paks_for_this_mod, m.name
            ));
            folder_letter += 1;
            if folder_letter > b'z' {
                folder_letter = b'a';
                tildes += 1;
            }
        }

        // 3. Deploy UE4SS and LogicMods directories (skip disk walk for pure-pak mods)
        if m.has_ue4ss || m.has_logic_mods {
            for entry in WalkDir::new(mod_root).into_iter().filter_map(|e| e.ok()) {
                if !entry.file_type().is_dir() {
                    continue;
                }
                let dname = entry.file_name().to_string_lossy().to_lowercase();
                if dname.ends_with("ue4ss") {
                    if let Some(ref target_ue4ss) = ue4ss_mods_dir {
                        let src_root = resolve_mod_ue4ss_source_root(entry.path());
                        if let Ok(top_entries) = fs::read_dir(&src_root) {
                            for top in top_entries.flatten() {
                                if top.path().is_dir() {
                                    let sub_name = top.file_name().to_string_lossy().to_string();
                                    if !UE4SS_BUILTIN_DIRS.contains(&sub_name.to_lowercase().as_str())
                                        && !deployed_ue4ss_dirs.contains(&sub_name)
                                    {
                                        deployed_ue4ss_dirs.push(sub_name);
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
                        ue4ss_mods += 1;
                        logs.push(format!("Deployed UE4SS files from '{}'", m.name));
                    }
                } else if dname.ends_with("logicmods") {
                    for f in WalkDir::new(entry.path()).into_iter().filter_map(|e| e.ok()) {
                        if !f.file_type().is_file() {
                            continue;
                        }
                        if let Ok(rel) = f.path().strip_prefix(entry.path()) {
                            place_file(f.path(), &logic_mods_dir.join(rel), mode)?;
                        }
                    }
                    ue4ss_mods += 1;
                    logs.push(format!("Deployed LogicMods from '{}'", m.name));
                }
            }
        }

        // 4. Deploy ZeroSpark / DBColorZ JSONs and Movies / Splash / Sound asset replacements
        if m.has_asset_replacements || (game.supports_sz_modlib && m.has_sz_modlib) {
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
                            replaced_assets += replace_matching_assets(path, &content_dir.join(sub));
                        }
                    }
                    "bmp" => {
                        replaced_assets += replace_matching_assets(path, &content_dir.join("Splash"));
                    }
                    "awb" => {
                        for sub in ["Sound", "CriWareData"] {
                            replaced_assets += replace_matching_assets(path, &content_dir.join(sub));
                        }
                    }
                    "json" if game.supports_sz_modlib => {
                        let fname = entry.file_name().to_string_lossy();
                        if fname.eq_ignore_ascii_case("mod.json") {
                            continue;
                        }
                        if let Ok(text) = fs::read_to_string(path) {
                            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                                if val.get("ZeroSparkVersion").is_some() {
                                    fs::create_dir_all(&zs_json_dir).ok();
                                    let dst = zs_json_dir.join(fname.as_ref());
                                    if fs::copy(path, &dst).is_ok() {
                                        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                                            zs_json_files.push(stem.to_string());
                                        }
                                        sz_mods += 1;
                                    }
                                } else if val.get("presetName").is_some() {
                                    fs::create_dir_all(&sz_color_dir).ok();
                                    let dst = next_unique_color_path(&sz_color_dir.join(fname.as_ref()));
                                    if fs::copy(path, &dst).is_ok() {
                                        used_dbcolorz = true;
                                        sz_mods += 1;
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        deployed_mods += 1;
    }

    // Update ZeroSpark JsonFiles.json if needed
    if !zs_json_files.is_empty() {
        let json_files_path = zs_json_dir.join("JsonFiles.json");
        if json_files_path.is_file() {
            if let Ok(text) = fs::read_to_string(&json_files_path) {
                if let Ok(mut root) = serde_json::from_str::<serde_json::Value>(&text) {
                    if let Some(obj) = root.as_object_mut() {
                        obj.insert(
                            "Unverum".to_string(),
                            serde_json::Value::Array(
                                zs_json_files
                                    .into_iter()
                                    .map(serde_json::Value::String)
                                    .collect(),
                            ),
                        );
                        let _ = fs::write(
                            &json_files_path,
                            serde_json::to_string_pretty(&root).unwrap_or_default(),
                        );
                        logs.push("Updated ZeroSpark JsonFiles.json".into());
                    }
                }
            }
        } else {
            warnings.push(
                "ZeroSpark JSON mods detected, but SparkingZERO Mod Loader (ZeroSpark) is not in your enabled loadout.".into(),
            );
        }
    }

    if used_sz_modlib && !sz_modlib_dir.join("SZModLib").join("SZModLib.uplugin").is_file() {
        warnings.push(
            "SZModLib .uplugin mod detected — make sure SparkingZERO Mod Loader (SZModLib) is enabled in your loadout.".into(),
        );
    }
    if used_dbcolorz && !sz_modlib_dir.join("DBColorZ").join("DBColorZ.uplugin").is_file() {
        warnings.push(
            "DBColorZ color preset detected — make sure DBColorZ is enabled in your loadout.".into(),
        );
    }

    if ue4ss_mods > 0 {
        if let Some(ref bin) = game.binaries_dir {
            let bpath = Path::new(bin);
            let ue4ss_present = bpath.join("dwmapi.dll").is_file()
                || bpath.join("ue4ss.dll").is_file()
                || bpath.join("UE4SS-settings.ini").is_file()
                || bpath.join("ue4ss").join("UE4SS.dll").is_file()
                || bpath.join("ue4ss").join("UE4SS-settings.ini").is_file();
            if !ue4ss_present {
                warnings.push(
                    "UE4SS / LogicMods detected, but UE4SS is not yet installed in Binaries/Win64. Remember to add WINEDLLOVERRIDES=\"dwmapi=n,b\" %command% in Steam Launch Options once UE4SS is installed.".into(),
                );
            }
        }
    }

    if !deployed_ue4ss_dirs.is_empty() {
        if let Some(ref target_ue4ss) = ue4ss_mods_dir {
            update_ue4ss_mods_txt(target_ue4ss, &deployed_ue4ss_dirs, &[]);
            logs.push(format!(
                "Registered {} UE4SS mod(s) in mods.txt",
                deployed_ue4ss_dirs.len()
            ));
        }
    }

    let manifest = DeployManifest {
        fingerprint: compute_deploy_fingerprint(game, mods, mode),
        expected_paks: deployed_paks,
        ue4ss_mod_dirs: deployed_ue4ss_dirs,
    };
    if let Ok(json) = serde_json::to_string(&manifest) {
        let _ = fs::write(mods_deploy_dir.join(DEPLOY_MANIFEST_FILE), json);
    }

    logs.push(format!(
        "Build finished: {} mod(s), {} pak(s), {} sig(s).",
        deployed_mods, deployed_paks, copied_sigs
    ));

    Ok(DeployResult {
        game_id: game.id.clone(),
        deployed_mods,
        deployed_paks,
        copied_sigs,
        ue4ss_mods,
        sz_mods,
        replaced_assets,
        warnings,
        logs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{GameSource, LaunchMode};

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
        assert!(mods_deploy_dir.join("a/ModTwo/GokuSkin_P_9_P.pak").is_file());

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
        // Deleting a deployed pak must invalidate the smart deploy cache
        fs::remove_file(mods_deploy_dir.join("a/UpperMod/SolBadguy_9_P.pak")).unwrap();
        assert!(!is_deploy_up_to_date(&game, &[item], &DeployMode::Copy));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn staging_verification_rejects_symlinks() {
        let tmp = std::env::temp_dir().join(format!("unverum-stage-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/passwd", tmp.join("evil.pak")).unwrap();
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
        if find_in_path("unrar").is_some() || find_7z_binary().is_some() || find_in_path("bsdtar").is_some() {
            let bad_rar = tmp.join("corrupt.rar");
            fs::write(&bad_rar, b"not a valid rar file").unwrap();
            let err = extract_or_import_source(&bad_rar, &tmp.join("rar_out")).unwrap_err();
            assert!(!err.contains("was found on PATH"), "unexpected error: {}", err);
        }
        let _ = fs::remove_dir_all(&tmp);
    }
}

