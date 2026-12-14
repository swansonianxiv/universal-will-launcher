import React, {
  useState,
  useEffect,
  useCallback,
  useMemo,
  useRef,
  useImperativeHandle,
  forwardRef,
} from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { X, Upload, Loader2 } from "lucide-react";
import type {
  AppSettings,
  DeepLinkResolved,
  DownloadTaskEvent,
  GameBananaFile,
  GameBananaModSummary,
  GameDefinition,
  GameHealthStatus,
  ImportedProfileResult,
  InstalledGame,
  LaunchMode,
  MissingSharedMod,
  ModConflict,
  ModItem,
  ModProfile,
  ModUpdateInfo,
  NavTab,
  ProtocolStatus,
  ToastMessage,
} from "./types";
import { api } from "./lib/tauri";
import { applyTheme } from "./lib/themes";
import { Sidebar } from "./components/Sidebar";
import { TopBar } from "./components/TopBar";
import { GameSelectorModal } from "./components/GameSelectorModal";
import { DeepLinkInstallModal } from "./components/DeepLinkInstallModal";
import { DashboardView } from "./components/views/DashboardView";
import { ModsLibraryView } from "./components/views/ModsLibraryView";
import { BrowseModsView } from "./components/views/BrowseModsView";
import { ProfilesView } from "./components/views/ProfilesView";
import { DownloadsView } from "./components/views/DownloadsView";
import { SettingsView } from "./components/views/SettingsView";

