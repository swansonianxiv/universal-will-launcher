import type {
  AppSettings,
  BootstrapPayload,
  DeepLinkResolved,
  DownloadTaskEvent,
  GameBananaFile,
  GameBananaModSummary,
  GameDefinition,
  GameHealthStatus,
  GameLoadoutState,
  InstalledGame,
  LibraryStateSnapshot,
  ModConflict,
  ModItem,
  ModProfile,
  ProtocolStatus,
} from "../types";

export const DEFAULT_SETTINGS: AppSettings = {
  theme: "slate-cobalt",
  deployMode: "copy",
  customScanDirs: [],
  showNsfwMods: false,
  autoDeployOnLaunch: true,
  autoRegisterProtocol: true,
  selectedGameId: null,
  activeProfiles: {},
  customModsDir: null,
  muteThemeSfx: false,
};

export interface RetryableDownloadEntry {
  gameId: string;
  modSummary: GameBananaModSummary;
  file: GameBananaFile;
  replaceModId?: string;
}

export interface AppStoreState {
  booting: boolean;
  appVersion: string;
  catalog: GameDefinition[];
  games: InstalledGame[];
  allMods: ModItem[];
  allProfiles: ModProfile[];
  deploySlots: Record<string, string>;
  settings: AppSettings;
  protocolStatus: ProtocolStatus | null;
  detectedSteamRoots: string[];
  health: GameHealthStatus | null;
  conflicts: ModConflict[];
  downloads: DownloadTaskEvent[];
  deepLinkQueue: DeepLinkResolved[];
  lastDeployLogs: string[];
  retryableDownloads: Record<string, RetryableDownloadEntry>;
}

export const INITIAL_APP_STATE: AppStoreState = {
  booting: true,
  appVersion: "",
  catalog: [],
  games: [],
  allMods: [],
  allProfiles: [],
  deploySlots: {},
  settings: DEFAULT_SETTINGS,
  protocolStatus: null,
  detectedSteamRoots: [],
  health: null,
  conflicts: [],
  downloads: [],
  deepLinkQueue: [],
  lastDeployLogs: [],
  retryableDownloads: {},
};

export type AppAction =
  | { type: "bootstrapSuccess"; payload: BootstrapPayload }
  | { type: "bootstrapDone" }
  | { type: "applyLibrary"; snapshot: LibraryStateSnapshot }
  | { type: "applyLoadout"; loadout: GameLoadoutState }
  | { type: "updateGame"; game: InstalledGame }
  | { type: "setSettings"; settings: AppSettings }
  | { type: "setProtocolStatus"; status: ProtocolStatus }
  | { type: "setHealth"; health: GameHealthStatus | null }
  | { type: "setDeployUpToDate"; gameId: string; deployUpToDate: boolean }
  | { type: "setConflicts"; conflicts: ModConflict[] }
  | { type: "setLastDeployLogs"; logs: string[] }
  | { type: "upsertDownload"; event: DownloadTaskEvent }
  | { type: "clearCompletedDownloads" }
  | { type: "enqueueDeepLink"; resolved: DeepLinkResolved }
  | { type: "shiftDeepLink" }
  | { type: "recordRetryableDownload"; entry: RetryableDownloadEntry };

export function getDownloadRetryKey(
  gameId: string,
  modName: string,
  fileName: string,
): string {
  return `${gameId}::${modName}::${fileName}`;
}

