use crate::games::{
    build_installed_game, builtin_game_catalog, find_definition_by_steam_app_id,
    truncate_short_name,
};
use crate::models::{GameDefinition, GameSource, InstalledGame};
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Return all candidate Steam root folders on Linux (native, symlinked, Flatpak, Snap, plus user-added)
pub fn discover_steam_roots(custom_roots: &[String]) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".local/share/Steam"));
        candidates.push(home.join(".steam/steam"));
        candidates.push(home.join(".steam/root"));
        candidates.push(home.join(".steam/debian-installation"));
        candidates.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
        candidates.push(home.join(".var/app/com.valvesoftware.Steam/.steam/steam"));
        candidates.push(home.join("snap/steam/common/.local/share/Steam"));
    }
    for custom in custom_roots {
        if !custom.trim().is_empty() {
            candidates.push(PathBuf::from(custom.trim()));
        }
    }

    let mut seen = HashSet::new();
    let mut valid = Vec::new();
    for path in candidates {
        if path.is_dir() {
            let canonical = fs::canonicalize(&path).unwrap_or(path);
            if seen.insert(canonical.clone()) {
                valid.push(canonical);
            }
        }
    }
    valid
}

/// Parse `steamapps/libraryfolders.vdf` to extract all Steam library folders across drives/mountpoints
pub fn parse_steam_library_folders(steam_root: &Path) -> Vec<PathBuf> {
    let mut libraries = Vec::new();
    let mut seen = HashSet::new();

    let default_steamapps = steam_root.join("steamapps");
    if default_steamapps.is_dir() {
        let canon = fs::canonicalize(&default_steamapps).unwrap_or(default_steamapps);
        if seen.insert(canon.clone()) {
            libraries.push(canon);
        }
    }

    let vdf_paths = [
        steam_root.join("steamapps/libraryfolders.vdf"),
        steam_root.join("config/libraryfolders.vdf"),
    ];

    static PATH_RE: OnceLock<Regex> = OnceLock::new();
    static LEGACY_RE: OnceLock<Regex> = OnceLock::new();
    let path_re =
        PATH_RE.get_or_init(|| Regex::new(r#""path"\s+"([^"]+)""#).expect("valid vdf path regex"));
    // Legacy VDF format uses numbered keys directly pointing to paths: "1" "/mnt/games/SteamLibrary"
    let legacy_re = LEGACY_RE
        .get_or_init(|| Regex::new(r#""\d+"\s+"(/[^"]+)""#).expect("valid legacy vdf regex"));

    for vdf_path in &vdf_paths {
        if let Ok(content) = fs::read_to_string(vdf_path) {
            for cap in path_re.captures_iter(&content) {
                let raw = cap[1].replace("\\\\", "/");
                let steamapps = PathBuf::from(&raw).join("steamapps");
                if steamapps.is_dir() {
                    let canon = fs::canonicalize(&steamapps).unwrap_or(steamapps);
                    if seen.insert(canon.clone()) {
                        libraries.push(canon);
                    }
                }
            }
            for cap in legacy_re.captures_iter(&content) {
                let raw = cap[1].replace("\\\\", "/");
                let steamapps = PathBuf::from(&raw).join("steamapps");
                if steamapps.is_dir() {
                    let canon = fs::canonicalize(&steamapps).unwrap_or(steamapps);
                    if seen.insert(canon.clone()) {
                        libraries.push(canon);
                    }
                }
            }
        }
    }

    libraries
}

#[derive(Debug)]
struct SteamAppManifest {
    app_id: String,
    name: String,
    install_dir: String,
}

fn parse_app_manifest(acf_path: &Path) -> Option<SteamAppManifest> {
    static APPID_RE: OnceLock<Regex> = OnceLock::new();
    static NAME_RE: OnceLock<Regex> = OnceLock::new();
    static DIR_RE: OnceLock<Regex> = OnceLock::new();

    let content = fs::read_to_string(acf_path).ok()?;
    let appid_re = APPID_RE
        .get_or_init(|| Regex::new(r#""appid"\s+"(\d+)""#).expect("valid appid regex"));
    let name_re =
        NAME_RE.get_or_init(|| Regex::new(r#""name"\s+"([^"]+)""#).expect("valid name regex"));
    let dir_re = DIR_RE
        .get_or_init(|| Regex::new(r#""installdir"\s+"([^"]+)""#).expect("valid installdir regex"));

    let app_id = appid_re.captures(&content)?.get(1)?.as_str().to_string();
    let name = name_re
        .captures(&content)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| format!("Steam App {}", app_id));
    let install_dir = dir_re.captures(&content)?.get(1)?.as_str().to_string();

    Some(SteamAppManifest {
        app_id,
        name,
        install_dir,
    })
}

fn match_definition_by_directory(dir: &Path, catalog: &[GameDefinition]) -> Option<GameDefinition> {
    let dir_name = dir.file_name()?.to_string_lossy().to_lowercase();
    for def in catalog {
        if def
            .default_folder_names
            .iter()
            .any(|n| n.to_lowercase() == dir_name)
        {
            return Some(def.clone());
        }
        for exe in &def.executable_names {
            if dir.join(exe).is_file() {
                return Some(def.clone());
            }
        }
    }
    None
}

/// Parse Heroic Games Launcher installed JSON files (Epic/Legendary and GOG) for install paths.
fn parse_heroic_installed_json(content: &str) -> Vec<(Option<String>, PathBuf)> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(content) else {
        return Vec::new();
    };
    let mut results = Vec::new();
    // Legendary format: { "<appName>": { "title": "...", "install_path": "..." } }
    if let Some(obj) = val.as_object() {
        if let Some(installed_arr) = obj.get("installed").and_then(|v| v.as_array()) {
            // GOG format: { "installed": [ { "appName": "...", "install_path": "..." } ] }
            for item in installed_arr {
                if let Some(path) = item.get("install_path").and_then(|v| v.as_str()) {
                    let title = item.get("title").and_then(|v| v.as_str()).map(str::to_string);
                    results.push((title, PathBuf::from(path)));
                }
            }
        } else {
            for entry in obj.values() {
                if let Some(path) = entry.get("install_path").and_then(|v| v.as_str()) {
                    let title = entry.get("title").and_then(|v| v.as_str()).map(str::to_string);
                    results.push((title, PathBuf::from(path)));
                }
            }
        }
    }
    results
}

fn discover_heroic_games() -> Vec<(Option<String>, PathBuf)> {
    let mut files = Vec::new();
    if let Some(cfg) = dirs::config_dir() {
        files.push(cfg.join("heroic/legendaryConfig/legendary/installed.json"));
        files.push(cfg.join("heroic/gog_store/installed.json"));
    }
    if let Some(home) = dirs::home_dir() {
        let flatpak = home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic");
        files.push(flatpak.join("legendaryConfig/legendary/installed.json"));
        files.push(flatpak.join("gog_store/installed.json"));
    }
    let mut found = Vec::new();
    for f in files {
        if let Ok(text) = fs::read_to_string(&f) {
            found.extend(parse_heroic_installed_json(&text));
        }
    }
    found
}

/// Automatically scan all Steam libraries, Heroic Games Launcher, and custom user directories
/// for supported and generic Unreal Engine games.
pub fn scan_all_games(custom_steam_roots: &[String], custom_scan_dirs: &[String]) -> Vec<InstalledGame> {
    let mut detected: Vec<InstalledGame> = Vec::new();
    let mut seen_install_dirs: HashSet<PathBuf> = HashSet::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let catalog = builtin_game_catalog();

    // 1. Scan all Steam libraries via appmanifest_*.acf
    let steam_roots = discover_steam_roots(custom_steam_roots);
    for root in steam_roots {
        let libraries = parse_steam_library_folders(&root);
        for steamapps in libraries {
            let common_dir = steamapps.join("common");
            if let Ok(entries) = fs::read_dir(&steamapps) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let fname = entry.file_name().to_string_lossy().to_string();
                    if !(fname.starts_with("appmanifest_") && fname.ends_with(".acf")) {
                        continue;
                    }
                    if let Some(manifest) = parse_app_manifest(&path) {
                        let game_dir = common_dir.join(&manifest.install_dir);
                        if !game_dir.is_dir() {
                            continue;
                        }
                        let canon = fs::canonicalize(&game_dir).unwrap_or(game_dir.clone());
                        if seen_install_dirs.contains(&canon) {
                            continue;
                        }

                        // Priority 1: Official Unverum catalog match by Steam AppID
                        if let Some(def) = find_definition_by_steam_app_id(&manifest.app_id) {
                            if let Some(game) = build_installed_game(
                                &canon,
                                Some(&def),
                                Some(manifest.app_id.clone()),
                                GameSource::Steam,
                                None,
                                None,
                            ) {
                                seen_install_dirs.insert(canon);
                                seen_ids.insert(game.id.clone());
                                detected.push(game);
                            }
                        } else {
                            // Priority 2: Any other Steam Unreal Engine game (has <Proj>/Content/Paks)
                            // Skip Steamworks/Proton tools
                            let lower_name = manifest.name.to_lowercase();
                            if lower_name.contains("proton")
                                || lower_name.contains("steam linux runtime")
                                || lower_name.contains("steamworks")
                            {
                                continue;
                            }
                            if let Some(game) = build_installed_game(
                                &canon,
                                None,
                                Some(manifest.app_id.clone()),
                                GameSource::Steam,
                                Some(manifest.name.clone()),
                                None,
                            ) {
                                seen_install_dirs.insert(canon);
                                seen_ids.insert(game.id.clone());
                                detected.push(game);
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Scan Heroic Games Launcher (Epic / GOG) installs for Unreal Engine games
    for (title, dir) in discover_heroic_games() {
        if !dir.is_dir() {
            continue;
        }
        let canon = fs::canonicalize(&dir).unwrap_or(dir);
        if seen_install_dirs.contains(&canon) {
            continue;
        }
        let def = match_definition_by_directory(&canon, &catalog);
        if let Some(mut game) = build_installed_game(
            &canon,
            def.as_ref(),
            None,
            GameSource::CustomDirectory,
            if def.is_some() { None } else { title },
            None,
        ) {
            if seen_ids.contains(&game.id) {
                game.id = format!("{}-heroic", game.id);
            }
            seen_install_dirs.insert(canon);
            seen_ids.insert(game.id.clone());
            detected.push(game);
        }
    }

    // 3. Scan custom user directories (both direct game folders and parent folders containing multiple games)
    for raw_dir in custom_scan_dirs {
        let dir = PathBuf::from(raw_dir.trim());
        if !dir.is_dir() {
            continue;
        }
        let canon = fs::canonicalize(&dir).unwrap_or(dir.clone());

        // Check if `dir` itself is a game directory
        if !seen_install_dirs.contains(&canon) {
            let def = match_definition_by_directory(&canon, &catalog);
            if let Some(mut game) = build_installed_game(
                &canon,
                def.as_ref(),
                None,
                GameSource::CustomDirectory,
                None,
                None,
            ) {
                if seen_ids.contains(&game.id) {
                    game.id = format!("{}-custom", game.id);
                }
                seen_install_dirs.insert(canon.clone());
                seen_ids.insert(game.id.clone());
                detected.push(game);
                continue;
            }
        }

        // Otherwise inspect immediate child directories (e.g. ~/Games or /mnt/SSD/Games)
        if let Ok(entries) = fs::read_dir(&canon) {
            for entry in entries.flatten() {
                let child = entry.path();
                if !child.is_dir() {
                    continue;
                }
                let child_canon = fs::canonicalize(&child).unwrap_or(child);
                if seen_install_dirs.contains(&child_canon) {
                    continue;
                }
                let def = match_definition_by_directory(&child_canon, &catalog);
                if let Some(mut game) = build_installed_game(
                    &child_canon,
                    def.as_ref(),
                    None,
                    GameSource::CustomDirectory,
                    None,
                    None,
                ) {
                    if seen_ids.contains(&game.id) {
                        game.id = format!("{}-{}", game.id, &uuid::Uuid::new_v4().to_string()[..6]);
                    }
                    seen_install_dirs.insert(child_canon);
                    seen_ids.insert(game.id.clone());
                    detected.push(game);
                }
            }
        }
    }

    // Sort official Unverum games first, then alphabetically
    detected.sort_by(|a, b| {
        let a_official = a.definition_id.is_some();
        let b_official = b.definition_id.is_some();
        b_official.cmp(&a_official).then_with(|| a.name.cmp(&b.name))
    });

    detected
}

/// Inspect a single user-selected directory (either a game root or a Paks folder)
pub fn inspect_single_game_directory(
    raw_dir: &str,
    preferred_def_id: Option<&str>,
    custom_name: Option<String>,
    custom_gamebanana_id: Option<u64>,
) -> Result<InstalledGame, String> {
    let dir = PathBuf::from(raw_dir.trim());
    if !dir.is_dir() {
        return Err(format!("Directory does not exist: {}", raw_dir));
    }
    let canon = fs::canonicalize(&dir).unwrap_or(dir);
    let catalog = builtin_game_catalog();

    let def = preferred_def_id
        .and_then(|id| catalog.iter().find(|d| d.id == id).cloned())
        .or_else(|| match_definition_by_directory(&canon, &catalog));

    if let Some(game) = build_installed_game(
        &canon,
        def.as_ref(),
        None,
        GameSource::CustomDirectory,
        custom_name.clone(),
        custom_gamebanana_id,
    ) {
        return Ok(game);
    }

    // Fallback: What if the user picked the `Paks` folder directly or a Switch emulator mod folder?
    let has_pak_or_paks_name = canon
        .file_name()
        .map(|n| n.to_string_lossy().eq_ignore_ascii_case("Paks"))
        .unwrap_or(false);
    if has_pak_or_paks_name {
        let name = custom_name.unwrap_or_else(|| {
            canon
                .parent()
                .and_then(|p| p.parent())
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "Custom UE Game".to_string())
        });
        let short_name = truncate_short_name(&name, 22);
        let id = format!("custom-{}", &uuid::Uuid::new_v4().to_string()[..8]);
        return Ok(InstalledGame {
            id,
            definition_id: def.as_ref().map(|d| d.id.clone()),
            name,
            short_name,
            engine: def.as_ref().map(|d| d.engine.clone()).unwrap_or_else(|| "UE4 / UE5".into()),
            install_dir: canon.to_string_lossy().to_string(),
            paks_dir: canon.to_string_lossy().to_string(),
            mods_deploy_dir: canon.join("~mods").to_string_lossy().to_string(),
            content_dir: canon
                .parent()
                .unwrap_or(&canon)
                .to_string_lossy()
                .to_string(),
            binaries_dir: None,
            executable_path: None,
            steam_app_id: None,
            gamebanana_id: custom_gamebanana_id.or_else(|| def.as_ref().and_then(|d| d.gamebanana_id)),
            source: GameSource::CustomDirectory,
            launch_mode: crate::models::LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: def
                .as_ref()
                .map(|d| d.required_mod_args.clone())
                .unwrap_or_else(|| vec!["-fileopenlog".into()]),
            required_dll_overrides: def
                .as_ref()
                .map(|d| d.required_dll_overrides.clone())
                .unwrap_or_default(),
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: false,
            has_eac: false,
            proton_launch_hint: None,
            notes: Some("Configured directly from Paks folder.".into()),
            last_deployed_at: None,
        });
    }

    Err("Could not find an Unreal Engine Content/Paks folder inside the selected directory. Select the game's root folder (or its Paks folder directly).".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_heroic_legendary_and_gog_installed_json() {
        let epic = r#"{"AppA":{"title":"Kingdom Hearts III","install_path":"/games/KH3"}}"#;
        let epic_res = parse_heroic_installed_json(epic);
        assert_eq!(epic_res.len(), 1);
        assert_eq!(epic_res[0].0.as_deref(), Some("Kingdom Hearts III"));
        assert_eq!(epic_res[0].1, PathBuf::from("/games/KH3"));

        let gog = r#"{"installed":[{"title":"UE Game","install_path":"/games/UE"}]}"#;
        let gog_res = parse_heroic_installed_json(gog);
        assert_eq!(gog_res.len(), 1);
        assert_eq!(gog_res[0].1, PathBuf::from("/games/UE"));
    }
}
