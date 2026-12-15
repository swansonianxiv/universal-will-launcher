use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DeployMode {
    #[default]
    Copy,
    Hardlink,
    Symlink,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LaunchMode {
    #[default]
    Auto,
    SteamApplaunch,
    DirectProton,
    CustomCommand,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum GameSource {
    Steam,
    #[default]
    CustomDirectory,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDefinition {
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub engine: String, // "UE4" or "UE5"
    pub steam_app_ids: Vec<String>,
    pub gamebanana_id: Option<u64>,
    pub project_folder: String, // e.g., "RED", "SparkingZERO", "" for root Content/Paks
    pub executable_names: Vec<String>,
    pub default_folder_names: Vec<String>,
    pub uses_sig: bool,
    pub uses_utoc: bool,
    pub supports_sz_modlib: bool,
    pub supports_ue4ss: bool,
    pub has_eac: bool,
    pub accent_color: String,
    /// Arguments forced automatically when starting modded (e.g. `["-fileopenlog"]`)
    #[serde(default)]
    pub required_mod_args: Vec<String>,
    /// DLL overrides forced automatically when detected or required (e.g. `["dwmapi", "dsound"]`)
    #[serde(default)]
    pub required_dll_overrides: Vec<String>,
    pub proton_launch_hint: Option<String>,
    pub notes: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledGame {
    pub id: String, // matches GameDefinition.id or "custom-<uuid>"
    pub definition_id: Option<String>,
    pub name: String,
    pub short_name: String,
    pub engine: String,
    pub install_dir: String,
    pub paks_dir: String,
    pub mods_deploy_dir: String, // usually <paks_dir>/~mods
    pub content_dir: String,
    pub binaries_dir: Option<String>,
    pub executable_path: Option<String>,
    pub steam_app_id: Option<String>,
    pub gamebanana_id: Option<u64>,
    pub source: GameSource,
    #[serde(default)]
    pub launch_mode: LaunchMode,
    #[serde(default = "default_true")]
    pub force_mod_launch_options: bool,
    #[serde(default)]
    pub required_mod_args: Vec<String>,
    #[serde(default)]
    pub required_dll_overrides: Vec<String>,
    pub custom_launch_command: Option<String>,
    pub launch_args: String,
    pub uses_sig: bool,
    pub uses_utoc: bool,
    pub supports_sz_modlib: bool,
    pub supports_ue4ss: bool,
    pub has_eac: bool,
    pub proton_launch_hint: Option<String>,
    pub notes: Option<String>,
    pub last_deployed_at: Option<String>,
    #[serde(default)]
    pub proton_override: Option<String>,
    #[serde(default)]
    pub use_gamemode: bool,
    #[serde(default)]
    pub use_mangohud: bool,
    #[serde(default)]
    pub extra_env: String,
}

impl Default for InstalledGame {
    fn default() -> Self {
        Self {
            id: String::new(),
            definition_id: None,
            name: String::new(),
            short_name: String::new(),
            engine: "UE4 / UE5".into(),
            install_dir: String::new(),
            paks_dir: String::new(),
            mods_deploy_dir: String::new(),
            content_dir: String::new(),
            binaries_dir: None,
            executable_path: None,
            steam_app_id: None,
            gamebanana_id: None,
            source: GameSource::CustomDirectory,
            launch_mode: LaunchMode::Auto,
            force_mod_launch_options: true,
            required_mod_args: Vec::new(),
            required_dll_overrides: Vec::new(),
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
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModdedLaunchPlan {
    pub game_id: String,
    pub effective_mode: String, // "steam-applaunch" | "direct-proton" | "custom-command" | "steam-uri" | "native"
    pub forced_args: Vec<String>,
    pub detected_hook_dlls: Vec<String>,
    pub effective_dll_overrides: Vec<String>,
    pub wine_dll_overrides_env: Option<String>,
    pub command_preview: String,
    pub steam_launch_options_line: String,
    pub detected_proton_name: Option<String>,
    pub detected_proton_path: Option<String>,
    pub compat_data_path: Option<String>,
    pub steam_localconfig_synced: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PakFileEntry {
    pub relative_path: String,
    pub enabled: bool,
    pub has_utoc: bool,
    pub has_ucas: bool,
    pub has_sig: bool,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModItem {
    pub id: String,
    pub game_id: String,
    pub name: String,
    pub folder_name: String,
    pub folder_path: String,
    pub enabled: bool,
    pub priority: usize,
    pub author: Option<String>,
    pub description: Option<String>,
    pub category: Option<String>,
    #[serde(default)]
    pub root_category: Option<String>,
    #[serde(default)]
    pub sub_category: Option<String>,
    pub version: Option<String>,
    pub preview_url: Option<String>,
    pub homepage_url: Option<String>,
    pub gamebanana_mod_id: Option<u64>,
    pub gamebanana_model_type: Option<String>,
    #[serde(default)]
    pub gamebanana_date_updated: Option<u64>,
    pub installed_at: String,
    pub updated_at: Option<String>,
    pub size_bytes: u64,
    pub paks: Vec<PakFileEntry>,
    pub has_ue4ss: bool,
    pub has_logic_mods: bool,
    pub has_sz_modlib: bool,
    pub has_asset_replacements: bool,
    pub file_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModConflict {
    pub mod_a_id: String,
    pub mod_a_name: String,
    pub mod_b_id: String,
    pub mod_b_name: String,
    pub conflicting_files: Vec<String>,
    pub severity: String, // "warning" | "high"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileModState {
    pub mod_id: String,
    pub enabled: bool,
    pub priority: usize,
    #[serde(default)]
    pub disabled_paks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModProfile {
    pub id: String,
    pub game_id: String,
    pub name: String,
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
    pub mods: Vec<ProfileModState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameHealthStatus {
    pub game_id: String,
    pub install_exists: bool,
    pub paks_exists: bool,
    pub default_sig_found: bool,
    pub default_sig_name: Option<String>,
    pub deployed_mod_count: usize,
    pub ue4ss_installed: bool,
    pub asi_loader_installed: bool,
    pub dbfz_eac_bypass_ready: bool,
    pub sz_modlib_installed: bool,
    pub deploy_up_to_date: bool,
    pub same_filesystem_for_hardlink: bool,
    pub has_case_conflict_mods_dir: bool,
    pub proton_launch_hint: Option<String>,
    pub warnings: Vec<String>,
    pub launch_plan: ModdedLaunchPlan,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployResult {
    pub game_id: String,
    pub deployed_mods: usize,
    pub deployed_paks: usize,
    pub copied_sigs: usize,
    pub ue4ss_mods: usize,
    pub sz_mods: usize,
    pub replaced_assets: usize,
    pub warnings: Vec<String>,
    pub logs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: String,
    pub deploy_mode: DeployMode,
    pub custom_scan_dirs: Vec<String>,
    pub show_nsfw_mods: bool,
    pub auto_deploy_on_launch: bool,
    pub auto_register_protocol: bool,
    pub selected_game_id: Option<String>,
    #[serde(default)]
    pub active_profiles: HashMap<String, String>, // game_id -> profile_id
    #[serde(default)]
    pub custom_mods_dir: Option<String>,
    #[serde(default)]
    pub mute_theme_sfx: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "slate-cobalt".to_string(),
            deploy_mode: DeployMode::Copy,
            custom_scan_dirs: Vec::new(),
            show_nsfw_mods: false,
            auto_deploy_on_launch: true,
            auto_register_protocol: true,
            selected_game_id: None,
            active_profiles: HashMap::new(),
            custom_mods_dir: None,
            mute_theme_sfx: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppStateData {
    pub games: Vec<InstalledGame>,
    pub mods: Vec<ModItem>,
    pub profiles: Vec<ModProfile>,
    pub settings: AppSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTaskEvent {
    pub task_id: String,
    pub game_id: String,
    pub mod_name: String,
    pub file_name: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub status: String, // "downloading" | "extracting" | "completed" | "failed"
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameBananaFile {
    pub id: u64,
    pub file_name: String,
    pub file_size: u64,
    pub description: String,
    pub download_url: String,
    pub download_count: u64,
    pub date_added: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameBananaModSummary {
    pub id: u64,
    pub model_type: String,
    pub name: String,
    pub description: String,
    pub text_html: Option<String>,
    pub profile_url: String,
    pub author: String,
    pub author_avatar: Option<String>,
    pub category: String,
    pub root_category: Option<String>,
    pub sub_category: Option<String>,
    pub category_id: Option<u64>,
    pub root_category_id: Option<u64>,
    pub category_icon: Option<String>,
    pub preview_image: Option<String>,
    pub screenshots: Vec<String>,
    pub likes: u64,
    pub views: u64,
    pub downloads: u64,
    pub date_added: u64,
    pub date_updated: u64,
    pub is_nsfw: bool,
    pub game_id: Option<u64>,
    pub game_name: Option<String>,
    pub files: Vec<GameBananaFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUpdateInfo {
    pub mod_id: String,
    pub gamebanana_mod_id: u64,
    pub model_type: String,
    pub mod_name: String,
    pub latest_date_updated: u64,
    pub mod_summary: GameBananaModSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingSharedMod {
    pub name: String,
    pub gb_id: Option<u64>,
    pub model_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameBananaFeedResponse {
    pub records: Vec<GameBananaModSummary>,
    pub page: u32,
    pub total_pages: u32,
    pub total_records: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameBananaCategory {
    pub id: u64,
    pub parent_id: u64,
    pub name: String,
    pub item_count: u64,
    pub child_count: u64,
    pub icon_url: Option<String>,
    pub profile_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtocolStatus {
    pub registered: bool,
    pub desktop_file_path: String,
    pub exec_command: String,
    pub handler_output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeepLinkInstallPayload {
    pub raw_uri: String,
    pub download_url: String,
    pub model_type: String,
    pub mod_id: u64,
    pub file_id: Option<u64>,
}

fn deserialize_optional_nullable<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::deserialize(deserializer)?))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSettingsPatch {
    pub game_id: String,
    #[serde(default, deserialize_with = "deserialize_optional_nullable")]
    pub custom_launch_command: Option<Option<String>>,
    #[serde(default)]
    pub launch_args: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_nullable")]
    pub gamebanana_id: Option<Option<u64>>,
    #[serde(default)]
    pub launch_mode: Option<LaunchMode>,
    #[serde(default)]
    pub force_mod_launch_options: Option<bool>,
    #[serde(default)]
    pub required_mod_args: Option<Vec<String>>,
    #[serde(default)]
    pub required_dll_overrides: Option<Vec<String>>,
    #[serde(default, deserialize_with = "deserialize_optional_nullable")]
    pub proton_override: Option<Option<String>>,
    #[serde(default)]
    pub use_gamemode: Option<bool>,
    #[serde(default)]
    pub use_mangohud: Option<bool>,
    #[serde(default)]
    pub extra_env: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLoadoutState {
    pub game_id: String,
    pub mods: Vec<ModItem>,
    pub profiles: Vec<ModProfile>,
    pub active_profile_id: Option<String>,
    pub deploy_slots: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryStateSnapshot {
    pub games: Vec<InstalledGame>,
    pub mods: Vec<ModItem>,
    pub profiles: Vec<ModProfile>,
    pub settings: AppSettings,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detected_steam_roots: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddedGameResult {
    pub game: InstalledGame,
    pub library: LibraryStateSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledModResult {
    pub mod_item: ModItem,
    pub loadout: GameLoadoutState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedProfileResult {
    pub profile: ModProfile,
    pub loadout: GameLoadoutState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedProfileResult {
    pub profile: ModProfile,
    pub loadout: GameLoadoutState,
    pub matched_count: usize,
    pub missing_mods: Vec<String>,
    pub missing_mod_details: Vec<MissingSharedMod>,
    pub source_game_id: String,
    pub game_mismatch: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPayload {
    pub app_version: String,
    pub catalog: Vec<GameDefinition>,
    pub games: Vec<InstalledGame>,
    pub mods: Vec<ModItem>,
    pub profiles: Vec<ModProfile>,
    pub settings: AppSettings,
    pub deploy_slots: HashMap<String, String>,
    pub protocol_status: ProtocolStatus,
    pub detected_steam_roots: Vec<String>,
    pub pending_deep_links: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeepLinkResolved {
    pub payload: DeepLinkInstallPayload,
    pub mod_summary: GameBananaModSummary,
    pub matched_game_id: Option<String>,
    pub matched_file: Option<GameBananaFile>,
}
