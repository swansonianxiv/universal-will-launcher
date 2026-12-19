import React, {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
} from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AppSettings,
  DeepLinkResolved,
  DownloadTaskEvent,
  GameBananaFile,
  GameBananaModSummary,
  GameDefinition,
  GameHealthStatus,
  GameSettingsPatch,
  ImportedProfileResult,
  InstalledGame,
  MissingSharedMod,
  ModConflict,
  ModItem,
  ModProfile,
  ModUpdateInfo,
  NavTab,
  ProtocolStatus,
  ToastMessage,
} from "../types";
import { api } from "./tauri";
import { applyTheme } from "./themes";
import {
  appReducer,
  createLatestRequestGuard,
  getDownloadRetryKey,
  INITIAL_APP_STATE,
  selectActiveGame,
  selectActiveGameMods,
  selectActiveGameProfiles,
  selectActiveProfileId,
} from "./appStore";

export type BackendClient = typeof api;

export type PushToastFn = (
  title: string,
  variant?: ToastMessage["variant"],
  description?: string,
) => void;

export interface AppController {
  client: BackendClient;
  booting: boolean;
  appVersion: string;
  activeTab: NavTab;
  setActiveTab: (tab: NavTab) => void;
  gameSelectorOpen: boolean;
  setGameSelectorOpen: (open: boolean) => void;
  catalog: GameDefinition[];
  games: InstalledGame[];
  activeGame: InstalledGame | null;
  activeGameMods: ModItem[];
  activeGameProfiles: ModProfile[];
  activeProfileId: string | null;
  deploySlots: Record<string, string>;
  settings: AppSettings;
  protocolStatus: ProtocolStatus | null;
  detectedSteamRoots: string[];
  health: GameHealthStatus | null;
  conflicts: ModConflict[];
  deepLinkModal: DeepLinkResolved | null;
  dismissDeepLinkModal: () => void;
  isDeploying: boolean;
  isLaunching: boolean;
  isDragHover: boolean;
  lastDeployLogs: string[];
  enabledModCount: number;
  activeDownloadCount: number;
  updateSettings: (next: AppSettings) => Promise<void>;
  selectGame: (gameId: string) => Promise<void>;
  rescanGames: () => Promise<void>;
  addCustomGame: (params: {
    directory: string;
    definitionId?: string | null;
    customName?: string | null;
    gamebananaId?: number | null;
  }) => Promise<void>;
  removeGame: (gameId: string) => Promise<void>;
  updateGameSettings: (patch: GameSettingsPatch) => Promise<void>;
  syncSteamLaunchOptions: () => Promise<void>;
  importArchive: () => Promise<void>;
  importFolder: () => Promise<void>;
  toggleMod: (modId: string, enabled: boolean) => Promise<void>;
  toggleModPak: (modId: string, relativePath: string, enabled: boolean) => Promise<void>;
  reorderMods: (orderedIds: string[]) => Promise<void>;
  renameMod: (modId: string, newName: string) => Promise<void>;
  updateModCategories: (
    modId: string,
    rootCategory: string | null,
    subCategory: string | null,
  ) => Promise<void>;
  deleteMod: (modId: string) => Promise<void>;
  bulkSetModsEnabled: (modIds: string[], enabled: boolean) => Promise<void>;
  bulkDeleteMods: (modIds: string[]) => Promise<void>;
  deploy: () => Promise<void>;
  launch: (modded: boolean) => Promise<void>;
  createProfile: (
    name: string,
    description: string,
    copyFromCurrent: boolean,
    sourceProfileId?: string | null,
  ) => Promise<void>;
  switchProfile: (profileId: string) => Promise<void>;
  renameProfile: (profileId: string, name: string, description: string) => Promise<void>;
  deleteProfile: (profileId: string) => Promise<void>;
  exportProfileCode: (profileId: string) => Promise<void>;
  importProfileCode: (code: string) => Promise<ImportedProfileResult | undefined>;
  downloadMissingProfileMods: (
    profileId: string,
    items: MissingSharedMod[],
  ) => Promise<number[]>;
  installLinks: (rawInput: string) => Promise<void>;
  checkModUpdates: () => Promise<ModUpdateInfo[]>;
  installGameBananaFile: (
    mod: GameBananaModSummary,
    file: GameBananaFile,
    overrideGameId?: string,
    replaceModId?: string,
  ) => Promise<void>;
  registerProtocol: () => Promise<void>;
  prepareDbfzEac: () => Promise<void>;
  fixPaksModsCasing: () => Promise<void>;
  installUe4ssArchive: () => Promise<void>;
  openPath: (path: string) => void;
}

export interface DownloadsController {
  downloads: DownloadTaskEvent[];
  canRetryDownload: (dl: DownloadTaskEvent) => boolean;
  retryDownload: (dl: DownloadTaskEvent) => Promise<void>;
  clearCompletedDownloads: () => void;
}

