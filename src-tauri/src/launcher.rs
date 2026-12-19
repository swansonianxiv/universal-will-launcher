use crate::games::{
    eac_bypass_executables, find_definition_by_id, preferred_direct_proton_exe,
};
use crate::host_env::{clean_external_command, find_in_path};
use crate::models::{
    DeployMode, GameHealthStatus, InstalledGame, LaunchMode, ModItem, ModdedLaunchPlan,
};
use crate::mods::{
    clean_deployed_mods, count_deployed_paks, deploy_mods, find_default_sig, is_deploy_up_to_date,
    is_ue4ss_installed_in,
};
use crate::steam::{
    build_steam_launch_options_line, check_localconfig_synced, find_steam_cli_for_game,
    find_steam_localconfigs, find_steam_sniper_entry_point, format_env_assignment,
    resolve_proton_for_game, sync_localconfigs_at, DetectedProton, LaunchOptionsSpec,
};
use crate::storage::app_data_dir;
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use walkdir::WalkDir;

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
pub fn collect_effective_dll_overrides(
    game: &InstalledGame,
) -> (Vec<String>, Vec<String>, Option<String>) {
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

fn resolve_target_executable(
    game: &InstalledGame,
    modded: bool,
    for_direct_proton: bool,
) -> Option<PathBuf> {
    if let Some(ref bin) = game.binaries_dir {
        let bin_path = Path::new(bin);
        if modded {
            if let Some((_, bypass_exe)) = eac_bypass_executables(game.definition_id.as_deref()) {
                let candidate = bin_path.join(bypass_exe);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        if for_direct_proton {
            if let Some(preferred) = preferred_direct_proton_exe(game.definition_id.as_deref()) {
                let shipping = bin_path.join(preferred);
                if shipping.is_file() {
                    return Some(shipping);
                }
            }
        }
    }
    if !modded {
        if let Some((source_exe, bypass_exe)) = eac_bypass_executables(game.definition_id.as_deref())
        {
            let saved_is_bypass = game.executable_path.as_deref().is_some_and(|p| {
                let lower_p = p.to_ascii_lowercase();
                let lower_bypass = bypass_exe.to_ascii_lowercase();
                lower_p == lower_bypass
                    || lower_p.ends_with(&format!("/{}", lower_bypass))
                    || lower_p.ends_with(&format!("\\{}", lower_bypass))
            });
            if saved_is_bypass {
                let install_dir = Path::new(&game.install_dir);
                if let Some(def) = game.definition_id.as_deref().and_then(find_definition_by_id) {
                    for exe_name in &def.executable_names {
                        let is_bypass = Path::new(exe_name)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.eq_ignore_ascii_case(bypass_exe));
                        if !is_bypass {
                            let candidate = install_dir.join(exe_name);
                            if candidate.is_file() {
                                return Some(candidate);
                            }
                        }
                    }
                }
                if let Some(ref bin) = game.binaries_dir {
                    let source_candidate = Path::new(bin).join(source_exe);
                    if source_candidate.is_file() {
                        return Some(source_candidate);
                    }
                }
            }
        }
    }
    game.executable_path.as_ref().map(PathBuf::from)
}

fn format_launch_prefix(
    game: &InstalledGame,
    wine_dll_env: Option<&str>,
    extra_env_pairs: &[(String, String)],
) -> String {
    let mut prefix_parts: Vec<String> = extra_env_pairs
        .iter()
        .map(|(k, v)| format_env_assignment(k, v))
        .collect();
    if let Some(e) = wine_dll_env {
        prefix_parts.push(format!("WINEDLLOVERRIDES=\"{}\"", e));
    }
    if game.use_gamemode {
        prefix_parts.push("gamemoderun".into());
    }
    if game.use_mangohud {
        prefix_parts.push("mangohud".into());
    }
    if prefix_parts.is_empty() {
        String::new()
    } else {
        format!("{} ", prefix_parts.join(" "))
    }
}

/// Shared Direct Proton preview formatter used by both explicit `DirectProton` and `Auto` modes
/// so preview and execution never drift on gamemode, MangoHud, or extra env vars.
fn format_direct_proton_preview(
    game: &InstalledGame,
    proton_name: &str,
    forced_args: &[String],
    wine_dll_env: Option<&str>,
    extra_env_pairs: &[(String, String)],
) -> String {
    let exe_str = resolve_target_executable(game, true, true)
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_else(|| "game.exe".into());

    let env_prefix = format_launch_prefix(game, wine_dll_env, extra_env_pairs);
    let args_suffix = if forced_args.is_empty() {
        String::new()
    } else {
        format!(" {}", forced_args.join(" "))
    };
    format!("{}[{}] run {}{}", env_prefix, proton_name, exe_str, args_suffix)
}

/// Shared Custom Command preview formatter used by both explicit `CustomCommand` and `Auto` modes
/// so preview and execution never drift on gamemode, MangoHud, extra env vars, or forced args.
fn format_custom_command_preview(
    game: &InstalledGame,
    cmd: &str,
    forced_args: &[String],
    wine_dll_env: Option<&str>,
    extra_env_pairs: &[(String, String)],
) -> String {
    let env_prefix = format_launch_prefix(game, wine_dll_env, extra_env_pairs);
    let mut full_cmd = cmd.to_string();
    for a in forced_args {
        if !full_cmd.contains(a) {
            full_cmd.push(' ');
            full_cmd.push_str(a);
        }
    }
    format!("{}{}", env_prefix, full_cmd)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResolvedMode {
    CustomCommand,
    DirectProton,
    SteamApplaunch,
    Native,
}

impl ResolvedMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::CustomCommand => "custom-command",
            Self::DirectProton => "direct-proton",
            Self::SteamApplaunch => "steam-applaunch",
            Self::Native => "native",
        }
    }
}

