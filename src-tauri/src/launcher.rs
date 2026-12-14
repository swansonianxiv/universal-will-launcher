use crate::models::{
    DeployMode, GameHealthStatus, InstalledGame, LaunchMode, ModItem, ModdedLaunchPlan,
    ProtocolStatus,
};
use crate::mods::{clean_deployed_mods, deploy_mods, is_deploy_up_to_date};
use crate::steam::{discover_steam_roots, parse_steam_library_folders};
use crate::storage::app_data_dir;
use regex::Regex;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;
use walkdir::WalkDir;

/// Environment variables injected by AppImage/linuxdeploy AppRun that break
/// external host binaries (`steam`, `proton`, `xdg-open`, `7z`, `unrar`) if inherited.
const APPIMAGE_POLLUTED_ENVS: &[&str] = &[
    "LD_LIBRARY_PATH",
    "LD_PRELOAD",
    "APPDIR",
    "APPIMAGE",
    "OWD",
    "GTK_PATH",
    "GIO_MODULE_DIR",
    "GDK_PIXBUF_MODULE_FILE",
    "GSETTINGS_SCHEMA_DIR",
    "QT_PLUGIN_PATH",
    "QML2_IMPORT_PATH",
    "PERLLIB",
    "PYTHONHOME",
    "PYTHONPATH",
];

/// Build a `Command` for launching an external host process with AppImage runtime
/// library overrides scrubbed so Steam, Proton, and system tools use host libraries.
pub fn clean_external_command(program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    for key in APPIMAGE_POLLUTED_ENVS {
        cmd.env_remove(key);
    }
    if let Ok(orig_ld) = std::env::var("APPIMAGE_ORIG_LD_LIBRARY_PATH") {
        if !orig_ld.is_empty() {
            cmd.env("LD_LIBRARY_PATH", orig_ld);
        }
    }
    cmd
}

/// Locate an auxiliary binary (e.g. `7z`, `unrar`, `bsdtar`) bundled inside an AppImage
/// (`$APPDIR/usr/bin/<binary>`), alongside the current executable, or on `PATH`.
// shortcut: shells out to bundled/host 7z/unrar because sevenz-rust2 is not cached offline; add sevenz-rust2 when online for pure-Rust .7z
pub fn find_bundled_or_path(binary: &str) -> Option<PathBuf> {
    if let Ok(appdir) = std::env::var("APPDIR") {
        if !appdir.trim().is_empty() {
            let candidate = Path::new(&appdir).join("usr/bin").join(binary);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(binary);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    find_in_path(binary)
}

/// Fast zero-spawn PATH lookup for an executable binary on Linux.
pub fn find_in_path(binary: &str) -> Option<PathBuf> {
    let is_exec = |p: &Path| -> bool {
        if !p.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            p.metadata()
                .map(|m| m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        }
        #[cfg(not(unix))]
        {
            true
        }
    };

    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(binary);
            if is_exec(&candidate) {
                return Some(candidate);
            }
        }
    }
    for fallback in ["/usr/bin", "/usr/local/bin"] {
        let candidate = Path::new(fallback).join(binary);
        if is_exec(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Known Windows DLL hooks/proxies dropped into Binaries/Win64 by UE4SS, ASI loaders,
/// UTOC sig bypasses, resolution fixes, and audio hooks.
const KNOWN_HOOK_DLLS: &[&str] = &[
    "dwmapi",
    "dsound",
    "dinput8",
    "version",
    "winmm",
    "xapofx1_5",
    "sensapi",
    "xinput1_3",
];

/// Scan the game's Binaries/Win64 directory for known mod hook/proxy DLLs.
pub fn detect_hook_dlls(game: &InstalledGame) -> Vec<String> {
    let mut found = Vec::new();
    let Some(ref bin) = game.binaries_dir else {
        return found;
    };
    let bin_path = Path::new(bin);
    if !bin_path.is_dir() {
        return found;
    }
    if let Ok(entries) = fs::read_dir(bin_path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_lowercase())
                .unwrap_or_default();
            if ext != "dll" {
                continue;
            }
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                let lower = stem.to_lowercase();
                if KNOWN_HOOK_DLLS.contains(&lower.as_str()) && !found.contains(&lower) {
                    found.push(lower);
                }
            }
        }
    }
    found.sort();
    found
}

/// Merge a game's required modded args (e.g. `-fileopenlog`) and any user-provided launch args
/// without duplicates.
pub fn collect_forced_mod_args(game: &InstalledGame) -> Vec<String> {
    let mut args = Vec::new();
    let mut seen = HashSet::new();

    if game.force_mod_launch_options {
        for a in &game.required_mod_args {
            let trimmed = a.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_lowercase()) {
                args.push(trimmed.to_string());
            }
        }
    }

    for token in game.launch_args.split_whitespace() {
        let trimmed = token.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_lowercase()) {
            args.push(trimmed.to_string());
        }
    }

    args
}

/// Build the deduplicated DLL override list and WINEDLLOVERRIDES value (e.g. `dwmapi=n,b;dsound=n,b`).
pub fn collect_effective_dll_overrides(game: &InstalledGame) -> (Vec<String>, Vec<String>, Option<String>) {
    let detected = detect_hook_dlls(game);
    let mut merged = Vec::new();
    let mut seen = HashSet::new();

    if game.force_mod_launch_options {
        for dll in &game.required_dll_overrides {
            let clean = dll.trim().trim_end_matches(".dll").to_lowercase();
            if !clean.is_empty() && seen.insert(clean.clone()) {
                merged.push(clean);
            }
        }
        for dll in &detected {
            if seen.insert(dll.clone()) {
                merged.push(dll.clone());
            }
        }
    }

    let env_val = if merged.is_empty() {
        None
    } else {
        Some(
            merged
                .iter()
                .map(|d| format!("{}=n,b", d))
                .collect::<Vec<_>>()
                .join(";"),
        )
    };
    (detected, merged, env_val)
}

#[derive(Debug, Clone)]
pub struct DetectedProton {
    pub name: String,
    pub proton_bin: PathBuf,
    pub steam_root: PathBuf,
    pub compat_data: Option<PathBuf>,
}