const AppControllerContext = createContext<AppController | null>(null);
const DownloadsControllerContext = createContext<DownloadsController | null>(null);

export function useApp(): AppController {
  const ctx = useContext(AppControllerContext);
  if (!ctx) {
    throw new Error("useApp must be used inside AppProvider");
  }
  return ctx;
}

export function useDownloads(): DownloadsController {
  const ctx = useContext(DownloadsControllerContext);
  if (!ctx) {
    throw new Error("useDownloads must be used inside AppProvider");
  }
  return ctx;
}

interface AppProviderProps {
  client?: BackendClient;
  pushToast: PushToastFn;
  children: React.ReactNode;
}

export const AppProvider: React.FC<AppProviderProps> = ({
  client = api,
  pushToast,
  children,
}) => {
  const [state, dispatch] = useReducer(appReducer, INITIAL_APP_STATE);
  const [activeTab, setActiveTab] = useState<NavTab>("dashboard");
  const [gameSelectorOpen, setGameSelectorOpen] = useState(false);
  const [isDeploying, setIsDeploying] = useState(false);
  const [isLaunching, setIsLaunching] = useState(false);
  const [isDragHover, setIsDragHover] = useState(false);

  const activeGame = useMemo(() => selectActiveGame(state), [state.games, state.settings.selectedGameId]);
  const activeGameMods = useMemo(
    () => selectActiveGameMods(state, activeGame),
    [state.allMods, activeGame],
  );
  const activeGameProfiles = useMemo(
    () => selectActiveGameProfiles(state, activeGame),
    [state.allProfiles, activeGame],
  );
  const activeProfileId = useMemo(
    () => selectActiveProfileId(state, activeGame, activeGameProfiles),
    [state.settings.activeProfiles, activeGame, activeGameProfiles],
  );

  const healthGuardRef = useRef(createLatestRequestGuard());
  const deployStatusGuardRef = useRef(createLatestRequestGuard());
  const conflictsGuardRef = useRef(createLatestRequestGuard());

  const refreshHealth = useCallback(
    async (gameId: string) => {
      const isLatest = healthGuardRef.current.next();
      deployStatusGuardRef.current.invalidate();
      try {
        const h = await client.getGameHealth(gameId);
        if (isLatest()) {
          dispatch({ type: "setHealth", health: h });
        }
      } catch {
        // ignore transient errors
      }
    },
    [client],
  );

  const refreshConflicts = useCallback(
    async (gameId: string) => {
      const isLatest = conflictsGuardRef.current.next();
      try {
        const c = await client.getModConflicts(gameId);
        if (isLatest()) {
          dispatch({ type: "setConflicts", conflicts: c });
        }
      } catch {
        // ignore transient errors
      }
    },
    [client],
  );

  const refreshGameDerived = useCallback(
    async (gameId: string) => {
      await Promise.all([refreshHealth(gameId), refreshConflicts(gameId)]);
    },
    [refreshHealth, refreshConflicts],
  );

  const handleIncomingUri = useCallback(
    async (rawUri: string) => {
      try {
        pushToast("Resolving 1-click link", "info");
        const resolved = await client.resolveUnverumUri(rawUri);
        dispatch({ type: "enqueueDeepLink", resolved });
      } catch (e) {
        pushToast("Invalid 1-click link", "error", String(e));
      }
    },
    [client, pushToast],
  );

  const activeGameRef = useRef<InstalledGame | null>(activeGame);
  activeGameRef.current = activeGame;
  const handleIncomingUriRef = useRef(handleIncomingUri);
  handleIncomingUriRef.current = handleIncomingUri;
  const pushToastRef = useRef(pushToast);
  pushToastRef.current = pushToast;

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const data = await client.getBootstrapState();
        if (!active) return;
        dispatch({ type: "bootstrapSuccess", payload: data });
        applyTheme(data.settings.theme, data.settings.muteThemeSfx);
        for (const uri of data.pendingDeepLinks) {
          void handleIncomingUriRef.current(uri);
        }
      } catch (e) {
        if (!active) return;
        pushToastRef.current("Failed to load Universal Will Launcher state", "error", String(e));
        dispatch({ type: "bootstrapDone" });
      }
    })();
    return () => {
      active = false;
    };
  }, [client]);

  const lastHealthGameIdRef = useRef<string | null>(null);
  useEffect(() => {
    if (!activeGame) {
      lastHealthGameIdRef.current = null;
      dispatch({ type: "setLastDeployLogs", logs: [] });
      healthGuardRef.current.invalidate();
      dispatch({ type: "setHealth", health: null });
      return;
    }
    if (lastHealthGameIdRef.current !== activeGame.id) {
      lastHealthGameIdRef.current = activeGame.id;
      dispatch({ type: "setLastDeployLogs", logs: [] });
      void refreshHealth(activeGame.id);
      return;
    }
    const timer = window.setTimeout(() => {
      void refreshHealth(activeGame.id);
    }, 250);
    return () => window.clearTimeout(timer);
  }, [activeGame?.id, state.settings.customModsDir, refreshHealth]);

  const lastDeployStatusGameIdRef = useRef<string | null>(null);
  useEffect(() => {
    if (!activeGame) {
      lastDeployStatusGameIdRef.current = null;
      deployStatusGuardRef.current.invalidate();
      return;
    }
    if (lastDeployStatusGameIdRef.current !== activeGame.id) {
      lastDeployStatusGameIdRef.current = activeGame.id;
      deployStatusGuardRef.current.invalidate();
      return;
    }
    const gameId = activeGame.id;
    const timer = window.setTimeout(() => {
      const isLatest = deployStatusGuardRef.current.next();
      client
        .checkDeployUpToDate(gameId)
        .then((deployUpToDate) => {
          if (isLatest()) {
            dispatch({ type: "setDeployUpToDate", gameId, deployUpToDate });
          }
        })
        .catch(() => {
          // ignore transient errors
        });
    }, 250);
    return () => window.clearTimeout(timer);
  }, [activeGame?.id, activeGameMods, state.settings.deployMode, client]);

  const conflictsSignature = useMemo(() => {
    if (!activeGame) return "";
    return activeGameMods
      .filter((m) => m.enabled)
      .map((m) => {
        const enabledPaks = m.paks
          .filter((p) => p.enabled)
          .map((p) => p.relativePath)
          .join(",");
        return `${m.id}:${m.priority}:${enabledPaks}`;
      })
      .join("|");
  }, [activeGame?.id, activeGameMods]);

  const lastConflictsGameIdRef = useRef<string | null>(null);
  useEffect(() => {
    if (!activeGame) {
      lastConflictsGameIdRef.current = null;
      conflictsGuardRef.current.invalidate();
      dispatch({ type: "setConflicts", conflicts: [] });
      return;
    }
    if (lastConflictsGameIdRef.current !== activeGame.id) {
      lastConflictsGameIdRef.current = activeGame.id;
      void refreshConflicts(activeGame.id);
      return;
    }
    const timer = window.setTimeout(() => {
      void refreshConflicts(activeGame.id);
    }, 200);
    return () => window.clearTimeout(timer);
  }, [activeGame?.id, conflictsSignature, refreshConflicts]);

  useEffect(() => {
    let disposed = false;
    let unlistenDl: (() => void) | null = null;
    let unlistenUri: (() => void) | null = null;
    let unlistenDrop: (() => void) | null = null;

    listen<DownloadTaskEvent>("download-progress", (event) => {
      dispatch({ type: "upsertDownload", event: event.payload });
    }).then((fn) => {
      if (disposed) fn();
      else unlistenDl = fn;
    });

    listen<string>("unverum-deep-link", (event) => {
      if (event.payload) {
        void handleIncomingUriRef.current(event.payload);
      }
    }).then((fn) => {
      if (disposed) fn();
      else unlistenUri = fn;
    });

    getCurrentWebview()
      .onDragDropEvent(async (event) => {
        if (event.payload.type === "over") {
          setIsDragHover(true);
        } else if (event.payload.type === "leave") {
          setIsDragHover(false);
        } else if (event.payload.type === "drop") {
          setIsDragHover(false);
          const currentGame = activeGameRef.current;
          if (!currentGame) {
            pushToastRef.current("Select a game before dropping mods", "warning");
            return;
          }
          for (const p of event.payload.paths) {
            try {
              const res = await client.importLocalMod({ gameId: currentGame.id, sourcePath: p });
              dispatch({ type: "applyLoadout", loadout: res.loadout });
              pushToastRef.current(
                `Imported ${res.modItem.name}`,
                "success",
                `${res.modItem.paks.length} pak detected`,
              );
            } catch (err) {
              pushToastRef.current("Import failed", "error", String(err));
            }
          }
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlistenDrop = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      if (unlistenDl) unlistenDl();
      if (unlistenUri) unlistenUri();
      if (unlistenDrop) unlistenDrop();
    };
  }, [client]);

  const updateSettings = useCallback(
    async (next: AppSettings) => {
      dispatch({ type: "setSettings", settings: next });
      applyTheme(next.theme, next.muteThemeSfx);
      try {
        await client.updateSettings(next);
      } catch (e) {
        pushToast("Failed saving settings", "error", String(e));
      }
    },
    [client, pushToast],
  );

  const selectGame = useCallback(
    async (gameId: string) => {
      await updateSettings({ ...state.settings, selectedGameId: gameId });
    },
    [state.settings, updateSettings],
  );

  const rescanGames = useCallback(async () => {
    try {
      const snapshot = await client.scanGames();
      dispatch({ type: "applyLibrary", snapshot });
      pushToast(`Scan complete · ${snapshot.games.length} games found`, "success");
    } catch (e) {
      pushToast("Rescan failed", "error", String(e));
    }
  }, [client, pushToast]);

  const addCustomGame = useCallback(
    async (params: {
      directory: string;
      definitionId?: string | null;
      customName?: string | null;
      gamebananaId?: number | null;
    }) => {
      try {
        const res = await client.addCustomGame(params);
        dispatch({ type: "applyLibrary", snapshot: res.library });
        pushToast(`Added ${res.game.name}`, "success", res.game.paksDir);
      } catch (e) {
        pushToast("Could not add game directory", "error", String(e));
        throw e;
      }
    },
    [client, pushToast],
  );

  const removeGame = useCallback(
    async (gameId: string) => {
      try {
        const snapshot = await client.removeGame(gameId);
        dispatch({ type: "applyLibrary", snapshot });
        pushToast("Removed game from library", "info");
      } catch (e) {
        pushToast("Failed removing game", "error", String(e));
      }
    },
    [client, pushToast],
  );

  const updateGameSettings = useCallback(
    async (patch: GameSettingsPatch) => {
      try {
        const updated = await client.updateGameSettings(patch);
        dispatch({ type: "updateGame", game: updated });
        await refreshGameDerived(updated.id);
        pushToast("Saved game settings", "success");
      } catch (e) {
        pushToast("Failed updating game settings", "error", String(e));
      }
    },
    [client, refreshGameDerived, pushToast],
  );

  const syncSteamLaunchOptions = useCallback(async () => {
    if (!activeGame) return;
    try {
      const msg = await client.syncSteamLaunchOptions(activeGame.id);
      await refreshGameDerived(activeGame.id);
      pushToast("Synced Steam launch options", "success", msg);
    } catch (e) {
      pushToast("Steam sync failed", "error", String(e));
    }
  }, [activeGame, client, refreshGameDerived, pushToast]);

  const importArchive = useCallback(async () => {
    if (!activeGame) return;
    const selected = await open({
      multiple: true,
      title: `Import archive or pak for ${activeGame.shortName}`,
      filters: [
        {
          name: "Mod archives and paks",
          extensions: ["zip", "7z", "rar", "tar", "gz", "tgz", "xz", "zst", "bz2", "pak"],
        },
      ],
    });
    const paths = Array.isArray(selected) ? selected : selected ? [selected] : [];
    for (const p of paths) {
      try {
        const res = await client.importLocalMod({ gameId: activeGame.id, sourcePath: p });
        dispatch({ type: "applyLoadout", loadout: res.loadout });
        pushToast(
          `Imported ${res.modItem.name}`,
          "success",
          `${res.modItem.paks.length} pak found`,
        );
      } catch (e) {
        pushToast("Import failed", "error", String(e));
      }
    }
  }, [activeGame, client, pushToast]);

  const importFolder = useCallback(async () => {
    if (!activeGame) return;
    const dir = await open({
      directory: true,
      multiple: false,
      title: `Select mod folder for ${activeGame.shortName}`,
    });
    if (typeof dir === "string") {
      try {
        const res = await client.importLocalMod({ gameId: activeGame.id, sourcePath: dir });
        dispatch({ type: "applyLoadout", loadout: res.loadout });
        pushToast(`Imported ${res.modItem.name}`, "success");
      } catch (e) {
        pushToast("Folder import failed", "error", String(e));
      }
    }
  }, [activeGame, client, pushToast]);

  const toggleMod = useCallback(
    async (modId: string, enabled: boolean) => {
      try {
        const loadout = await client.toggleMod(modId, enabled);
        dispatch({ type: "applyLoadout", loadout });
      } catch (e) {
        pushToast("Failed toggling mod", "error", String(e));
      }
    },
    [client, pushToast],
  );

  const toggleModPak = useCallback(
    async (modId: string, relativePath: string, enabled: boolean) => {
      try {
        const loadout = await client.toggleModPak(modId, relativePath, enabled);
        dispatch({ type: "applyLoadout", loadout });
      } catch (e) {
        pushToast("Failed updating pak selection", "error", String(e));
      }
    },
    [client, pushToast],
  );

  const reorderMods = useCallback(
    async (orderedIds: string[]) => {
      if (!activeGame) return;
      try {
        const loadout = await client.reorderMods(activeGame.id, orderedIds);
        dispatch({ type: "applyLoadout", loadout });
      } catch (e) {
        pushToast("Failed reordering mods", "error", String(e));
      }
    },
    [activeGame, client, pushToast],
  );

  const renameMod = useCallback(
    async (modId: string, newName: string) => {
      try {
        const loadout = await client.renameMod(modId, newName);
        dispatch({ type: "applyLoadout", loadout });
      } catch (e) {
        pushToast("Rename failed", "error", String(e));
      }
    },
    [client, pushToast],
  );

  const updateModCategories = useCallback(
    async (modId: string, rootCategory: string | null, subCategory: string | null) => {
      try {
        const loadout = await client.updateModCategories(modId, rootCategory, subCategory);
        dispatch({ type: "applyLoadout", loadout });
        pushToast("Updated mod category", "success");
      } catch (e) {
        pushToast("Failed updating mod category", "error", String(e));
      }
    },
    [client, pushToast],
  );

  const deleteMod = useCallback(
    async (modId: string) => {
      if (!activeGame) return;
      try {
        const loadout = await client.deleteMod(modId);
        dispatch({ type: "applyLoadout", loadout });
        pushToast("Deleted mod", "info");
      } catch (e) {
        pushToast("Failed deleting mod", "error", String(e));
      }
    },
    [activeGame, client, pushToast],
  );

  const bulkSetModsEnabled = useCallback(
    async (modIds: string[], enabled: boolean) => {
      if (!activeGame || modIds.length === 0) return;
      try {
        const loadout = await client.bulkSetModsEnabled(activeGame.id, modIds, enabled);
        dispatch({ type: "applyLoadout", loadout });
        pushToast(
          `${enabled ? "Enabled" : "Disabled"} ${modIds.length} mod${modIds.length === 1 ? "" : "s"}`,
          "info",
        );
      } catch (e) {
        pushToast("Bulk update failed", "error", String(e));
      }
    },
    [activeGame, client, pushToast],
  );

  const bulkDeleteMods = useCallback(
    async (modIds: string[]) => {
      if (!activeGame || modIds.length === 0) return;
      try {
        const loadout = await client.bulkDeleteMods(activeGame.id, modIds);
        dispatch({ type: "applyLoadout", loadout });
        pushToast(`Deleted ${modIds.length} mod${modIds.length === 1 ? "" : "s"}`, "info");
      } catch (e) {
        pushToast("Bulk delete failed", "error", String(e));
      }
    },
    [activeGame, client, pushToast],
  );

  const deploy = useCallback(async () => {
    if (!activeGame || isDeploying || isLaunching) return;
    setIsDeploying(true);
    try {
      const res = await client.deployGameMods(activeGame.id);
      dispatch({ type: "setLastDeployLogs", logs: res.logs });
      await refreshGameDerived(activeGame.id);
      pushToast(
        `Built loadout for ${activeGame.shortName}`,
        res.warnings.length > 0 ? "warning" : "success",
        `${res.deployedMods} mods · ${res.deployedPaks} paks · ${res.copiedSigs} sigs${
          res.warnings.length > 0 ? ` · ${res.warnings[0]}` : ""
        }`,
      );
    } catch (e) {
      pushToast("Build failed", "error", String(e));
    } finally {
      setIsDeploying(false);
    }
  }, [activeGame, isDeploying, isLaunching, client, refreshGameDerived, pushToast]);

  const launch = useCallback(
    async (modded: boolean) => {
      if (!activeGame || isDeploying || isLaunching) return;
      setIsLaunching(true);
      try {
        const msg = await client.launchGame(activeGame.id, modded);
        await refreshHealth(activeGame.id);
        pushToast(modded ? "Launching modded" : "Launching vanilla", "success", msg);
      } catch (e) {
        pushToast("Launch failed", "error", String(e));
      } finally {
        setIsLaunching(false);
      }
    },
    [activeGame, isDeploying, isLaunching, client, refreshHealth, pushToast],
  );

  const createProfile = useCallback(
    async (
      name: string,
      description: string,
      copyFromCurrent: boolean,
      sourceProfileId?: string | null,
    ) => {
      if (!activeGame) return;
      try {
        const res = await client.createProfile({
          gameId: activeGame.id,
          name,
          description,
          copyFromCurrent,
          sourceProfileId: sourceProfileId ?? null,
        });
        dispatch({ type: "applyLoadout", loadout: res.loadout });
        pushToast(`Profile ${res.profile.name} created`, "success");
      } catch (e) {
        pushToast("Failed creating profile", "error", String(e));
      }
    },
    [activeGame, client, pushToast],
  );

  const switchProfile = useCallback(
    async (profileId: string) => {
      if (!activeGame) return;
      try {
        const loadout = await client.switchProfile(activeGame.id, profileId);
        dispatch({ type: "applyLoadout", loadout });
        const target = loadout.profiles.find((p) => p.id === profileId);
        pushToast(`Switched to ${target?.name ?? "loadout"}`, "info");
      } catch (e) {
        pushToast("Failed switching profile", "error", String(e));
      }
    },
    [activeGame, client, pushToast],
  );

  const renameProfile = useCallback(
    async (profileId: string, name: string, description: string) => {
      try {
        const loadout = await client.renameProfile(profileId, name, description);
        dispatch({ type: "applyLoadout", loadout });
        pushToast("Updated profile", "success");
      } catch (e) {
        pushToast("Failed updating profile", "error", String(e));
      }
    },
    [client, pushToast],
  );

  const deleteProfile = useCallback(
    async (profileId: string) => {
      if (!activeGame) return;
      try {
        const loadout = await client.deleteProfile(activeGame.id, profileId);
        dispatch({ type: "applyLoadout", loadout });
        pushToast("Deleted profile", "info");
      } catch (e) {
        pushToast("Cannot delete profile", "error", String(e));
      }
    },
    [activeGame, client, pushToast],
  );

  const exportProfileCode = useCallback(
    async (profileId: string) => {
      if (!activeGame) return;
      try {
        const code = await client.exportProfileCode(activeGame.id, profileId);
        await navigator.clipboard.writeText(code);
        pushToast(
          "Copied share code",
          "success",
          "Share this uwl1: code to replicate this loadout",
        );
      } catch (e) {
        pushToast("Failed exporting share code", "error", String(e));
      }
    },
    [activeGame, client, pushToast],
  );

  const importProfileCode = useCallback(
    async (code: string): Promise<ImportedProfileResult | undefined> => {
      if (!activeGame) return undefined;
      try {
        const res = await client.importProfileCode(activeGame.id, code);
        dispatch({ type: "applyLoadout", loadout: res.loadout });
        const missingNote =
          res.missingMods.length > 0
            ? ` · ${res.missingMods.length} not installed (${res.missingMods.slice(0, 2).join(", ")}${res.missingMods.length > 2 ? "…" : ""})`
            : "";
        pushToast(
          `Imported ${res.profile.name}`,
          res.missingMods.length > 0 ? "warning" : "success",
          `${res.matchedCount} mod${res.matchedCount === 1 ? "" : "s"} matched${missingNote}`,
        );
        return res;
      } catch (e) {
        pushToast("Invalid share code", "error", String(e));
        throw e;
      }
    },
    [activeGame, client, pushToast],
  );

  const installGameBananaFile = useCallback(
    async (
      mod: GameBananaModSummary,
      file: GameBananaFile,
      overrideGameId?: string,
      replaceModId?: string,
    ) => {
      const targetGameId = overrideGameId || activeGame?.id;
      if (!targetGameId) return;
      dispatch({
        type: "recordRetryableDownload",
        entry: { gameId: targetGameId, modSummary: mod, file, replaceModId },
      });
      try {
        pushToast(
          replaceModId ? `Updating ${mod.name}` : `Downloading ${mod.name}`,
          "info",
          file.fileName,
        );
        const res = await client.gbDownloadAndInstall({
          gameId: targetGameId,
          modSummary: mod,
          file,
          replaceModId: replaceModId ?? null,
        });
        dispatch({ type: "applyLoadout", loadout: res.loadout });
        pushToast(
          replaceModId ? `Updated ${res.modItem.name}` : `Installed ${res.modItem.name}`,
          "success",
          `${res.modItem.paks.length} pak ready`,
        );
      } catch (e) {
        pushToast("Download failed", "error", String(e));
      }
    },
    [activeGame, client, pushToast],
  );

  const downloadMissingProfileMods = useCallback(
    async (_profileId: string, items: MissingSharedMod[]): Promise<number[]> => {
      if (!activeGame) return [];
      const gameId = activeGame.id;
      const downloadedGbIds: number[] = [];
      let failedCount = 0;

      for (const item of items) {
        if (item.gbId === null) continue;
        const segment =
          item.modelType === "Sound" ? "sounds" : item.modelType === "Wip" ? "wips" : "mods";
        try {
          const resolved = await client.resolveUnverumUri(
            `https://gamebanana.com/${segment}/${item.gbId}`,
          );
          const file = resolved.matchedFile ?? resolved.modSummary.files[0];
          if (!file) {
            failedCount++;
            continue;
          }
          dispatch({
            type: "recordRetryableDownload",
            entry: { gameId, modSummary: resolved.modSummary, file },
          });
          const res = await client.gbDownloadAndInstall({
            gameId,
            modSummary: resolved.modSummary,
            file,
          });
          if (!res.modItem.enabled) {
            const toggled = await client.toggleMod(res.modItem.id, true);
            dispatch({ type: "applyLoadout", loadout: toggled });
          } else {
            dispatch({ type: "applyLoadout", loadout: res.loadout });
          }
          downloadedGbIds.push(item.gbId);
        } catch {
          failedCount++;
        }
      }

      pushToast(
        `Downloaded ${downloadedGbIds.length} missing mod${downloadedGbIds.length === 1 ? "" : "s"}`,
        failedCount > 0 ? "warning" : "success",
        failedCount > 0 ? `${failedCount} failed` : undefined,
      );
      return downloadedGbIds;
    },
    [activeGame, client, pushToast],
  );

  const installLinks = useCallback(
    async (rawInput: string) => {
      const links = rawInput
        .split(/\r?\n/)
        .map((l) => l.trim())
        .filter(Boolean);
      if (links.length === 0) return;
      if (links.length === 1) {
        await handleIncomingUri(links[0]);
        return;
      }
      let installedCount = 0;
      let failedCount = 0;
      for (const link of links) {
        try {
          const resolved = await client.resolveUnverumUri(link);
          const targetGameId = resolved.matchedGameId || activeGame?.id;
          if (!targetGameId || !resolved.matchedFile) {
            failedCount++;
            continue;
          }
          dispatch({
            type: "recordRetryableDownload",
            entry: {
              gameId: targetGameId,
              modSummary: resolved.modSummary,
              file: resolved.matchedFile,
            },
          });
          const res = await client.gbDownloadAndInstall({
            gameId: targetGameId,
            modSummary: resolved.modSummary,
            file: resolved.matchedFile,
          });
          dispatch({ type: "applyLoadout", loadout: res.loadout });
          installedCount++;
        } catch {
          failedCount++;
        }
      }
      pushToast(
        "Batch import finished",
        failedCount > 0 ? "warning" : "success",
        `${installedCount} installed${failedCount > 0 ? ` · ${failedCount} failed` : ""}`,
      );
    },
    [activeGame, client, handleIncomingUri, pushToast],
  );

  const checkModUpdates = useCallback(async (): Promise<ModUpdateInfo[]> => {
    if (!activeGame) return [];
    try {
      const updates = await client.checkModUpdates(activeGame.id);
      if (updates.length === 0) {
        pushToast("All mods are up to date", "info");
      } else {
        pushToast(
          `Found ${updates.length} mod update${updates.length === 1 ? "" : "s"}`,
          "info",
        );
      }
      return updates;
    } catch (e) {
      pushToast("Update check failed", "error", String(e));
      return [];
    }
  }, [activeGame, client, pushToast]);

  const canRetryDownload = useCallback(
    (dl: DownloadTaskEvent) =>
      Boolean(
        state.retryableDownloads[getDownloadRetryKey(dl.gameId, dl.modName, dl.fileName)],
      ),
    [state.retryableDownloads],
  );

  const retryDownload = useCallback(
    async (dl: DownloadTaskEvent) => {
      const entry =
        state.retryableDownloads[getDownloadRetryKey(dl.gameId, dl.modName, dl.fileName)];
      if (!entry) return;
      await installGameBananaFile(
        entry.modSummary,
        entry.file,
        entry.gameId,
        entry.replaceModId,
      );
    },
    [state.retryableDownloads, installGameBananaFile],
  );

  const clearCompletedDownloads = useCallback(() => {
    dispatch({ type: "clearCompletedDownloads" });
  }, []);

  const dismissDeepLinkModal = useCallback(() => {
    dispatch({ type: "shiftDeepLink" });
  }, []);

  const registerProtocol = useCallback(async () => {
    try {
      const status = await client.registerProtocol();
      dispatch({ type: "setProtocolStatus", status });
      pushToast("Registered unverum:// protocol", "success");
    } catch (e) {
      pushToast("Protocol registration failed", "error", String(e));
    }
  }, [client, pushToast]);

  const prepareDbfzEac = useCallback(async () => {
    if (!activeGame) return;
    try {
      const msg = await client.prepareDbfzEac(activeGame.id);
      await refreshGameDerived(activeGame.id);
      pushToast("DBFZ offline EAC binary ready", "success", msg);
    } catch (e) {
      pushToast("EAC setup failed", "error", String(e));
    }
  }, [activeGame, client, refreshGameDerived, pushToast]);

  const fixPaksModsCasing = useCallback(async () => {
    if (!activeGame) return;
    try {
      const msg = await client.fixPaksModsCasing(activeGame.id);
      await refreshHealth(activeGame.id);
      pushToast("Fixed ~mods folder casing", "success", msg);
    } catch (e) {
      pushToast("Failed fixing ~mods casing", "error", String(e));
    }
  }, [activeGame, client, refreshHealth, pushToast]);

  const installUe4ssArchive = useCallback(async () => {
    if (!activeGame) return;
    const selected = await open({
      multiple: false,
      title: `Select UE4SS or ASI loader archive for ${activeGame.shortName}`,
      filters: [
        {
          name: "Mod loader archives",
          extensions: ["zip", "7z", "rar", "tar", "gz", "tgz", "xz", "zst", "bz2"],
        },
      ],
    });
    if (typeof selected !== "string") return;
    try {
      const msg = await client.installUe4ssFromArchive(activeGame.id, selected);
      await refreshHealth(activeGame.id);
      pushToast("Installed UE4SS / ASI loader", "success", msg);
    } catch (e) {
      pushToast("UE4SS / ASI install failed", "error", String(e));
    }
  }, [activeGame, client, refreshHealth, pushToast]);

  const openPath = useCallback(
    (path: string) => {
      client
        .openPathInFileManager(path)
        .catch((e) => pushToast("Failed opening folder", "error", String(e)));
    },
    [client, pushToast],
  );

  const enabledModCount = useMemo(
    () => activeGameMods.filter((m) => m.enabled).length,
    [activeGameMods],
  );
  const activeDownloadCount = useMemo(
    () =>
      state.downloads.filter((d) => d.status === "downloading" || d.status === "extracting")
        .length,
    [state.downloads],
  );

  const downloadsValue = useMemo<DownloadsController>(
    () => ({
      downloads: state.downloads,
      canRetryDownload,
      retryDownload,
      clearCompletedDownloads,
    }),
    [state.downloads, canRetryDownload, retryDownload, clearCompletedDownloads],
  );

  const deepLinkModal = state.deepLinkQueue[0] ?? null;

  const value = useMemo<AppController>(
    () => ({
      client,
      booting: state.booting,
      appVersion: state.appVersion,
      activeTab,
      setActiveTab,
      gameSelectorOpen,
      setGameSelectorOpen,
      catalog: state.catalog,
      games: state.games,
      activeGame,
      activeGameMods,
      activeGameProfiles,
      activeProfileId,
      deploySlots: state.deploySlots,
      settings: state.settings,
      protocolStatus: state.protocolStatus,
      detectedSteamRoots: state.detectedSteamRoots,
      health: state.health,
      conflicts: state.conflicts,
      deepLinkModal,
      dismissDeepLinkModal,
      isDeploying,
      isLaunching,
      isDragHover,
      lastDeployLogs: state.lastDeployLogs,
      enabledModCount,
      activeDownloadCount,
      updateSettings,
      selectGame,
      rescanGames,
      addCustomGame,
      removeGame,
      updateGameSettings,
      syncSteamLaunchOptions,
      importArchive,
      importFolder,
      toggleMod,
      toggleModPak,
      reorderMods,
      renameMod,
      updateModCategories,
      deleteMod,
      bulkSetModsEnabled,
      bulkDeleteMods,
      deploy,
      launch,
      createProfile,
      switchProfile,
      renameProfile,
      deleteProfile,
      exportProfileCode,
      importProfileCode,
      downloadMissingProfileMods,
      installLinks,
      checkModUpdates,
      installGameBananaFile,
      registerProtocol,
      prepareDbfzEac,
      fixPaksModsCasing,
      installUe4ssArchive,
      openPath,
    }),
    [
      client,
      state.booting,
      state.appVersion,
      activeTab,
      gameSelectorOpen,
      state.catalog,
      state.games,
      activeGame,
      activeGameMods,
      activeGameProfiles,
      activeProfileId,
      state.deploySlots,
      state.settings,
      state.protocolStatus,
      state.detectedSteamRoots,
      state.health,
      state.conflicts,
      deepLinkModal,
      dismissDeepLinkModal,
      isDeploying,
      isLaunching,
      isDragHover,
      state.lastDeployLogs,
      enabledModCount,
      activeDownloadCount,
      updateSettings,
      selectGame,
      rescanGames,
      addCustomGame,
      removeGame,
      updateGameSettings,
      syncSteamLaunchOptions,
      importArchive,
      importFolder,
      toggleMod,
      toggleModPak,
      reorderMods,
      renameMod,
      updateModCategories,
      deleteMod,
      bulkSetModsEnabled,
      bulkDeleteMods,
      deploy,
      launch,
      createProfile,
      switchProfile,
      renameProfile,
      deleteProfile,
      exportProfileCode,
      importProfileCode,
      downloadMissingProfileMods,
      installLinks,
      checkModUpdates,
      installGameBananaFile,
      registerProtocol,
      prepareDbfzEac,
      fixPaksModsCasing,
      installUe4ssArchive,
      openPath,
    ],
  );

  return (
    <AppControllerContext.Provider value={value}>
      <DownloadsControllerContext.Provider value={downloadsValue}>
        {children}
      </DownloadsControllerContext.Provider>
    </AppControllerContext.Provider>
  );
};
