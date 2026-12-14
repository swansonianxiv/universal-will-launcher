use crate::models::{GameDefinition, GameSource, InstalledGame, LaunchMode};
use std::path::{Path, PathBuf};

/// Complete catalog of officially supported Unverum UE4/UE5 games,
/// verified against TekkaGB/Unverum's game definitions, launch requirements, and GameBanana IDs.
pub fn builtin_game_catalog() -> Vec<GameDefinition> {
    vec![
        GameDefinition {
            id: "dbsz".into(),
            name: "Dragon Ball: Sparking! ZERO".into(),
            short_name: "Sparking! ZERO".into(),
            engine: "UE5".into(),
            steam_app_ids: vec!["1790600".into()],
            gamebanana_id: Some(21179),
            project_folder: "SparkingZERO".into(),
            executable_names: vec![
                "SparkingZERO.exe".into(),
                "SparkingZERO/Binaries/Win64/SparkingZERO-Win64-Shipping.exe".into(),
            ],
            default_folder_names: vec!["DRAGON BALL Sparking! ZERO".into()],
            uses_sig: true,
            uses_utoc: true,
            supports_sz_modlib: true,
            supports_ue4ss: true,
            has_eac: false,
            accent_color: "#3b82f6".into(),
            required_mod_args: vec!["-fileopenlog".into()],
            required_dll_overrides: vec![],
            proton_launch_hint: Some(
                "WINEDLLOVERRIDES=\"dsound=n,b;dwmapi=n,b;dinput8=n,b\" %command% -fileopenlog".into(),
            ),
            notes: Some(
                "Automatically forces -fileopenlog when starting modded, and forces WINEDLLOVERRIDES via Proton whenever UTOC bypass or UE4SS DLLs are detected in Binaries/Win64.".into(),
            ),
        },
        GameDefinition {
            id: "ggst".into(),
            name: "Guilty Gear -Strive-".into(),
            short_name: "GG Strive".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["1384160".into()],
            gamebanana_id: Some(11534),
            project_folder: "RED".into(),
            executable_names: vec![
                "GGST.exe".into(),
                "RED/Binaries/Win64/GGST-Win64-Shipping.exe".into(),
            ],
            default_folder_names: vec!["GUILTY GEAR -STRIVE-".into()],
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: true,
            has_eac: false,
            accent_color: "#60a5fa".into(),
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            proton_launch_hint: Some("WINEDLLOVERRIDES=\"dwmapi=n,b;xapofx1_5=n,b\" %command%".into()),
            notes: Some(
                "Loads ~mods .pak + .sig natively through Steam/Proton without needing -fileopenlog. WINEDLLOVERRIDES is only needed if UE4SS or hook DLLs (dwmapi, xapofx1_5) are installed in RED/Binaries/Win64.".into(),
            ),
        },
        GameDefinition {
            id: "gbvsr".into(),
            name: "Granblue Fantasy Versus: Rising".into(),
            short_name: "GBVSR".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["2157560".into(), "2667960".into()],
            gamebanana_id: Some(19552),
            project_folder: "RED".into(),
            executable_names: vec![
                "GBVSR.exe".into(),
                "RED/Binaries/Win64/GBVSR-Win64-Shipping.exe".into(),
            ],
            default_folder_names: vec!["Granblue Fantasy Versus Rising".into()],
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: true,
            has_eac: false,
            accent_color: "#2563eb".into(),
            required_mod_args: vec!["-fileopenlog".into()],
            required_dll_overrides: vec![],
            proton_launch_hint: Some("%command% -fileopenlog".into()),
            notes: Some(
                "GBVSR strictly requires -fileopenlog for ~mods to load. Universal Will Launcher automatically forces -fileopenlog on every modded launch (supports Full 2157560 & Free 2667960 editions).".into(),
            ),
        },
        GameDefinition {
            id: "dbfz".into(),
            name: "Dragon Ball FighterZ".into(),
            short_name: "DBFZ".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["678950".into()],
            gamebanana_id: Some(6246),
            project_folder: "RED".into(),
            executable_names: vec![
                "RED/Binaries/Win64/RED-Win64-Shipping-eac-nop-loaded.exe".into(),
                "DBFighterZ.exe".into(),
                "RED/Binaries/Win64/RED-Win64-Shipping.exe".into(),
            ],
            default_folder_names: vec!["DRAGON BALL FighterZ".into()],
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: false,
            has_eac: true,
            accent_color: "#38bdf8".into(),
            required_mod_args: vec!["-eac-nop-loaded".into()],
            required_dll_overrides: vec![],
            proton_launch_hint: Some("%command% -eac-nop-loaded".into()),
            notes: Some(
                "Uses EasyAntiCheat online. Universal Will Launcher can create RED-Win64-Shipping-eac-nop-loaded.exe and force-launch it via Proton with -eac-nop-loaded for offline modding.".into(),
            ),
        },
        GameDefinition {
            id: "gbvs".into(),
            name: "Granblue Fantasy: Versus".into(),
            short_name: "GBVS".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["1090630".into()],
            gamebanana_id: Some(8897),
            project_folder: "RED".into(),
            executable_names: vec!["GBVS.exe".into()],
            default_folder_names: vec!["Granblue Fantasy Versus".into()],
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: false,
            has_eac: false,
            accent_color: "#3b82f6".into(),
            required_mod_args: vec!["-fileopenlog".into()],
            required_dll_overrides: vec![],
            proton_launch_hint: Some("%command% -fileopenlog".into()),
            notes: Some("Standard UE4 ~mods + .sig deployment with automatic -fileopenlog.".into()),
        },
        GameDefinition {
            id: "dnf".into(),
            name: "DNF Duel".into(),
            short_name: "DNF Duel".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["1216060".into()],
            gamebanana_id: Some(16693),
            project_folder: "RED".into(),
            executable_names: vec!["DNFDuel.exe".into()],
            default_folder_names: vec!["DNFDuel".into(), "DNF Duel".into()],
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: false,
            has_eac: false,
            accent_color: "#60a5fa".into(),
            required_mod_args: vec!["-fileopenlog".into()],
            required_dll_overrides: vec![],
            proton_launch_hint: Some("%command% -fileopenlog".into()),
            notes: None,
        },
        GameDefinition {
            id: "kofxv".into(),
            name: "The King of Fighters XV".into(),
            short_name: "KOF XV".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["1498570".into()],
            gamebanana_id: Some(15769),
            project_folder: "KOFXV".into(),
            executable_names: vec!["KOFXV_Steam.exe".into(), "KOFXV.exe".into()],
            default_folder_names: vec!["THE KING OF FIGHTERS XV".into()],
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: false,
            has_eac: false,
            accent_color: "#38bdf8".into(),
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            proton_launch_hint: None,
            notes: None,
        },
        GameDefinition {
            id: "mhoj2".into(),
            name: "My Hero One's Justice 2".into(),
            short_name: "MHOJ2".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["1058450".into()],
            gamebanana_id: Some(11605),
            project_folder: "HeroGame".into(),
            executable_names: vec![
                "HeroGame/Binaries/Win64/MHOJ2.exe".into(),
                "MHOJ2.exe".into(),
            ],
            default_folder_names: vec!["My Hero Ones Justice 2".into()],
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: false,
            has_eac: false,
            accent_color: "#3b82f6".into(),
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            proton_launch_hint: None,
            notes: None,
        },
        GameDefinition {
            id: "sn".into(),
            name: "Scarlet Nexus".into(),
            short_name: "Scarlet Nexus".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["775500".into()],
            gamebanana_id: Some(12028),
            project_folder: "ScarletNexus".into(),
            executable_names: vec!["ScarletNexus.exe".into()],
            default_folder_names: vec!["ScarletNexus".into(), "Scarlet Nexus".into()],
            uses_sig: true,
            uses_utoc: true,
            supports_sz_modlib: false,
            supports_ue4ss: true,
            has_eac: false,
            accent_color: "#60a5fa".into(),
            required_mod_args: vec!["-fileopenlog".into()],
            required_dll_overrides: vec![],
            proton_launch_hint: Some("WINEDLLOVERRIDES=\"dsound=n,b;dinput8=n,b\" %command% -fileopenlog".into()),
            notes: Some("Uses IO Store (UTOC/UCAS) archives alongside PAK files.".into()),
        },
        GameDefinition {
            id: "toa".into(),
            name: "Tales of Arise".into(),
            short_name: "Tales of Arise".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["740130".into()],
            gamebanana_id: Some(13821),
            project_folder: "Arise".into(),
            executable_names: vec![
                "Arise/Binaries/Win64/Tales of Arise.exe".into(),
                "Tales of Arise.exe".into(),
            ],
            default_folder_names: vec!["Tales of Arise".into()],
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: true,
            has_eac: false,
            accent_color: "#3b82f6".into(),
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            proton_launch_hint: None,
            notes: None,
        },
        GameDefinition {
            id: "ds".into(),
            name: "Demon Slayer: The Hinokami Chronicles".into(),
            short_name: "Demon Slayer".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["1490890".into()],
            gamebanana_id: Some(14246),
            project_folder: "APK".into(),
            executable_names: vec!["APK.exe".into()],
            default_folder_names: vec![
                "Demon Slayer".into(),
                "Demon Slayer -Kimetsu no Yaiba- The Hinokami Chronicles".into(),
            ],
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: false,
            has_eac: false,
            accent_color: "#38bdf8".into(),
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            proton_launch_hint: None,
            notes: None,
        },
        GameDefinition {
            id: "kh3".into(),
            name: "Kingdom Hearts III".into(),
            short_name: "KH III".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["2552450".into()],
            gamebanana_id: Some(9219),
            project_folder: "KINGDOM HEARTS III".into(),
            executable_names: vec![
                "KINGDOM HEARTS III/Binaries/Win64/KINGDOM HEARTS III.exe".into(),
                "Binaries/Win64/KINGDOM HEARTS III.exe".into(),
            ],
            default_folder_names: vec!["KINGDOM HEARTS III".into()],
            uses_sig: false,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: false,
            has_eac: false,
            accent_color: "#60a5fa".into(),
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            proton_launch_hint: None,
            notes: Some("Supports both Steam and Epic Games / Heroic install directories.".into()),
        },
        GameDefinition {
            id: "jf".into(),
            name: "Jump Force".into(),
            short_name: "Jump Force".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["816020".into()],
            gamebanana_id: Some(7019),
            project_folder: "JUMP_FORCE".into(),
            executable_names: vec!["JUMP_FORCE.exe".into()],
            default_folder_names: vec!["JUMP FORCE".into()],
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: false,
            has_eac: true,
            accent_color: "#2563eb".into(),
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            proton_launch_hint: Some("Requires offline / EAC-disabled executable for modded play.".into()),
            notes: None,
        },
        GameDefinition {
            id: "im".into(),
            name: "THE IDOLM@STER STARLIT SEASON".into(),
            short_name: "Starlit Season".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["1046480".into()],
            gamebanana_id: Some(14247),
            project_folder: "StarlitSeason".into(),
            executable_names: vec!["StarlitSeason.exe".into()],
            default_folder_names: vec!["StarlitSeason".into(), "THE IDOLM@STER STARLIT SEASON".into()],
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: false,
            has_eac: false,
            accent_color: "#3b82f6".into(),
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            proton_launch_hint: None,
            notes: None,
        },
        GameDefinition {
            id: "smtv".into(),
            name: "Shin Megami Tensei V: Vengeance".into(),
            short_name: "SMT V".into(),
            engine: "UE4".into(),
            steam_app_ids: vec!["1875830".into()],
            gamebanana_id: Some(14768),
            project_folder: "Project".into(),
            executable_names: vec![
                "Project/Binaries/Win64/SMT5V-Win64-Shipping.exe".into(),
                "SMT5V.exe".into(),
            ],
            default_folder_names: vec!["Shin Megami Tensei V Vengeance".into()],
            uses_sig: true,
            uses_utoc: false,
            supports_sz_modlib: false,
            supports_ue4ss: true,
            has_eac: false,
            accent_color: "#60a5fa".into(),
            required_mod_args: vec![],
            required_dll_overrides: vec![],
            proton_launch_hint: None,
            notes: Some("Supports Steam PC (Vengeance) as well as custom Switch emulator mod directories.".into()),
        },
    ]
}