export function appReducer(state: AppStoreState, action: AppAction): AppStoreState {
  switch (action.type) {
    case "bootstrapSuccess": {
      const d = action.payload;
      return {
        ...state,
        booting: false,
        appVersion: d.appVersion,
        catalog: d.catalog,
        games: d.games,
        allMods: d.mods,
        allProfiles: d.profiles,
        deploySlots: d.deploySlots,
        settings: d.settings,
        protocolStatus: d.protocolStatus,
        detectedSteamRoots: d.detectedSteamRoots,
      };
    }
    case "bootstrapDone":
      return { ...state, booting: false };
    case "applyLibrary": {
      const s = action.snapshot;
      const validModIds = new Set(s.mods.map((m) => m.id));
      const nextSlots: Record<string, string> = {};
      for (const [modId, slot] of Object.entries(state.deploySlots)) {
        if (validModIds.has(modId)) {
          nextSlots[modId] = slot;
        }
      }
      return {
        ...state,
        games: s.games,
        allMods: s.mods,
        allProfiles: s.profiles,
        deploySlots: nextSlots,
        settings: s.settings,
        detectedSteamRoots: s.detectedSteamRoots ?? state.detectedSteamRoots,
      };
    }
    case "applyLoadout": {
      const l = action.loadout;
      const oldGameModIds = new Set(
        state.allMods.filter((m) => m.gameId === l.gameId).map((m) => m.id),
      );
      const nextSlots: Record<string, string> = {};
      for (const [modId, slot] of Object.entries(state.deploySlots)) {
        if (!oldGameModIds.has(modId)) {
          nextSlots[modId] = slot;
        }
      }
      Object.assign(nextSlots, l.deploySlots);

      const nextSettings =
        l.activeProfileId && state.settings.activeProfiles[l.gameId] !== l.activeProfileId
          ? {
              ...state.settings,
              activeProfiles: {
                ...state.settings.activeProfiles,
                [l.gameId]: l.activeProfileId,
              },
            }
          : state.settings;

      return {
        ...state,
        allMods: [...state.allMods.filter((m) => m.gameId !== l.gameId), ...l.mods],
        allProfiles: [...state.allProfiles.filter((p) => p.gameId !== l.gameId), ...l.profiles],
        deploySlots: nextSlots,
        settings: nextSettings,
      };
    }
    case "updateGame":
      return {
        ...state,
        games: state.games.map((g) => (g.id === action.game.id ? action.game : g)),
      };
    case "setSettings":
      return { ...state, settings: action.settings };
    case "setProtocolStatus":
      return { ...state, protocolStatus: action.status };
    case "setHealth":
      return { ...state, health: action.health };
    case "setDeployUpToDate":
      if (!state.health || state.health.gameId !== action.gameId) {
        return state;
      }
      return {
        ...state,
        health: { ...state.health, deployUpToDate: action.deployUpToDate },
      };
    case "setConflicts":
      return { ...state, conflicts: action.conflicts };
    case "setLastDeployLogs":
      return { ...state, lastDeployLogs: action.logs };
    case "upsertDownload": {
      const idx = state.downloads.findIndex((d) => d.taskId === action.event.taskId);
      const downloads =
        idx === -1
          ? [action.event, ...state.downloads]
          : state.downloads.map((d, i) => (i === idx ? action.event : d));
      return { ...state, downloads };
    }
    case "clearCompletedDownloads":
      return {
        ...state,
        downloads: state.downloads.filter(
          (d) => d.status === "downloading" || d.status === "extracting",
        ),
      };
    case "enqueueDeepLink":
      return { ...state, deepLinkQueue: [...state.deepLinkQueue, action.resolved] };
    case "shiftDeepLink":
      return { ...state, deepLinkQueue: state.deepLinkQueue.slice(1) };
    case "recordRetryableDownload": {
      const key = getDownloadRetryKey(
        action.entry.gameId,
        action.entry.modSummary.name,
        action.entry.file.fileName,
      );
      return {
        ...state,
        retryableDownloads: {
          ...state.retryableDownloads,
          [key]: action.entry,
        },
      };
    }
  }
}

export function selectActiveGame(state: AppStoreState): InstalledGame | null {
  return (
    state.games.find((g) => g.id === state.settings.selectedGameId) ||
    state.games[0] ||
    null
  );
}

export function selectActiveGameMods(
  state: AppStoreState,
  activeGame: InstalledGame | null,
): ModItem[] {
  if (!activeGame) return [];
  return state.allMods
    .filter((m) => m.gameId === activeGame.id)
    .sort((a, b) => a.priority - b.priority);
}

export function selectActiveGameProfiles(
  state: AppStoreState,
  activeGame: InstalledGame | null,
): ModProfile[] {
  if (!activeGame) return [];
  return state.allProfiles.filter((p) => p.gameId === activeGame.id);
}

export function selectActiveProfileId(
  state: AppStoreState,
  activeGame: InstalledGame | null,
  activeGameProfiles: ModProfile[],
): string | null {
  if (!activeGame) return null;
  return state.settings.activeProfiles[activeGame.id] || activeGameProfiles[0]?.id || null;
}

/** Monotonic request token tracker so stale async responses never overwrite newer state. */
export function createLatestRequestGuard() {
  let seq = 0;
  return {
    next() {
      const token = ++seq;
      return () => token === seq;
    },
    invalidate() {
      seq++;
    },
  };
}
