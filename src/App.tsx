import React, { useState, useEffect, useCallback, useMemo } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import {
  CheckCircle2,
  AlertTriangle,
  XCircle,
  Info,
  X,
  Upload,
  Loader2,
} from "lucide-react";
import type {
  AppSettings,
  DeepLinkResolved,
  DownloadTaskEvent,
  GameBananaFile,
  GameBananaModSummary,
  GameDefinition,
  GameHealthStatus,
  InstalledGame,
  ModConflict,
  ModItem,
  ModProfile,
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
  customSteamRoots: [],
  showNsfwMods: false,
  autoDeployOnLaunch: true,
  autoRegisterProtocol: true,
  selectedGameId: null,
  activeProfiles: {},
};

export function App() {
  const [booting, setBooting] = useState(true);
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
  const [toasts, setToasts] = useState<ToastMessage[]>([]);

  const [gameSelectorOpen, setGameSelectorOpen] = useState(false);
  const [deepLinkModal, setDeepLinkModal] = useState<DeepLinkResolved | null>(null);
  const [isDeploying, setIsDeploying] = useState(false);
  const [isLaunching, setIsLaunching] = useState(false);
  const [isDragHover, setIsDragHover] = useState(false);

  const pushToast = useCallback(
    (title: string, variant: ToastMessage["variant"] = "info", description?: string) => {
      const id = `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
      setToasts((prev) => [...prev.slice(-4), { id, title, description, variant }]);
      setTimeout(() => {
        setToasts((prev) => prev.filter((t) => t.id !== id));
      }, 4500);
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

  const refreshGameDerived = useCallback(async (gameId: string) => {
    try {
      const [h, c] = await Promise.all([
        api.getGameHealth(gameId),
        api.getModConflicts(gameId),
      ]);
      setHealth(h);
      setConflicts(c);
    } catch {
      // ignore transient errors
    }
  }, []);

  const bootstrap = useCallback(async () => {
    try {
      const data = await api.getBootstrapState();
      setCatalog(data.catalog);
      setGames(data.games);
      setAllMods(data.mods);
      setAllProfiles(data.profiles);
      setSettings(data.settings);
      setProtocolStatus(data.protocolStatus);
      setDetectedSteamRoots(data.detectedSteamRoots);
      applyTheme(data.settings.theme);
    } catch (e) {
      pushToast("Failed to load Unverum Linux state", "error", String(e));
    } finally {
      setBooting(false);
    }
  }, [pushToast]);

  useEffect(() => {
    bootstrap();
  }, [bootstrap]);

  useEffect(() => {
    if (activeGame) {
      refreshGameDerived(activeGame.id);
    } else {
      setHealth(null);
      setConflicts([]);
    }
  }, [activeGame, allMods, refreshGameDerived]);

  const handleIncomingUri = useCallback(
    async (rawUri: string) => {
      try {
        pushToast("Resolving 1-Click GameBanana link...", "info");
        const resolved = await api.resolveUnverumUri(rawUri);
        setDeepLinkModal(resolved);
      } catch (e) {
        pushToast("Invalid 1-Click link", "error", String(e));
      }
    },
    [pushToast],
  );

  // Listen to backend download progress & unverum:// deep link events
  useEffect(() => {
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
      unlistenDl = fn;
    });

    listen<string>("unverum-deep-link", (event) => {
      if (event.payload) {
        handleIncomingUri(event.payload);
      }
    }).then((fn) => {
      unlistenUri = fn;
    });

    getCurrentWebview()
      .onDragDropEvent(async (event) => {
        if (event.payload.type === "over") {
          setIsDragHover(true);
        } else if (event.payload.type === "leave") {
          setIsDragHover(false);
        } else if (event.payload.type === "drop") {
          setIsDragHover(false);
          if (!activeGame) {
            pushToast("Select a game first before dropping mods", "warning");
            return;
          }
          const paths = event.payload.paths;
          for (const p of paths) {
            try {
              const item = await api.importLocalMod({ gameId: activeGame.id, sourcePath: p });
              setAllMods((prev) => [...prev, item]);
              pushToast(`Imported "${item.name}"`, "success", `${item.paks.length} pak(s) detected`);
            } catch (err) {
              pushToast("Import failed", "error", String(err));
            }
          }
        }
      })
      .then((fn) => {
        unlistenDrop = fn;
      })
      .catch(() => {});

    return () => {
      if (unlistenDl) unlistenDl();
      if (unlistenUri) unlistenUri();
      if (unlistenDrop) unlistenDrop();
    };
  }, [activeGame, handleIncomingUri, pushToast]);

  const handleUpdateSettings = async (next: AppSettings) => {
    setSettings(next);
    applyTheme(next.theme);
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
      setGames(updated);
      const data = await api.getBootstrapState();
      setAllProfiles(data.profiles);
      setDetectedSteamRoots(data.detectedSteamRoots);
      pushToast(`Scan complete — ${updated.length} game(s) found`, "success");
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
      pushToast(`Added "${added.name}"`, "success", added.paksDir);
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
  }) => {
    try {
      const updated = await api.updateGameSettings(params);
      setGames((prev) => prev.map((g) => (g.id === updated.id ? updated : g)));
      pushToast("Saved game settings", "success");
    } catch (e) {
      pushToast("Failed updating game settings", "error", String(e));
    }
  };

  const handleImportArchive = async () => {
    if (!activeGame) return;
    const selected = await open({
      multiple: true,
      title: `Import Mod Archive or PAK for ${activeGame.shortName}`,
      filters: [
        { name: "Mod Archives & PAKs", extensions: ["zip", "7z", "rar", "pak"] },
      ],
    });
    const paths = Array.isArray(selected) ? selected : selected ? [selected] : [];
    for (const p of paths) {
      try {
        const item = await api.importLocalMod({ gameId: activeGame.id, sourcePath: p });
        setAllMods((prev) => [...prev, item]);
        pushToast(`Imported "${item.name}"`, "success", `${item.paks.length} pak(s) found`);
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
      title: `Select Mod Folder to Import for ${activeGame.shortName}`,
    });
    if (typeof dir === "string") {
      try {
        const item = await api.importLocalMod({ gameId: activeGame.id, sourcePath: dir });
        setAllMods((prev) => [...prev, item]);
        pushToast(`Imported "${item.name}"`, "success");
      } catch (e) {
        pushToast("Folder import failed", "error", String(e));
      }
    }
  };

  const handleToggleMod = async (modId: string, enabled: boolean) => {
    try {
      const updated = await api.toggleMod(modId, enabled);
      setAllMods((prev) => prev.map((m) => (m.id === modId ? updated : m)));
    } catch (e) {
      pushToast("Failed toggling mod", "error", String(e));
    }
  };

  const handleToggleModPak = async (modId: string, relativePath: string, enabled: boolean) => {
    try {
      const updated = await api.toggleModPak(modId, relativePath, enabled);
      setAllMods((prev) => prev.map((m) => (m.id === modId ? updated : m)));
    } catch (e) {
      pushToast("Failed updating pak selection", "error", String(e));
    }
  };

  const handleReorderMods = async (orderedIds: string[]) => {
    if (!activeGame) return;
    try {
      const updatedGameMods = await api.reorderMods(activeGame.id, orderedIds);
      setAllMods((prev) => [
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

  const handleDeleteMod = async (modId: string) => {
    try {
      await api.deleteMod(modId);
      setAllMods((prev) => prev.filter((m) => m.id !== modId));
      pushToast("Deleted mod", "info");
    } catch (e) {
      pushToast("Failed deleting mod", "error", String(e));
    }
  };

  const handleDeploy = async () => {
    if (!activeGame) return;
    setIsDeploying(true);
    try {
      const res = await api.deployGameMods(activeGame.id);
      await refreshGameDerived(activeGame.id);
      pushToast(
        `Built loadout for ${activeGame.shortName}`,
        res.warnings.length > 0 ? "warning" : "success",
        `${res.deployedMods} mod(s), ${res.deployedPaks} pak(s), ${res.copiedSigs} .sig file(s)${
          res.warnings.length > 0 ? ` • ${res.warnings[0]}` : ""
        }`,
      );
    } catch (e) {
      pushToast("Build failed", "error", String(e));
    } finally {
      setIsDeploying(false);
    }
  };

  const handleLaunch = async (modded: boolean) => {
    if (!activeGame) return;
    setIsLaunching(true);
    try {
      const msg = await api.launchGame(activeGame.id, modded);
      await refreshGameDerived(activeGame.id);
      pushToast(modded ? "Launching Modded" : "Launching Vanilla", "success", msg);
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
  ) => {
    if (!activeGame) return;
    try {
      const created = await api.createProfile({
        gameId: activeGame.id,
        name,
        description,
        copyFromCurrent,
      });
      const data = await api.getBootstrapState();
      setAllProfiles(data.profiles);
      setAllMods(data.mods);
      setSettings(data.settings);
      pushToast(`Profile "${created.name}" created & activated`, "success");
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
      pushToast(`Switched to profile "${target?.name ?? "Loadout"}"`, "info");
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
      const data = await api.getBootstrapState();
      setAllProfiles(data.profiles);
      setAllMods(data.mods);
      setSettings({
        ...data.settings,
        activeProfiles: { ...data.settings.activeProfiles, [activeGame.id]: nextActive },
      });
      pushToast("Deleted profile", "info");
    } catch (e) {
      pushToast("Cannot delete profile", "error", String(e));
    }
  };

  const handleInstallGameBananaFile = async (
    mod: GameBananaModSummary,
    file: GameBananaFile,
    overrideGameId?: string,
  ) => {
    const targetGameId = overrideGameId || activeGame?.id;
    if (!targetGameId) return;
    try {
      pushToast(`Downloading "${mod.name}"`, "info", file.fileName);
      const installed = await api.gbDownloadAndInstall({
        gameId: targetGameId,
        modSummary: mod,
        file,
      });
      setAllMods((prev) => [...prev, installed]);
      pushToast(`Installed "${installed.name}"`, "success", `${installed.paks.length} pak(s) ready`);
    } catch (e) {
      pushToast("Download/install failed", "error", String(e));
    }
  };

  const handleRegisterProtocol = async () => {
    try {
      const status = await api.registerProtocol();
      setProtocolStatus(status);
      pushToast(
        "Registered unverum:// protocol",
        "success",
        "GameBanana 1-Click Install links will now open Unverum Linux.",
      );
    } catch (e) {
      pushToast("Protocol registration failed", "error", String(e));
    }
  };

  const handlePrepareDbfzEac = async () => {
    if (!activeGame) return;
    try {
      const msg = await api.prepareDbfzEac(activeGame.id);
      await refreshGameDerived(activeGame.id);
      pushToast("DBFZ Offline EAC Binary Ready", "success", msg);
    } catch (e) {
      pushToast("EAC setup failed", "error", String(e));
    }
  };

  const handleOpenPath = (path: string) => {
    api.openPathInFileManager(path).catch((e) => pushToast("Failed opening folder", "error", String(e)));
  };

  if (booting) {
    return (
      <div className="h-screen w-screen bg-[var(--bg-base)] flex flex-col items-center justify-center gap-3 text-[var(--text-secondary)]">
        <Loader2 className="w-8 h-8 animate-spin text-[var(--accent-primary)]" />
        <div className="text-sm font-semibold">Scanning Steam libraries & loading Unverum Linux...</div>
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
        <div className="fixed inset-0 z-50 bg-[var(--bg-base)]/85 backdrop-blur-sm border-2 border-dashed border-[var(--accent-primary)] m-3 rounded-2xl flex flex-col items-center justify-center gap-3 pointer-events-none">
          <div className="w-16 h-16 rounded-2xl bg-[var(--accent-soft)] text-[var(--accent-primary)] flex items-center justify-center">
            <Upload className="w-8 h-8" />
          </div>
          <div className="text-lg font-bold text-white">
            Drop Mod Archive or Folder to Import
          </div>
          <div className="text-xs text-[var(--text-secondary)]">
            Supports .zip, .7z, .rar, .pak, or unpacked mod folders
          </div>
        </div>
      )}

      <Sidebar
        activeTab={activeTab}
        onSelectTab={setActiveTab}
        activeGame={activeGame}
        gamesCount={games.length}
        onOpenGameSelector={() => setGameSelectorOpen(true)}
        enabledModCount={enabledCount}
        totalModCount={activeGameMods.length}
        conflictCount={conflicts.length}
        activeDownloadCount={activeDownloads}
        protocolStatus={protocolStatus}
        onRegisterProtocol={handleRegisterProtocol}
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
              onOpenGameSelector={() => setGameSelectorOpen(true)}
              onOpenPath={handleOpenPath}
              onRescan={handleRescanGames}
              onPrepareDbfzEac={handlePrepareDbfzEac}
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
              onDeleteMod={handleDeleteMod}
              onImportArchive={handleImportArchive}
              onImportFolder={handleImportFolder}
              onOpenPath={handleOpenPath}
              onDeploy={handleDeploy}
              isDeploying={isDeploying}
            />
          )}

          {activeTab === "browse" && (
            <BrowseModsView
              activeGame={activeGame}
              settings={settings}
              onInstallFile={(mod, file) => handleInstallGameBananaFile(mod, file)}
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
          )}

          {activeTab === "profiles" && (
            <ProfilesView
              activeGame={activeGame}
              profiles={activeGameProfiles}
              activeProfileId={activeProfileId}
              onCreateProfile={handleCreateProfile}
              onSwitchProfile={handleSwitchProfile}
              onRenameProfile={handleRenameProfile}
              onDeleteProfile={handleDeleteProfile}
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
              onHandleManualUri={handleIncomingUri}
            />
          )}

          {activeTab === "settings" && (
            <SettingsView
              settings={settings}
              activeGame={activeGame}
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
        onClose={() => setDeepLinkModal(null)}
        onConfirmInstall={async (gameId) => {
          if (!deepLinkModal || !deepLinkModal.matchedFile) return;
          await handleInstallGameBananaFile(
            deepLinkModal.modSummary,
            deepLinkModal.matchedFile,
            gameId,
          );
        }}
      />

      {/* Toast Stack */}
      <div className="fixed bottom-4 right-4 z-50 flex flex-col gap-2 max-w-sm w-full pointer-events-none">
        {toasts.map((t) => (
          <div
            key={t.id}
            className={`pointer-events-auto rounded-xl px-4 py-3 border shadow-2xl backdrop-blur-md flex items-start gap-2.5 text-xs ${
              t.variant === "success"
                ? "bg-[var(--bg-elevated)]/95 border-emerald-500/40 text-[var(--text-primary)]"
                : t.variant === "error"
                  ? "bg-[var(--bg-elevated)]/95 border-red-500/50 text-[var(--text-primary)]"
                  : t.variant === "warning"
                    ? "bg-[var(--bg-elevated)]/95 border-amber-500/50 text-[var(--text-primary)]"
                    : "bg-[var(--bg-elevated)]/95 border-[var(--accent-primary)]/40 text-[var(--text-primary)]"
            }`}
          >
            {t.variant === "success" && <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />}
            {t.variant === "error" && <XCircle className="w-4 h-4 text-red-400 shrink-0 mt-0.5" />}
            {t.variant === "warning" && <AlertTriangle className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />}
            {t.variant === "info" && <Info className="w-4 h-4 text-[var(--accent-primary)] shrink-0 mt-0.5" />}
            <div className="flex-1 min-w-0">
              <div className="font-bold leading-snug">{t.title}</div>
              {t.description && (
                <div className="text-[11px] text-[var(--text-secondary)] mt-0.5 break-words">
                  {t.description}
                </div>
              )}
            </div>
            <button
              onClick={() => setToasts((prev) => prev.filter((x) => x.id !== t.id))}
              className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        ))}
      </div>
    </div>
  );
}

export default App;