struct ResolvedLaunch {
    mode: ResolvedMode,
    plan: ModdedLaunchPlan,
    proton: Option<DetectedProton>,
    extra_env_pairs: Vec<(String, String)>,
}

/// Pure launch-plan computation parameterized by already-discovered Proton and Steam sync state
/// so planning decisions are 100% deterministic and testable in-process.
fn build_resolved_launch(
    game: &InstalledGame,
    proton: Option<DetectedProton>,
    steam_localconfig_synced: bool,
) -> ResolvedLaunch {
    let forced_args = collect_forced_mod_args(game);
    let (detected_hook_dlls, effective_dll_overrides, wine_dll_overrides_env) =
        collect_effective_dll_overrides(game);
    let extra_env_pairs = parse_extra_env(&game.extra_env);
    let opts_spec = LaunchOptionsSpec {
        forced_args: &forced_args,
        effective_dlls: &effective_dll_overrides,
        use_gamemode: game.use_gamemode,
        use_mangohud: game.use_mangohud,
        extra_env: &extra_env_pairs,
    };
    let steam_launch_options_line = build_steam_launch_options_line(&opts_spec);

    let has_eac_bypass_bin = eac_bypass_executables(game.definition_id.as_deref())
        .and_then(|(_, bypass_exe)| {
            game.binaries_dir
                .as_ref()
                .map(|b| Path::new(b).join(bypass_exe).is_file())
        })
        .unwrap_or(false);

    let can_direct_proton = proton
        .as_ref()
        .map(|p| p.compat_data.is_some())
        .unwrap_or(false)
        && resolve_target_executable(game, true, true)
            .map(|e| e.is_file())
            .unwrap_or(false);

    let (mode, command_preview, reason) = match game.launch_mode {
        LaunchMode::CustomCommand => {
            let cmd = game
                .custom_launch_command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("<not configured>");
            let preview = format_custom_command_preview(
                game,
                cmd,
                &forced_args,
                wine_dll_overrides_env.as_deref(),
                &extra_env_pairs,
            );
            (
                ResolvedMode::CustomCommand,
                preview,
                "Using user custom launch command with forced mod environment.".to_string(),
            )
        }
        LaunchMode::DirectProton => {
            let p_name = proton
                .as_ref()
                .map(|p| p.name.as_str())
                .unwrap_or("Proton (not found)");
            (
                ResolvedMode::DirectProton,
                format_direct_proton_preview(
                    game,
                    p_name,
                    &forced_args,
                    wine_dll_overrides_env.as_deref(),
                    &extra_env_pairs,
                ),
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
            (ResolvedMode::SteamApplaunch, preview, reason)
        }
        LaunchMode::Auto => {
            if let Some(custom) = game
                .custom_launch_command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let preview = format_custom_command_preview(
                    game,
                    custom,
                    &forced_args,
                    wine_dll_overrides_env.as_deref(),
                    &extra_env_pairs,
                );
                (
                    ResolvedMode::CustomCommand,
                    preview,
                    "Custom launch command configured.".to_string(),
                )
            } else {
                let needs_direct_for_dlls =
                    !effective_dll_overrides.is_empty() && !steam_localconfig_synced;
                if (has_eac_bypass_bin || needs_direct_for_dlls) && can_direct_proton {
                    let p_name = proton.as_ref().map(|p| p.name.as_str()).unwrap_or("Proton");
                    let reason = if has_eac_bypass_bin {
                        "Auto-selected Direct Proton to run DBFZ's offline EAC-bypass executable with forced flags."
                    } else {
                        "Auto-selected Direct Proton because mod hook DLLs were detected in Binaries/Win64 and Steam Launch Options are not synced yet."
                    };
                    (
                        ResolvedMode::DirectProton,
                        format_direct_proton_preview(
                            game,
                            p_name,
                            &forced_args,
                            wine_dll_overrides_env.as_deref(),
                            &extra_env_pairs,
                        ),
                        reason.to_string(),
                    )
                } else if let Some(ref aid) = game.steam_app_id {
                    if forced_args.is_empty() || steam_localconfig_synced {
                        let reason = if forced_args.is_empty() && effective_dll_overrides.is_empty()
                        {
                            "Launching cleanly through Steam with your configured Proton runtime."
                        } else {
                            "Steam Launch Options are synced — launching cleanly through Steam's Proton runtime."
                        };
                        (
                            ResolvedMode::SteamApplaunch,
                            format!("steam steam://rungameid/{}", aid),
                            reason.to_string(),
                        )
                    } else {
                        (
                            ResolvedMode::SteamApplaunch,
                            format!("steam -applaunch {} {}", aid, forced_args.join(" ")),
                            "Forcing required mod flags automatically via `steam -applaunch`."
                                .to_string(),
                        )
                    }
                } else {
                    (
                        ResolvedMode::Native,
                        game.executable_path
                            .clone()
                            .unwrap_or_else(|| "Set Custom Launch Command".into()),
                        "Non-Steam game — configure a Custom Launch Command if it requires Wine/Proton.".to_string(),
                    )
                }
            }
        }
    };

    let plan = ModdedLaunchPlan {
        game_id: game.id.clone(),
        effective_mode: mode.as_str().to_string(),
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
    };

    ResolvedLaunch {
        mode,
        plan,
        proton,
        extra_env_pairs,
    }
}

