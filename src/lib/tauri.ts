import { invoke } from "@tauri-apps/api/core";
import type {
  AppSettings,
  BootstrapPayload,
  CreatedProfileResult,
  DeepLinkResolved,
  DeployResult,
  GameBananaCategory,
  GameBananaFeedResponse,
  GameBananaFile,
  GameBananaModSummary,
  GameHealthStatus,
  ImportedProfileResult,
  InstalledGame,
  LaunchMode,
  ModConflict,
  ModItem,
  ModProfile,
  ModUpdateInfo,
  ProtocolStatus,
} from "../types";

export const api = {
  getBootstrapState: () => invoke<BootstrapPayload>("get_bootstrap_state"),
  scanGames: () => invoke<InstalledGame[]>("scan_games"),
  addCustomGame: (params: {
    directory: string;
    definitionId?: string | null;
    customName?: string | null;
    gamebananaId?: number | null;
  }) => invoke<InstalledGame>("add_custom_game", params),
  removeGame: (gameId: string) => invoke<InstalledGame[]>("remove_game", { gameId }),
  updateGameSettings: (params: {
    gameId: string;
    customLaunchCommand: string | null;
    launchArgs: string;
    gamebananaId: number | null;
    launchMode?: LaunchMode;
    forceModLaunchOptions?: boolean;
    requiredModArgs?: string[];
    requiredDllOverrides?: string[];
    protonOverride?: string | null;
    useGamemode?: boolean;
    useMangohud?: boolean;
    extraEnv?: string;
  }) => invoke<InstalledGame>("update_game_settings", params),

  listAvailableProtons: () => invoke<string[]>("list_available_protons"),
  fixPaksModsCasing: (gameId: string) =>
    invoke<string>("fix_paks_mods_casing", { gameId }),
  installUe4ssFromArchive: (gameId: string, archivePath: string) =>
    invoke<string>("install_ue4ss_from_archive", { gameId, archivePath }),

  getGameHealth: (gameId: string) => invoke<GameHealthStatus>("get_game_health", { gameId }),
  syncSteamLaunchOptions: (gameId: string) =>
    invoke<string>("sync_steam_launch_options_cmd", { gameId }),
  prepareDbfzEac: (gameId: string) => invoke<string>("prepare_dbfz_eac", { gameId }),

  importLocalMod: (params: {
    gameId: string;
    sourcePath: string;
    customName?: string | null;
  }) => invoke<ModItem>("import_local_mod", params),
  toggleMod: (modId: string, enabled: boolean) =>
    invoke<ModItem>("toggle_mod", { modId, enabled }),
  toggleModPak: (modId: string, relativePath: string, enabled: boolean) =>
    invoke<ModItem>("toggle_mod_pak", { modId, relativePath, enabled }),
  reorderMods: (gameId: string, orderedModIds: string[]) =>
    invoke<ModItem[]>("reorder_mods", { gameId, orderedModIds }),
  renameMod: (modId: string, newName: string) =>
    invoke<ModItem>("rename_mod", { modId, newName }),
  updateModCategories: (
    modId: string,
    rootCategory: string | null,
    subCategory: string | null,
  ) => invoke<ModItem>("update_mod_categories", { modId, rootCategory, subCategory }),
  deleteMod: (modId: string) => invoke<ModItem[]>("delete_mod", { modId }),
  bulkSetModsEnabled: (gameId: string, modIds: string[], enabled: boolean) =>
    invoke<ModItem[]>("bulk_set_mods_enabled", { gameId, modIds, enabled }),
  bulkDeleteMods: (gameId: string, modIds: string[]) =>
    invoke<ModItem[]>("bulk_delete_mods", { gameId, modIds }),

  getModConflicts: (gameId: string) => invoke<ModConflict[]>("get_mod_conflicts", { gameId }),
  deployGameMods: (gameId: string) => invoke<DeployResult>("deploy_game_mods", { gameId }),
  launchGame: (gameId: string, modded: boolean) =>
    invoke<string>("launch_game_cmd", { gameId, modded }),

  createProfile: (params: {
    gameId: string;
    name: string;
    description: string;
    copyFromCurrent: boolean;
    sourceProfileId?: string | null;
  }) => invoke<CreatedProfileResult>("create_profile", params),
  switchProfile: (gameId: string, profileId: string) =>
    invoke<ModItem[]>("switch_profile", { gameId, profileId }),
  renameProfile: (profileId: string, name: string, description: string) =>
    invoke<ModProfile>("rename_profile", { profileId, name, description }),
  deleteProfile: (gameId: string, profileId: string) =>
    invoke<string>("delete_profile", { gameId, profileId }),
  exportProfileCode: (gameId: string, profileId: string) =>
    invoke<string>("export_profile_code", { gameId, profileId }),
  importProfileCode: (gameId: string, code: string) =>
    invoke<ImportedProfileResult>("import_profile_code", { gameId, code }),

  updateSettings: (settings: AppSettings) =>
    invoke<AppSettings>("update_settings", { settings }),
  openPathInFileManager: (path: string) =>
    invoke<void>("open_path_in_file_manager", { path }),

  gbFetchFeed: (params: {
    gamebananaId: number;
    modelType: string;
    sort: string;
    page: number;
    perPage: number;
    search: string | null;
    categoryId: number | null;
    subCategoryId: number | null;
    includeNsfw: boolean;
    hideZerospark?: boolean;
    hideColorz?: boolean;
  }) => invoke<GameBananaFeedResponse>("gb_fetch_feed", params),
  gbFetchCategories: (gamebananaId: number, modelType: string) =>
    invoke<GameBananaCategory[]>("gb_fetch_categories", { gamebananaId, modelType }),
  gbFetchSubcategoryCounts: (modelType: string, parentCategoryId: number) =>
    invoke<Record<string, number>>("gb_fetch_subcategory_counts", {
      modelType,
      parentCategoryId,
    }),
  gbClearCache: () => invoke<void>("gb_clear_cache"),
  gbDownloadAndInstall: (params: {
    gameId: string;
    modSummary: GameBananaModSummary;
    file: GameBananaFile;
    replaceModId?: string | null;
  }) => invoke<ModItem>("gb_download_and_install", params),
  checkModUpdates: (gameId: string) =>
    invoke<ModUpdateInfo[]>("check_mod_updates", { gameId }),
  resolveUnverumUri: (rawUri: string) =>
    invoke<DeepLinkResolved>("resolve_unverum_uri", { rawUri }),

  registerProtocol: () => invoke<ProtocolStatus>("register_protocol"),
  getModsStorageDir: () => invoke<string>("get_mods_storage_dir"),
  getLastLaunchLog: () => invoke<string>("get_last_launch_log"),
};