fn discover_proton_candidates(roots: &[PathBuf]) -> Vec<(String, PathBuf, PathBuf)> {
    let mut proton_candidates: Vec<(String, PathBuf, PathBuf)> = Vec::new();
    for root in roots {
        // Scan compatibilitytools.d (GE-Proton, Proton-CachyOS, etc.)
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

        // Scan all Steam libraries for steamapps/common/Proton*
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

    // 0. Per-game explicit override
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

    // 1. Exact match from Steam CompatToolMapping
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

    // 2. Prefer Proton Experimental / GE-Proton / newest Proton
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

fn parse_compat_tool_mapping(vdf: &str, app_id: &str) -> Option<String> {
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

fn find_steam_cli() -> Option<(PathBuf, Vec<&'static str>)> {
    if let Some(steam_bin) = find_in_path("steam") {
        return Some((steam_bin, vec![]));
    }
    find_flatpak_steam_cli()
}

fn find_steam_cli_for_game(game: &InstalledGame) -> Option<(PathBuf, Vec<&'static str>)> {
    if game.install_dir.contains(".var/app/com.valvesoftware.Steam") {
        if let Some(fp) = find_flatpak_steam_cli() {
            return Some(fp);
        }
    }
    find_steam_cli()
}

/// Locate Valve's Steam Linux Runtime 3.0 (sniper) `_v2-entry-point` needed by Proton 8/9/10/Experimental.
fn find_steam_sniper_entry_point(steam_root: &Path) -> Option<PathBuf> {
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
                        if let Some((bs, be)) = find_vdf_block_range(loginusers_vdf, key, ts.saturating_sub(1), ue) {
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
fn find_steam_localconfigs() -> Vec<PathBuf> {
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

/// Find the byte range `(body_start, body_end)` inside a Valve KeyValues (VDF) block
/// `"<key>" { ... }`, properly handling nested `{ ... }` sub-blocks and escaped quotes `\"`.
fn find_vdf_block_range(vdf: &str, key: &str, search_start: usize, search_end: usize) -> Option<(usize, usize)> {
    let bytes = vdf.as_bytes();
    let mut i = search_start;
    let end = search_end.min(bytes.len());
    let mut depth: i32 = 0;

    while i < end {
        match bytes[i] {
            b'"' => {
                // Parse a quoted VDF token (respecting \" escapes)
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
                i += 1; // consume closing '"'

                if depth == 0 && tok.eq_ignore_ascii_case(key) {
                    // Skip whitespace/comments to see if the next token is '{'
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

/// Locate the `Software -> Valve -> Steam -> apps -> "<app_id>"` block in `localconfig.vdf`,
/// falling back to any nested `apps -> "<app_id>"` block if top-level casing differs.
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

/// Find a direct key's `"LaunchOptions"` value byte range `(val_start, val_end)` at depth 0 inside an app block.
fn find_vdf_direct_value_range(vdf: &str, body_start: usize, body_end: usize, key: &str) -> Option<(usize, usize)> {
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

fn escape_vdf_string(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn unescape_vdf_string(s: &str) -> String {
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

/// Parse `KEY=VALUE` environment variable pairs, respecting simple single or double quotes.
pub fn parse_extra_env(raw: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut chars = raw.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let mut token = String::new();
        let mut quote: Option<char> = None;
        while let Some(&ch) = chars.peek() {
            if let Some(q) = quote {
                chars.next();
                if ch == q {
                    quote = None;
                } else {
                    token.push(ch);
                }
            } else if ch == '"' || ch == '\'' {
                quote = Some(ch);
                chars.next();
            } else if ch.is_whitespace() {
                break;
            } else {
                token.push(ch);
                chars.next();
            }
        }
        if let Some((k, v)) = token.split_once('=') {
            let key = k.trim();
            if !key.is_empty() && key.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
                pairs.push((key.to_string(), v.to_string()));
            }
        }
    }
    pairs
}

fn format_env_assignment(key: &str, val: &str) -> String {
    if val.is_empty() || val.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'') {
        format!("{}=\"{}\"", key, val.replace('"', "\\\""))
    } else {
        format!("{}={}", key, val)
    }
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
#[allow(clippy::too_many_arguments)]
fn merge_steam_launch_options_with_opts(
    existing: &str,
    forced_args: &[String],
    effective_dlls: &[String],
    use_gamemode: bool,
    use_mangohud: bool,
    extra_env: &[(String, String)],
) -> String {
    let trimmed = existing.trim();
    if trimmed.is_empty() {
        let dll_env = if effective_dlls.is_empty() {
            None
        } else {
            Some(
                effective_dlls
                    .iter()
                    .map(|d| format!("{}=n,b", d))
                    .collect::<Vec<_>>()
                    .join(";"),
            )
        };
        return build_steam_launch_options_line(
            forced_args,
            dll_env.as_deref(),
            use_gamemode,
            use_mangohud,
            extra_env,
        );
    }

    let mut merged = trimmed.to_string();

    // 1. Merge missing DLL overrides into existing WINEDLLOVERRIDES="..." or prepend a new one.
    let missing_dlls: Vec<String> = effective_dlls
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
            merged = format!("WINEDLLOVERRIDES=\"{}\" {}", missing_dlls.join(";"), merged);
        }
    }

    // 1b. Prepend any missing extra env vars
    let missing_env: Vec<String> = extra_env
        .iter()
        .filter(|(k, _)| !has_env_var(&merged, k))
        .map(|(k, v)| format_env_assignment(k, v))
        .collect();
    if !missing_env.is_empty() {
        merged = format!("{} {}", missing_env.join(" "), merged);
    }

    // 2. Ensure %command% is present when env prefixes or forced args are used.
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

    // 2b. Ensure gamemoderun / mangohud wrappers sit before %command%
    if use_gamemode && !has_wrapper_token(&merged, "gamemoderun") {
        insert_before_command(&mut merged, "gamemoderun");
    }
    if use_mangohud && !has_wrapper_token(&merged, "mangohud") {
        insert_before_command(&mut merged, "mangohud");
    }

    // 3. Append any missing forced CLI arguments after %command%.
    for arg in forced_args {
        if !has_launch_arg(&merged, arg) {
            merged.push(' ');
            merged.push_str(arg);
        }
    }

    merged
}

#[allow(dead_code)]
fn merge_steam_launch_options(
    existing: &str,
    forced_args: &[String],
    effective_dlls: &[String],
) -> String {
    merge_steam_launch_options_with_opts(existing, forced_args, effective_dlls, false, false, &[])
}

fn check_localconfig_synced_in_text_with_opts(
    vdf: &str,
    app_id: &str,
    forced_args: &[String],
    effective_dlls: &[String],
    use_gamemode: bool,
    use_mangohud: bool,
    extra_env: &[(String, String)],
) -> bool {
    if forced_args.is_empty()
        && effective_dlls.is_empty()
        && !use_gamemode
        && !use_mangohud
        && extra_env.is_empty()
    {
        return true;
    }
    let Some((bs, be)) = find_steam_app_block_in_localconfig(vdf, app_id) else {
        return false;
    };
    let Some((vs, ve)) = find_vdf_direct_value_range(vdf, bs, be, "LaunchOptions") else {
        return false;
    };
    let opts = unescape_vdf_string(&vdf[vs..ve]);
    let all_args = forced_args.iter().all(|a| has_launch_arg(&opts, a));
    let all_dlls = effective_dlls.iter().all(|d| has_dll_override(&opts, d));
    let gm_ok = !use_gamemode || has_wrapper_token(&opts, "gamemoderun");
    let mh_ok = !use_mangohud || has_wrapper_token(&opts, "mangohud");
    let env_ok = extra_env.iter().all(|(k, _)| has_env_var(&opts, k));
    all_args && all_dlls && gm_ok && mh_ok && env_ok
}

#[cfg(test)]
fn check_localconfig_synced_in_text(
    vdf: &str,
    app_id: &str,
    forced_args: &[String],
    effective_dlls: &[String],
) -> bool {
    check_localconfig_synced_in_text_with_opts(
        vdf,
        app_id,
        forced_args,
        effective_dlls,
        false,
        false,
        &[],
    )
}

fn update_localconfig_launch_options_with_opts(
    vdf: &str,
    app_id: &str,
    forced_args: &[String],
    effective_dlls: &[String],
    use_gamemode: bool,
    use_mangohud: bool,
    extra_env: &[(String, String)],
) -> Option<String> {
    let (bs, be) = find_steam_app_block_in_localconfig(vdf, app_id)?;
    if let Some((vs, ve)) = find_vdf_direct_value_range(vdf, bs, be, "LaunchOptions") {
        let existing = unescape_vdf_string(&vdf[vs..ve]);
        let merged = merge_steam_launch_options_with_opts(
            &existing,
            forced_args,
            effective_dlls,
            use_gamemode,
            use_mangohud,
            extra_env,
        );
        let desired_escaped = escape_vdf_string(&merged);
        let mut out = String::with_capacity(vdf.len() + desired_escaped.len());
        out.push_str(&vdf[..vs]);
        out.push_str(&desired_escaped);
        out.push_str(&vdf[ve..]);
        return Some(out);
    }
    let merged = merge_steam_launch_options_with_opts(
        "",
        forced_args,
        effective_dlls,
        use_gamemode,
        use_mangohud,
        extra_env,
    );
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

#[cfg(test)]
fn update_localconfig_launch_options(
    vdf: &str,
    app_id: &str,
    forced_args: &[String],
    effective_dlls: &[String],
) -> Option<String> {
    update_localconfig_launch_options_with_opts(
        vdf,
        app_id,
        forced_args,
        effective_dlls,
        false,
        false,
        &[],
    )
}

fn check_localconfig_synced(
    app_id: Option<&str>,
    forced_args: &[String],
    effective_dlls: &[String],
    use_gamemode: bool,
    use_mangohud: bool,
    extra_env: &[(String, String)],
) -> bool {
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
                return check_localconfig_synced_in_text_with_opts(
                    &text,
                    aid,
                    forced_args,
                    effective_dlls,
                    use_gamemode,
                    use_mangohud,
                    extra_env,
                );
            }
            if check_localconfig_synced_in_text_with_opts(
                &text,
                aid,
                forced_args,
                effective_dlls,
                use_gamemode,
                use_mangohud,
                extra_env,
            ) {
                return true;
            }
        }
    }
    false
}

/// Build the recommended Steam Launch Options string for Steam UI / localconfig.vdf.
pub fn build_steam_launch_options_line(
    forced_args: &[String],
    wine_dll_env: Option<&str>,
    use_gamemode: bool,
    use_mangohud: bool,
    extra_env: &[(String, String)],
) -> String {
    let mut parts = Vec::new();
    for (k, v) in extra_env {
        parts.push(format_env_assignment(k, v));
    }
    if let Some(env_val) = wine_dll_env {
        parts.push(format!("WINEDLLOVERRIDES=\"{}\"", env_val));
    }
    if use_gamemode {
        parts.push("gamemoderun".to_string());
    }
    if use_mangohud {
        parts.push("mangohud".to_string());
    }
    parts.push("%command%".to_string());
    for a in forced_args {
        parts.push(a.clone());
    }
    parts.join(" ")
}

fn resolve_target_executable(
    game: &InstalledGame,
    modded: bool,
    for_direct_proton: bool,
) -> Option<PathBuf> {
    if let Some(ref bin) = game.binaries_dir {
        let bin_path = Path::new(bin);
        // For DBFZ modded launch, strongly prefer the EAC-nop-loaded binary if it exists
        if modded && game.definition_id.as_deref() == Some("dbfz") {
            let eac_nop = bin_path.join("RED-Win64-Shipping-eac-nop-loaded.exe");
            if eac_nop.is_file() {
                return Some(eac_nop);
            }
        }
        // For GGST Direct Proton launch, prefer the shipping binary over the GGST.exe bootstrapper stub
        if for_direct_proton && game.definition_id.as_deref() == Some("ggst") {
            let shipping = bin_path.join("GGST-Win64-Shipping.exe");
            if shipping.is_file() {
                return Some(shipping);
            }
        }
    }
    game.executable_path.as_ref().map(PathBuf::from)
}

/// Compute the exact effective modded launch plan for UI preview and execution.
pub fn compute_modded_launch_plan(game: &InstalledGame) -> ModdedLaunchPlan {
    let forced_args = collect_forced_mod_args(game);
    let (detected_hook_dlls, effective_dll_overrides, wine_dll_overrides_env) =
        collect_effective_dll_overrides(game);
    let extra_env_pairs = parse_extra_env(&game.extra_env);
    let proton = resolve_proton_for_game(
        game.steam_app_id.as_deref(),
        game.proton_override.as_deref(),
    );
    let steam_launch_options_line = build_steam_launch_options_line(
        &forced_args,
        wine_dll_overrides_env.as_deref(),
        game.use_gamemode,
        game.use_mangohud,
        &extra_env_pairs,
    );
    let steam_localconfig_synced = check_localconfig_synced(
        game.steam_app_id.as_deref(),
        &forced_args,
        &effective_dll_overrides,
        game.use_gamemode,
        game.use_mangohud,
        &extra_env_pairs,
    );

    let has_dbfz_eac_bin = game.definition_id.as_deref() == Some("dbfz")
        && game
            .binaries_dir
            .as_ref()
            .map(|b| Path::new(b).join("RED-Win64-Shipping-eac-nop-loaded.exe").is_file())
            .unwrap_or(false);

    let can_direct_proton = proton
        .as_ref()
        .map(|p| p.compat_data.is_some())
        .unwrap_or(false)
        && resolve_target_executable(game, true, true)
            .map(|e| e.is_file())
            .unwrap_or(false);

    let (effective_mode, command_preview, reason) = match game.launch_mode {
        LaunchMode::CustomCommand => {
            let cmd = game
                .custom_launch_command
                .clone()
                .unwrap_or_else(|| "<not configured>".into());
            let preview = if let Some(ref env) = wine_dll_overrides_env {
                format!("WINEDLLOVERRIDES=\"{}\" {}", env, cmd)
            } else {
                cmd
            };
            (
                "custom-command".to_string(),
                preview,
                "Using user custom launch command with forced mod environment.".to_string(),
            )
        }
        LaunchMode::DirectProton => {
            let exe_str = resolve_target_executable(game, true, true)
                .map(|p| p.file_name().unwrap_or_default().to_string_lossy().to_string())
                .unwrap_or_else(|| "game.exe".into());
            let p_name = proton
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "Proton (not found)".into());
            let mut prefix_parts: Vec<String> = extra_env_pairs
                .iter()
                .map(|(k, v)| format_env_assignment(k, v))
                .collect();
            if let Some(ref e) = wine_dll_overrides_env {
                prefix_parts.push(format!("WINEDLLOVERRIDES=\"{}\"", e));
            }
            if game.use_gamemode {
                prefix_parts.push("gamemoderun".into());
            }
            if game.use_mangohud {
                prefix_parts.push("mangohud".into());
            }
            let env_prefix = if prefix_parts.is_empty() {
                String::new()
            } else {
                format!("{} ", prefix_parts.join(" "))
            };
            let args_suffix = if forced_args.is_empty() {
                String::new()
            } else {
                format!(" {}", forced_args.join(" "))
            };
            (
                "direct-proton".to_string(),
                format!("{}[{}] run {}{}", env_prefix, p_name, exe_str, args_suffix),
                "Forcing Direct Proton execution (via Steam Linux Runtime Sniper / umu-run when available) so WINEDLLOVERRIDES and mod flags apply immediately.".to_string(),
            )
        }
        LaunchMode::SteamApplaunch => {
            let aid = game.steam_app_id.as_deref().unwrap_or("?");
            let preview = if forced_args.is_empty() || steam_localconfig_synced {
                format!("steam steam://rungameid/{}", aid)
            } else {
                format!("steam -applaunch {} {}", aid, forced_args.join(" "))
            };
            let reason = if forced_args.is_empty() {
                "Launching cleanly through Steam with your configured Proton runtime.".to_string()
            } else if steam_localconfig_synced {
                "Steam Launch Options are synced — launching cleanly through Steam without confirmation popups.".to_string()
            } else {
                "Forcing modded CLI arguments via Steam -applaunch.".to_string()
            };
            ("steam-applaunch".to_string(), preview, reason)
        }
        LaunchMode::Auto => {
            if let Some(custom) = game
                .custom_launch_command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let preview = if let Some(ref env) = wine_dll_overrides_env {
                    format!("WINEDLLOVERRIDES=\"{}\" {}", env, custom)
                } else {
                    custom.to_string()
                };
                (
                    "custom-command".to_string(),
                    preview,
                    "Custom launch command configured.".to_string(),
                )
            } else {
                auto_select_steam_or_proton(
                    game,
                    &forced_args,
                    &effective_dll_overrides,
                    wine_dll_overrides_env.as_deref(),
                    proton.as_ref(),
                    has_dbfz_eac_bin,
                    can_direct_proton,
                    steam_localconfig_synced,
                )
            }
        }
    };

    ModdedLaunchPlan {
        game_id: game.id.clone(),
        effective_mode,
        forced_args,
        detected_hook_dlls,
        effective_dll_overrides,
        wine_dll_overrides_env,
        command_preview,
        steam_launch_options_line,
        detected_proton_name: proton.as_ref().map(|p| p.name.clone()),
        detected_proton_path: proton
            .as_ref()
            .map(|p| p.proton_bin.to_string_lossy().to_string()),
        compat_data_path: proton
            .as_ref()
            .and_then(|p| p.compat_data.as_ref())
            .map(|c| c.to_string_lossy().to_string()),
        steam_localconfig_synced,
        reason,
    }
}

#[allow(clippy::too_many_arguments)]
fn auto_select_steam_or_proton(
    game: &InstalledGame,
    forced_args: &[String],
    effective_dll_overrides: &[String],
    wine_dll_env: Option<&str>,
    proton: Option<&DetectedProton>,
    has_dbfz_eac_bin: bool,
    can_direct_proton: bool,
    steam_localconfig_synced: bool,
) -> (String, String, String) {
    let args_suffix = if forced_args.is_empty() {
        String::new()
    } else {
        format!(" {}", forced_args.join(" "))
    };

    // Only auto-switch to Direct Proton when DBFZ needs its offline EAC binary, or when
    // hook DLLs are present AND Steam Launch Options are not yet synced in localconfig.vdf.
    let needs_direct_for_dlls = !effective_dll_overrides.is_empty() && !steam_localconfig_synced;
    if (has_dbfz_eac_bin || needs_direct_for_dlls) && can_direct_proton {
        let exe_str = resolve_target_executable(game, true, true)
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .unwrap_or_else(|| "game.exe".into());
        let p_name = proton.map(|p| p.name.as_str()).unwrap_or("Proton");
        let env_prefix = wine_dll_env
            .map(|e| format!("WINEDLLOVERRIDES=\"{}\" ", e))
            .unwrap_or_default();
        let reason = if has_dbfz_eac_bin {
            "Auto-selected Direct Proton to run DBFZ's offline EAC-bypass executable with forced flags."
        } else {
            "Auto-selected Direct Proton because mod hook DLLs were detected in Binaries/Win64 and Steam Launch Options are not synced yet."
        };
        return (
            "direct-proton".to_string(),
            format!("{}[{}] run {}{}", env_prefix, p_name, exe_str, args_suffix),
            reason.to_string(),
        );
    }

    if let Some(ref aid) = game.steam_app_id {
        if forced_args.is_empty() || steam_localconfig_synced {
            let reason = if forced_args.is_empty() && effective_dll_overrides.is_empty() {
                "Launching cleanly through Steam with your configured Proton runtime."
            } else {
                "Steam Launch Options are synced — launching cleanly through Steam's Proton runtime."
            };
            return (
                "steam-applaunch".to_string(),
                format!("steam steam://rungameid/{}", aid),
                reason.to_string(),
            );
        }
        return (
            "steam-applaunch".to_string(),
            format!("steam -applaunch {}{}", aid, args_suffix),
            "Forcing required mod flags automatically via `steam -applaunch`.".to_string(),
        );
    }

    (
        "native".to_string(),
        game.executable_path
            .clone()
            .unwrap_or_else(|| "Set Custom Launch Command".into()),
        "Non-Steam game — configure a Custom Launch Command if it requires Wine/Proton.".to_string(),
    )
}

/// Sync the game's forced modded LaunchOptions directly into Steam's `localconfig.vdf`
/// (creating a `.unverum.bak` backup first and writing atomically via a temp file).
pub fn sync_steam_launch_options(game: &InstalledGame) -> Result<String, String> {
    let app_id = game
        .steam_app_id
        .as_deref()
        .ok_or_else(|| "This game does not have a Steam AppID.".to_string())?;
    let plan = compute_modded_launch_plan(game);

    let configs = find_steam_localconfigs();
    if configs.is_empty() {
        return Err("No Steam userdata/config/localconfig.vdf found.".into());
    }

    let extra_env_pairs = parse_extra_env(&game.extra_env);
    let mut updated_count = 0usize;
    for cfg in &configs {
        let Ok(content) = fs::read_to_string(cfg) else {
            continue;
        };
        let Some(replaced) = update_localconfig_launch_options_with_opts(
            &content,
            app_id,
            &plan.forced_args,
            &plan.effective_dll_overrides,
            game.use_gamemode,
            game.use_mangohud,
            &extra_env_pairs,
        ) else {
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

    Ok(format!(
        "Synced Steam Launch Options for App {} in {} profile(s). Restart Steam if it's currently open so Steam reloads localconfig.vdf.",
        app_id, updated_count
    ))
}

fn device_id_for_nearest_existing(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        for anc in path.ancestors() {
            if anc.exists() {
                return fs::metadata(anc).ok().map(|m| m.dev());
            }
        }
        None
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// Inspect a game's installation health on Linux (Paks, .sig, UE4SS, ASI loader, DBFZ EAC bypass, SZModLib, launch plan).
pub fn inspect_game_health(
    game: &InstalledGame,
    mods: &[ModItem],
    deploy_mode: &DeployMode,
    mods_root: &Path,
) -> GameHealthStatus {
    let install_path = Path::new(&game.install_dir);
    let paks_path = Path::new(&game.paks_dir);
    let mods_deploy_path = Path::new(&game.mods_deploy_dir);
    let content_path = Path::new(&game.content_dir);

    let install_exists = install_path.is_dir();
    let paks_exists = paks_path.is_dir();

    let mut default_sig_name: Option<String> = None;
    if paks_exists {
        if let Ok(entries) = fs::read_dir(paks_path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("sig"))
                        .unwrap_or(false)
                {
                    default_sig_name = Some(entry.file_name().to_string_lossy().to_string());
                    break;
                }
            }
        }
    }

    let deployed_mod_count = if mods_deploy_path.is_dir() {
        WalkDir::new(mods_deploy_path)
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
    } else {
        0
    };

    let mut ue4ss_installed = false;
    let mut asi_loader_installed = false;
    let mut dbfz_eac_bypass_ready = false;

    if let Some(ref bin) = game.binaries_dir {
        let bin_path = Path::new(bin);
        ue4ss_installed = bin_path.join("ue4ss.dll").is_file()
            || bin_path.join("UE4SS-settings.ini").is_file()
            || bin_path.join("dwmapi.dll").is_file()
            || bin_path.join("ue4ss").join("UE4SS.dll").is_file()
            || bin_path.join("ue4ss").join("UE4SS-settings.ini").is_file();

        asi_loader_installed = bin_path.join("dsound.dll").is_file()
            || bin_path.join("dinput8.dll").is_file()
            || bin_path.join("plugins").is_dir();

        dbfz_eac_bypass_ready = bin_path
            .join("RED-Win64-Shipping-eac-nop-loaded.exe")
            .is_file();
    }

    let sz_modlib_installed = content_path
        .parent()
        .map(|root| root.join("Mods").join("SZModLib").join("SZModLib.uplugin").is_file())
        .unwrap_or(false);

    let launch_plan = compute_modded_launch_plan(game);

    let mut warnings = Vec::new();
    if !install_exists {
        warnings.push("Game directory no longer exists at the saved path. Try rescanning or updating its path.".into());
    } else if !paks_exists {
        warnings.push("Content/Paks folder was not found. Verify game files in Steam.".into());
    }
    if game.uses_sig && default_sig_name.is_none() && paks_exists {
        warnings.push("No base .sig file detected in Content/Paks.".into());
    }
    if game.has_eac && game.definition_id.as_deref() == Some("dbfz") && !dbfz_eac_bypass_ready {
        warnings.push("DBFZ offline EAC bypass binary is not created yet. Click 'Prepare EAC Bypass' for offline modding.".into());
    }
    let mut has_case_conflict_mods_dir = false;
    if paks_exists {
        if let Ok(entries) = fs::read_dir(paks_path) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.eq_ignore_ascii_case("~mods") && name != "~mods" {
                        has_case_conflict_mods_dir = true;
                        warnings.push(format!(
                            "Case-conflicting '{}' folder found in Content/Paks alongside '~mods'. Linux filesystems are case-sensitive; Unreal Engine only loads lowercase '~mods'.",
                            name
                        ));
                    }
                }
            }
        }
    }

    let same_filesystem_for_hardlink = match (
        device_id_for_nearest_existing(mods_root),
        device_id_for_nearest_existing(paks_path),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    };

    GameHealthStatus {
        game_id: game.id.clone(),
        install_exists,
        paks_exists,
        default_sig_found: default_sig_name.is_some(),
        default_sig_name,
        deployed_mod_count,
        ue4ss_installed,
        asi_loader_installed,
        dbfz_eac_bypass_ready,
        sz_modlib_installed,
        deploy_up_to_date: crate::mods::is_deploy_up_to_date(game, mods, deploy_mode),
        same_filesystem_for_hardlink,
        has_case_conflict_mods_dir,
        proton_launch_hint: game.proton_launch_hint.clone(),
        warnings,
        launch_plan,
    }
}

/// Move files from any case-conflicting `~Mods`/`~MODS` directory in `Content/Paks` into `~mods`.
pub fn fix_paks_mods_casing(game: &InstalledGame) -> Result<String, String> {
    let paks_path = Path::new(&game.paks_dir);
    if !paks_path.is_dir() {
        return Err(format!("Paks directory not found: {}", paks_path.display()));
    }
    let target_mods = paks_path.join("~mods");
    let mut fixed_dirs: Vec<String> = Vec::new();
    let mut moved_files = 0usize;

    let entries = fs::read_dir(paks_path)
        .map_err(|e| format!("Failed reading {}: {}", paks_path.display(), e))?;
    for entry in entries.flatten() {
        let bad_dir = entry.path();
        if !bad_dir.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.eq_ignore_ascii_case("~mods") && name != "~mods" {
            fs::create_dir_all(&target_mods)
                .map_err(|e| format!("Failed creating ~mods directory: {}", e))?;
            for item in WalkDir::new(&bad_dir).into_iter().filter_map(|e| e.ok()) {
                if !item.file_type().is_file() {
                    continue;
                }
                if let Ok(rel) = item.path().strip_prefix(&bad_dir) {
                    let dst = target_mods.join(rel);
                    if let Some(parent) = dst.parent() {
                        fs::create_dir_all(parent)
                            .map_err(|e| format!("Failed creating dir {}: {}", parent.display(), e))?;
                    }
                    if fs::rename(item.path(), &dst).is_err() {
                        fs::copy(item.path(), &dst)
                            .map_err(|e| format!("Failed copying {}: {}", item.path().display(), e))?;
                    }
                    moved_files += 1;
                }
            }
            fs::remove_dir_all(&bad_dir)
                .map_err(|e| format!("Failed removing '{}': {}", name, e))?;
            fixed_dirs.push(name);
        }
    }

    if fixed_dirs.is_empty() {
        Ok("No case-conflicting ~mods folder found in Content/Paks.".to_string())
    } else {
        Ok(format!(
            "Merged {} into ~mods ({} file(s) moved).",
            fixed_dirs.join(", "),
            moved_files
        ))
    }
}

/// For Dragon Ball FighterZ: copy RED-Win64-Shipping.exe -> RED-Win64-Shipping-eac-nop-loaded.exe
pub fn prepare_dbfz_eac_bypass(game: &InstalledGame) -> Result<String, String> {
    let bin_dir = game
        .binaries_dir
        .as_ref()
        .ok_or_else(|| "Binaries/Win64 folder not found for this game.".to_string())?;
    let bin_path = Path::new(bin_dir);
    let orig = bin_path.join("RED-Win64-Shipping.exe");
    let target = bin_path.join("RED-Win64-Shipping-eac-nop-loaded.exe");
    if !orig.is_file() {
        return Err(format!("Could not find {}", orig.display()));
    }
    fs::copy(&orig, &target)
        .map_err(|e| format!("Failed copying EAC-bypass binary: {}", e))?;
    Ok(format!("Created {}", target.display()))
}

fn spawn_steam_applaunch(
    game: &InstalledGame,
    app_id: &str,
    args: &[String],
    localconfig_synced: bool,
) -> Result<String, String> {
    let pass_cli_args = !args.is_empty() && !localconfig_synced;

    if let Some((bin, prefix_args)) = find_steam_cli_for_game(game) {
        let mut cmd = clean_external_command(&bin);
        for p in &prefix_args {
            cmd.arg(p);
        }
        if pass_cli_args {
            cmd.arg("-applaunch").arg(app_id);
            for a in args {
                cmd.arg(a);
            }
        } else {
            // Using steam://rungameid/<id> with no trailing args avoids Valve's hidden
            // "Allow game launch with optional parameters?" modal dialog.
            cmd.arg(format!("steam://rungameid/{}", app_id));
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.spawn()
            .map_err(|e| format!("Failed spawning Steam ({}): {}", bin.display(), e))?;
        return if pass_cli_args {
            Ok(format!(
                "Steam -applaunch {} with forced args: {}",
                app_id,
                args.join(" ")
            ))
        } else {
            Ok(format!("Steam (App {})", app_id))
        };
    }

    // Fallback to xdg-open steam://
    let uri = if !pass_cli_args {
        format!("steam://rungameid/{}", app_id)
    } else {
        let joined = args.join(" ");
        format!("steam://run/{}//{}", app_id, urlencoding::encode(&joined))
    };
    clean_external_command("xdg-open")
        .arg(&uri)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed opening Steam URI '{}': {}", uri, e))?;
    Ok(uri)
}

fn spawn_direct_proton(
    game: &InstalledGame,
    proton: &DetectedProton,
    forced_args: &[String],
    wine_dll_env: Option<&str>,
    modded: bool,
) -> Result<String, String> {
    let exe = resolve_target_executable(game, modded, true)
        .filter(|p| p.is_file())
        .ok_or_else(|| "Could not find game .exe for Direct Proton launch.".to_string())?;
    let compat_data = proton.compat_data.as_ref().ok_or_else(|| {
        "Steam compatdata prefix not found for this game. Launch the game once via Steam first to create its Proton prefix.".to_string()
    })?;

    // Prefer SteamLinuxRuntime_sniper (required by Proton 8/9/10/Experimental) or umu-run,
    // falling back to bare proton run only if neither runtime wrapper is installed.
    let sniper = find_steam_sniper_entry_point(&proton.steam_root);
    let umu = if sniper.is_none() {
        find_in_path("umu-run")
    } else {
        None
    };

    let (base_prog, mut base_args, runtime_label): (PathBuf, Vec<std::ffi::OsString>, String) =
        if let Some(ref sniper_entry) = sniper {
            (
                sniper_entry.clone(),
                vec![
                    "--verb=waitforexitandrun".into(),
                    "--".into(),
                    proton.proton_bin.as_os_str().to_os_string(),
                    "waitforexitandrun".into(),
                    exe.as_os_str().to_os_string(),
                ],
                format!("{} via Sniper", proton.name),
            )
        } else if let Some(ref umu_bin) = umu {
            (
                umu_bin.clone(),
                vec![exe.as_os_str().to_os_string()],
                format!("{} via umu-run", proton.name),
            )
        } else {
            (
                proton.proton_bin.clone(),
                vec!["run".into(), exe.as_os_str().to_os_string()],
                proton.name.clone(),
            )
        };

    for a in forced_args {
        base_args.push(a.into());
    }

    let mut wrappers = Vec::new();
    if game.use_gamemode {
        if let Some(gm) = find_in_path("gamemoderun") {
            wrappers.push(gm);
        }
    }
    if game.use_mangohud {
        if let Some(mh) = find_in_path("mangohud") {
            wrappers.push(mh);
        }
    }
    let mut cmd = if let Some(first_wrapper) = wrappers.first() {
        let mut c = clean_external_command(first_wrapper);
        for w in wrappers.iter().skip(1) {
            c.arg(w);
        }
        c.arg(&base_prog);
        c.args(&base_args);
        c
    } else {
        let mut c = clean_external_command(&base_prog);
        c.args(&base_args);
        c
    };

    if sniper.is_none() && umu.is_some() {
        if let Some(proton_dir) = proton.proton_bin.parent() {
            cmd.env("PROTONPATH", proton_dir);
        }
        cmd.env("WINEPREFIX", compat_data.join("pfx"));
        if let Some(ref aid) = game.steam_app_id {
            cmd.env("GAMEID", format!("umu-{}", aid));
        }
    }

    if let Some(work_dir) = exe.parent() {
        cmd.current_dir(work_dir);
    }
    cmd.env("STEAM_COMPAT_DATA_PATH", compat_data);
    cmd.env("STEAM_COMPAT_CLIENT_INSTALL_PATH", &proton.steam_root);
    if let Some(ref aid) = game.steam_app_id {
        cmd.env("STEAM_COMPAT_APP_ID", aid);
        cmd.env("SteamAppId", aid);
        cmd.env("SteamGameId", aid);
    }
    for (k, v) in parse_extra_env(&game.extra_env) {
        cmd.env(k, v);
    }
    if let Some(dlls) = wine_dll_env {
        cmd.env("WINEDLLOVERRIDES", dlls);
    }

    let log_path = app_data_dir().join("last_launch.log");
    let stderr_cfg = fs::File::create(&log_path)
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null());

    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr_cfg);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed launching via {}: {}", runtime_label, e))?;

    // Catch immediate startup failures (e.g. missing runtime/libs) instead of falsely reporting success.
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(100));
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => {
                let tail = fs::read_to_string(&log_path)
                    .ok()
                    .map(|s| {
                        s.lines()
                            .rev()
                            .take(4)
                            .collect::<Vec<_>>()
                            .into_iter()
                            .rev()
                            .collect::<Vec<_>>()
                            .join(" | ")
                    })
                    .unwrap_or_default();
                let detail = if tail.trim().is_empty() {
                    format!("exited immediately with {}", status)
                } else {
                    format!("exited ({}): {}", status, tail.trim())
                };
                return Err(format!(
                    "Direct Proton launch failed ({}). Try switching Launch Mode to 'Steam -applaunch' or syncing Steam Launch Options.",
                    detail
                ));
            }
            Ok(Some(_)) => break,
            Ok(None) => continue,
            Err(_) => break,
        }
    }

    Ok(format!(
        "{} ({}{})",
        runtime_label,
        exe.file_name().unwrap_or_default().to_string_lossy(),
        if forced_args.is_empty() {
            String::new()
        } else {
            format!(" {}", forced_args.join(" "))
        }
    ))
}