fn resolve_launch_from_host(game: &InstalledGame) -> ResolvedLaunch {
    let forced_args = collect_forced_mod_args(game);
    let (_, effective_dll_overrides, _) = collect_effective_dll_overrides(game);
    let extra_env_pairs = parse_extra_env(&game.extra_env);
    let spec = LaunchOptionsSpec {
        forced_args: &forced_args,
        effective_dlls: &effective_dll_overrides,
        use_gamemode: game.use_gamemode,
        use_mangohud: game.use_mangohud,
        extra_env: &extra_env_pairs,
    };
    let proton = resolve_proton_for_game(
        game.steam_app_id.as_deref(),
        game.proton_override.as_deref(),
    );
    let synced = check_localconfig_synced(game.steam_app_id.as_deref(), &spec);
    build_resolved_launch(game, proton, synced)
}

/// Compute the exact effective modded launch plan for UI preview and execution.
pub fn compute_modded_launch_plan(game: &InstalledGame) -> ModdedLaunchPlan {
    resolve_launch_from_host(game).plan
}

/// Sync the game's forced modded LaunchOptions directly into Steam's `localconfig.vdf`
/// (creating a `.unverum.bak` backup first and writing atomically via a temp file).
pub fn sync_steam_launch_options(game: &InstalledGame) -> Result<String, String> {
    let app_id = game
        .steam_app_id
        .as_deref()
        .ok_or_else(|| "This game does not have a Steam AppID.".to_string())?;
    let resolved = resolve_launch_from_host(game);
    let configs = find_steam_localconfigs();
    let spec = LaunchOptionsSpec {
        forced_args: &resolved.plan.forced_args,
        effective_dlls: &resolved.plan.effective_dll_overrides,
        use_gamemode: game.use_gamemode,
        use_mangohud: game.use_mangohud,
        extra_env: &resolved.extra_env_pairs,
    };
    let updated_count = sync_localconfigs_at(&configs, app_id, &spec)?;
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

    let default_sig_name = if paks_exists {
        find_default_sig(paks_path)
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
    } else {
        None
    };

    let deployed_mod_count = count_deployed_paks(mods_deploy_path);

    let mut ue4ss_installed = false;
    let mut asi_loader_installed = false;
    let mut dbfz_eac_bypass_ready = false;

    if let Some(ref bin) = game.binaries_dir {
        let bin_path = Path::new(bin);
        ue4ss_installed = is_ue4ss_installed_in(bin_path);
        asi_loader_installed = bin_path.join("dsound.dll").is_file()
            || bin_path.join("dinput8.dll").is_file()
            || bin_path.join("plugins").is_dir();
        dbfz_eac_bypass_ready = eac_bypass_executables(game.definition_id.as_deref())
            .map(|(_, bypass_exe)| bin_path.join(bypass_exe).is_file())
            .unwrap_or(false);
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
    if game.has_eac
        && eac_bypass_executables(game.definition_id.as_deref()).is_some()
        && !dbfz_eac_bypass_ready
    {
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
        deploy_up_to_date: is_deploy_up_to_date(game, mods, deploy_mode),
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
                        fs::create_dir_all(parent).map_err(|e| {
                            format!("Failed creating dir {}: {}", parent.display(), e)
                        })?;
                    }
                    if fs::rename(item.path(), &dst).is_err() {
                        fs::copy(item.path(), &dst).map_err(|e| {
                            format!("Failed copying {}: {}", item.path().display(), e)
                        })?;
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

/// Create the game's offline EAC-bypass executable (e.g. DBFZ's `RED-Win64-Shipping-eac-nop-loaded.exe`).
pub fn prepare_dbfz_eac_bypass(game: &InstalledGame) -> Result<String, String> {
    let (src_name, dst_name) = eac_bypass_executables(game.definition_id.as_deref())
        .unwrap_or(("RED-Win64-Shipping.exe", "RED-Win64-Shipping-eac-nop-loaded.exe"));
    let bin_dir = game
        .binaries_dir
        .as_ref()
        .ok_or_else(|| "Binaries/Win64 folder not found for this game.".to_string())?;
    let bin_path = Path::new(bin_dir);
    let orig = bin_path.join(src_name);
    let target = bin_path.join(dst_name);
    if !orig.is_file() {
        return Err(format!("Could not find {}", orig.display()));
    }
    fs::copy(&orig, &target).map_err(|e| format!("Failed copying EAC-bypass binary: {}", e))?;
    Ok(format!("Created {}", target.display()))
}

#[derive(Debug, Clone)]
struct SpawnSpec {
    program: PathBuf,
    args: Vec<OsString>,
    envs: Vec<(String, OsString)>,
    cwd: Option<PathBuf>,
    check_early_exit: bool,
    label: String,
}

trait ProcessRunner {
    fn spawn(&self, spec: &SpawnSpec) -> Result<(), String>;
}

struct OsProcessRunner;

impl ProcessRunner for OsProcessRunner {
    fn spawn(&self, spec: &SpawnSpec) -> Result<(), String> {
        let mut cmd = clean_external_command(&spec.program);
        cmd.args(&spec.args);
        if let Some(ref dir) = spec.cwd {
            cmd.current_dir(dir);
        }
        for (k, v) in &spec.envs {
            cmd.env(k, v);
        }

        let log_path = if spec.check_early_exit {
            let p = app_data_dir().join("last_launch.log");
            let stderr_cfg = fs::File::create(&p)
                .map(Stdio::from)
                .unwrap_or_else(|_| Stdio::null());
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(stderr_cfg);
            Some(p)
        } else {
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            None
        };

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed launching {}: {}", spec.label, e))?;

        if let Some(log_path) = log_path {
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
        }
        Ok(())
    }
}

struct HostTools {
    steam_cli: Option<(PathBuf, Vec<&'static str>)>,
    sniper_entry: Option<PathBuf>,
    umu_run: Option<PathBuf>,
    gamemoderun: Option<PathBuf>,
    mangohud: Option<PathBuf>,
}

fn discover_host_tools(game: &InstalledGame, proton: Option<&DetectedProton>) -> HostTools {
    let sniper_entry = proton.and_then(|p| find_steam_sniper_entry_point(&p.steam_root));
    let umu_run = if sniper_entry.is_none() {
        find_in_path("umu-run")
    } else {
        None
    };
    HostTools {
        steam_cli: find_steam_cli_for_game(game),
        sniper_entry,
        umu_run,
        gamemoderun: if game.use_gamemode {
            find_in_path("gamemoderun")
        } else {
            None
        },
        mangohud: if game.use_mangohud {
            find_in_path("mangohud")
        } else {
            None
        },
    }
}

fn build_steam_spawn_spec(
    steam_cli: Option<&(PathBuf, Vec<&'static str>)>,
    app_id: &str,
    args: &[String],
    localconfig_synced: bool,
) -> (SpawnSpec, String) {
    let pass_cli_args = !args.is_empty() && !localconfig_synced;
    if let Some((bin, prefix_args)) = steam_cli {
        let mut cmd_args: Vec<OsString> = prefix_args.iter().map(OsString::from).collect();
        if pass_cli_args {
            cmd_args.push("-applaunch".into());
            cmd_args.push(app_id.into());
            for a in args {
                cmd_args.push(a.into());
            }
        } else {
            // Using steam://rungameid/<id> with no trailing args avoids Valve's hidden
            // "Allow game launch with optional parameters?" modal dialog.
            cmd_args.push(format!("steam://rungameid/{}", app_id).into());
        }
        let detail = if pass_cli_args {
            format!("Steam -applaunch {} with forced args: {}", app_id, args.join(" "))
        } else {
            format!("Steam (App {})", app_id)
        };
        return (
            SpawnSpec {
                program: bin.clone(),
                args: cmd_args,
                envs: Vec::new(),
                cwd: None,
                check_early_exit: false,
                label: format!("Steam ({})", bin.display()),
            },
            detail,
        );
    }

    let uri = if !pass_cli_args {
        format!("steam://rungameid/{}", app_id)
    } else {
        let joined = args.join(" ");
        format!("steam://run/{}//{}", app_id, urlencoding::encode(&joined))
    };
    (
        SpawnSpec {
            program: PathBuf::from("xdg-open"),
            args: vec![uri.clone().into()],
            envs: Vec::new(),
            cwd: None,
            check_early_exit: false,
            label: format!("Steam URI '{}'", uri),
        },
        uri,
    )
}

fn wrap_with_tools(
    tools: &HostTools,
    base_prog: PathBuf,
    base_args: Vec<OsString>,
) -> (PathBuf, Vec<OsString>) {
    let mut prefixes = Vec::new();
    if let Some(ref gm) = tools.gamemoderun {
        prefixes.push(gm.clone());
    }
    if let Some(ref mh) = tools.mangohud {
        prefixes.push(mh.clone());
    }

    if let Some(first) = prefixes.first() {
        let mut full_args: Vec<OsString> = prefixes
            .iter()
            .skip(1)
            .map(|p| p.as_os_str().to_os_string())
            .collect();
        full_args.push(base_prog.as_os_str().to_os_string());
        full_args.extend(base_args);
        (first.clone(), full_args)
    } else {
        (base_prog, base_args)
    }
}

fn build_direct_proton_spawn_spec(
    game: &InstalledGame,
    proton: &DetectedProton,
    tools: &HostTools,
    forced_args: &[String],
    wine_dll_env: Option<&str>,
    extra_env_pairs: &[(String, String)],
    modded: bool,
) -> Result<(SpawnSpec, String), String> {
    let exe = resolve_target_executable(game, modded, true)
        .filter(|p| p.is_file())
        .ok_or_else(|| "Could not find game .exe for Direct Proton launch.".to_string())?;
    let compat_data = proton.compat_data.as_ref().ok_or_else(|| {
        "Steam compatdata prefix not found for this game. Launch the game once via Steam first to create its Proton prefix.".to_string()
    })?;

    let (base_prog, mut base_args, runtime_label): (PathBuf, Vec<OsString>, String) =
        if let Some(ref sniper_entry) = tools.sniper_entry {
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
        } else if let Some(ref umu_bin) = tools.umu_run {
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

    let (program, args) = wrap_with_tools(tools, base_prog, base_args);

    let mut envs: Vec<(String, OsString)> = Vec::new();
    if tools.sniper_entry.is_none() && tools.umu_run.is_some() {
        if let Some(proton_dir) = proton.proton_bin.parent() {
            envs.push(("PROTONPATH".into(), proton_dir.as_os_str().to_os_string()));
        }
        envs.push((
            "WINEPREFIX".into(),
            compat_data.join("pfx").as_os_str().to_os_string(),
        ));
        if let Some(ref aid) = game.steam_app_id {
            envs.push(("GAMEID".into(), format!("umu-{}", aid).into()));
        }
    }
    envs.push((
        "STEAM_COMPAT_DATA_PATH".into(),
        compat_data.as_os_str().to_os_string(),
    ));
    envs.push((
        "STEAM_COMPAT_CLIENT_INSTALL_PATH".into(),
        proton.steam_root.as_os_str().to_os_string(),
    ));
    if let Some(ref aid) = game.steam_app_id {
        envs.push(("STEAM_COMPAT_APP_ID".into(), aid.into()));
        envs.push(("SteamAppId".into(), aid.into()));
        envs.push(("SteamGameId".into(), aid.into()));
    }
    for (k, v) in extra_env_pairs {
        envs.push((k.clone(), v.into()));
    }
    if let Some(dlls) = wine_dll_env {
        envs.push(("WINEDLLOVERRIDES".into(), dlls.into()));
    }

    let detail = format!(
        "{} ({}{})",
        runtime_label,
        exe.file_name().unwrap_or_default().to_string_lossy(),
        if forced_args.is_empty() {
            String::new()
        } else {
            format!(" {}", forced_args.join(" "))
        }
    );

    Ok((
        SpawnSpec {
            program,
            args,
            envs,
            cwd: exe.parent().map(Path::to_path_buf),
            check_early_exit: true,
            label: runtime_label,
        },
        detail,
    ))
}

fn execute_resolved_launch(
    game: &InstalledGame,
    resolved: &ResolvedLaunch,
    tools: &HostTools,
    modded: bool,
    hook_note: &str,
    runner: &dyn ProcessRunner,
) -> Result<String, String> {
    if !modded
        && !matches!(
            game.launch_mode,
            LaunchMode::DirectProton | LaunchMode::CustomCommand
        )
    {
        if let Some(ref aid) = game.steam_app_id {
            let (spec, detail) = build_steam_spawn_spec(tools.steam_cli.as_ref(), aid, &[], false);
            runner.spawn(&spec)?;
            return Ok(format!(
                "Launched {} (Vanilla) via {}.{}",
                game.name, detail, hook_note
            ));
        }
    }

    match resolved.mode {
        ResolvedMode::CustomCommand => {
            let raw_cmd = game
                .custom_launch_command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Custom launch command is empty. Set one in Settings.".to_string())?;
            let mut full_cmd = raw_cmd.to_string();
            if modded {
                for a in &resolved.plan.forced_args {
                    if !full_cmd.contains(a) {
                        full_cmd.push(' ');
                        full_cmd.push_str(a);
                    }
                }
            }
            let mut envs: Vec<(String, OsString)> = resolved
                .extra_env_pairs
                .iter()
                .map(|(k, v)| (k.clone(), v.into()))
                .collect();
            if modded {
                if let Some(ref dlls) = resolved.plan.wine_dll_overrides_env {
                    envs.push(("WINEDLLOVERRIDES".into(), dlls.into()));
                }
            }
            let (program, args) = wrap_with_tools(
                tools,
                PathBuf::from("sh"),
                vec!["-c".into(), full_cmd.into()],
            );
            runner.spawn(&SpawnSpec {
                program,
                args,
                envs,
                cwd: None,
                check_early_exit: false,
                label: "custom launch command".into(),
            })?;
            Ok(format!(
                "Launched {} ({}) via custom command.",
                game.name,
                if modded { "Modded" } else { "Vanilla" }
            ))
        }
        ResolvedMode::DirectProton => {
            let proton = resolved.proton.as_ref().ok_or_else(|| {
                "No Steam Proton installation found for Direct Proton launch. Switch Launch Mode to 'Steam -applaunch' or install Proton in Steam.".to_string()
            })?;
            let (spec, detail) = build_direct_proton_spawn_spec(
                game,
                proton,
                tools,
                if modded {
                    &resolved.plan.forced_args
                } else {
                    &[]
                },
                if modded {
                    resolved.plan.wine_dll_overrides_env.as_deref()
                } else {
                    None
                },
                &resolved.extra_env_pairs,
                modded,
            )?;
            runner.spawn(&spec)?;
            Ok(format!(
                "Launched {} ({}) via {}.{}",
                game.name,
                if modded { "Modded" } else { "Vanilla" },
                detail,
                hook_note
            ))
        }
        ResolvedMode::SteamApplaunch => {
            let aid = game
                .steam_app_id
                .as_deref()
                .ok_or_else(|| "Missing Steam AppID for Steam launch.".to_string())?;
            let (spec, detail) = build_steam_spawn_spec(
                tools.steam_cli.as_ref(),
                aid,
                &resolved.plan.forced_args,
                resolved.plan.steam_localconfig_synced,
            );
            runner.spawn(&spec)?;
            Ok(format!("Launched {} (Modded) via {}.", game.name, detail))
        }
        ResolvedMode::Native => {
            if let Some(ref exe) = game.executable_path {
                let exe_path = Path::new(exe);
                if exe_path.is_file() {
                    if exe.to_lowercase().ends_with(".exe") {
                        return Err(
                            "This is a non-Steam Windows .exe. Set a Custom Launch Command in Settings (e.g., `umu-run \"...\"` or `lutris lutris:rungame/...`).".to_string()
                        );
                    }
                    let args: Vec<OsString> = if modded {
                        resolved
                            .plan
                            .forced_args
                            .iter()
                            .map(OsString::from)
                            .collect()
                    } else {
                        Vec::new()
                    };
                    runner.spawn(&SpawnSpec {
                        program: exe_path.to_path_buf(),
                        args,
                        envs: Vec::new(),
                        cwd: None,
                        check_early_exit: false,
                        label: "executable".into(),
                    })?;
                    return Ok(format!("Launched {}", game.name));
                }
            }
            Err("No Steam AppID or Custom Launch Command configured for this game.".to_string())
        }
    }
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

    let resolved = resolve_launch_from_host(game);
    let tools = discover_host_tools(game, resolved.proton.as_ref());
    execute_resolved_launch(game, &resolved, &tools, modded, &hook_note, &OsProcessRunner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::GameSource;
    use crate::steam::merge_steam_launch_options;
    use std::cell::RefCell;

    struct FakeRunner {
        spawned: RefCell<Vec<SpawnSpec>>,
    }

    impl FakeRunner {
        fn new() -> Self {
            Self {
                spawned: RefCell::new(Vec::new()),
            }
        }
    }

    impl ProcessRunner for FakeRunner {
        fn spawn(&self, spec: &SpawnSpec) -> Result<(), String> {
            self.spawned.borrow_mut().push(spec.clone());
            Ok(())
        }
    }

    fn base_game(id: &str, app_id: Option<&str>) -> InstalledGame {
        InstalledGame {
            id: id.into(),
            definition_id: Some(id.into()),
            name: id.into(),
            short_name: id.into(),
            engine: "UE4".into(),
            install_dir: format!("/tmp/nonexistent-{}", id),
            paks_dir: format!("/tmp/nonexistent-{}/RED/Content/Paks", id),
            mods_deploy_dir: format!("/tmp/nonexistent-{}/RED/Content/Paks/~mods", id),
            content_dir: format!("/tmp/nonexistent-{}/RED/Content", id),
            binaries_dir: None,
            executable_path: None,
            steam_app_id: app_id.map(str::to_string),
            gamebanana_id: None,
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
        }
    }

    #[test]
    fn collects_forced_mod_args_without_duplicates() {
        let mut game = base_game("gbvsr", Some("2157560"));
        game.required_mod_args = vec!["-fileopenlog".into()];
        game.launch_args = "-FILEOPENLOG -dx11".into();

        let args = collect_forced_mod_args(&game);
        assert_eq!(args, vec!["-fileopenlog", "-dx11"]);
        let dlls = vec!["dwmapi".to_string()];
        let line = build_steam_launch_options_line(&LaunchOptionsSpec {
            forced_args: &args,
            effective_dlls: &dlls,
            ..Default::default()
        });
        assert_eq!(
            line,
            "WINEDLLOVERRIDES=\"dwmapi=n,b\" %command% -fileopenlog -dx11"
        );
    }

    #[test]
    fn detects_hook_dlls_in_binaries_dir() {
        let tmp = std::env::temp_dir().join(format!("unverum-dll-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("dwmapi.dll"), b"DLL").unwrap();
        fs::write(tmp.join("xapofx1_5.dll"), b"DLL").unwrap();
        fs::write(tmp.join("unrelated.dll"), b"DLL").unwrap();

        let mut game = base_game("ggst", Some("1384160"));
        game.binaries_dir = Some(tmp.to_string_lossy().into());
        game.required_mod_args = vec!["-fileopenlog".into()];

        let (detected, merged, env_val) = collect_effective_dll_overrides(&game);
        assert_eq!(detected, vec!["dwmapi", "xapofx1_5"]);
        assert_eq!(merged, vec!["dwmapi", "xapofx1_5"]);
        assert_eq!(env_val.as_deref(), Some("dwmapi=n,b;xapofx1_5=n,b"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn forces_fileopenlog_in_gbvsr_modded_launch_plan() {
        let mut game = base_game("gbvsr", Some("2157560"));
        game.required_mod_args = vec!["-fileopenlog".into()];

        let resolved = build_resolved_launch(&game, None, false);
        assert_eq!(resolved.plan.effective_mode, "steam-applaunch");
        assert_eq!(resolved.plan.forced_args, vec!["-fileopenlog"]);
        assert_eq!(
            resolved.plan.command_preview,
            "steam -applaunch 2157560 -fileopenlog"
        );
        assert_eq!(
            resolved.plan.steam_launch_options_line,
            "%command% -fileopenlog"
        );
    }

    #[test]
    fn ggst_launches_cleanly_via_steam_without_fileopenlog() {
        let game = base_game("ggst", Some("1384160"));
        let resolved = build_resolved_launch(&game, None, false);
        assert_eq!(resolved.plan.effective_mode, "steam-applaunch");
        assert!(resolved.plan.forced_args.is_empty());
        assert_eq!(resolved.plan.command_preview, "steam steam://rungameid/1384160");
    }

    #[test]
    fn auto_direct_proton_preview_and_spawn_both_include_gamemode_mangohud_and_extra_env() {
        let tmp = std::env::temp_dir().join(format!("unverum-auto-dp-{}", uuid::Uuid::new_v4()));
        let bin_dir = tmp.join("RED/Binaries/Win64");
        fs::create_dir_all(&bin_dir).unwrap();
        let exe = bin_dir.join("GGST-Win64-Shipping.exe");
        fs::write(&exe, b"EXE").unwrap();
        fs::write(bin_dir.join("dwmapi.dll"), b"DLL").unwrap();

        let mut game = base_game("ggst", Some("1384160"));
        game.binaries_dir = Some(bin_dir.to_string_lossy().into());
        game.executable_path = Some(exe.to_string_lossy().into());
        game.use_gamemode = true;
        game.use_mangohud = true;
        game.extra_env = "PROTON_ENABLE_NVAPI=1".into();

        let proton = DetectedProton {
            name: "GE-Proton9-25".into(),
            proton_bin: PathBuf::from("/opt/proton/proton"),
            steam_root: PathBuf::from("/steam"),
            compat_data: Some(PathBuf::from("/steam/compatdata/1384160")),
        };

        let resolved = build_resolved_launch(&game, Some(proton), false);
        assert_eq!(resolved.plan.effective_mode, "direct-proton");
        assert!(resolved.plan.command_preview.contains("PROTON_ENABLE_NVAPI=1"));
        assert!(resolved.plan.command_preview.contains("WINEDLLOVERRIDES=\"dwmapi=n,b\""));
        assert!(resolved.plan.command_preview.contains("gamemoderun"));
        assert!(resolved.plan.command_preview.contains("mangohud"));

        let tools = HostTools {
            steam_cli: None,
            sniper_entry: Some(PathBuf::from("/steam/sniper/_v2-entry-point")),
            umu_run: None,
            gamemoderun: Some(PathBuf::from("/usr/bin/gamemoderun")),
            mangohud: Some(PathBuf::from("/usr/bin/mangohud")),
        };
        let runner = FakeRunner::new();
        let msg = execute_resolved_launch(&game, &resolved, &tools, true, "", &runner).unwrap();
        assert!(msg.contains("GE-Proton9-25 via Sniper"));

        let spawned = runner.spawned.borrow();
        assert_eq!(spawned.len(), 1);
        assert_eq!(spawned[0].program, PathBuf::from("/usr/bin/gamemoderun"));
        assert_eq!(spawned[0].args[0], OsString::from("/usr/bin/mangohud"));
        assert_eq!(
            spawned[0].args[1],
            OsString::from("/steam/sniper/_v2-entry-point")
        );
        assert!(spawned[0]
            .envs
            .iter()
            .any(|(k, v)| k == "PROTON_ENABLE_NVAPI" && v == "1"));
        assert!(spawned[0]
            .envs
            .iter()
            .any(|(k, v)| k == "WINEDLLOVERRIDES" && v == "dwmapi=n,b"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn execute_resolved_launch_vanilla_uses_clean_steam_rungameid() {
        let mut game = base_game("gbvsr", Some("2157560"));
        game.required_mod_args = vec!["-fileopenlog".into()];
        let resolved = build_resolved_launch(&game, None, false);
        let tools = HostTools {
            steam_cli: Some((PathBuf::from("/usr/bin/steam"), vec![])),
            sniper_entry: None,
            umu_run: None,
            gamemoderun: None,
            mangohud: None,
        };
        let runner = FakeRunner::new();
        let msg = execute_resolved_launch(&game, &resolved, &tools, false, "", &runner).unwrap();
        assert!(msg.contains("(Vanilla)"));
        let spawned = runner.spawned.borrow();
        assert_eq!(spawned[0].program, PathBuf::from("/usr/bin/steam"));
        assert_eq!(
            spawned[0].args,
            vec![OsString::from("steam://rungameid/2157560")]
        );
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

        let mut game = base_game("dbfz", Some("678950"));
        game.binaries_dir = Some(bin_dir.to_string_lossy().into());
        game.executable_path = Some(std_exe.to_string_lossy().into());
        game.launch_mode = LaunchMode::DirectProton;
        game.has_eac = true;

        assert_eq!(resolve_target_executable(&game, false, true), Some(std_exe));
        assert_eq!(resolve_target_executable(&game, true, true), Some(eac_nop));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn dbfz_vanilla_avoids_eac_bypass_in_rescan_and_saved_state() {
        let tmp = std::env::temp_dir().join(format!("unverum-dbfz-rescan-{}", uuid::Uuid::new_v4()));
        let paks = tmp.join("RED/Content/Paks");
        let bin_dir = tmp.join("RED/Binaries/Win64");
        fs::create_dir_all(&paks).unwrap();
        fs::create_dir_all(&bin_dir).unwrap();
        let std_exe = tmp.join("DBFighterZ.exe");
        let shipping_exe = bin_dir.join("RED-Win64-Shipping.exe");
        let eac_nop = bin_dir.join("RED-Win64-Shipping-eac-nop-loaded.exe");
        fs::write(&std_exe, b"STD").unwrap();
        fs::write(&shipping_exe, b"SHIP").unwrap();
        fs::write(&eac_nop, b"NOP").unwrap();

        let dbfz_def = find_definition_by_id("dbfz").expect("dbfz catalog entry");
        let (_, _, _, detected_exe, _, _) =
            crate::games::resolve_ue_structure(&tmp, Some(dbfz_def)).expect("should resolve dbfz");
        assert_eq!(detected_exe, Some(std_exe.clone()));

        let mut game = base_game("dbfz", Some("678950"));
        game.install_dir = tmp.to_string_lossy().into();
        game.binaries_dir = Some(bin_dir.to_string_lossy().into());
        game.executable_path = Some(eac_nop.to_string_lossy().into());
        game.has_eac = true;

        assert_eq!(resolve_target_executable(&game, false, true), Some(std_exe));
        assert_eq!(resolve_target_executable(&game, true, true), Some(eac_nop.clone()));

        // If DBFighterZ.exe is absent, fall back to RED-Win64-Shipping.exe.
        fs::remove_file(tmp.join("DBFighterZ.exe")).unwrap();
        assert_eq!(
            resolve_target_executable(&game, false, true),
            Some(shipping_exe)
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn custom_command_preview_and_spawn_include_extra_env_dlls_gamemode_and_mangohud() {
        let mut game = base_game("ggst", Some("1384160"));
        game.launch_mode = LaunchMode::CustomCommand;
        game.custom_launch_command = Some("umu-run /games/GGST.exe".into());
        game.required_mod_args = vec!["-fileopenlog".into()];
        game.required_dll_overrides = vec!["dwmapi".into()];
        game.use_gamemode = true;
        game.use_mangohud = true;
        game.extra_env = "PROTON_ENABLE_NVAPI=1".into();

        let resolved = build_resolved_launch(&game, None, false);
        assert_eq!(resolved.plan.effective_mode, "custom-command");
        assert_eq!(
            resolved.plan.command_preview,
            "PROTON_ENABLE_NVAPI=1 WINEDLLOVERRIDES=\"dwmapi=n,b\" gamemoderun mangohud umu-run /games/GGST.exe -fileopenlog"
        );

        let mut auto_game = game.clone();
        auto_game.launch_mode = LaunchMode::Auto;
        let auto_resolved = build_resolved_launch(&auto_game, None, false);
        assert_eq!(auto_resolved.plan.effective_mode, "custom-command");
        assert_eq!(
            auto_resolved.plan.command_preview,
            resolved.plan.command_preview
        );

        let tools = HostTools {
            steam_cli: None,
            sniper_entry: None,
            umu_run: None,
            gamemoderun: Some(PathBuf::from("/usr/bin/gamemoderun")),
            mangohud: Some(PathBuf::from("/usr/bin/mangohud")),
        };
        let runner = FakeRunner::new();
        execute_resolved_launch(&game, &resolved, &tools, true, "", &runner).unwrap();
        let spawned = runner.spawned.borrow();
        assert_eq!(spawned.len(), 1);
        assert_eq!(spawned[0].program, PathBuf::from("/usr/bin/gamemoderun"));
        assert_eq!(
            spawned[0].args,
            vec![
                OsString::from("/usr/bin/mangohud"),
                OsString::from("sh"),
                OsString::from("-c"),
                OsString::from("umu-run /games/GGST.exe -fileopenlog"),
            ]
        );
        assert!(spawned[0]
            .envs
            .iter()
            .any(|(k, v)| k == "PROTON_ENABLE_NVAPI" && v == "1"));
        assert!(spawned[0]
            .envs
            .iter()
            .any(|(k, v)| k == "WINEDLLOVERRIDES" && v == "dwmapi=n,b"));
    }

    #[test]
    fn parse_extra_env_and_steam_launch_options_support_wrappers_and_quotes() {
        let env = parse_extra_env(
            "PROTON_ENABLE_NVAPI=1 DXVK_HUD=\"fps,devinfo\" BAD_TOKEN MANGOHUD_CONFIG='font_size=24'",
        );
        assert_eq!(
            env,
            vec![
                ("PROTON_ENABLE_NVAPI".into(), "1".into()),
                ("DXVK_HUD".into(), "fps,devinfo".into()),
                ("MANGOHUD_CONFIG".into(), "font_size=24".into()),
            ]
        );

        let forced = vec!["-fileopenlog".to_string()];
        let dlls = vec!["dwmapi".to_string()];
        let line = build_steam_launch_options_line(&LaunchOptionsSpec {
            forced_args: &forced,
            effective_dlls: &dlls,
            use_gamemode: true,
            use_mangohud: true,
            extra_env: &env,
        });
        assert_eq!(
            line,
            "PROTON_ENABLE_NVAPI=1 DXVK_HUD=fps,devinfo MANGOHUD_CONFIG=font_size=24 WINEDLLOVERRIDES=\"dwmapi=n,b\" gamemoderun mangohud %command% -fileopenlog"
        );

        let extra = vec![("PROTON_ENABLE_NVAPI".into(), "1".into())];
        let merged = merge_steam_launch_options(
            "%command% -dx11",
            &LaunchOptionsSpec {
                forced_args: &forced,
                effective_dlls: &dlls,
                use_gamemode: true,
                use_mangohud: false,
                extra_env: &extra,
            },
        );
        assert!(merged.contains("PROTON_ENABLE_NVAPI=1"));
        assert!(merged.contains("WINEDLLOVERRIDES=\"dwmapi=n,b\""));
        assert!(merged.contains("gamemoderun %command%"));
        assert!(merged.contains("-dx11 -fileopenlog"));
    }

    #[test]
    fn fix_paks_mods_casing_merges_into_lowercase_tilde_mods() {
        let tmp = std::env::temp_dir().join(format!("unverum-casefix-{}", uuid::Uuid::new_v4()));
        let paks = tmp.join("Content/Paks");
        fs::create_dir_all(paks.join("~Mods/Sub")).unwrap();
        fs::write(paks.join("~Mods/Sub/Skin_9_P.pak"), b"PAK").unwrap();

        let mut game = base_game("ggst", None);
        game.install_dir = tmp.to_string_lossy().into();
        game.paks_dir = paks.to_string_lossy().into();
        game.mods_deploy_dir = paks.join("~mods").to_string_lossy().into();
        game.content_dir = tmp.join("Content").to_string_lossy().into();

        let msg = fix_paks_mods_casing(&game).unwrap();
        assert!(msg.contains("~Mods"));
        assert!(!paks.join("~Mods").exists());
        assert!(paks.join("~mods/Sub/Skin_9_P.pak").is_file());
        let _ = fs::remove_dir_all(&tmp);
    }
}
