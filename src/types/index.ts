export type DeployMode = "copy" | "hardlink" | "symlink";
export type LaunchMode = "auto" | "steamApplaunch" | "directProton" | "customCommand";
export type GameSource = "steam" | "customDirectory";

export type NavTab =
  | "dashboard"
  | "mods"
  | "browse"
  | "profiles"
  | "downloads"
  | "settings";

export interface GameDefinition {
  id: string;
  name: string;
  shortName: string;
  engine: string;
  steamAppIds: string[];
  gamebananaId: number | null;
  projectFolder: string;
  executableNames: string[];
  defaultFolderNames: string[];
  usesSig: boolean;
  usesUtoc: boolean;
  supportsSzModlib: boolean;
  supportsUe4ss: boolean;
  hasEac: boolean;
  accentColor: string;
  requiredModArgs: string[];
  requiredDllOverrides: string[];
  protonLaunchHint: string | null;
  notes: string | null;
}

export interface InstalledGame {
  id: string;
  definitionId: string | null;
  name: string;
  shortName: string;
  engine: string;
  installDir: string;
  paksDir: string;
  modsDeployDir: string;
  contentDir: string;
  binariesDir: string | null;
  executablePath: string | null;
  steamAppId: string | null;
  gamebananaId: number | null;
  source: GameSource;
  launchMode: LaunchMode;
  forceModLaunchOptions: boolean;
  requiredModArgs: string[];
  requiredDllOverrides: string[];
  customLaunchCommand: string | null;
  launchArgs: string;
  usesSig: boolean;
  usesUtoc: boolean;
  supportsSzModlib: boolean;
  supportsUe4ss: boolean;
  hasEac: boolean;
  protonOverride: string | null;
  useGamemode: boolean;
  useMangohud: boolean;
  extraEnv: string;
  protonLaunchHint: string | null;
  notes: string | null;
  lastDeployedAt: string | null;
}

export interface ModdedLaunchPlan {
  gameId: string;
  effectiveMode: string;
  forcedArgs: string[];
  detectedHookDlls: string[];
  effectiveDllOverrides: string[];
  wineDllOverridesEnv: string | null;
  commandPreview: string;
  steamLaunchOptionsLine: string;
  detectedProtonName: string | null;
  detectedProtonPath: string | null;
  compatDataPath: string | null;
  steamLocalconfigSynced: boolean;
  reason: string;
}

export interface PakFileEntry {
  relativePath: string;
  enabled: boolean;
  hasUtoc: boolean;
  hasUcas: boolean;
  hasSig: boolean;
  sizeBytes: number;
}

export interface ModItem {
  id: string;
  gameId: string;
  name: string;
  folderName: string;
  folderPath: string;
  enabled: boolean;
  priority: number;
  author: string | null;
  description: string | null;
  category: string | null;
  rootCategory: string | null;
  subCategory: string | null;
  version: string | null;
  previewUrl: string | null;
  homepageUrl: string | null;
  gamebananaModId: number | null;
  gamebananaModelType: string | null;
  gamebananaDateUpdated: number | null;
  installedAt: string;
  updatedAt: string | null;
  sizeBytes: number;
  paks: PakFileEntry[];
  hasUe4ss: boolean;
  hasLogicMods: boolean;
  hasSzModlib: boolean;
  hasAssetReplacements: boolean;
  fileCount: number;
}

export interface ModConflict {
  modAId: string;
  modAName: string;
  modBId: string;
  modBName: string;
  conflictingFiles: string[];
  severity: "warning" | "high";
}

export interface ProfileModState {
  modId: string;
  enabled: boolean;
  priority: number;
  disabledPaks: string[];
}

export interface ModProfile {
  id: string;
  gameId: string;
  name: string;
  description: string;
  createdAt: string;
  updatedAt: string;
  mods: ProfileModState[];
}

export interface GameHealthStatus {
  gameId: string;
  installExists: boolean;
  paksExists: boolean;
  defaultSigFound: boolean;
  defaultSigName: string | null;
  deployedModCount: number;
  ue4ssInstalled: boolean;
  asiLoaderInstalled: boolean;
  dbfzEacBypassReady: boolean;
  szModlibInstalled: boolean;
  protonLaunchHint: string | null;
  warnings: string[];
  deployUpToDate: boolean;
  sameFilesystemForHardlink: boolean;
  hasCaseConflictModsDir: boolean;
  launchPlan: ModdedLaunchPlan;
}

export interface DeployResult {
  gameId: string;
  deployedMods: number;
  deployedPaks: number;
  copiedSigs: number;
  ue4ssMods: number;
  szMods: number;
  replacedAssets: number;
  warnings: string[];
  logs: string[];
}

