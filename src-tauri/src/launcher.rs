use crate::models::{DeployMode, GameHealthStatus, InstalledGame, ModItem, ProtocolStatus};
use crate::mods::{clean_deployed_mods, deploy_mods};
use std::fs;
use std::path::Path;
use std::process::Command;
use walkdir::WalkDir;

/// Inspect a game's installation health on Linux (Paks, .sig, UE4SS, ASI loader, DBFZ EAC bypass, SZModLib).
pub fn inspect_game_health(game: &InstalledGame) -> GameHealthStatus {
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
        warnings.push("DBFZ offline EAC bypass binary is not created yet. Click 'Prepare EAC Bypass' in Launch Helpers for offline modding.".into());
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

/// Launch a game either modded (deploying active mods first) or vanilla (cleaning ~mods first).
pub fn launch_game(
    game: &InstalledGame,
    mods: &[ModItem],
    deploy_mode: &DeployMode,
    modded: bool,
    auto_deploy: bool,
) -> Result<String, String> {
    if modded {
        if auto_deploy {
            deploy_mods(game, mods, deploy_mode)?;
        }
    } else {
        clean_deployed_mods(game)?;
    }

    // 1. Custom launch command takes highest priority
    if let Some(ref custom_cmd) = game.custom_launch_command {
        let trimmed = custom_cmd.trim();
        if !trimmed.is_empty() {
            Command::new("sh")
                .arg("-c")
                .arg(trimmed)
                .spawn()
                .map_err(|e| format!("Failed spawning custom launch command: {}", e))?;
            return Ok(format!(
                "Launched {} ({}) via custom command.",
                game.name,
                if modded { "Modded" } else { "Vanilla" }
            ));
        }
    }

    // 2. Steam game -> launch seamlessly through Steam URI (uses the user's configured Proton version automatically!)
    if let Some(ref app_id) = game.steam_app_id {
        let uri = if game.launch_args.trim().is_empty() {
            format!("steam://rungameid/{}", app_id)
        } else {
            let encoded = urlencoding::encode(game.launch_args.trim());
            format!("steam://run/{}//{}", app_id, encoded)
        };
        Command::new("xdg-open")
            .arg(&uri)
            .spawn()
            .map_err(|e| format!("Failed opening Steam URI '{}': {}", uri, e))?;
        return Ok(format!(
            "Launched {} ({}) via Steam ({}).",
            game.name,
            if modded { "Modded" } else { "Vanilla" },
            uri
        ));
    }

    // 3. Fallback: try running native executable if present
    if let Some(ref exe) = game.executable_path {
        let exe_path = Path::new(exe);
        if exe_path.is_file() {
            let is_windows_exe = exe.to_lowercase().ends_with(".exe");
            if is_windows_exe {
                return Err(
                    "This is a non-Steam Windows .exe. Set a Custom Launch Command in Settings (e.g., `umu-run \"...\"`, `lutris lutris:rungame/...`, or `heroic://launch/...`) so Unverum Linux knows which Proton/Wine runner to use.".to_string()
                );
            }
            Command::new(exe_path)
                .spawn()
                .map_err(|e| format!("Failed launching executable: {}", e))?;
            return Ok(format!("Launched {}", game.name));
        }
    }

    Err("No Steam AppID or Custom Launch Command configured for this game. Add a launch command in Settings.".to_string())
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
/// so GameBanana 1-Click Unverum buttons open straight into Unverum Linux — even from an AppImage!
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
