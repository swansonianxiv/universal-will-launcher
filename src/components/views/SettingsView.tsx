import React, { useState, useEffect } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  Palette,
  FolderSearch,
  Plus,
  Trash2,
  RefreshCw,
  HardDrive,
  Gamepad2,
  FolderOpen,
  Link2,
  Check,
  Save,
} from "lucide-react";
import type { AppSettings, DeployMode, InstalledGame, ProtocolStatus } from "../../types";
import { THEMES } from "../../lib/themes";
import { api } from "../../lib/tauri";

interface SettingsViewProps {
  settings: AppSettings;
  activeGame: InstalledGame | null;
  detectedSteamRoots: string[];
  protocolStatus: ProtocolStatus | null;
  onUpdateSettings: (next: AppSettings) => Promise<void>;
  onUpdateGameSettings: (params: {
    gameId: string;
    customLaunchCommand: string | null;
    launchArgs: string;
    gamebananaId: number | null;
  }) => Promise<void>;
  onRescanGames: () => Promise<void>;
  onRegisterProtocol: () => Promise<void>;
  onOpenPath: (path: string) => void;
}

export const SettingsView: React.FC<SettingsViewProps> = ({
  settings,
  activeGame,
  detectedSteamRoots,
  protocolStatus,
  onUpdateSettings,
  onUpdateGameSettings,
  onRescanGames,
  onRegisterProtocol,
  onOpenPath,
}) => {
  const [customLaunchCmd, setCustomLaunchCmd] = useState(activeGame?.customLaunchCommand ?? "");
  const [launchArgs, setLaunchArgs] = useState(activeGame?.launchArgs ?? "");
  const [gbIdInput, setGbIdInput] = useState(activeGame?.gamebananaId ? String(activeGame.gamebananaId) : "");
  const [storageDir, setStorageDir] = useState("");
  const [savingGame, setSavingGame] = useState(false);

  useEffect(() => {
    setCustomLaunchCmd(activeGame?.customLaunchCommand ?? "");
    setLaunchArgs(activeGame?.launchArgs ?? "");
    setGbIdInput(activeGame?.gamebananaId ? String(activeGame.gamebananaId) : "");
  }, [activeGame]);

  useEffect(() => {
    api.getModsStorageDir().then(setStorageDir).catch(() => {});
  }, []);

  const addScanDir = async () => {
    const dir = await open({
      directory: true,
      multiple: false,
      title: "Select Directory to Scan for Unreal Engine Games",
    });
    if (typeof dir === "string" && !settings.customScanDirs.includes(dir)) {
      await onUpdateSettings({
        ...settings,
        customScanDirs: [...settings.customScanDirs, dir],
      });
      await onRescanGames();
    }
  };

  const removeScanDir = async (dir: string) => {
    await onUpdateSettings({
      ...settings,
      customScanDirs: settings.customScanDirs.filter((d) => d !== dir),
    });
  };

  const handleSaveGameConfig = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!activeGame) return;
    setSavingGame(true);
    try {
      const parsedGb = gbIdInput.trim() ? Number(gbIdInput.trim()) : null;
      await onUpdateGameSettings({
        gameId: activeGame.id,
        customLaunchCommand: customLaunchCmd.trim() || null,
        launchArgs: launchArgs.trim(),
        gamebananaId: parsedGb && !Number.isNaN(parsedGb) ? parsedGb : null,
      });
    } finally {
      setSavingGame(false);
    }
  };

  return (
    <div className="p-6 space-y-6 max-w-4xl mx-auto">
      {/* Themes Section */}
      <section className="rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 space-y-4">
        <div className="flex items-center gap-2">
          <Palette className="w-4 h-4 text-[var(--accent-primary)]" />
          <h3 className="text-sm font-bold text-[var(--text-primary)]">
            Appearance & Themes
          </h3>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
          {THEMES.map((t) => {
            const active = settings.theme === t.id;
            return (
              <button
                key={t.id}
                onClick={() => onUpdateSettings({ ...settings, theme: t.id })}
                className={`p-3.5 rounded-xl border text-left transition-all cursor-pointer ${
                  active
                    ? "bg-[var(--accent-soft)] border-[var(--accent-primary)]"
                    : "bg-[var(--bg-base)]/60 border-[var(--border-subtle)] hover:border-[var(--border-strong)]"
                }`}
              >
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-1.5">
                    {t.swatches.map((hex, i) => (
                      <span
                        key={i}
                        className="w-4 h-4 rounded-full border border-white/15"
                        style={{ backgroundColor: hex }}
                      />
                    ))}
                  </div>
                  {active && <Check className="w-4 h-4 text-[var(--accent-primary)]" />}
                </div>
                <div className="text-xs font-bold text-[var(--text-primary)] mt-2.5">
                  {t.name}
                </div>
                <div className="text-[11px] text-[var(--text-muted)] mt-0.5 leading-snug">
                  {t.description}
                </div>
              </button>
            );
          })}
        </div>
      </section>

      {/* Steam & Custom Game Scan Directories */}
      <section className="rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 space-y-4">
        <div className="flex items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <FolderSearch className="w-4 h-4 text-[var(--accent-primary)]" />
            <h3 className="text-sm font-bold text-[var(--text-primary)]">
              Game Auto-Detection
            </h3>
          </div>
          <button
            onClick={onRescanGames}
            className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] text-xs font-semibold text-[var(--text-primary)] cursor-pointer"
          >
            <RefreshCw className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
            <span>Rescan All</span>
          </button>
        </div>

        <div className="space-y-2">
          <div className="text-[11px] font-bold uppercase tracking-wider text-[var(--text-muted)]">
            Detected Steam Installations (Native & Flatpak)
          </div>
          {detectedSteamRoots.length === 0 ? (
            <div className="text-xs text-[var(--text-muted)] bg-[var(--bg-base)] px-3 py-2.5 rounded-lg border border-[var(--border-subtle)]">
              No default Steam directory found. Add custom game folders below.
            </div>
          ) : (
            <div className="space-y-1.5">
              {detectedSteamRoots.map((root) => (
                <div
                  key={root}
                  className="text-xs font-mono text-[var(--text-secondary)] bg-[var(--bg-base)] px-3 py-2 rounded-lg border border-[var(--border-subtle)]"
                >
                  {root}
                </div>
              ))}
            </div>
          )}
        </div>

        <div className="space-y-2 pt-2">
          <div className="flex items-center justify-between">
            <div className="text-[11px] font-bold uppercase tracking-wider text-[var(--text-muted)]">
              Additional Custom Scan Directories (Heroic, Lutris, Secondary Drives)
            </div>
            <button
              onClick={addScanDir}
              className="flex items-center gap-1 text-xs font-semibold text-[var(--accent-primary)] hover:underline cursor-pointer"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>Add Folder</span>
            </button>
          </div>

          {settings.customScanDirs.length === 0 ? (
            <div className="text-xs text-[var(--text-muted)] bg-[var(--bg-base)]/60 px-3 py-2.5 rounded-lg border border-dashed border-[var(--border-strong)]">
              No custom scan folders added yet. Click "Add Folder" to automatically detect Unreal Engine games stored outside Steam.
            </div>
          ) : (
            <div className="space-y-1.5">
              {settings.customScanDirs.map((dir) => (
                <div
                  key={dir}
                  className="flex items-center justify-between gap-2 bg-[var(--bg-base)] px-3 py-2 rounded-lg border border-[var(--border-subtle)]"
                >
                  <span className="text-xs font-mono text-[var(--text-primary)] truncate">
                    {dir}
                  </span>
                  <button
                    onClick={() => removeScanDir(dir)}
                    className="p-1 text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      </section>

      {/* Deployment & General Behavior */}
      <section className="rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 space-y-4">
        <div className="flex items-center gap-2">
          <HardDrive className="w-4 h-4 text-[var(--accent-primary)]" />
          <h3 className="text-sm font-bold text-[var(--text-primary)]">
            Deployment & General Preferences
          </h3>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
          {(
            [
              ["copy", "Copy Files", "Safest across NTFS/ext4/btrfs drives & Proton"],
              ["hardlink", "Hardlink", "Zero extra disk space on same filesystem (auto-fallback to copy)"],
              ["symlink", "Symlink", "Fast symbolic links (supported by Proton & UE4/UE5)"],
            ] as [DeployMode, string, string][]
          ).map(([mode, title, desc]) => (
            <button
              key={mode}
              onClick={() => onUpdateSettings({ ...settings, deployMode: mode })}
              className={`p-3 rounded-xl border text-left cursor-pointer transition-colors ${
                settings.deployMode === mode
                  ? "bg-[var(--accent-soft)] border-[var(--accent-primary)]"
                  : "bg-[var(--bg-base)]/60 border-[var(--border-subtle)] hover:border-[var(--border-strong)]"
              }`}
            >
              <div className="text-xs font-bold text-[var(--text-primary)]">{title}</div>
              <div className="text-[11px] text-[var(--text-muted)] mt-0.5 leading-snug">{desc}</div>
            </button>
          ))}
        </div>

        <div className="space-y-2.5 pt-1">
          <label className="flex items-center justify-between gap-3 p-3 rounded-xl bg-[var(--bg-base)]/60 border border-[var(--border-subtle)] cursor-pointer">
            <div>
              <div className="text-xs font-semibold text-[var(--text-primary)]">
                Auto-deploy loadout on Launch Modded
              </div>
              <div className="text-[11px] text-[var(--text-muted)]">
                Rebuilds ~mods, .sig copies, and UE4SS/SZModLib files right before launching the game
              </div>
            </div>
            <input
              type="checkbox"
              checked={settings.autoDeployOnLaunch}
              onChange={(e) =>
                onUpdateSettings({ ...settings, autoDeployOnLaunch: e.target.checked })
              }
              className="accent-[var(--accent-primary)] w-4 h-4 cursor-pointer"
            />
          </label>

          <label className="flex items-center justify-between gap-3 p-3 rounded-xl bg-[var(--bg-base)]/60 border border-[var(--border-subtle)] cursor-pointer">
            <div>
              <div className="text-xs font-semibold text-[var(--text-primary)]">
                Show NSFW mods in GameBanana Browser
              </div>
              <div className="text-[11px] text-[var(--text-muted)]">
                Hidden by default; toggle on to include mature submissions in Browse Mods
              </div>
            </div>
            <input
              type="checkbox"
              checked={settings.showNsfwMods}
              onChange={(e) =>
                onUpdateSettings({ ...settings, showNsfwMods: e.target.checked })
              }
              className="accent-[var(--accent-primary)] w-4 h-4 cursor-pointer"
            />
          </label>
        </div>

        <div className="flex items-center justify-between gap-3 pt-1 flex-wrap">
          <div className="text-xs text-[var(--text-muted)] font-mono truncate">
            Local Mods Storage: {storageDir || "~/.local/share/unverum-linux/mods"}
          </div>
          <div className="flex items-center gap-2">
            {storageDir && (
              <button
                onClick={() => onOpenPath(storageDir)}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] text-xs font-medium text-[var(--text-primary)] cursor-pointer"
              >
                <FolderOpen className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                <span>Open Storage</span>
              </button>
            )}
            <button
              onClick={onRegisterProtocol}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[var(--accent-soft)] hover:bg-[var(--accent-primary)]/25 border border-[var(--accent-primary)]/30 text-xs font-semibold text-[var(--accent-primary)] cursor-pointer"
            >
              <Link2 className="w-3.5 h-3.5" />
              <span>
                {protocolStatus?.registered ? "Re-register unverum://" : "Register unverum://"}
              </span>
            </button>
          </div>
        </div>
      </section>

      {/* Per-Game Launch Options */}
      {activeGame && (
        <section className="rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 space-y-4">
          <div className="flex items-center gap-2">
            <Gamepad2 className="w-4 h-4 text-[var(--accent-primary)]" />
            <h3 className="text-sm font-bold text-[var(--text-primary)]">
              Game Settings: {activeGame.name}
            </h3>
          </div>

          <form onSubmit={handleSaveGameConfig} className="space-y-3">
            <div>
              <label className="block text-[11px] font-semibold text-[var(--text-secondary)] mb-1">
                Custom Launch Command (Optional — overrides Steam URI)
              </label>
              <input
                type="text"
                value={customLaunchCmd}
                onChange={(e) => setCustomLaunchCmd(e.target.value)}
                placeholder='e.g. lutris lutris:rungame/game-slug  or  umu-run "/path/to/game.exe"'
                className="w-full px-3 py-2 rounded-xl bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] focus:outline-none focus:border-[var(--accent-primary)]"
              />
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label className="block text-[11px] font-semibold text-[var(--text-secondary)] mb-1">
                  Extra Launch Arguments (Steam)
                </label>
                <input
                  type="text"
                  value={launchArgs}
                  onChange={(e) => setLaunchArgs(e.target.value)}
                  placeholder="e.g. -fileopenlog"
                  className="w-full px-3 py-2 rounded-xl bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] focus:outline-none focus:border-[var(--accent-primary)]"
                />
              </div>

              <div>
                <label className="block text-[11px] font-semibold text-[var(--text-secondary)] mb-1">
                  GameBanana Game ID
                </label>
                <input
                  type="text"
                  value={gbIdInput}
                  onChange={(e) => setGbIdInput(e.target.value)}
                  placeholder="e.g. 21179"
                  className="w-full px-3 py-2 rounded-xl bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] focus:outline-none focus:border-[var(--accent-primary)]"
                />
              </div>
            </div>

            <div className="flex justify-end pt-1">
              <button
                type="submit"
                disabled={savingGame}
                className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-bold text-white cursor-pointer disabled:opacity-50"
              >
                <Save className="w-3.5 h-3.5" />
                <span>{savingGame ? "Saving..." : "Save Game Settings"}</span>
              </button>
            </div>
          </form>
        </section>
      )}
    </div>
  );
};