/// Launch a game either modded (deploying active mods + forcing required launch args/env)
/// or vanilla (cleaning ~mods first and launching clean).
pub fn launch_game(
    game: &InstalledGame,
    mods: &[ModItem],
    deploy_mode: &DeployMode,
    modded: bool,
    auto_deploy: bool,
) -> Result<String, String> {
    let hook_note = if modded {
        if auto_deploy && !is_deploy_up_to_date(game, mods, deploy_mode) {
            deploy_mods(game, mods, deploy_mode)?;
        }
        String::new()
    } else {
        clean_deployed_mods(game)?;
        if detect_hook_dlls(game).is_empty() {
            String::new()
        } else {
            " (Note: hook DLLs in Binaries/Win64 may still load if Steam Launch Options are synced)"
                .to_string()
        }
    };

    if !modded
        && !matches!(
            game.launch_mode,
            LaunchMode::DirectProton | LaunchMode::CustomCommand
        )
    {
        // Vanilla launch: clean Steam launch without forced mod args or DLL overrides
        if let Some(ref aid) = game.steam_app_id {
            let detail = spawn_steam_applaunch(game, aid, &[], false)?;
            return Ok(format!(
                "Launched {} (Vanilla) via {}.{}",
                game.name, detail, hook_note
            ));
        }
    }

    let plan = compute_modded_launch_plan(game);

    match plan.effective_mode.as_str() {
        "custom-command" => {
            let raw_cmd = game
                .custom_launch_command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Custom launch command is empty. Set one in Settings.".to_string())?;

            // Append any missing forced mod args when starting modded
            let mut full_cmd = raw_cmd.to_string();
            if modded {
                for a in &plan.forced_args {
                    if !full_cmd.contains(a) {
                        full_cmd.push(' ');
                        full_cmd.push_str(a);
                    }
                }
            }

            let mut cmd = clean_external_command("sh");
            cmd.arg("-c")
                .arg(&full_cmd)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if modded {
                if let Some(ref dlls) = plan.wine_dll_overrides_env {
                    cmd.env("WINEDLLOVERRIDES", dlls);
                }
            }
            cmd.spawn()
                .map_err(|e| format!("Failed spawning custom launch command: {}", e))?;
            Ok(format!(
                "Launched {} ({}) via custom command.",
                game.name,
                if modded { "Modded" } else { "Vanilla" }
            ))
        }
        "direct-proton" => {
            let proton = resolve_proton_for_game(
                game.steam_app_id.as_deref(),
                game.proton_override.as_deref(),
            )
                .ok_or_else(|| {
                    "No Steam Proton installation found for Direct Proton launch. Switch Launch Mode to 'Steam -applaunch' or install Proton in Steam.".to_string()
                })?;
            let detail = spawn_direct_proton(
                game,
                &proton,
                if modded { &plan.forced_args } else { &[] },
                if modded {
                    plan.wine_dll_overrides_env.as_deref()
                } else {
                    None
                },
                modded,
            )?;
            Ok(format!(
                "Launched {} ({}) via {}.{}",
                game.name,
                if modded { "Modded" } else { "Vanilla" },
                detail,
                hook_note
            ))
        }
        "steam-applaunch" => {
            let aid = game
                .steam_app_id
                .as_deref()
                .ok_or_else(|| "Missing Steam AppID for Steam launch.".to_string())?;
            let detail = spawn_steam_applaunch(
                game,
                aid,
                &plan.forced_args,
                plan.steam_localconfig_synced,
            )?;
            Ok(format!("Launched {} (Modded) via {}.", game.name, detail))
        }
        _ => {
            if let Some(ref exe) = game.executable_path {
                let exe_path = Path::new(exe);
                if exe_path.is_file() {
                    if exe.to_lowercase().ends_with(".exe") {
                        return Err(
                            "This is a non-Steam Windows .exe. Set a Custom Launch Command in Settings (e.g., `umu-run \"...\"` or `lutris lutris:rungame/...`).".to_string()
                        );
                    }
                    let mut cmd = clean_external_command(exe_path);
                    if modded {
                        for a in &plan.forced_args {
                            cmd.arg(a);
                        }
                    }
                    cmd.stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null());
                    cmd.spawn()
                        .map_err(|e| format!("Failed launching executable: {}", e))?;
                    return Ok(format!("Launched {}", game.name));
                }
            }
            Err("No Steam AppID or Custom Launch Command configured for this game.".to_string())
        }
    }
}

