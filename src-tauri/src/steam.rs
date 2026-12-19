use crate::games::{
    build_installed_game, build_installed_game_from_paks_dir, find_definition_by_steam_app_id,
    game_catalog,
};
use crate::host_env::find_in_path;
use crate::models::{GameDefinition, GameSource, InstalledGame};
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Return all candidate Steam root folders on Linux (native, symlinked, Flatpak, Snap)
pub fn discover_steam_roots() -> Vec<PathBuf> {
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
    let content = fs::read_to_string(acf_path).ok()?;
    let (bs, be) = find_vdf_block_range(&content, "AppState", 0, content.len())
        .unwrap_or((0, content.len()));
    let (as_, ae) = find_vdf_direct_value_range(&content, bs, be, "appid")?;
    let app_id = unescape_vdf_string(&content[as_..ae]);
    let name = find_vdf_direct_value_range(&content, bs, be, "name")
        .map(|(s, e)| unescape_vdf_string(&content[s..e]))
        .unwrap_or_else(|| format!("Steam App {}", app_id));
    let (ds, de) = find_vdf_direct_value_range(&content, bs, be, "installdir")?;
    let install_dir = unescape_vdf_string(&content[ds..de]);

    Some(SteamAppManifest {
        app_id,
        name,
        install_dir,
    })
}