const DEFAULT_SETTINGS: AppSettings = {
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

interface ToastHostHandle {
  push: (title: string, variant?: ToastMessage["variant"], description?: string) => void;
}

const ToastHost = forwardRef<ToastHostHandle>(function ToastHost(_props, ref) {
  const [toasts, setToasts] = useState<ToastMessage[]>([]);

  useImperativeHandle(
    ref,
    () => ({
      push(title, variant = "info", description) {
        const id = `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
        setToasts((prev) => [...prev.slice(-4), { id, title, description, variant }]);
        window.setTimeout(() => {
          setToasts((prev) => prev.filter((t) => t.id !== id));
        }, 4500);
      },
    }),
    [],
  );

  return (
    <div className="fixed bottom-4 right-4 z-50 flex flex-col gap-2 max-w-sm w-full pointer-events-none">
      {toasts.map((t) => (
        <div
          key={t.id}
          className="pointer-events-auto rounded-xl px-4 py-3 bg-[var(--bg-elevated)] border border-[var(--border-strong)] shadow-[0_8px_24px_rgba(0,0,0,0.45)] flex items-start gap-2.5 text-xs"
        >
          <span
            className={`w-1.5 h-1.5 rounded-full shrink-0 mt-1.5 ${
              t.variant === "success"
                ? "bg-[var(--success)]"
                : t.variant === "error"
                  ? "bg-[var(--danger)]"
                  : t.variant === "warning"
                    ? "bg-[var(--warning)]"
                    : "bg-[var(--accent-indicator)]"
            }`}
          />
          <div className="flex-1 min-w-0">
            <div className="font-medium text-[var(--text-primary)] leading-snug">{t.title}</div>
            {t.description && (
              <div className="text-xs text-[var(--text-secondary)] mt-0.5 break-words">
                {t.description}
              </div>
            )}
          </div>
          <button
            onClick={() => setToasts((prev) => prev.filter((x) => x.id !== t.id))}
            className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            <X className="w-3.5 h-3.5" strokeWidth={1.5} />
          </button>
        </div>
      ))}
    </div>
  );
});

export function App() {
  const [booting, setBooting] = useState(true);
  const [appVersion, setAppVersion] = useState("");
  const [activeTab, setActiveTab] = useState<NavTab>("dashboard");
  const [catalog, setCatalog] = useState<GameDefinition[]>([]);
  const [games, setGames] = useState<InstalledGame[]>([]);
  const [allMods, setAllMods] = useState<ModItem[]>([]);
  const [allProfiles, setAllProfiles] = useState<ModProfile[]>([]);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [protocolStatus, setProtocolStatus] = useState<ProtocolStatus | null>(null);
  const [detectedSteamRoots, setDetectedSteamRoots] = useState<string[]>([]);

  const [health, setHealth] = useState<GameHealthStatus | null>(null);
  const [conflicts, setConflicts] = useState<ModConflict[]>([]);
  const [downloads, setDownloads] = useState<DownloadTaskEvent[]>([]);
  const toastHostRef = useRef<ToastHostHandle>(null);

  const [gameSelectorOpen, setGameSelectorOpen] = useState(false);
  const [deepLinkQueue, setDeepLinkQueue] = useState<DeepLinkResolved[]>([]);
  const deepLinkModal = deepLinkQueue[0] ?? null;
  const [isDeploying, setIsDeploying] = useState(false);
  const [isLaunching, setIsLaunching] = useState(false);
  const [isDragHover, setIsDragHover] = useState(false);
  const [lastDeployLogs, setLastDeployLogs] = useState<string[]>([]);
  const [retryableDownloads, setRetryableDownloads] = useState<
    Record<
      string,
      {
        gameId: string;
        modSummary: GameBananaModSummary;
        file: GameBananaFile;
        replaceModId?: string;
      }
    >
  >({});

  const pushToast = useCallback(
    (title: string, variant: ToastMessage["variant"] = "info", description?: string) => {
      toastHostRef.current?.push(title, variant, description);
    },
    [],
  );

  const activeGame = useMemo(
    () => games.find((g) => g.id === settings.selectedGameId) || games[0] || null,
    [games, settings.selectedGameId],
  );

  const activeGameMods = useMemo(() => {
    if (!activeGame) return [];
    return allMods
      .filter((m) => m.gameId === activeGame.id)
      .sort((a, b) => a.priority - b.priority);
  }, [allMods, activeGame]);

  const activeGameProfiles = useMemo(() => {
    if (!activeGame) return [];
    return allProfiles.filter((p) => p.gameId === activeGame.id);
  }, [allProfiles, activeGame]);

  const activeProfileId = activeGame
    ? settings.activeProfiles[activeGame.id] || activeGameProfiles[0]?.id || null
    : null;

  const healthReqRef = useRef(0);
  const conflictsReqRef = useRef(0);

  const refreshHealth = useCallback(async (gameId: string) => {
    const reqId = ++healthReqRef.current;
    try {
      const h = await api.getGameHealth(gameId);
      if (reqId === healthReqRef.current) {
        setHealth(h);
      }
    } catch {
      // ignore transient errors
    }
  }, []);

  const refreshConflicts = useCallback(async (gameId: string) => {
    const reqId = ++conflictsReqRef.current;
    try {
      const c = await api.getModConflicts(gameId);
      if (reqId === conflictsReqRef.current) {
        setConflicts(c);
      }
    } catch {
      // ignore transient errors
    }
  }, []);

  const refreshGameDerived = useCallback(
    async (gameId: string) => {
      await Promise.all([refreshHealth(gameId), refreshConflicts(gameId)]);
    },
    [refreshHealth, refreshConflicts],
  );

  const activeProfilesRef = useRef<Record<string, string>>(settings.activeProfiles);
  activeProfilesRef.current = settings.activeProfiles;

  // Keep both allMods and the active profile's mod snapshot in sync after any mod change.
  const applyModsUpdate = useCallback(
    (gameId: string, updater: (prev: ModItem[]) => ModItem[]) => {
      setAllMods((prevMods) => {
        const nextMods = updater(prevMods);
        const gameMods = nextMods.filter((m) => m.gameId === gameId);
        setAllProfiles((prevProfiles) => {
          const targetId =
            activeProfilesRef.current[gameId] ||
            prevProfiles.find((p) => p.gameId === gameId)?.id;
          if (!targetId) return prevProfiles;
          const snapshot = gameMods.map((m) => ({
            modId: m.id,
            enabled: m.enabled,
            priority: m.priority,
            disabledPaks: m.paks.filter((pk) => !pk.enabled).map((pk) => pk.relativePath),
          }));
          return prevProfiles.map((p) => (p.id === targetId ? { ...p, mods: snapshot } : p));
        });
        return nextMods;
      });
    },
    [],
  );

  const bootstrap = useCallback(async () => {
    try {
      const data = await api.getBootstrapState();
      setAppVersion(data.appVersion);
      setCatalog(data.catalog);
      setGames(data.games);
      setAllMods(data.mods);
      setAllProfiles(data.profiles);
      setSettings(data.settings);
      setProtocolStatus(data.protocolStatus);
      setDetectedSteamRoots(data.detectedSteamRoots);
      applyTheme(data.settings.theme, data.settings.muteThemeSfx);
      for (const uri of data.pendingDeepLinks) {
        void handleIncomingUriRef.current(uri);
      }
    } catch (e) {
      pushToast("Failed to load Universal Will Launcher state", "error", String(e));
    } finally {
      setBooting(false);
    }
  }, [pushToast]);

  useEffect(() => {
    bootstrap();
  }, [bootstrap]);

  const lastHealthGameIdRef = useRef<string | null>(null);

  // Refresh health immediately on game switch, and debounce 250ms on mod or deploy-mode edits.
  useEffect(() => {
    if (!activeGame) {
      lastHealthGameIdRef.current = null;
      setLastDeployLogs([]);
      healthReqRef.current++;
      setHealth(null);
      return;
    }
    if (lastHealthGameIdRef.current !== activeGame.id) {
      lastHealthGameIdRef.current = activeGame.id;
      setLastDeployLogs([]);
      refreshHealth(activeGame.id);
      return;
    }
    const timer = window.setTimeout(() => {
      refreshHealth(activeGame.id);
    }, 250);
    return () => window.clearTimeout(timer);
  }, [activeGame?.id, activeGameMods, settings.deployMode, settings.customModsDir, refreshHealth]);

  // Refresh fast conflict check whenever the active game's mod list changes
  useEffect(() => {
    if (activeGame) {
      refreshConflicts(activeGame.id);
    } else {
      conflictsReqRef.current++;
      setConflicts([]);
    }
  }, [activeGame?.id, activeGameMods, refreshConflicts]);

  const handleIncomingUri = useCallback(
    async (rawUri: string) => {
      try {
        pushToast("Resolving 1-click link", "info");
        const resolved = await api.resolveUnverumUri(rawUri);
        setDeepLinkQueue((prev) => [...prev, resolved]);
      } catch (e) {
        pushToast("Invalid 1-click link", "error", String(e));
      }
    },
    [pushToast],
  );

  const activeGameRef = useRef<InstalledGame | null>(activeGame);
  activeGameRef.current = activeGame;
  const handleIncomingUriRef = useRef(handleIncomingUri);
  handleIncomingUriRef.current = handleIncomingUri;
  const pushToastRef = useRef(pushToast);
  pushToastRef.current = pushToast;

  useEffect(() => {
    let disposed = false;
    let unlistenDl: (() => void) | null = null;
    let unlistenUri: (() => void) | null = null;
    let unlistenDrop: (() => void) | null = null;

    listen<DownloadTaskEvent>("download-progress", (event) => {
      const payload = event.payload;
      setDownloads((prev) => {
        const idx = prev.findIndex((d) => d.taskId === payload.taskId);
        if (idx === -1) return [payload, ...prev];
        const next = [...prev];
        next[idx] = payload;
        return next;
      });
    }).then((fn) => {
      if (disposed) fn();
      else unlistenDl = fn;
    });

    listen<string>("unverum-deep-link", (event) => {
      if (event.payload) {
        handleIncomingUriRef.current(event.payload);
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
          const paths = event.payload.paths;
          for (const p of paths) {
            try {
              const item = await api.importLocalMod({ gameId: currentGame.id, sourcePath: p });
              applyModsUpdate(currentGame.id, (prev) => [...prev, item]);
              pushToastRef.current(
                `Imported ${item.name}`,
                "success",
                `${item.paks.length} pak detected`,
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
  }, []);

  const handleUpdateSettings = async (next: AppSettings) => {
    setSettings(next);
    applyTheme(next.theme, next.muteThemeSfx);
    try {
      await api.updateSettings(next);
    } catch (e) {
      pushToast("Failed saving settings", "error", String(e));
    }
  };

  const handleSelectGame = async (gameId: string) => {
    await handleUpdateSettings({ ...settings, selectedGameId: gameId });
  };

  const handleRescanGames = async () => {
    try {
      const updated = await api.scanGames();
      const prevIds = new Set(games.map((g) => g.id));
      const hasNewGame = updated.some((g) => !prevIds.has(g.id));
      setGames(updated);
      if (hasNewGame) {
        const data = await api.getBootstrapState();
        setAllProfiles(data.profiles);
        setSettings(data.settings);
        setDetectedSteamRoots(data.detectedSteamRoots);
      }
      pushToast(`Scan complete · ${updated.length} games found`, "success");
    } catch (e) {
      pushToast("Rescan failed", "error", String(e));
    }
  };

  const handleAddCustomGame = async (params: {
    directory: string;
    definitionId?: string | null;
    customName?: string | null;
    gamebananaId?: number | null;
  }) => {
    try {
      const added = await api.addCustomGame(params);
      const data = await api.getBootstrapState();
      setGames(data.games);
      setAllProfiles(data.profiles);
      setSettings(data.settings);
      pushToast(`Added ${added.name}`, "success", added.paksDir);
    } catch (e) {
      pushToast("Could not add game directory", "error", String(e));
      throw e;
    }
  };

  const handleRemoveGame = async (gameId: string) => {
    try {
      const updated = await api.removeGame(gameId);
      setGames(updated);
      if (settings.selectedGameId === gameId) {
        setSettings((s) => ({ ...s, selectedGameId: updated[0]?.id ?? null }));
      }
      pushToast("Removed game from library", "info");
    } catch (e) {
      pushToast("Failed removing game", "error", String(e));
    }
  };

  const handleUpdateGameSettings = async (params: {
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
  }) => {
    try {
      const updated = await api.updateGameSettings(params);
      setGames((prev) => prev.map((g) => (g.id === updated.id ? updated : g)));
      await refreshGameDerived(updated.id);
      pushToast("Saved game settings", "success");
    } catch (e) {
      pushToast("Failed updating game settings", "error", String(e));
    }
  };

  const handleSyncSteamLaunchOptions = async () => {
    if (!activeGame) return;
    try {
      const msg = await api.syncSteamLaunchOptions(activeGame.id);
      await refreshGameDerived(activeGame.id);
      pushToast("Synced Steam launch options", "success", msg);
    } catch (e) {
      pushToast("Steam sync failed", "error", String(e));
    }
  };

  const handleImportArchive = async () => {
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
        const item = await api.importLocalMod({ gameId: activeGame.id, sourcePath: p });
        applyModsUpdate(activeGame.id, (prev) => [...prev, item]);
        pushToast(`Imported ${item.name}`, "success", `${item.paks.length} pak found`);
      } catch (e) {
        pushToast("Import failed", "error", String(e));
      }
    }
  };

  const handleImportFolder = async () => {
    if (!activeGame) return;
    const dir = await open({
      directory: true,
      multiple: false,
      title: `Select mod folder for ${activeGame.shortName}`,
    });
    if (typeof dir === "string") {
      try {
        const item = await api.importLocalMod({ gameId: activeGame.id, sourcePath: dir });
        applyModsUpdate(activeGame.id, (prev) => [...prev, item]);
        pushToast(`Imported ${item.name}`, "success");
      } catch (e) {
        pushToast("Folder import failed", "error", String(e));
      }
    }
  };

  const handleToggleMod = async (modId: string, enabled: boolean) => {
    try {
      const updated = await api.toggleMod(modId, enabled);
      applyModsUpdate(updated.gameId, (prev) => prev.map((m) => (m.id === modId ? updated : m)));
    } catch (e) {
      pushToast("Failed toggling mod", "error", String(e));
    }
  };

  const handleToggleModPak = async (modId: string, relativePath: string, enabled: boolean) => {
    try {
      const updated = await api.toggleModPak(modId, relativePath, enabled);
      applyModsUpdate(updated.gameId, (prev) => prev.map((m) => (m.id === modId ? updated : m)));
    } catch (e) {
      pushToast("Failed updating pak selection", "error", String(e));
    }
  };

  const handleReorderMods = async (orderedIds: string[]) => {
    if (!activeGame) return;
    try {
      const updatedGameMods = await api.reorderMods(activeGame.id, orderedIds);
      applyModsUpdate(activeGame.id, (prev) => [
        ...prev.filter((m) => m.gameId !== activeGame.id),
        ...updatedGameMods,
      ]);
    } catch (e) {
      pushToast("Failed reordering mods", "error", String(e));
    }
  };

  const handleRenameMod = async (modId: string, newName: string) => {
    try {
      const updated = await api.renameMod(modId, newName);
      setAllMods((prev) => prev.map((m) => (m.id === modId ? updated : m)));
    } catch (e) {
      pushToast("Rename failed", "error", String(e));
    }
  };

  const handleUpdateModCategories = async (
    modId: string,
    rootCategory: string | null,
    subCategory: string | null,
  ) => {
    try {
      const updated = await api.updateModCategories(modId, rootCategory, subCategory);
      setAllMods((prev) => prev.map((m) => (m.id === modId ? updated : m)));
      pushToast("Updated mod category", "success");
    } catch (e) {
      pushToast("Failed updating mod category", "error", String(e));
    }
  };

  const handleDeleteMod = async (modId: string) => {
    if (!activeGame) return;
    const gameId = activeGame.id;
    try {
      const remainingGameMods = await api.deleteMod(modId);
      applyModsUpdate(gameId, (prev) => [
        ...prev.filter((m) => m.gameId !== gameId),
        ...remainingGameMods,
      ]);
      setAllProfiles((prev) =>
        prev.map((p) =>
          p.gameId === gameId ? { ...p, mods: p.mods.filter((m) => m.modId !== modId) } : p,
        ),
      );
      pushToast("Deleted mod", "info");
    } catch (e) {
      pushToast("Failed deleting mod", "error", String(e));
    }
  };

  const handleBulkSetModsEnabled = async (modIds: string[], enabled: boolean) => {
    if (!activeGame || modIds.length === 0) return;
    try {
      const updatedGameMods = await api.bulkSetModsEnabled(activeGame.id, modIds, enabled);
      applyModsUpdate(activeGame.id, (prev) => [
        ...prev.filter((m) => m.gameId !== activeGame.id),
        ...updatedGameMods,
      ]);
      pushToast(
        `${enabled ? "Enabled" : "Disabled"} ${modIds.length} mod${modIds.length === 1 ? "" : "s"}`,
        "info",
      );
    } catch (e) {
      pushToast("Bulk update failed", "error", String(e));
    }
  };

  const handleBulkDeleteMods = async (modIds: string[]) => {
    if (!activeGame || modIds.length === 0) return;
    const gameId = activeGame.id;
    const deletedSet = new Set(modIds);
    try {
      const remainingGameMods = await api.bulkDeleteMods(gameId, modIds);
      applyModsUpdate(gameId, (prev) => [
        ...prev.filter((m) => m.gameId !== gameId),
        ...remainingGameMods,
      ]);
      setAllProfiles((prev) =>
        prev.map((p) =>
          p.gameId === gameId
            ? { ...p, mods: p.mods.filter((m) => !deletedSet.has(m.modId)) }
            : p,
        ),
      );
      pushToast(`Deleted ${modIds.length} mod${modIds.length === 1 ? "" : "s"}`, "info");
    } catch (e) {
      pushToast("Bulk delete failed", "error", String(e));
    }
  };

  const handleDeploy = async () => {
    if (!activeGame || isDeploying || isLaunching) return;
    setIsDeploying(true);
    try {
      const res = await api.deployGameMods(activeGame.id);
      setLastDeployLogs(res.logs);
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
  };

  const handleLaunch = async (modded: boolean) => {
    if (!activeGame || isDeploying || isLaunching) return;
    setIsLaunching(true);
    try {
      const msg = await api.launchGame(activeGame.id, modded);
      await refreshHealth(activeGame.id);
      pushToast(modded ? "Launching modded" : "Launching vanilla", "success", msg);
    } catch (e) {
      pushToast("Launch failed", "error", String(e));
    } finally {
      setIsLaunching(false);
    }
  };

  const handleCreateProfile = async (
    name: string,
    description: string,
    copyFromCurrent: boolean,
    sourceProfileId?: string | null,
  ) => {
    if (!activeGame) return;
    try {
      const res = await api.createProfile({
        gameId: activeGame.id,
        name,
        description,
        copyFromCurrent,
        sourceProfileId: sourceProfileId ?? null,
      });
      setAllProfiles((prev) => [...prev, res.profile]);
      setAllMods((prev) => [
        ...prev.filter((m) => m.gameId !== activeGame.id),
        ...res.mods,
      ]);
      setSettings((s) => ({
        ...s,
        activeProfiles: { ...s.activeProfiles, [activeGame.id]: res.profile.id },
      }));
      pushToast(`Profile ${res.profile.name} created`, "success");
    } catch (e) {
      pushToast("Failed creating profile", "error", String(e));
    }
  };

  const handleSwitchProfile = async (profileId: string) => {
    if (!activeGame) return;
    try {
      const updatedGameMods = await api.switchProfile(activeGame.id, profileId);
      setAllMods((prev) => [
        ...prev.filter((m) => m.gameId !== activeGame.id),
        ...updatedGameMods,
      ]);
      setSettings((s) => ({
        ...s,
        activeProfiles: { ...s.activeProfiles, [activeGame.id]: profileId },
      }));
      const target = allProfiles.find((p) => p.id === profileId);
      pushToast(`Switched to ${target?.name ?? "loadout"}`, "info");
    } catch (e) {
      pushToast("Failed switching profile", "error", String(e));
    }
  };

  const handleRenameProfile = async (profileId: string, name: string, description: string) => {
    try {
      const updated = await api.renameProfile(profileId, name, description);
      setAllProfiles((prev) => prev.map((p) => (p.id === profileId ? updated : p)));
      pushToast("Updated profile", "success");
    } catch (e) {
      pushToast("Failed updating profile", "error", String(e));
    }
  };

  const handleDeleteProfile = async (profileId: string) => {
    if (!activeGame) return;
    try {
      const nextActive = await api.deleteProfile(activeGame.id, profileId);
      setAllProfiles((prev) => prev.filter((p) => p.id !== profileId));
      const updatedGameMods = await api.switchProfile(activeGame.id, nextActive);
      setAllMods((prev) => [
        ...prev.filter((m) => m.gameId !== activeGame.id),
        ...updatedGameMods,
      ]);
      setSettings((s) => ({
        ...s,
        activeProfiles: { ...s.activeProfiles, [activeGame.id]: nextActive },
      }));
      pushToast("Deleted profile", "info");
    } catch (e) {
      pushToast("Cannot delete profile", "error", String(e));
    }
  };

  const handleExportProfileCode = async (profileId: string) => {
    if (!activeGame) return;
    try {
      const code = await api.exportProfileCode(activeGame.id, profileId);
      await navigator.clipboard.writeText(code);
      pushToast("Copied share code", "success", "Share this uwl1: code to replicate this loadout");
    } catch (e) {
      pushToast("Failed exporting share code", "error", String(e));
    }
  };

  const handleImportProfileCode = async (
    code: string,
  ): Promise<ImportedProfileResult | undefined> => {
    if (!activeGame) return undefined;
    try {
      const res = await api.importProfileCode(activeGame.id, code);
      setAllProfiles((prev) => [...prev, res.profile]);
      setAllMods((prev) => [
        ...prev.filter((m) => m.gameId !== activeGame.id),
        ...res.mods,
      ]);
      setSettings((s) => ({
        ...s,
        activeProfiles: { ...s.activeProfiles, [activeGame.id]: res.profile.id },
      }));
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
  };

  const handleDownloadMissingProfileMods = async (
    profileId: string,
    items: MissingSharedMod[],
  ): Promise<number[]> => {
    if (!activeGame) return [];
    const gameId = activeGame.id;
    const downloadedGbIds: number[] = [];
    let failedCount = 0;

    for (const item of items) {
      if (item.gbId === null) continue;
      const segment =
        item.modelType === "Sound" ? "sounds" : item.modelType === "Wip" ? "wips" : "mods";
      try {
        const resolved = await api.resolveUnverumUri(
          `https://gamebanana.com/${segment}/${item.gbId}`,
        );
        const file = resolved.matchedFile ?? resolved.modSummary.files[0];
        if (!file) {
          failedCount++;
          continue;
        }
        recordRetryableDownload(gameId, resolved.modSummary, file);
        const installed = await api.gbDownloadAndInstall({
          gameId,
          modSummary: resolved.modSummary,
          file,
        });
        if (!installed.enabled) {
          await api.toggleMod(installed.id, true);
        }
        applyModsUpdate(gameId, (prev) => [...prev, { ...installed, enabled: true }]);
        setAllProfiles((prev) =>
          prev.map((p) => {
            if (p.id !== profileId) return p;
            const existing = p.mods.some((m) => m.modId === installed.id);
            const nextMods = existing
              ? p.mods.map((m) => (m.modId === installed.id ? { ...m, enabled: true } : m))
              : [
                  ...p.mods,
                  {
                    modId: installed.id,
                    enabled: true,
                    priority: installed.priority,
                    disabledPaks: installed.paks
                      .filter((pk) => !pk.enabled)
                      .map((pk) => pk.relativePath),
                  },
                ];
            return { ...p, mods: nextMods };
          }),
        );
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
  };

  const handleInstallLinks = async (rawInput: string) => {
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
        const resolved = await api.resolveUnverumUri(link);
        const targetGameId = resolved.matchedGameId || activeGame?.id;
        if (!targetGameId || !resolved.matchedFile) {
          failedCount++;
          continue;
        }
        recordRetryableDownload(targetGameId, resolved.modSummary, resolved.matchedFile);
        const installed = await api.gbDownloadAndInstall({
          gameId: targetGameId,
          modSummary: resolved.modSummary,
          file: resolved.matchedFile,
        });
        applyModsUpdate(targetGameId, (prev) => [...prev, installed]);
        installedCount++;
      } catch {
        failedCount++;
      }
    }
    pushToast(
      `Batch import finished`,
      failedCount > 0 ? "warning" : "success",
      `${installedCount} installed${failedCount > 0 ? ` · ${failedCount} failed` : ""}`,
    );
  };

  const handleCheckModUpdates = async (): Promise<ModUpdateInfo[]> => {
    if (!activeGame) return [];
    try {
      const updates = await api.checkModUpdates(activeGame.id);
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
  };

  const recordRetryableDownload = (
    gameId: string,
    modSummary: GameBananaModSummary,
    file: GameBananaFile,
    replaceModId?: string,
  ) => {
    const dlKey = `${gameId}::${modSummary.name}::${file.fileName}`;
    setRetryableDownloads((prev) => ({
      ...prev,
      [dlKey]: { gameId, modSummary, file, replaceModId },
    }));
  };

  const handleInstallGameBananaFile = async (
    mod: GameBananaModSummary,
    file: GameBananaFile,
    overrideGameId?: string,
    replaceModId?: string,
  ) => {
    const targetGameId = overrideGameId || activeGame?.id;
    if (!targetGameId) return;
    recordRetryableDownload(targetGameId, mod, file, replaceModId);
    try {
      pushToast(
        replaceModId ? `Updating ${mod.name}` : `Downloading ${mod.name}`,
        "info",
        file.fileName,
      );
      const installed = await api.gbDownloadAndInstall({
        gameId: targetGameId,
        modSummary: mod,
        file,
        replaceModId: replaceModId ?? null,
      });
      applyModsUpdate(targetGameId, (prev) =>
        replaceModId
          ? prev.map((m) => (m.id === replaceModId || m.id === installed.id ? installed : m))
          : [...prev, installed],
      );
      pushToast(
        replaceModId ? `Updated ${installed.name}` : `Installed ${installed.name}`,
        "success",
        `${installed.paks.length} pak ready`,
      );
    } catch (e) {
      pushToast("Download failed", "error", String(e));
    }
  };

  const getDownloadRetryKey = (dl: DownloadTaskEvent) =>
    `${dl.gameId}::${dl.modName}::${dl.fileName}`;

  const canRetryDownload = (dl: DownloadTaskEvent) =>
    Boolean(retryableDownloads[getDownloadRetryKey(dl)]);

  const handleRetryDownload = async (dl: DownloadTaskEvent) => {
    const entry = retryableDownloads[getDownloadRetryKey(dl)];
    if (!entry) return;
    await handleInstallGameBananaFile(
      entry.modSummary,
      entry.file,
      entry.gameId,
      entry.replaceModId,
    );
  };

  const handleRegisterProtocol = async () => {
    try {
      const status = await api.registerProtocol();
      setProtocolStatus(status);
      pushToast("Registered unverum:// protocol", "success");
    } catch (e) {
      pushToast("Protocol registration failed", "error", String(e));
    }
  };

  const handlePrepareDbfzEac = async () => {
    if (!activeGame) return;
    try {
      const msg = await api.prepareDbfzEac(activeGame.id);
      await refreshGameDerived(activeGame.id);
      pushToast("DBFZ offline EAC binary ready", "success", msg);
    } catch (e) {
      pushToast("EAC setup failed", "error", String(e));
    }
  };

  const handleFixPaksModsCasing = async () => {
    if (!activeGame) return;
    try {
      const msg = await api.fixPaksModsCasing(activeGame.id);
      await refreshHealth(activeGame.id);
      pushToast("Fixed ~mods folder casing", "success", msg);
    } catch (e) {
      pushToast("Failed fixing ~mods casing", "error", String(e));
    }
  };

  const handleInstallUe4ssArchive = async () => {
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
      const msg = await api.installUe4ssFromArchive(activeGame.id, selected);
      await refreshHealth(activeGame.id);
      pushToast("Installed UE4SS / ASI loader", "success", msg);
    } catch (e) {
      pushToast("UE4SS / ASI install failed", "error", String(e));
    }
  };

  const handleOpenPath = (path: string) => {
    api
      .openPathInFileManager(path)
      .catch((e) => pushToast("Failed opening folder", "error", String(e)));
  };

  if (booting) {
    return (
      <div className="h-screen w-screen bg-[var(--bg-base)] flex flex-col items-center justify-center gap-3 text-[var(--text-secondary)]">
        <Loader2 className="w-5 h-5 animate-spin text-[var(--text-muted)]" strokeWidth={1.5} />
        <div className="text-xs font-medium">Scanning Steam libraries</div>
      </div>
    );
  }

  const enabledCount = activeGameMods.filter((m) => m.enabled).length;
  const activeDownloads = downloads.filter(
    (d) => d.status === "downloading" || d.status === "extracting",
  ).length;

  return (
    <div className="h-screen w-screen flex bg-[var(--bg-base)] text-[var(--text-primary)] overflow-hidden relative">
      {/* Drag & Drop Overlay */}
      {isDragHover && (
        <div className="fixed inset-0 z-50 bg-[var(--bg-base)]/90 border border-dashed border-[var(--accent-indicator)] m-4 rounded-xl flex flex-col items-center justify-center gap-2 pointer-events-none">
          <Upload className="w-6 h-6 text-[var(--accent-text)]" strokeWidth={1.5} />
          <div className="text-sm font-medium text-[var(--text-primary)]">
            Drop archive or folder to import
          </div>
          <div className="text-xs text-[var(--text-muted)]">
            .zip, .7z, .rar, .tar.*, .pak, or unpacked mod folders
          </div>
        </div>
      )}

      <Sidebar
        appVersion={appVersion}
        activeTab={activeTab}
        onSelectTab={setActiveTab}
        activeGame={activeGame}
        gamesCount={games.length}
        onOpenGameSelector={() => setGameSelectorOpen(true)}
        enabledModCount={enabledCount}
        totalModCount={activeGameMods.length}
        conflictCount={conflicts.length}
        activeDownloadCount={activeDownloads}
      />

      <div className="flex-1 flex flex-col min-w-0 h-full overflow-hidden">
        <TopBar
          activeTab={activeTab}
          activeGame={activeGame}
          profiles={activeGameProfiles}
          activeProfileId={activeProfileId}
          onSwitchProfile={handleSwitchProfile}
          onDeploy={handleDeploy}
          onLaunch={handleLaunch}
          isDeploying={isDeploying}
          isLaunching={isLaunching}
          enabledModCount={enabledCount}
          deployUpToDate={health?.deployUpToDate}
        />

        <main className="flex-1 overflow-y-auto">
          {activeTab === "dashboard" && (
            <DashboardView
              activeGame={activeGame}
              health={health}
              mods={activeGameMods}
              conflicts={conflicts}
              profiles={activeGameProfiles}
              activeProfileId={activeProfileId}
              lastDeployLogs={lastDeployLogs}
              onOpenGameSelector={() => setGameSelectorOpen(true)}
              onOpenPath={handleOpenPath}
              onRescan={handleRescanGames}
              onPrepareDbfzEac={handlePrepareDbfzEac}
              onSyncSteamLaunchOptions={handleSyncSteamLaunchOptions}
              onFixPaksModsCasing={handleFixPaksModsCasing}
              onInstallUe4ssArchive={handleInstallUe4ssArchive}
              onChangeLaunchMode={async (mode) => {
                if (!activeGame) return;
                await handleUpdateGameSettings({
                  gameId: activeGame.id,
                  customLaunchCommand: activeGame.customLaunchCommand,
                  launchArgs: activeGame.launchArgs,
                  gamebananaId: activeGame.gamebananaId,
                  launchMode: mode,
                });
              }}
              onNavigate={setActiveTab}
              onImportMod={handleImportArchive}
            />
          )}

          {activeTab === "mods" && (
            <ModsLibraryView
              activeGame={activeGame}
              mods={activeGameMods}
              conflicts={conflicts}
              onToggleMod={handleToggleMod}
              onToggleModPak={handleToggleModPak}
              onReorderMods={handleReorderMods}
              onRenameMod={handleRenameMod}
              onUpdateModCategories={handleUpdateModCategories}
              onDeleteMod={handleDeleteMod}
              onBulkSetModsEnabled={handleBulkSetModsEnabled}
              onBulkDeleteMods={handleBulkDeleteMods}
              onImportArchive={handleImportArchive}
              onImportFolder={handleImportFolder}
              onOpenPath={handleOpenPath}
              onDeploy={handleDeploy}
              onCheckUpdates={handleCheckModUpdates}
              onUpdateModFile={(mod, file, replaceModId) =>
                handleInstallGameBananaFile(mod, file, undefined, replaceModId)
              }
              isDeploying={isDeploying}
            />
          )}

          <div className={activeTab === "browse" ? "h-full" : "hidden"}>
            <BrowseModsView
              key={activeGame?.id ?? "none"}
              activeGame={activeGame}
              installedMods={activeGameMods}
              settings={settings}
              onInstallFile={(mod, file, replaceModId) =>
                handleInstallGameBananaFile(mod, file, undefined, replaceModId)
              }
              onUpdateGameBananaId={async (gbId) => {
                if (!activeGame) return;
                await handleUpdateGameSettings({
                  gameId: activeGame.id,
                  customLaunchCommand: activeGame.customLaunchCommand,
                  launchArgs: activeGame.launchArgs,
                  gamebananaId: gbId,
                });
              }}
            />
          </div>

          {activeTab === "profiles" && (
            <ProfilesView
              activeGame={activeGame}
              profiles={activeGameProfiles}
              activeProfileId={activeProfileId}
              onCreateProfile={handleCreateProfile}
              onSwitchProfile={handleSwitchProfile}
              onRenameProfile={handleRenameProfile}
              onDeleteProfile={handleDeleteProfile}
              onExportProfileCode={handleExportProfileCode}
              onImportProfileCode={handleImportProfileCode}
              onDownloadMissingMods={handleDownloadMissingProfileMods}
            />
          )}

          {activeTab === "downloads" && (
            <DownloadsView
              downloads={downloads}
              onClearCompleted={() =>
                setDownloads((prev) =>
                  prev.filter((d) => d.status === "downloading" || d.status === "extracting"),
                )
              }
              protocolStatus={protocolStatus}
              onRegisterProtocol={handleRegisterProtocol}
              onHandleManualUri={handleInstallLinks}
              canRetryDownload={canRetryDownload}
              onRetryDownload={handleRetryDownload}
            />
          )}

          {activeTab === "settings" && (
            <SettingsView
              settings={settings}
              activeGame={activeGame}
              sameFilesystemForHardlink={health?.sameFilesystemForHardlink ?? true}
              detectedSteamRoots={detectedSteamRoots}
              protocolStatus={protocolStatus}
              onUpdateSettings={handleUpdateSettings}
              onUpdateGameSettings={handleUpdateGameSettings}
              onRescanGames={handleRescanGames}
              onRegisterProtocol={handleRegisterProtocol}
              onOpenPath={handleOpenPath}
            />
          )}
        </main>
      </div>

      {/* Modals */}
      <GameSelectorModal
        isOpen={gameSelectorOpen}
        onClose={() => setGameSelectorOpen(false)}
        games={games}
        catalog={catalog}
        activeGameId={activeGame?.id ?? null}
        onSelectGame={handleSelectGame}
        onRescan={handleRescanGames}
        onAddCustomGame={handleAddCustomGame}
        onRemoveGame={handleRemoveGame}
      />

      <DeepLinkInstallModal
        resolved={deepLinkModal}
        games={games}
        onClose={() => setDeepLinkQueue((prev) => prev.slice(1))}
        onConfirmInstall={async (gameId, file) => {
          if (!deepLinkModal) return;
          await handleInstallGameBananaFile(deepLinkModal.modSummary, file, gameId);
        }}
      />

      <ToastHost ref={toastHostRef} />
    </div>
  );
}

export default App;