pub const DESKTOP_APP_ID: &str = "app.unverum.linux";
pub const DESKTOP_FILE_NAME: &str = "app.unverum.linux.desktop";

const ICON_32_PNG: &[u8] = include_bytes!("../icons/32x32.png");
const ICON_128_PNG: &[u8] = include_bytes!("../icons/128x128.png");
const ICON_256_PNG: &[u8] = include_bytes!("../icons/128x128@2x.png");
const ICON_512_PNG: &[u8] = include_bytes!("../icons/icon.png");
const ICON_SVG: &[u8] = include_bytes!("../icons/icon.svg");

fn resolve_app_exec_path() -> String {
    if let Ok(appimage) = std::env::var("APPIMAGE") {
        if !appimage.trim().is_empty() {
            return appimage;
        }
    }
    std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "unverum-linux".to_string())
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<bool, String> {
    if let Ok(existing) = fs::read(path) {
        if existing == bytes {
            return Ok(false);
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating {}: {}", parent.display(), e))?;
    }
    fs::write(path, bytes).map_err(|e| format!("Failed writing {}: {}", path.display(), e))?;
    Ok(true)
}

fn build_desktop_entry(exec_bin: &str, icon_path: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Name=Universal Will Launcher\n\
         Comment=Native Linux Unreal Engine Mod Manager\n\
         Exec=\"{}\" %u\n\
         Icon={}\n\
         Terminal=false\n\
         Type=Application\n\
         Categories=Game;Utility;\n\
         MimeType=x-scheme-handler/unverum;\n\
         StartupNotify=true\n\
         StartupWMClass={}\n\
         X-KDE-StartupNotify=true\n",
        exec_bin,
        icon_path.to_string_lossy(),
        DESKTOP_APP_ID
    )
}