pub fn truncate_short_name(name: &str, max_chars: usize) -> String {
    if name.chars().count() > max_chars {
        let prefix: String = name.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{}…", prefix)
    } else {
        name.to_string()
    }
}

pub fn find_definition_by_id(id: &str) -> Option<GameDefinition> {
    builtin_game_catalog().into_iter().find(|g| g.id == id)
}

pub fn find_definition_by_steam_app_id(app_id: &str) -> Option<GameDefinition> {
    builtin_game_catalog()
        .into_iter()
        .find(|g| g.steam_app_ids.iter().any(|s| s == app_id))
}

pub fn find_definition_by_gamebanana_id(gb_id: u64) -> Option<GameDefinition> {
    builtin_game_catalog()
        .into_iter()
        .find(|g| g.gamebanana_id == Some(gb_id))
}

pub type ResolvedUeStructure = (PathBuf, PathBuf, Option<PathBuf>, Option<PathBuf>, bool, bool);

/// Given a game root directory and an optional GameDefinition, locates the Unreal Engine
/// `Content/Paks` directory, `Content` directory, `Binaries/Win64` directory, and executable.
pub fn resolve_ue_structure(
    install_dir: &Path,
    def: Option<&GameDefinition>,
) -> Option<ResolvedUeStructure> {
    let mut candidate_projects: Vec<PathBuf> = Vec::new();
    if let Some(d) = def {
        if !d.project_folder.is_empty() {
            candidate_projects.push(install_dir.join(&d.project_folder));
        }
    }
    candidate_projects.push(install_dir.to_path_buf());

    if let Ok(entries) = std::fs::read_dir(install_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.eq_ignore_ascii_case("Engine") || name.starts_with('.') {
                    continue;
                }
                if !candidate_projects.contains(&p) {
                    candidate_projects.push(p);
                }
            }
        }
    }

    for project_root in candidate_projects {
        let content_dir = project_root.join("Content");
        let paks_dir = content_dir.join("Paks");
        if paks_dir.is_dir() {
            let binaries_win64 = project_root.join("Binaries").join("Win64");
            let binaries_dir = if binaries_win64.is_dir() {
                Some(binaries_win64)
            } else {
                None
            };

            let mut has_sig = false;
            let mut has_utoc = false;
            if let Ok(pak_entries) = std::fs::read_dir(&paks_dir) {
                for entry in pak_entries.flatten() {
                    if let Some(ext) = entry.path().extension().and_then(|e| e.to_str()) {
                        if ext.eq_ignore_ascii_case("sig") {
                            has_sig = true;
                        } else if ext.eq_ignore_ascii_case("utoc") {
                            has_utoc = true;
                        }
                    }
                }
            }

            let mut exe_path: Option<PathBuf> = None;
            if let Some(d) = def {
                for exe_name in &d.executable_names {
                    let candidate = install_dir.join(exe_name);
                    if candidate.is_file() {
                        exe_path = Some(candidate);
                        break;
                    }
                }
            }
            if exe_path.is_none() {
                if let Ok(entries) = std::fs::read_dir(install_dir) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        if p.is_file()
                            && p.extension()
                                .and_then(|e| e.to_str())
                                .map(|e| e.eq_ignore_ascii_case("exe"))
                                .unwrap_or(false)
                        {
                            exe_path = Some(p);
                            break;
                        }
                    }
                }
            }
            if exe_path.is_none() {
                if let Some(ref bin) = binaries_dir {
                    if let Ok(entries) = std::fs::read_dir(bin) {
                        for entry in entries.flatten() {
                            let p = entry.path();
                            if p.is_file()
                                && p.extension()
                                    .and_then(|e| e.to_str())
                                    .map(|e| e.eq_ignore_ascii_case("exe"))
                                    .unwrap_or(false)
                            {
                                exe_path = Some(p);
                                break;
                            }
                        }
                    }
                }
            }

            return Some((paks_dir, content_dir, binaries_dir, exe_path, has_sig, has_utoc));
        }
    }

    None
}