fn match_definition_by_directory<'a>(
    dir: &Path,
    catalog: &'a [GameDefinition],
) -> Option<&'a GameDefinition> {
    let dir_name = dir.file_name()?.to_string_lossy().to_lowercase();
    for def in catalog {
        if def
            .default_folder_names
            .iter()
            .any(|n| n.to_lowercase() == dir_name)
        {
            return Some(def);
        }
        for exe in &def.executable_names {
            if dir.join(exe).is_file() {
                return Some(def);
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
pub fn scan_all_games(custom_scan_dirs: &[String]) -> Vec<InstalledGame> {
    let mut detected: Vec<InstalledGame> = Vec::new();
    let mut seen_install_dirs: HashSet<PathBuf> = HashSet::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let catalog = game_catalog();

    // 1. Scan all Steam libraries via appmanifest_*.acf
    let steam_roots = discover_steam_roots();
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
                                Some(def),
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
        let def = match_definition_by_directory(&canon, catalog);
        if let Some(mut game) = build_installed_game(
            &canon,
            def,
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
            let def = match_definition_by_directory(&canon, catalog);
            if let Some(mut game) = build_installed_game(
                &canon,
                def,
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
                let def = match_definition_by_directory(&child_canon, catalog);
                if let Some(mut game) = build_installed_game(
                    &child_canon,
                    def,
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
    let catalog = game_catalog();

    let def = preferred_def_id
        .and_then(|id| catalog.iter().find(|d| d.id == id))
        .or_else(|| match_definition_by_directory(&canon, catalog));

    if let Some(game) = build_installed_game(
        &canon,
        def,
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
        return Ok(build_installed_game_from_paks_dir(
            &canon,
            def,
            custom_name,
            custom_gamebanana_id,
        ));
    }

    Err("Could not find an Unreal Engine Content/Paks folder inside the selected directory. Select the game's root folder (or its Paks folder directly).".to_string())
}

#[derive(Debug, Clone)]
pub struct DetectedProton {
    pub name: String,
    pub proton_bin: PathBuf,
    pub steam_root: PathBuf,
    pub compat_data: Option<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct LaunchOptionsSpec<'a> {
    pub forced_args: &'a [String],
    pub effective_dlls: &'a [String],
    pub use_gamemode: bool,
    pub use_mangohud: bool,
    pub extra_env: &'a [(String, String)],
}

impl<'a> LaunchOptionsSpec<'a> {
    pub fn wine_dll_overrides_env(&self) -> Option<String> {
        if self.effective_dlls.is_empty() {
            None
        } else {
            Some(
                self.effective_dlls
                    .iter()
                    .map(|d| format!("{}=n,b", d))
                    .collect::<Vec<_>>()
                    .join(";"),
            )
        }
    }

    pub fn is_empty(&self) -> bool {
        self.forced_args.is_empty()
            && self.effective_dlls.is_empty()
            && !self.use_gamemode
            && !self.use_mangohud
            && self.extra_env.is_empty()
    }
}

pub fn format_env_assignment(key: &str, val: &str) -> String {
    if val.is_empty() || val.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'') {
        format!("{}=\"{}\"", key, val.replace('"', "\\\""))
    } else {
        format!("{}={}", key, val)
    }
}

/// Build the recommended Steam Launch Options string for Steam UI / localconfig.vdf.
pub fn build_steam_launch_options_line(spec: &LaunchOptionsSpec<'_>) -> String {
    let mut parts = Vec::new();
    for (k, v) in spec.extra_env {
        parts.push(format_env_assignment(k, v));
    }
    if let Some(env_val) = spec.wine_dll_overrides_env() {
        parts.push(format!("WINEDLLOVERRIDES=\"{}\"", env_val));
    }
    if spec.use_gamemode {
        parts.push("gamemoderun".to_string());
    }
    if spec.use_mangohud {
        parts.push("mangohud".to_string());
    }
    parts.push("%command%".to_string());
    for a in spec.forced_args {
        parts.push(a.clone());
    }
    parts.join(" ")
}

fn discover_proton_candidates(roots: &[PathBuf]) -> Vec<(String, PathBuf, PathBuf)> {
    let mut proton_candidates: Vec<(String, PathBuf, PathBuf)> = Vec::new();
    for root in roots {
        let compat_dirs = [
            root.join("compatibilitytools.d"),
            PathBuf::from("/usr/share/steam/compatibilitytools.d"),
        ];
        for cdir in compat_dirs {
            if let Ok(entries) = fs::read_dir(&cdir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    let bin = p.join("proton");
                    if bin.is_file() {
                        let name = entry.file_name().to_string_lossy().to_string();
                        proton_candidates.push((name, bin, root.clone()));
                    }
                }
            }
        }

        for steamapps in parse_steam_library_folders(root) {
            let common = steamapps.join("common");
            if let Ok(entries) = fs::read_dir(&common) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.to_lowercase().contains("proton") {
                        let bin = p.join("proton");
                        if bin.is_file() {
                            proton_candidates.push((name, bin, root.clone()));
                        }
                    }
                }
            }
        }
    }
    proton_candidates
}

/// Return a deduplicated, sorted list of all discovered Proton installation names.
pub fn list_available_protons() -> Vec<String> {
    let roots = discover_steam_roots();
    let mut names: Vec<String> = discover_proton_candidates(&roots)
        .into_iter()
        .map(|(name, _, _)| name)
        .collect();
    names.sort();
    names.dedup();
    names
}

fn normalize_proton_name(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn find_matching_proton<'a>(
    candidates: &'a [(String, PathBuf, PathBuf)],
    target: &str,
) -> Option<&'a (String, PathBuf, PathBuf)> {
    let tl_norm = normalize_proton_name(target);
    if tl_norm.is_empty() {
        return None;
    }
    candidates
        .iter()
        .find(|(n, _, _)| n.eq_ignore_ascii_case(target.trim()))
        .or_else(|| {
            candidates.iter().find(|(n, _, _)| {
                let nl = normalize_proton_name(n);
                nl == tl_norm || nl.contains(&tl_norm) || tl_norm.contains(&nl)
            })
        })
}

/// Discover the exact Steam Proton binary and compatdata prefix for a given Steam AppID.
pub fn resolve_proton_for_game(
    app_id: Option<&str>,
    proton_override: Option<&str>,
) -> Option<DetectedProton> {
    let roots = discover_steam_roots();
    let mut compat_data: Option<PathBuf> = None;
    let mut primary_root: Option<PathBuf> = None;
    let mut mapped_tool_name: Option<String> = None;

    for root in &roots {
        if primary_root.is_none() {
            primary_root = Some(root.clone());
        }
        if mapped_tool_name.is_none() {
            if let Some(aid) = app_id {
                let cfg_path = root.join("config/config.vdf");
                if let Ok(content) = fs::read_to_string(&cfg_path) {
                    mapped_tool_name = parse_compat_tool_mapping(&content, aid)
                        .or_else(|| parse_compat_tool_mapping(&content, "0"));
                }
            }
        }
        if compat_data.is_none() {
            if let Some(aid) = app_id {
                for steamapps in parse_steam_library_folders(root) {
                    let cd = steamapps.join("compatdata").join(aid);
                    if cd.is_dir() {
                        compat_data = Some(cd);
                        break;
                    }
                }
            }
        }
    }

    let mut proton_candidates = discover_proton_candidates(&roots);
    if proton_candidates.is_empty() {
        return None;
    }

    if let Some(ov) = proton_override.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((name, bin, root)) = find_matching_proton(&proton_candidates, ov) {
            return Some(DetectedProton {
                name: name.clone(),
                proton_bin: bin.clone(),
                steam_root: root.clone(),
                compat_data,
            });
        }
    }

    if let Some(ref mapped) = mapped_tool_name {
        if let Some((name, bin, root)) = find_matching_proton(&proton_candidates, mapped) {
            return Some(DetectedProton {
                name: name.clone(),
                proton_bin: bin.clone(),
                steam_root: root.clone(),
                compat_data,
            });
        }
    }

    proton_candidates.sort_by(|(a, _, _), (b, _, _)| {
        let score = |s: &str| -> i32 {
            let l = s.to_lowercase();
            if l.contains("experimental") {
                100
            } else if l.contains("ge-proton") || l.contains("cachyos") {
                95
            } else if l.contains("proton 10") || l.contains("proton - 10") {
                90
            } else if l.contains("proton 9") {
                80
            } else {
                50
            }
        };
        score(b).cmp(&score(a)).then_with(|| b.cmp(a))
    });

    let (name, bin, root) = proton_candidates.remove(0);
    Some(DetectedProton {
        name,
        proton_bin: bin,
        steam_root: primary_root.unwrap_or(root),
        compat_data,
    })
}

