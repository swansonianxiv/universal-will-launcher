use crate::models::{
    DeployMode, GameHealthStatus, InstalledGame, LaunchMode, ModItem, ModdedLaunchPlan,
    ProtocolStatus,
};
use crate::mods::{clean_deployed_mods, deploy_mods};
use crate::steam::{discover_steam_roots, parse_steam_library_folders};
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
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
    "xinput1_4",
    "opengl32",
    "dxgi",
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

/// Discover the exact Steam Proton binary and compatdata prefix for a given Steam AppID.
pub fn resolve_proton_for_game(
    app_id: Option<&str>,
    custom_steam_roots: &[String],
) -> Option<DetectedProton> {
    let roots = discover_steam_roots(custom_steam_roots);
    let mut compat_data: Option<PathBuf> = None;
    let mut primary_root: Option<PathBuf> = None;
    let mut proton_candidates: Vec<(String, PathBuf, PathBuf)> = Vec::new();
    let mut mapped_tool_name: Option<String> = None;

    for root in &roots {
        if primary_root.is_none() {
            primary_root = Some(root.clone());
        }

        // Check Steam's config/config.vdf CompatToolMapping for this app_id
        if mapped_tool_name.is_none() {
            if let Some(aid) = app_id {
                let cfg_path = root.join("config/config.vdf");
                if let Ok(content) = fs::read_to_string(&cfg_path) {
                    mapped_tool_name = parse_compat_tool_mapping(&content, aid)
                        .or_else(|| parse_compat_tool_mapping(&content, "0"));
                }
            }
        }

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

        // Scan all Steam libraries for compatdata/<appid> and steamapps/common/Proton*
        for steamapps in parse_steam_library_folders(root) {
            if compat_data.is_none() {
                if let Some(aid) = app_id {
                    let cd = steamapps.join("compatdata").join(aid);
                    if cd.is_dir() {
                        compat_data = Some(cd);
                    }
                }
            }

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

    if proton_candidates.is_empty() {
        return None;
    }

    // 1. Exact match from Steam CompatToolMapping
    if let Some(ref mapped) = mapped_tool_name {
        let ml = mapped.to_lowercase();
        if let Some((name, bin, root)) = proton_candidates.iter().find(|(n, _, _)| {
            let nl = n.to_lowercase().replace(' ', "_").replace('-', "_");
            let ml_norm = ml.replace(' ', "_").replace('-', "_");
            nl == ml_norm || nl.contains(&ml_norm) || ml_norm.contains(&nl)
        }) {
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
    let pattern = format!(
        r#""{}"\s*\{{\s*[^}}]*?"name"\s+"([^"]+)""#,
        regex::escape(app_id)
    );
    let re = Regex::new(&pattern).ok()?;
    re.captures(vdf)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .filter(|s| !s.is_empty())
}

fn find_steam_cli() -> Option<(&'static str, Vec<&'static str>)> {
    if Command::new("steam").arg("--version").output().is_ok() {
        return Some(("steam", vec![]));
    }
    // Check Flatpak Steam
    if let Ok(out) = Command::new("flatpak")
        .args(["info", "com.valvesoftware.Steam"])
        .output()
    {
        if out.status.success() {
            return Some(("flatpak", vec!["run", "com.valvesoftware.Steam"]));
        }
    }
    None
}

/// Find Steam's `userdata/<uid>/config/localconfig.vdf` files on disk.
fn find_steam_localconfigs(custom_steam_roots: &[String]) -> Vec<PathBuf> {
    let mut configs = Vec::new();
    for root in discover_steam_roots(custom_steam_roots) {
        let userdata = root.join("userdata");
        if let Ok(entries) = fs::read_dir(&userdata) {
            for entry in entries.flatten() {
                let cfg = entry.path().join("config/localconfig.vdf");
                if cfg.is_file() {
                    configs.push(cfg);
                }
            }
        }
    }
    configs
}

fn check_localconfig_synced(
    app_id: Option<&str>,
    forced_args: &[String],
    effective_dlls: &[String],
    custom_steam_roots: &[String],
) -> bool {
    let Some(aid) = app_id else {
        return false;
    };
    let configs = find_steam_localconfigs(custom_steam_roots);
    if configs.is_empty() {
        return false;
    }
    let block_re = match Regex::new(&format!(
        r#""{}"\s*\{{[^}}]*?"LaunchOptions"\s+"([^"]*)""#,
        regex::escape(aid)
    )) {
        Ok(r) => r,
        Err(_) => return false,
    };

    for cfg in configs {
        if let Ok(text) = fs::read_to_string(&cfg) {
            if let Some(cap) = block_re.captures(&text) {
                let opts = cap.get(1).map(|m| m.as_str()).unwrap_or("");
                let all_args = forced_args.iter().all(|a| opts.contains(a));
                let all_dlls = effective_dlls.iter().all(|d| opts.contains(d));
                if all_args && all_dlls {
                    return true;
                }
            }
        }
    }
    false
}

/// Build the recommended Steam Launch Options string for Steam UI / localconfig.vdf.
pub fn build_steam_launch_options_line(forced_args: &[String], wine_dll_env: Option<&str>) -> String {
    let mut parts = Vec::new();
    if let Some(env_val) = wine_dll_env {
        parts.push(format!("WINEDLLOVERRIDES=\"{}\"", env_val));
    }
    parts.push("%command%".to_string());
    for a in forced_args {
        parts.push(a.clone());
    }
    parts.join(" ")
}

fn resolve_target_executable(game: &InstalledGame, modded: bool) -> Option<PathBuf> {
    // For DBFZ modded launch, strongly prefer the EAC-nop-loaded binary if it exists
    if modded && game.definition_id.as_deref() == Some("dbfz") {
        if let Some(ref bin) = game.binaries_dir {
            let eac_nop = Path::new(bin).join("RED-Win64-Shipping-eac-nop-loaded.exe");
            if eac_nop.is_file() {
                return Some(eac_nop);
            }
        }
    }
    game.executable_path.as_ref().map(PathBuf::from)
}

/// Compute the exact effective modded launch plan for UI preview and execution.
pub fn compute_modded_launch_plan(
    game: &InstalledGame,
    custom_steam_roots: &[String],
) -> ModdedLaunchPlan {
    let forced_args = collect_forced_mod_args(game);
    let (detected_hook_dlls, effective_dll_overrides, wine_dll_overrides_env) =
        collect_effective_dll_overrides(game);
    let proton = resolve_proton_for_game(game.steam_app_id.as_deref(), custom_steam_roots);
    let steam_launch_options_line =
        build_steam_launch_options_line(&forced_args, wine_dll_overrides_env.as_deref());
    let steam_localconfig_synced = check_localconfig_synced(
        game.steam_app_id.as_deref(),
        &forced_args,
        &effective_dll_overrides,
        custom_steam_roots,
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
        && resolve_target_executable(game, true)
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
            let exe_str = resolve_target_executable(game, true)
                .map(|p| p.file_name().unwrap_or_default().to_string_lossy().to_string())
                .unwrap_or_else(|| "game.exe".into());
            let p_name = proton
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "Proton (not found)".into());
            let env_prefix = wine_dll_overrides_env
                .as_ref()
                .map(|e| format!("WINEDLLOVERRIDES=\"{}\" ", e))
                .unwrap_or_default();
            let args_suffix = if forced_args.is_empty() {
                String::new()
            } else {
                format!(" {}", forced_args.join(" "))
            };
            (
                "direct-proton".to_string(),
                format!("{}[{}] run {}{}", env_prefix, p_name, exe_str, args_suffix),
                "Forcing Direct Proton execution so WINEDLLOVERRIDES and mod flags apply immediately.".to_string(),
            )
        }
        LaunchMode::SteamApplaunch => {
            let aid = game.steam_app_id.as_deref().unwrap_or("?");
            let args_suffix = if forced_args.is_empty() {
                String::new()
            } else {
                format!(" {}", forced_args.join(" "))
            };
            (
                "steam-applaunch".to_string(),
                format!("steam -applaunch {}{}", aid, args_suffix),
                "Forcing modded CLI arguments via Steam -applaunch.".to_string(),
            )
        }
        LaunchMode::Auto => {
            if let Some(ref custom) = game.custom_launch_command {
                if !custom.trim().is_empty() {
                    let preview = if let Some(ref env) = wine_dll_overrides_env {
                        format!("WINEDLLOVERRIDES=\"{}\" {}", env, custom.trim())
                    } else {
                        custom.trim().to_string()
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
                    )
                }
            } else {
                auto_select_steam_or_proton(
                    game,
                    &forced_args,
                    &effective_dll_overrides,
                    wine_dll_overrides_env.as_deref(),
                    proton.as_ref(),
                    has_dbfz_eac_bin,
                    can_direct_proton,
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

fn auto_select_steam_or_proton(
    game: &InstalledGame,
    forced_args: &[String],
    effective_dll_overrides: &[String],
    wine_dll_env: Option<&str>,
    proton: Option<&DetectedProton>,
    has_dbfz_eac_bin: bool,
    can_direct_proton: bool,
) -> (String, String, String) {
    let args_suffix = if forced_args.is_empty() {
        String::new()
    } else {
        format!(" {}", forced_args.join(" "))
    };

    if (has_dbfz_eac_bin || !effective_dll_overrides.is_empty()) && can_direct_proton {
        let exe_str = resolve_target_executable(game, true)
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .unwrap_or_else(|| "game.exe".into());
        let p_name = proton.map(|p| p.name.as_str()).unwrap_or("Proton");
        let env_prefix = wine_dll_env
            .map(|e| format!("WINEDLLOVERRIDES=\"{}\" ", e))
            .unwrap_or_default();
        let reason = if has_dbfz_eac_bin {
            "Auto-selected Direct Proton to run DBFZ's offline EAC-bypass executable with forced flags."
        } else {
            "Auto-selected Direct Proton because mod hook DLLs were detected in Binaries/Win64 (forces WINEDLLOVERRIDES + mod args immediately)."
        };
        return (
            "direct-proton".to_string(),
            format!("{}[{}] run {}{}", env_prefix, p_name, exe_str, args_suffix),
            reason.to_string(),
        );
    }

    if let Some(ref aid) = game.steam_app_id {
        let reason = if forced_args.is_empty() {
            "Launching through Steam with your configured Proton runtime."
        } else {
            "Forcing required mod flags automatically via `steam -applaunch`."
        };
        return (
            "steam-applaunch".to_string(),
            format!("steam -applaunch {}{}", aid, args_suffix),
            reason.to_string(),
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
/// (creating a `.unverum.bak` backup first) so launching directly from Steam UI also applies them.
pub fn sync_steam_launch_options(
    game: &InstalledGame,
    custom_steam_roots: &[String],
) -> Result<String, String> {
    let app_id = game
        .steam_app_id
        .as_deref()
        .ok_or_else(|| "This game does not have a Steam AppID.".to_string())?;
    let plan = compute_modded_launch_plan(game, custom_steam_roots);
    let desired_line = plan.steam_launch_options_line.replace('"', "\\\"");

    let configs = find_steam_localconfigs(custom_steam_roots);
    if configs.is_empty() {
        return Err("No Steam userdata/config/localconfig.vdf found.".into());
    }

    let app_block_re = Regex::new(&format!(
        r#"("{}"\s*\{{)([^}}]*?)(\}})"#,
        regex::escape(app_id)
    ))
    .map_err(|e| e.to_string())?;
    let launch_opt_re = Regex::new(r#"("LaunchOptions"\s+)"([^"]*)""#).map_err(|e| e.to_string())?;

    let mut updated_count = 0usize;
    for cfg in &configs {
        let Ok(content) = fs::read_to_string(cfg) else {
            continue;
        };
        if !app_block_re.is_match(&content) {
            continue;
        }
        let bak = PathBuf::from(format!("{}.unverum.bak", cfg.to_string_lossy()));
        if !bak.exists() {
            let _ = fs::copy(cfg, &bak);
        }

        let replaced = app_block_re.replace(&content, |caps: &regex::Captures| {
            let head = &caps[1];
            let body = &caps[2];
            let tail = &caps[3];
            let new_body = if launch_opt_re.is_match(body) {
                launch_opt_re
                    .replace(body, format!("${{1}}\"{}\"", desired_line))
                    .to_string()
            } else {
                format!("{}\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"{}\"\n\t\t\t\t\t", body.trim_end(), desired_line)
            };
            format!("{}{}{}", head, new_body, tail)
        });

        fs::write(cfg, replaced.as_ref())
            .map_err(|e| format!("Failed writing {}: {}", cfg.display(), e))?;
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

/// Inspect a game's installation health on Linux (Paks, .sig, UE4SS, ASI loader, DBFZ EAC bypass, SZModLib, launch plan).
pub fn inspect_game_health(
    game: &InstalledGame,
    custom_steam_roots: &[String],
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
            || bin_path.join("dwmapi.dll").is_file();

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

    let launch_plan = compute_modded_launch_plan(game, custom_steam_roots);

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
        proton_launch_hint: game.proton_launch_hint.clone(),
        warnings,
        launch_plan,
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

fn spawn_steam_applaunch(app_id: &str, args: &[String]) -> Result<String, String> {
    if let Some((bin, prefix_args)) = find_steam_cli() {
        let mut cmd = Command::new(bin);
        for p in &prefix_args {
            cmd.arg(p);
        }
        cmd.arg("-applaunch").arg(app_id);
        for a in args {
            cmd.arg(a);
        }
        cmd.spawn()
            .map_err(|e| format!("Failed spawning {} -applaunch {}: {}", bin, app_id, e))?;
        let arg_display = if args.is_empty() {
            String::new()
        } else {
            format!(" with forced args: {}", args.join(" "))
        };
        return Ok(format!("Steam -applaunch {}{}", app_id, arg_display));
    }

    // Fallback to xdg-open steam://
    let uri = if args.is_empty() {
        format!("steam://rungameid/{}", app_id)
    } else {
        let joined = args.join(" ");
        format!("steam://run/{}//{}", app_id, urlencoding::encode(&joined))
    };
    Command::new("xdg-open")
        .arg(&uri)
        .spawn()
        .map_err(|e| format!("Failed opening Steam URI '{}': {}", uri, e))?;
    Ok(uri)
}

fn spawn_direct_proton(
    game: &InstalledGame,
    proton: &DetectedProton,
    forced_args: &[String],
    wine_dll_env: Option<&str>,
) -> Result<String, String> {
    let exe = resolve_target_executable(game, true)
        .filter(|p| p.is_file())
        .ok_or_else(|| "Could not find game .exe for Direct Proton launch.".to_string())?;
    let compat_data = proton.compat_data.as_ref().ok_or_else(|| {
        "Steam compatdata prefix not found for this game. Launch the game once via Steam first to create its Proton prefix.".to_string()
    })?;

    let mut cmd = Command::new(&proton.proton_bin);
    cmd.arg("run").arg(&exe);
    for a in forced_args {
        cmd.arg(a);
    }
    if let Some(work_dir) = exe.parent() {
        cmd.current_dir(work_dir);
    }
    cmd.env("STEAM_COMPAT_DATA_PATH", compat_data);
    cmd.env("STEAM_COMPAT_CLIENT_INSTALL_PATH", &proton.steam_root);
    if let Some(ref aid) = game.steam_app_id {
        cmd.env("SteamAppId", aid);
        cmd.env("SteamGameId", aid);
    }
    if let Some(dlls) = wine_dll_env {
        cmd.env("WINEDLLOVERRIDES", dlls);
    }

    cmd.spawn()
        .map_err(|e| format!("Failed launching via {}: {}", proton.name, e))?;

    Ok(format!(
        "{} ({}{})",
        proton.name,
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
    custom_steam_roots: &[String],
) -> Result<String, String> {
    if modded {
        if auto_deploy {
            deploy_mods(game, mods, deploy_mode)?;
        }
    } else {
        clean_deployed_mods(game)?;
        // Vanilla launch: clean Steam launch without forced mod args or DLL overrides
        if let Some(ref aid) = game.steam_app_id {
            let detail = spawn_steam_applaunch(aid, &[])?;
            return Ok(format!("Launched {} (Vanilla) via {}.", game.name, detail));
        }
    }

    let plan = compute_modded_launch_plan(game, custom_steam_roots);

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

            let mut cmd = Command::new("sh");
            cmd.arg("-c").arg(&full_cmd);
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
            let proton = resolve_proton_for_game(game.steam_app_id.as_deref(), custom_steam_roots)
                .ok_or_else(|| {
                    "No Steam Proton installation found for Direct Proton launch. Switch Launch Mode to 'Steam -applaunch' or install Proton in Steam.".to_string()
                })?;
            let detail = spawn_direct_proton(
                game,
                &proton,
                &plan.forced_args,
                plan.wine_dll_overrides_env.as_deref(),
            )?;
            Ok(format!("Launched {} (Modded) via {}.", game.name, detail))
        }
        "steam-applaunch" => {
            let aid = game
                .steam_app_id
                .as_deref()
                .ok_or_else(|| "Missing Steam AppID for Steam launch.".to_string())?;
            let detail = spawn_steam_applaunch(aid, &plan.forced_args)?;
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
                    let mut cmd = Command::new(exe_path);
                    for a in &plan.forced_args {
                        cmd.arg(a);
                    }
                    cmd.spawn()
                        .map_err(|e| format!("Failed launching executable: {}", e))?;
                    return Ok(format!("Launched {}", game.name));
                }
            }
            Err("No Steam AppID or Custom Launch Command configured for this game.".to_string())
        }
    }
}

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

/// Register the `unverum://` (and `unverum:`) XDG protocol handler in `~/.local/share/applications/`
pub fn register_unverum_protocol() -> Result<ProtocolStatus, String> {
    let data_dir = dirs::data_local_dir()
        .ok_or_else(|| "Could not determine ~/.local/share directory".to_string())?;
    let apps_dir = data_dir.join("applications");
    fs::create_dir_all(&apps_dir)
        .map_err(|e| format!("Failed creating applications dir: {}", e))?;

    let desktop_path = apps_dir.join("unverum-linux.desktop");
    let exec_bin = resolve_app_exec_path();
    let exec_line = format!("\"{}\" %u", exec_bin);

    let desktop_content = format!(
        "[Desktop Entry]\n\
         Name=Unverum Linux\n\
         Comment=Native Linux Unreal Engine Mod Manager\n\
         Exec={}\n\
         Icon=unverum-linux\n\
         Terminal=false\n\
         Type=Application\n\
         Categories=Game;Utility;\n\
         MimeType=x-scheme-handler/unverum;\n\
         StartupWMClass=unverum-linux\n",
        exec_line
    );

    fs::write(&desktop_path, desktop_content)
        .map_err(|e| format!("Failed writing desktop file: {}", e))?;

    let _ = Command::new("xdg-mime")
        .args(["default", "unverum-linux.desktop", "x-scheme-handler/unverum"])
        .output();
    let _ = Command::new("update-desktop-database")
        .arg(&apps_dir)
        .output();

    Ok(check_protocol_status())
}

pub fn check_protocol_status() -> ProtocolStatus {
    let desktop_path = dirs::data_local_dir()
        .unwrap_or_default()
        .join("applications")
        .join("unverum-linux.desktop");
    let exec_bin = resolve_app_exec_path();

    let handler_output = Command::new("xdg-mime")
        .args(["query", "default", "x-scheme-handler/unverum"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    let registered = desktop_path.is_file() && handler_output.contains("unverum-linux.desktop");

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
        };

        let args = collect_forced_mod_args(&game);
        assert_eq!(args, vec!["-fileopenlog", "-dx11"]);
        let line = build_steam_launch_options_line(&args, Some("dwmapi=n,b"));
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
        };

        let plan = compute_modded_launch_plan(&game, &[]);
        assert_eq!(plan.effective_mode, "steam-applaunch");
        assert_eq!(plan.forced_args, vec!["-fileopenlog"]);
        assert_eq!(plan.command_preview, "steam -applaunch 2157560 -fileopenlog");
        assert_eq!(plan.steam_launch_options_line, "%command% -fileopenlog");
    }
}