/// Install hicolor PNG/SVG icons and a matching `app.unverum.linux.desktop` file into
/// `~/.local/share/` so KDE Plasma (Wayland & X11), GNOME, and AppImage launches display
/// the taskbar icon immediately and support `unverum://` 1-click links.
pub fn ensure_desktop_integration(register_protocol: bool) -> Result<PathBuf, String> {
    let data_dir = dirs::data_local_dir()
        .ok_or_else(|| "Could not determine ~/.local/share directory".to_string())?;
    let apps_dir = data_dir.join("applications");
    let hicolor_dir = data_dir.join("icons").join("hicolor");
    fs::create_dir_all(&apps_dir)
        .map_err(|e| format!("Failed creating applications dir: {}", e))?;

    let icon_targets: [(&str, &str, &[u8]); 5] = [
        ("32x32/apps", "png", ICON_32_PNG),
        ("128x128/apps", "png", ICON_128_PNG),
        ("256x256/apps", "png", ICON_256_PNG),
        ("512x512/apps", "png", ICON_512_PNG),
        ("scalable/apps", "svg", ICON_SVG),
    ];

    let mut icons_changed = false;
    for (subdir, ext, bytes) in icon_targets {
        let icon_file = hicolor_dir
            .join(subdir)
            .join(format!("{}.{}", DESKTOP_APP_ID, ext));
        if write_if_changed(&icon_file, bytes)? {
            icons_changed = true;
        }
    }

    let primary_icon_path = hicolor_dir
        .join("256x256/apps")
        .join(format!("{}.png", DESKTOP_APP_ID));
    let desktop_path = apps_dir.join(DESKTOP_FILE_NAME);
    let exec_bin = resolve_app_exec_path();
    let desktop_content = build_desktop_entry(&exec_bin, &primary_icon_path);
    let desktop_changed = write_if_changed(&desktop_path, desktop_content.as_bytes())?;

    // Remove legacy desktop entry if present so KDE Plasma does not match a stale iconless entry.
    let legacy_desktop = apps_dir.join("unverum-linux.desktop");
    if legacy_desktop.is_file() {
        let _ = fs::remove_file(&legacy_desktop);
    }

    if icons_changed {
        if let Some(bin) = find_in_path("gtk-update-icon-cache") {
            let _ = clean_external_command(bin)
                .args(["-f", "-t"])
                .arg(&hicolor_dir)
                .output();
        }
    }

    if register_protocol {
        if let Some(bin) = find_in_path("xdg-mime") {
            let _ = clean_external_command(bin)
                .args(["default", DESKTOP_FILE_NAME, "x-scheme-handler/unverum"])
                .output();
        }
    }

    if desktop_changed || icons_changed || register_protocol {
        if let Some(bin) = find_in_path("update-desktop-database") {
            let _ = clean_external_command(bin).arg(&apps_dir).output();
        }
        // Prompt KDE Plasma 6 / 5 KSyCoCa service cache to reload the new .desktop + icon immediately.
        for ksycoca in ["kbuildsycoca6", "kbuildsycoca5"] {
            if let Some(bin) = find_in_path(ksycoca) {
                let _ = clean_external_command(bin).output();
                break;
            }
        }
    }

    Ok(desktop_path)
}