fn find_flatpak_steam_cli() -> Option<(PathBuf, Vec<&'static str>)> {
    let mut flatpak_exports = vec![PathBuf::from(
        "/var/lib/flatpak/exports/bin/com.valvesoftware.Steam",
    )];
    if let Some(home) = dirs::home_dir() {
        flatpak_exports.push(home.join(".local/share/flatpak/exports/bin/com.valvesoftware.Steam"));
    }
    for exp in flatpak_exports {
        if exp.is_file() {
            if let Some(fp) = find_in_path("flatpak") {
                return Some((fp, vec!["run", "com.valvesoftware.Steam"]));
            }
            return Some((exp, vec![]));
        }
    }
    None
}

pub fn find_steam_cli_for_game(game: &InstalledGame) -> Option<(PathBuf, Vec<&'static str>)> {
    if game.install_dir.contains(".var/app/com.valvesoftware.Steam") {
        if let Some(fp) = find_flatpak_steam_cli() {
            return Some(fp);
        }
    }
    if let Some(steam_bin) = find_in_path("steam") {
        return Some((steam_bin, vec![]));
    }
    find_flatpak_steam_cli()
}

/// Locate Valve's Steam Linux Runtime 3.0 (sniper) `_v2-entry-point` needed by Proton 8/9/10/Experimental.
pub fn find_steam_sniper_entry_point(steam_root: &Path) -> Option<PathBuf> {
    let mut roots = vec![steam_root.to_path_buf()];
    for r in discover_steam_roots() {
        if !roots.contains(&r) {
            roots.push(r);
        }
    }
    for root in roots {
        for steamapps in parse_steam_library_folders(&root) {
            let entry = steamapps
                .join("common")
                .join("SteamLinuxRuntime_sniper")
                .join("_v2-entry-point");
            if entry.is_file() {
                return Some(entry);
            }
        }
    }
    None
}

pub fn steamid64_to_account_id3(steamid64: u64) -> Option<u32> {
    let diff = steamid64.checked_sub(76_561_197_960_265_728)?;
    u32::try_from(diff).ok()
}