export interface AppSettings {
  theme: string;
  deployMode: DeployMode;
  customScanDirs: string[];
  showNsfwMods: boolean;
  autoDeployOnLaunch: boolean;
  autoRegisterProtocol: boolean;
  selectedGameId: string | null;
  activeProfiles: Record<string, string>;
  customModsDir: string | null;
  muteThemeSfx: boolean;
}

export interface ProtocolStatus {
  registered: boolean;
  desktopFilePath: string;
  execCommand: string;
  handlerOutput: string;
}

export interface BootstrapPayload {
  appVersion: string;
  catalog: GameDefinition[];
  games: InstalledGame[];
  mods: ModItem[];
  profiles: ModProfile[];
  settings: AppSettings;
  deploySlots: Record<string, string>;
  protocolStatus: ProtocolStatus;
  detectedSteamRoots: string[];
  pendingDeepLinks: string[];
}

export interface DownloadTaskEvent {
  taskId: string;
  gameId: string;
  modName: string;
  fileName: string;
  downloadedBytes: number;
  totalBytes: number;
  status: "downloading" | "extracting" | "completed" | "failed";
  error: string | null;
}

export interface GameBananaFile {
  id: number;
  fileName: string;
  fileSize: number;
  description: string;
  downloadUrl: string;
  downloadCount: number;
  dateAdded: number;
}

export interface GameBananaModSummary {
  id: number;
  modelType: string;
  name: string;
  description: string;
  textHtml: string | null;
  profileUrl: string;
  author: string;
  authorAvatar: string | null;
  category: string;
  rootCategory: string | null;
  subCategory: string | null;
  categoryId: number | null;
  rootCategoryId: number | null;
  categoryIcon: string | null;
  previewImage: string | null;
  screenshots: string[];
  likes: number;
  views: number;
  downloads: number;
  dateAdded: number;
  dateUpdated: number;
  isNsfw: boolean;
  gameId: number | null;
  gameName: string | null;
  files: GameBananaFile[];
}

export interface GameBananaFeedResponse {
  records: GameBananaModSummary[];
  page: number;
  totalPages: number;
  totalRecords: number;
}

export interface GameBananaCategory {
  id: number;
  parentId: number;
  name: string;
  itemCount: number;
  childCount: number;
  iconUrl: string | null;
  profileUrl: string | null;
}

export interface DeepLinkInstallPayload {
  rawUri: string;
  downloadUrl: string;
  modelType: string;
  modId: number;
  fileId: number | null;
}

export interface DeepLinkResolved {
  payload: DeepLinkInstallPayload;
  modSummary: GameBananaModSummary;
  matchedGameId: string | null;
  matchedFile: GameBananaFile | null;
}

export interface GameSettingsPatch {
  gameId: string;
  customLaunchCommand?: string | null;
  launchArgs?: string;
  gamebananaId?: number | null;
  launchMode?: LaunchMode;
  forceModLaunchOptions?: boolean;
  requiredModArgs?: string[];
  requiredDllOverrides?: string[];
  protonOverride?: string | null;
  useGamemode?: boolean;
  useMangohud?: boolean;
  extraEnv?: string;
}

export interface GameLoadoutState {
  gameId: string;
  mods: ModItem[];
  profiles: ModProfile[];
  activeProfileId: string | null;
  deploySlots: Record<string, string>;
}

export interface LibraryStateSnapshot {
  games: InstalledGame[];
  mods: ModItem[];
  profiles: ModProfile[];
  settings: AppSettings;
  detectedSteamRoots?: string[];
}

export interface AddedGameResult {
  game: InstalledGame;
  library: LibraryStateSnapshot;
}

export interface InstalledModResult {
  modItem: ModItem;
  loadout: GameLoadoutState;
}

export interface CreatedProfileResult {
  profile: ModProfile;
  loadout: GameLoadoutState;
}

export interface ModUpdateInfo {
  modId: string;
  gamebananaModId: number;
  modelType: string;
  modName: string;
  latestDateUpdated: number;
  modSummary: GameBananaModSummary;
}

export interface MissingSharedMod {
  name: string;
  gbId: number | null;
  modelType: string;
}

export interface ImportedProfileResult {
  profile: ModProfile;
  loadout: GameLoadoutState;
  matchedCount: number;
  missingMods: string[];
  missingModDetails: MissingSharedMod[];
  sourceGameId: string;
  gameMismatch: boolean;
}

export interface ToastMessage {
  id: string;
  title: string;
  description?: string;
  variant: "info" | "success" | "warning" | "error";
}