/// Build an InstalledGame from a detected directory and optional matching definition
pub fn build_installed_game(
    install_dir: &Path,
    def: Option<&GameDefinition>,
    steam_app_id: Option<String>,
    source: GameSource,
    custom_name: Option<String>,
    custom_gamebanana_id: Option<u64>,
) -> Option<InstalledGame> {
    let (paks_dir, content_dir, binaries_dir, exe_path, detected_sig, detected_utoc) =
        resolve_ue_structure(install_dir, def)?;

    let mods_deploy_dir = paks_dir.join("~mods");

    if let Some(d) = def {
        Some(InstalledGame {
            id: d.id.clone(),
            definition_id: Some(d.id.clone()),
            name: custom_name.unwrap_or_else(|| d.name.clone()),
            short_name: d.short_name.clone(),
            engine: d.engine.clone(),
            install_dir: install_dir.to_string_lossy().to_string(),
            paks_dir: paks_dir.to_string_lossy().to_string(),
            mods_deploy_dir: mods_deploy_dir.to_string_lossy().to_string(),
            content_dir: content_dir.to_string_lossy().to_string(),
            binaries_dir: binaries_dir.map(|p| p.to_string_lossy().to_string()),
            executable_path: exe_path.map(|p| p.to_string_lossy().to_string()),
            steam_app_id: steam_app_id.or_else(|| d.steam_app_ids.first().cloned()),
            gamebanana_id: custom_gamebanana_id.or(d.gamebanana_id),
            source,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: d.required_mod_args.clone(),
            required_dll_overrides: d.required_dll_overrides.clone(),
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: d.uses_sig || detected_sig,
            uses_utoc: d.uses_utoc || detected_utoc,
            supports_sz_modlib: d.supports_sz_modlib,
            supports_ue4ss: d.supports_ue4ss,
            has_eac: d.has_eac,
            proton_launch_hint: d.proton_launch_hint.clone(),
            notes: d.notes.clone(),
            last_deployed_at: None,
            proton_override: None,
            use_gamemode: false,
            use_mangohud: false,
            extra_env: String::new(),
        })
    } else {
        let dir_name = install_dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Custom UE Game".to_string());
        let name = custom_name.unwrap_or_else(|| dir_name.clone());
        let short_name = truncate_short_name(&name, 22);
        let slug: String = name
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let slug = slug.trim_matches('-').to_string();
        let id = if let Some(ref app_id) = steam_app_id {
            format!("steam-{}", app_id)
        } else {
            format!(
                "custom-{}",
                if slug.is_empty() {
                    uuid::Uuid::new_v4().to_string()
                } else {
                    slug
                }
            )
        };

        Some(InstalledGame {
            id,
            definition_id: None,
            name,
            short_name,
            engine: if detected_utoc {
                "UE5 / UE4 IOStore".into()
            } else {
                "UE4 / UE5".into()
            },
            install_dir: install_dir.to_string_lossy().to_string(),
            paks_dir: paks_dir.to_string_lossy().to_string(),
            mods_deploy_dir: mods_deploy_dir.to_string_lossy().to_string(),
            content_dir: content_dir.to_string_lossy().to_string(),
            binaries_dir: binaries_dir.map(|p| p.to_string_lossy().to_string()),
            executable_path: exe_path.map(|p| p.to_string_lossy().to_string()),
            steam_app_id,
            gamebanana_id: custom_gamebanana_id,
            source,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: vec!["-fileopenlog".into()],
            required_dll_overrides: vec![],
            custom_launch_command: None,
            launch_args: String::new(),
            uses_sig: detected_sig,
            uses_utoc: detected_utoc,
            supports_sz_modlib: false,
            supports_ue4ss: true,
            has_eac: false,
            proton_launch_hint: Some("%command% -fileopenlog".into()),
            notes: Some(
                "Auto-detected Unreal Engine directory. Automatically forces -fileopenlog when starting with mods.".into(),
            ),
            last_deployed_at: None,
            proton_override: None,
            use_gamemode: false,
            use_mangohud: false,
            extra_env: String::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_short_name_handles_multibyte_utf8_safely() {
        let title = "GUILTY GEAR™ — STRIVE 日本語テスト";
        let truncated = truncate_short_name(title, 22);
        assert_eq!(truncated.chars().count(), 22);
        assert!(truncated.ends_with('…'));
        assert_eq!(truncate_short_name("Short", 22), "Short");
    }
}