/// Register the `unverum://` (and `unverum:`) XDG protocol handler in `~/.local/share/applications/`
pub fn register_unverum_protocol() -> Result<ProtocolStatus, String> {
    ensure_desktop_integration(true)?;
    Ok(check_protocol_status())
}

pub fn check_protocol_status() -> ProtocolStatus {
    let desktop_path = dirs::data_local_dir()
        .unwrap_or_default()
        .join("applications")
        .join(DESKTOP_FILE_NAME);
    let exec_bin = resolve_app_exec_path();

    let handler_output = clean_external_command("xdg-mime")
        .args(["query", "default", "x-scheme-handler/unverum"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    let registered = desktop_path.is_file() && handler_output.contains(DESKTOP_FILE_NAME);

    ProtocolStatus {
        registered,
        desktop_file_path: desktop_path.to_string_lossy().to_string(),
        exec_command: format!("\"{}\" %u", exec_bin),
        handler_output,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::GameSource;

    #[test]
    fn collects_forced_mod_args_without_duplicates() {
        let game = InstalledGame {
            id: "gbvsr".into(),
            definition_id: Some("gbvsr".into()),
            name: "Granblue Fantasy Versus: Rising".into(),
            short_name: "GBVSR".into(),
            engine: "UE4".into(),
            install_dir: "/tmp/gbvsr".into(),
            paks_dir: "/tmp/gbvsr/RED/Content/Paks".into(),
            mods_deploy_dir: "/tmp/gbvsr/RED/Content/Paks/~mods".into(),
            content_dir: "/tmp/gbvsr/RED/Content".into(),
            binaries_dir: None,
            executable_path: None,
            steam_app_id: Some("2157560".into()),
            gamebanana_id: Some(19552),
            source: GameSource::Steam,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: vec!["-fileopenlog".into()],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: "-FILEOPENLOG -dx11".into(),
            uses_sig: true,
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

        let args = collect_forced_mod_args(&game);
        assert_eq!(args, vec!["-fileopenlog", "-dx11"]);
        let line = build_steam_launch_options_line(&args, Some("dwmapi=n,b"), false, false, &[]);
        assert_eq!(line, "WINEDLLOVERRIDES=\"dwmapi=n,b\" %command% -fileopenlog -dx11");
    }

    #[test]
    fn detects_hook_dlls_in_binaries_dir() {
        let tmp = std::env::temp_dir().join(format!("unverum-dll-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("dwmapi.dll"), b"DLL").unwrap();
        fs::write(tmp.join("xapofx1_5.dll"), b"DLL").unwrap();
        fs::write(tmp.join("unrelated.dll"), b"DLL").unwrap();

        let game = InstalledGame {
            id: "ggst".into(),
            definition_id: Some("ggst".into()),
            name: "Guilty Gear -Strive-".into(),
            short_name: "GG Strive".into(),
            engine: "UE4".into(),
            install_dir: tmp.to_string_lossy().into(),
            paks_dir: tmp.to_string_lossy().into(),
            mods_deploy_dir: tmp.to_string_lossy().into(),
            content_dir: tmp.to_string_lossy().into(),
            binaries_dir: Some(tmp.to_string_lossy().into()),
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

        let (detected, merged, env_val) = collect_effective_dll_overrides(&game);
        assert_eq!(detected, vec!["dwmapi", "xapofx1_5"]);
        assert_eq!(merged, vec!["dwmapi", "xapofx1_5"]);
        assert_eq!(env_val.as_deref(), Some("dwmapi=n,b;xapofx1_5=n,b"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn forces_fileopenlog_in_gbvsr_modded_launch_plan() {
        let game = InstalledGame {
            id: "gbvsr".into(),
            definition_id: Some("gbvsr".into()),
            name: "Granblue Fantasy Versus: Rising".into(),
            short_name: "GBVSR".into(),
            engine: "UE4".into(),
            install_dir: "/tmp/nonexistent-gbvsr".into(),
            paks_dir: "/tmp/nonexistent-gbvsr/RED/Content/Paks".into(),
            mods_deploy_dir: "/tmp/nonexistent-gbvsr/RED/Content/Paks/~mods".into(),
            content_dir: "/tmp/nonexistent-gbvsr/RED/Content".into(),
            binaries_dir: None,
            executable_path: None,
            steam_app_id: Some("2157560".into()),
            gamebanana_id: Some(19552),
            source: GameSource::Steam,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: vec!["-fileopenlog".into()],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: true,
            has_eac: false,
            proton_launch_hint: Some("%command% -fileopenlog".into()),
            notes: None,
            last_deployed_at: None,
            proton_override: None,
            use_gamemode: false,
            use_mangohud: false,
            extra_env: String::new(),
        };

        let plan = compute_modded_launch_plan(&game);
        assert_eq!(plan.effective_mode, "steam-applaunch");
        assert_eq!(plan.forced_args, vec!["-fileopenlog"]);
        assert_eq!(plan.command_preview, "steam -applaunch 2157560 -fileopenlog");
        assert_eq!(plan.steam_launch_options_line, "%command% -fileopenlog");
    }

    #[test]
    fn ggst_launches_cleanly_via_steam_without_fileopenlog() {
        let game = InstalledGame {
            id: "ggst".into(),
            definition_id: Some("ggst".into()),
            name: "Guilty Gear -Strive-".into(),
            short_name: "GG Strive".into(),
            engine: "UE4".into(),
            install_dir: "/tmp/nonexistent-ggst".into(),
            paks_dir: "/tmp/nonexistent-ggst/RED/Content/Paks".into(),
            mods_deploy_dir: "/tmp/nonexistent-ggst/RED/Content/Paks/~mods".into(),
            content_dir: "/tmp/nonexistent-ggst/RED/Content".into(),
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

        let plan = compute_modded_launch_plan(&game);
        assert_eq!(plan.effective_mode, "steam-applaunch");
        assert!(plan.forced_args.is_empty());
        assert_eq!(plan.command_preview, "steam steam://rungameid/1384160");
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

        // First sync inserts LaunchOptions after nested "cloud" block inside Software/Valve/Steam/apps
        let once = update_localconfig_launch_options(sample, "1384160", &forced, &dlls).unwrap();
        assert!(check_localconfig_synced_in_text(&once, "1384160", &forced, &dlls));
        assert!(once.contains("\"last_sync_state\"\t\t\"synchronized\""));
        assert!(!once.contains("\"unrelated\"\t\t\"1\"\n\t\t\t\"LaunchOptions\""));

        // Second sync must be idempotent and not corrupt escaped quotes
        let twice = update_localconfig_launch_options(&once, "1384160", &forced, &dlls).unwrap();
        assert_eq!(once, twice);
        assert!(check_localconfig_synced_in_text(&twice, "1384160", &forced, &dlls));
    }

    #[test]
    fn clean_external_command_scrubs_appimage_env_vars() {
        let cmd = clean_external_command("sh");
        let envs: Vec<_> = cmd.get_envs().collect();
        assert!(envs
            .iter()
            .any(|(k, v)| k == &OsStr::new("APPIMAGE") && v.is_none()));
        assert!(envs
            .iter()
            .any(|(k, v)| k == &OsStr::new("GTK_PATH") && v.is_none()));
    }

    #[test]
    fn find_in_path_locates_standard_unix_shell() {
        assert!(find_in_path("sh").is_some());
        assert!(find_in_path("definitely-not-a-real-binary-xyz123").is_none());
    }

    #[test]
    fn desktop_entry_matches_gtk_app_id_and_icon_path() {
        let entry = build_desktop_entry(
            "/opt/Universal Will Launcher.AppImage",
            Path::new("/home/u/.local/share/icons/hicolor/256x256/apps/app.unverum.linux.png"),
        );
        assert!(entry.contains("Name=Universal Will Launcher\n"));
        assert!(entry.contains("StartupWMClass=app.unverum.linux\n"));
        assert!(entry.contains("Icon=/home/u/.local/share/icons/hicolor/256x256/apps/app.unverum.linux.png\n"));
        assert!(entry.contains("Exec=\"/opt/Universal Will Launcher.AppImage\" %u\n"));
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
        // PROTON_VERSION=1 must NOT falsely satisfy `version` DLL override!
        assert!(!check_localconfig_synced_in_text(
            sample,
            "2157560",
            &["-fileopenlog".into()],
            &["version".into()]
        ));

        let merged = update_localconfig_launch_options(
            sample,
            "2157560",
            &["-fileopenlog".into()],
            &["dwmapi".into()],
        )
        .unwrap();
        assert!(merged.contains("gamemoderun"));
        assert!(merged.contains("dsound=n,b;dwmapi=n,b"));
        assert!(merged.contains("-dx11 -fileopenlog"));
        assert!(check_localconfig_synced_in_text(
            &merged,
            "2157560",
            &["-fileopenlog".into()],
            &["dsound".into(), "dwmapi".into()]
        ));
        // Second sync is idempotent
        let merged_twice = update_localconfig_launch_options(
            &merged,
            "2157560",
            &["-fileopenlog".into()],
            &["dwmapi".into()],
        )
        .unwrap();
        assert_eq!(merged, merged_twice);

        // Escaping backslashes before quotes round-trips cleanly
        let raw = r#"FOO="C:\Games\Test" %command%"#;
        assert_eq!(unescape_vdf_string(&escape_vdf_string(raw)), raw);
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
        assert_eq!(parse_compat_tool_mapping(vdf, "0").as_deref(), Some("proton-cachyos-slr"));
        assert_eq!(
            parse_compat_tool_mapping(vdf, "1384160").as_deref(),
            Some("DW-Proton Latest")
        );
        assert_eq!(parse_compat_tool_mapping(vdf, "999999"), None);
    }

    #[test]
    fn resolve_target_executable_prefers_standard_dbfz_binary_for_vanilla() {
        let tmp = std::env::temp_dir().join(format!("unverum-dbfz-exe-{}", uuid::Uuid::new_v4()));
        let bin_dir = tmp.join("RED/Binaries/Win64");
        fs::create_dir_all(&bin_dir).unwrap();
        let std_exe = tmp.join("DBFighterZ.exe");
        let eac_nop = bin_dir.join("RED-Win64-Shipping-eac-nop-loaded.exe");
        fs::write(&std_exe, b"STD").unwrap();
        fs::write(&eac_nop, b"NOP").unwrap();

        let game = InstalledGame {
            id: "dbfz".into(),
            definition_id: Some("dbfz".into()),
            name: "DRAGON BALL FighterZ".into(),
            short_name: "DBFZ".into(),
            engine: "UE4".into(),
            install_dir: tmp.to_string_lossy().into(),
            paks_dir: tmp.join("RED/Content/Paks").to_string_lossy().into(),
            mods_deploy_dir: tmp.join("RED/Content/Paks/~mods").to_string_lossy().into(),
            content_dir: tmp.join("RED/Content").to_string_lossy().into(),
            binaries_dir: Some(bin_dir.to_string_lossy().into()),
            executable_path: Some(std_exe.to_string_lossy().into()),
            steam_app_id: Some("678950".into()),
            gamebanana_id: Some(6246),
            source: GameSource::Steam,
            launch_mode: LaunchMode::DirectProton,
            force_mod_launch_options: true,
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: false,
            has_eac: true,
            proton_launch_hint: None,
            notes: None,
            last_deployed_at: None,
            proton_override: None,
            use_gamemode: false,
            use_mangohud: false,
            extra_env: String::new(),
        };

        assert_eq!(resolve_target_executable(&game, false, true), Some(std_exe));
        assert_eq!(resolve_target_executable(&game, true, true), Some(eac_nop));
        let _ = fs::remove_dir_all(&tmp);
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
    fn parse_extra_env_and_steam_launch_options_support_wrappers_and_quotes() {
        let env = parse_extra_env("PROTON_ENABLE_NVAPI=1 DXVK_HUD=\"fps,devinfo\" BAD_TOKEN MANGOHUD_CONFIG='font_size=24'");
        assert_eq!(
            env,
            vec![
                ("PROTON_ENABLE_NVAPI".into(), "1".into()),
                ("DXVK_HUD".into(), "fps,devinfo".into()),
                ("MANGOHUD_CONFIG".into(), "font_size=24".into()),
            ]
        );

        let line = build_steam_launch_options_line(
            &["-fileopenlog".into()],
            Some("dwmapi=n,b"),
            true,
            true,
            &env,
        );
        assert_eq!(
            line,
            "PROTON_ENABLE_NVAPI=1 DXVK_HUD=fps,devinfo MANGOHUD_CONFIG=font_size=24 WINEDLLOVERRIDES=\"dwmapi=n,b\" gamemoderun mangohud %command% -fileopenlog"
        );

        let merged = merge_steam_launch_options_with_opts(
            "%command% -dx11",
            &["-fileopenlog".into()],
            &["dwmapi".into()],
            true,
            false,
            &[("PROTON_ENABLE_NVAPI".into(), "1".into())],
        );
        assert!(merged.contains("PROTON_ENABLE_NVAPI=1"));
        assert!(merged.contains("WINEDLLOVERRIDES=\"dwmapi=n,b\""));
        assert!(merged.contains("gamemoderun %command%"));
        assert!(merged.contains("-dx11 -fileopenlog"));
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
    fn fix_paks_mods_casing_merges_into_lowercase_tilde_mods() {
        let tmp = std::env::temp_dir().join(format!("unverum-casefix-{}", uuid::Uuid::new_v4()));
        let paks = tmp.join("Content/Paks");
        fs::create_dir_all(paks.join("~Mods/Sub")).unwrap();
        fs::write(paks.join("~Mods/Sub/Skin_9_P.pak"), b"PAK").unwrap();

        let game = InstalledGame {
            id: "ggst".into(),
            definition_id: Some("ggst".into()),
            name: "GGST".into(),
            short_name: "GGST".into(),
            engine: "UE4".into(),
            install_dir: tmp.to_string_lossy().into(),
            paks_dir: paks.to_string_lossy().into(),
            mods_deploy_dir: paks.join("~mods").to_string_lossy().into(),
            content_dir: tmp.join("Content").to_string_lossy().into(),
            binaries_dir: None,
            executable_path: None,
            steam_app_id: None,
            gamebanana_id: None,
            source: GameSource::CustomDirectory,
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

        let msg = fix_paks_mods_casing(&game).unwrap();
        assert!(msg.contains("~Mods"));
        assert!(!paks.join("~Mods").exists());
        assert!(paks.join("~mods/Sub/Skin_9_P.pak").is_file());
        let _ = fs::remove_dir_all(&tmp);
    }
}