fn parse_most_recent_steam_account_id(loginusers_vdf: &str) -> Option<u32> {
    let (us, ue) = find_vdf_block_range(loginusers_vdf, "users", 0, loginusers_vdf.len())?;
    let bytes = loginusers_vdf.as_bytes();
    let mut i = us;
    let mut depth: i32 = 0;

    while i < ue {
        match bytes[i] {
            b'"' => {
                let ts = i + 1;
                i += 1;
                while i < ue {
                    if bytes[i] == b'\\' && i + 1 < ue {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'"' {
                        break;
                    }
                    i += 1;
                }
                let te = i;
                i += 1;
                if depth == 0 {
                    let key = &loginusers_vdf[ts..te];
                    if let Ok(steamid64) = key.parse::<u64>() {
                        if let Some((bs, be)) =
                            find_vdf_block_range(loginusers_vdf, key, ts.saturating_sub(1), ue)
                        {
                            if let Some((vs, ve)) =
                                find_vdf_direct_value_range(loginusers_vdf, bs, be, "MostRecent")
                            {
                                if unescape_vdf_string(&loginusers_vdf[vs..ve]).trim() == "1" {
                                    if let Some(id3) = steamid64_to_account_id3(steamid64) {
                                        return Some(id3);
                                    }
                                }
                            }
                            i = be + 1;
                        }
                    }
                }
            }
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth = (depth - 1).max(0);
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

/// Find Steam's `userdata/<uid>/config/localconfig.vdf` files on disk,
/// prioritizing the most recently logged-in user from `config/loginusers.vdf`.
pub fn find_steam_localconfigs() -> Vec<PathBuf> {
    let mut prioritized = Vec::new();
    let mut others = Vec::new();
    for root in discover_steam_roots() {
        let active_uid = fs::read_to_string(root.join("config/loginusers.vdf"))
            .ok()
            .and_then(|s| parse_most_recent_steam_account_id(&s))
            .map(|id| id.to_string());
        let userdata = root.join("userdata");
        if let Ok(entries) = fs::read_dir(&userdata) {
            for entry in entries.flatten() {
                let cfg = entry.path().join("config/localconfig.vdf");
                if cfg.is_file() {
                    let is_active = active_uid
                        .as_deref()
                        .is_some_and(|u| entry.file_name().to_string_lossy() == u);
                    if is_active {
                        prioritized.push(cfg);
                    } else {
                        others.push(cfg);
                    }
                }
            }
        }
    }
    prioritized.extend(others);
    prioritized
}

pub fn parse_compat_tool_mapping(vdf: &str, app_id: &str) -> Option<String> {
    let mut range = (0, vdf.len());
    if let Some(root) = find_vdf_block_range(vdf, "InstallConfigStore", range.0, range.1) {
        range = root;
    }
    for key in ["Software", "Valve", "Steam", "CompatToolMapping"] {
        range = find_vdf_block_range(vdf, key, range.0, range.1)?;
    }
    let (bs, be) = find_vdf_block_range(vdf, app_id, range.0, range.1)?;
    let (vs, ve) = find_vdf_direct_value_range(vdf, bs, be, "name")?;
    let name = unescape_vdf_string(&vdf[vs..ve]);
    if name.trim().is_empty() {
        None
    } else {
        Some(name)
    }
}

/// Find the byte range `(body_start, body_end)` inside a Valve KeyValues (VDF) block
/// `"<key>" { ... }`, properly handling nested `{ ... }` sub-blocks and escaped quotes `\"`.
pub fn find_vdf_block_range(
    vdf: &str,
    key: &str,
    search_start: usize,
    search_end: usize,
) -> Option<(usize, usize)> {
    let bytes = vdf.as_bytes();
    let mut i = search_start;
    let end = search_end.min(bytes.len());
    let mut depth: i32 = 0;

    while i < end {
        match bytes[i] {
            b'"' => {
                let tok_start = i + 1;
                i += 1;
                while i < end {
                    if bytes[i] == b'\\' && i + 1 < end {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'"' {
                        break;
                    }
                    i += 1;
                }
                if i >= end {
                    break;
                }
                let tok = &vdf[tok_start..i];
                i += 1;

                if depth == 0 && tok.eq_ignore_ascii_case(key) {
                    let mut j = i;
                    while j < end && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < end && bytes[j] == b'{' {
                        let body_start = j + 1;
                        let mut k = body_start;
                        let mut inner_depth = 1i32;
                        let mut in_str = false;
                        while k < end && inner_depth > 0 {
                            if in_str {
                                if bytes[k] == b'\\' && k + 1 < end {
                                    k += 2;
                                    continue;
                                }
                                if bytes[k] == b'"' {
                                    in_str = false;
                                }
                            } else {
                                match bytes[k] {
                                    b'"' => in_str = true,
                                    b'{' => inner_depth += 1,
                                    b'}' => inner_depth -= 1,
                                    _ => {}
                                }
                            }
                            k += 1;
                        }
                        if inner_depth == 0 {
                            return Some((body_start, k - 1));
                        }
                    }
                }
            }
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth = (depth - 1).max(0);
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

fn find_steam_app_block_in_localconfig(vdf: &str, app_id: &str) -> Option<(usize, usize)> {
    let mut range = (0, vdf.len());
    if let Some(root) = find_vdf_block_range(vdf, "UserLocalConfigStore", range.0, range.1) {
        range = root;
    }
    for key in ["Software", "Valve", "Steam", "apps"] {
        range = find_vdf_block_range(vdf, key, range.0, range.1)?;
    }
    find_vdf_block_range(vdf, app_id, range.0, range.1)
}

/// Find a direct key's value byte range `(val_start, val_end)` at depth 0 inside a VDF block.
pub fn find_vdf_direct_value_range(
    vdf: &str,
    body_start: usize,
    body_end: usize,
    key: &str,
) -> Option<(usize, usize)> {
    let bytes = vdf.as_bytes();
    let mut i = body_start;
    let mut depth: i32 = 0;

    let read_quoted = |pos: &mut usize| -> Option<(usize, usize)> {
        while *pos < body_end && bytes[*pos].is_ascii_whitespace() {
            *pos += 1;
        }
        if *pos >= body_end || bytes[*pos] != b'"' {
            return None;
        }
        *pos += 1;
        let start = *pos;
        while *pos < body_end {
            if bytes[*pos] == b'\\' && *pos + 1 < body_end {
                *pos += 2;
                continue;
            }
            if bytes[*pos] == b'"' {
                let end = *pos;
                *pos += 1;
                return Some((start, end));
            }
            *pos += 1;
        }
        None
    };

    while i < body_end {
        match bytes[i] {
            b'"' => {
                let Some((ks, ke)) = read_quoted(&mut i) else {
                    break;
                };
                let kstr = &vdf[ks..ke];
                while i < body_end && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < body_end && bytes[i] == b'"' {
                    if let Some((vs, ve)) = read_quoted(&mut i) {
                        if depth == 0 && kstr.eq_ignore_ascii_case(key) {
                            return Some((vs, ve));
                        }
                    }
                }
            }
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth = (depth - 1).max(0);
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

pub fn escape_vdf_string(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

pub fn unescape_vdf_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn wine_dll_overrides_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"WINEDLLOVERRIDES=(?:"([^"]*)"|'([^']*)'|(\S+))"#)
            .expect("valid WINEDLLOVERRIDES regex")
    })
}

fn has_launch_arg(opts: &str, arg: &str) -> bool {
    let section = opts
        .split_once("%command%")
        .map(|(_, after)| after)
        .unwrap_or(opts);
    section
        .split_whitespace()
        .any(|tok| tok.eq_ignore_ascii_case(arg))
}

fn has_dll_override(opts: &str, dll: &str) -> bool {
    let Some(caps) = wine_dll_overrides_regex().captures(opts) else {
        return false;
    };
    let val = caps
        .get(1)
        .or_else(|| caps.get(2))
        .or_else(|| caps.get(3))
        .map(|m| m.as_str())
        .unwrap_or("");
    for entry in val.split(';') {
        let Some((names, mode)) = entry.split_once('=') else {
            continue;
        };
        if !mode.to_lowercase().contains('n') {
            continue;
        }
        if names
            .split(',')
            .any(|n| n.trim().trim_end_matches(".dll").eq_ignore_ascii_case(dll))
        {
            return true;
        }
    }
    false
}

fn has_wrapper_token(opts: &str, token: &str) -> bool {
    let prefix = opts
        .split_once("%command%")
        .map(|(before, _)| before)
        .unwrap_or(opts);
    prefix.split_whitespace().any(|t| t == token)
}

fn has_env_var(opts: &str, key: &str) -> bool {
    let prefix = opts
        .split_once("%command%")
        .map(|(before, _)| before)
        .unwrap_or(opts);
    let needle = format!("{}=", key);
    prefix
        .split_whitespace()
        .any(|t| t.starts_with(&needle))
}

fn insert_before_command(opts: &mut String, token: &str) {
    if let Some(pos) = opts.find("%command%") {
        opts.insert_str(pos, &format!("{} ", token));
    } else {
        *opts = format!("{} {}", token, opts);
    }
}

/// Merge required mod flags and `WINEDLLOVERRIDES` into a user's existing Steam `LaunchOptions`
/// without wiping `gamemoderun`, `mangohud`, existing DLL overrides, or custom flags.
pub fn merge_steam_launch_options(existing: &str, spec: &LaunchOptionsSpec<'_>) -> String {
    let trimmed = existing.trim();
    if trimmed.is_empty() {
        return build_steam_launch_options_line(spec);
    }

    let mut merged = trimmed.to_string();

    if !merged.contains("%command%") {
        if let Some(caps) = wine_dll_overrides_regex().captures(&merged) {
            let full = caps.get(0).unwrap();
            let prefix = merged[..full.end()].trim();
            let rest = merged[full.end()..].trim();
            merged = if rest.is_empty() {
                format!("{} %command%", prefix)
            } else {
                format!("{} %command% {}", prefix, rest)
            };
        } else {
            merged = format!("%command% {}", merged);
        }
    }

    let missing_dlls: Vec<String> = spec
        .effective_dlls
        .iter()
        .filter(|d| !has_dll_override(&merged, d))
        .map(|d| format!("{}=n,b", d))
        .collect();
    if !missing_dlls.is_empty() {
        if let Some(caps) = wine_dll_overrides_regex().captures(&merged) {
            let full = caps.get(0).unwrap();
            let current_val = caps
                .get(1)
                .or_else(|| caps.get(2))
                .or_else(|| caps.get(3))
                .map(|m| m.as_str())
                .unwrap_or("");
            let combined = if current_val.trim().is_empty() {
                missing_dlls.join(";")
            } else {
                format!("{};{}", current_val.trim_end_matches(';'), missing_dlls.join(";"))
            };
            let replacement = format!("WINEDLLOVERRIDES=\"{}\"", combined);
            merged.replace_range(full.start()..full.end(), &replacement);
        } else {
            insert_before_command(
                &mut merged,
                &format!("WINEDLLOVERRIDES=\"{}\"", missing_dlls.join(";")),
            );
        }
    }

    let missing_env: Vec<String> = spec
        .extra_env
        .iter()
        .filter(|(k, _)| !has_env_var(&merged, k))
        .map(|(k, v)| format_env_assignment(k, v))
        .collect();
    if !missing_env.is_empty() {
        insert_before_command(&mut merged, &missing_env.join(" "));
    }

    if spec.use_gamemode && !has_wrapper_token(&merged, "gamemoderun") {
        insert_before_command(&mut merged, "gamemoderun");
    }
    if spec.use_mangohud && !has_wrapper_token(&merged, "mangohud") {
        insert_before_command(&mut merged, "mangohud");
    }

    for arg in spec.forced_args {
        if !has_launch_arg(&merged, arg) {
            merged.push(' ');
            merged.push_str(arg);
        }
    }

    merged
}

pub fn check_localconfig_synced_in_text(
    vdf: &str,
    app_id: &str,
    spec: &LaunchOptionsSpec<'_>,
) -> bool {
    if spec.is_empty() {
        return true;
    }
    let Some((bs, be)) = find_steam_app_block_in_localconfig(vdf, app_id) else {
        return false;
    };
    let Some((vs, ve)) = find_vdf_direct_value_range(vdf, bs, be, "LaunchOptions") else {
        return false;
    };
    let opts = unescape_vdf_string(&vdf[vs..ve]);
    let all_args = spec.forced_args.iter().all(|a| has_launch_arg(&opts, a));
    let all_dlls = spec.effective_dlls.iter().all(|d| has_dll_override(&opts, d));
    let gm_ok = !spec.use_gamemode || has_wrapper_token(&opts, "gamemoderun");
    let mh_ok = !spec.use_mangohud || has_wrapper_token(&opts, "mangohud");
    let env_ok = spec.extra_env.iter().all(|(k, _)| has_env_var(&opts, k));
    all_args && all_dlls && gm_ok && mh_ok && env_ok
}

pub fn update_localconfig_launch_options(
    vdf: &str,
    app_id: &str,
    spec: &LaunchOptionsSpec<'_>,
) -> Option<String> {
    let (bs, be) = find_steam_app_block_in_localconfig(vdf, app_id)?;
    if let Some((vs, ve)) = find_vdf_direct_value_range(vdf, bs, be, "LaunchOptions") {
        let existing = unescape_vdf_string(&vdf[vs..ve]);
        let merged = merge_steam_launch_options(&existing, spec);
        let desired_escaped = escape_vdf_string(&merged);
        let mut out = String::with_capacity(vdf.len() + desired_escaped.len());
        out.push_str(&vdf[..vs]);
        out.push_str(&desired_escaped);
        out.push_str(&vdf[ve..]);
        return Some(out);
    }
    let merged = merge_steam_launch_options("", spec);
    let desired_escaped = escape_vdf_string(&merged);
    let body_trimmed_end = vdf[bs..be].trim_end().len() + bs;
    let mut out = String::with_capacity(vdf.len() + desired_escaped.len() + 64);
    out.push_str(&vdf[..body_trimmed_end]);
    out.push_str(&format!(
        "\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"{}\"\n\t\t\t\t\t",
        desired_escaped
    ));
    out.push_str(&vdf[be..]);
    Some(out)
}

pub fn check_localconfig_synced(app_id: Option<&str>, spec: &LaunchOptionsSpec<'_>) -> bool {
    let Some(aid) = app_id else {
        return false;
    };
    let configs = find_steam_localconfigs();
    if configs.is_empty() {
        return false;
    }
    for (idx, cfg) in configs.iter().enumerate() {
        if let Ok(text) = fs::read_to_string(cfg) {
            if idx == 0 && find_steam_app_block_in_localconfig(&text, aid).is_some() {
                return check_localconfig_synced_in_text(&text, aid, spec);
            }
            if check_localconfig_synced_in_text(&text, aid, spec) {
                return true;
            }
        }
    }
    false
}

/// Sync LaunchOptions into a given list of `localconfig.vdf` paths (atomic with `.unverum.bak`).
pub fn sync_localconfigs_at(
    configs: &[PathBuf],
    app_id: &str,
    spec: &LaunchOptionsSpec<'_>,
) -> Result<usize, String> {
    if configs.is_empty() {
        return Err("No Steam userdata/config/localconfig.vdf found.".into());
    }
    let mut updated_count = 0usize;
    for cfg in configs {
        let Ok(content) = fs::read_to_string(cfg) else {
            continue;
        };
        let Some(replaced) = update_localconfig_launch_options(&content, app_id, spec) else {
            continue;
        };
        let bak = PathBuf::from(format!("{}.unverum.bak", cfg.to_string_lossy()));
        if !bak.exists() {
            let _ = fs::copy(cfg, &bak);
        }
        let tmp = PathBuf::from(format!("{}.unverum.tmp", cfg.to_string_lossy()));
        fs::write(&tmp, replaced)
            .map_err(|e| format!("Failed writing temp {}: {}", tmp.display(), e))?;
        fs::rename(&tmp, cfg)
            .map_err(|e| format!("Failed finalizing {}: {}", cfg.display(), e))?;
        updated_count += 1;
    }
    if updated_count == 0 {
        return Err(format!(
            "Could not find Steam app entry {} in localconfig.vdf. Launch the game once in Steam first, or copy the Launch Options manually.",
            app_id
        ));
    }
    Ok(updated_count)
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

    #[test]
    fn parses_steam_app_manifest_via_shared_vdf_parser() {
        let tmp = std::env::temp_dir().join(format!("unverum-acf-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let acf = tmp.join("appmanifest_1384160.acf");
        fs::write(
            &acf,
            "\"AppState\"\n{\n\t\"appid\"\t\t\"1384160\"\n\t\"name\"\t\t\"GUILTY GEAR -STRIVE-\"\n\t\"installdir\"\t\t\"GUILTY GEAR -STRIVE-\"\n}\n",
        )
        .unwrap();
        let parsed = parse_app_manifest(&acf).unwrap();
        assert_eq!(parsed.app_id, "1384160");
        assert_eq!(parsed.name, "GUILTY GEAR -STRIVE-");
        assert_eq!(parsed.install_dir, "GUILTY GEAR -STRIVE-");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn vdf_sync_handles_nested_blocks_and_escaped_quotes_idempotently() {
        let sample = r#""UserLocalConfigStore"
{
	"WebStorage"
	{
		"1384160"
		{
			"unrelated"		"1"
		}
	}
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"apps"
				{
					"1384160"
					{
						"cloud"
						{
							"last_sync_state"		"synchronized"
						}
						"LastPlayed"		"1700000000"
					}
				}
			}
		}
	}
}
"#;
        let forced = vec!["-fileopenlog".to_string()];
        let dlls = vec!["dwmapi".to_string()];
        let spec = LaunchOptionsSpec {
            forced_args: &forced,
            effective_dlls: &dlls,
            ..Default::default()
        };

        let once = update_localconfig_launch_options(sample, "1384160", &spec).unwrap();
        assert!(check_localconfig_synced_in_text(&once, "1384160", &spec));
        assert!(once.contains("\"last_sync_state\"\t\t\"synchronized\""));
        assert!(!once.contains("\"unrelated\"\t\t\"1\"\n\t\t\t\"LaunchOptions\""));

        let twice = update_localconfig_launch_options(&once, "1384160", &spec).unwrap();
        assert_eq!(once, twice);
        assert!(check_localconfig_synced_in_text(&twice, "1384160", &spec));
    }

    #[test]
    fn vdf_sync_preserves_existing_user_options_and_avoids_dll_false_match() {
        let sample = r#""UserLocalConfigStore"
{
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"apps"
				{
					"2157560"
					{
						"LaunchOptions"		"gamemoderun WINEDLLOVERRIDES=\"dsound=n,b\" PROTON_VERSION=1 %command% -dx11"
					}
				}
			}
		}
	}
}
"#;
        let forced = vec!["-fileopenlog".to_string()];
        let version_dll = vec!["version".to_string()];
        assert!(!check_localconfig_synced_in_text(
            sample,
            "2157560",
            &LaunchOptionsSpec {
                forced_args: &forced,
                effective_dlls: &version_dll,
                ..Default::default()
            }
        ));

        let dwmapi_dll = vec!["dwmapi".to_string()];
        let spec = LaunchOptionsSpec {
            forced_args: &forced,
            effective_dlls: &dwmapi_dll,
            ..Default::default()
        };
        let merged = update_localconfig_launch_options(sample, "2157560", &spec).unwrap();
        assert!(merged.contains("gamemoderun"));
        assert!(merged.contains("dsound=n,b;dwmapi=n,b"));
        assert!(merged.contains("-dx11 -fileopenlog"));

        let both_dlls = vec!["dsound".to_string(), "dwmapi".to_string()];
        assert!(check_localconfig_synced_in_text(
            &merged,
            "2157560",
            &LaunchOptionsSpec {
                forced_args: &forced,
                effective_dlls: &both_dlls,
                ..Default::default()
            }
        ));

        let merged_twice = update_localconfig_launch_options(&merged, "2157560", &spec).unwrap();
        assert_eq!(merged, merged_twice);

        let raw = r#"FOO="C:\Games\Test" %command%"#;
        assert_eq!(unescape_vdf_string(&escape_vdf_string(raw)), raw);
    }

    #[test]
    fn merge_steam_launch_options_places_extra_env_before_command_without_overrides() {
        let extra = vec![("PROTON_ENABLE_NVAPI".into(), "1".into())];
        let spec = LaunchOptionsSpec {
            extra_env: &extra,
            ..Default::default()
        };
        let merged = merge_steam_launch_options("-dx11", &spec);
        assert_eq!(merged, "PROTON_ENABLE_NVAPI=1 %command% -dx11");

        let merged_twice = merge_steam_launch_options(&merged, &spec);
        assert_eq!(merged_twice, merged);

        let vdf = format!(
            "\"UserLocalConfigStore\"\n{{\n\t\"Software\"\n\t{{\n\t\t\"Valve\"\n\t\t{{\n\t\t\t\"Steam\"\n\t\t\t{{\n\t\t\t\t\"apps\"\n\t\t\t\t{{\n\t\t\t\t\t\"2157560\"\n\t\t\t\t\t{{\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"{}\"\n\t\t\t\t\t}}\n\t\t\t\t}}\n\t\t\t}}\n\t\t}}\n\t}}\n}}\n",
            escape_vdf_string(&merged)
        );
        assert!(check_localconfig_synced_in_text(&vdf, "2157560", &spec));
    }

    #[test]
    fn parse_compat_tool_mapping_ignores_decoy_blocks_outside_compat_section() {
        let vdf = r#""InstallConfigStore"
{
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"Accounts"
				{
					"0"
					{
						"name"		"WrongDecoyName"
					}
				}
				"CompatToolMapping"
				{
					"0"
					{
						"name"		"proton-cachyos-slr"
					}
					"1384160"
					{
						"name"		"DW-Proton Latest"
					}
				}
			}
		}
	}
}
"#;
        assert_eq!(
            parse_compat_tool_mapping(vdf, "0").as_deref(),
            Some("proton-cachyos-slr")
        );
        assert_eq!(
            parse_compat_tool_mapping(vdf, "1384160").as_deref(),
            Some("DW-Proton Latest")
        );
        assert_eq!(parse_compat_tool_mapping(vdf, "999999"), None);
    }

    #[test]
    fn find_matching_proton_selects_override_exact_and_normalized() {
        let candidates = vec![
            (
                "Proton - Experimental".into(),
                PathBuf::from("/p/exp/proton"),
                PathBuf::from("/steam"),
            ),
            (
                "GE-Proton9-25".into(),
                PathBuf::from("/p/ge/proton"),
                PathBuf::from("/steam"),
            ),
        ];
        assert_eq!(
            find_matching_proton(&candidates, "GE-Proton9-25").map(|c| c.0.as_str()),
            Some("GE-Proton9-25")
        );
        assert_eq!(
            find_matching_proton(&candidates, "proton experimental").map(|c| c.0.as_str()),
            Some("Proton - Experimental")
        );
        assert!(find_matching_proton(&candidates, "NonExistent").is_none());
    }

    #[test]
    fn converts_steamid64_to_account_id3_and_parses_most_recent_loginuser() {
        assert_eq!(steamid64_to_account_id3(76561198012345678), Some(52079950));
        assert_eq!(steamid64_to_account_id3(100), None);

        let loginusers = r#""users"
{
	"76561198000000001"
	{
		"AccountName"		"alt_user"
		"MostRecent"		"0"
	}
	"76561198012345678"
	{
		"AccountName"		"main_user"
		"MostRecent"		"1"
	}
}
"#;
        assert_eq!(parse_most_recent_steam_account_id(loginusers), Some(52079950));
    }

    #[test]
    fn sync_localconfigs_at_writes_backup_and_updates_atomically() {
        let tmp = std::env::temp_dir().join(format!("unverum-vdf-disk-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let cfg = tmp.join("localconfig.vdf");
        fs::write(
            &cfg,
            "\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t\t\"2157560\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"1\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n",
        )
        .unwrap();
        let forced = vec!["-fileopenlog".to_string()];
        let spec = LaunchOptionsSpec {
            forced_args: &forced,
            use_gamemode: true,
            ..Default::default()
        };
        let count = sync_localconfigs_at(std::slice::from_ref(&cfg), "2157560", &spec).unwrap();
        assert_eq!(count, 1);
        assert!(PathBuf::from(format!("{}.unverum.bak", cfg.to_string_lossy())).is_file());
        let updated = fs::read_to_string(&cfg).unwrap();
        assert!(check_localconfig_synced_in_text(&updated, "2157560", &spec));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parses_steam_library_folders_and_inspects_direct_paks_directory() {
        let tmp = std::env::temp_dir().join(format!("unverum-libvdf-{}", uuid::Uuid::new_v4()));
        let steam_root = tmp.join("Steam");
        let second_lib = tmp.join("NVMeLib");
        fs::create_dir_all(steam_root.join("steamapps")).unwrap();
        fs::create_dir_all(second_lib.join("steamapps")).unwrap();
        fs::write(
            steam_root.join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
                steam_root.display(),
                second_lib.display()
            ),
        )
        .unwrap();

        let libs = parse_steam_library_folders(&steam_root);
        assert_eq!(libs.len(), 2);

        let paks = tmp.join("CustomTitle/Content/Paks");
        fs::create_dir_all(&paks).unwrap();
        let game = inspect_single_game_directory(
            paks.to_str().unwrap(),
            None,
            Some("My Switch Mod".into()),
            None,
        )
        .unwrap();
        assert_eq!(game.name, "My Switch Mod");
        assert!(game.mods_deploy_dir.ends_with("~mods"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
