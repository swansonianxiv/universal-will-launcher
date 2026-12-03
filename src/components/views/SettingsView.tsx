import React, { useState, useEffect } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  Plus,
  Trash2,
  RefreshCw,
  FolderOpen,
  Link2,
  Check,
  Save,
} from "lucide-react";
import type {
  AppSettings,
  DeployMode,
  InstalledGame,
  LaunchMode,
  ProtocolStatus,
} from "../../types";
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
    launchMode?: LaunchMode;
    forceModLaunchOptions?: boolean;
    requiredModArgs?: string[];
    requiredDllOverrides?: string[];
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
  const [launchMode, setLaunchMode] = useState<LaunchMode>(activeGame?.launchMode ?? "auto");
  const [forceModOptions, setForceModOptions] = useState<boolean>(
    activeGame?.forceModLaunchOptions ?? true,
  );
  const [requiredArgsText, setRequiredArgsText] = useState(
    (activeGame?.requiredModArgs ?? []).join(" "),
  );
  const [requiredDllsText, setRequiredDllsText] = useState(
    (activeGame?.requiredDllOverrides ?? []).join(", "),
  );
  const [customLaunchCmd, setCustomLaunchCmd] = useState(activeGame?.customLaunchCommand ?? "");
  const [launchArgs, setLaunchArgs] = useState(activeGame?.launchArgs ?? "");
  const [gbIdInput, setGbIdInput] = useState(
    activeGame?.gamebananaId ? String(activeGame.gamebananaId) : "",
  );
  const [storageDir, setStorageDir] = useState("");
  const [savingGame, setSavingGame] = useState(false);

  useEffect(() => {
    setLaunchMode(activeGame?.launchMode ?? "auto");
    setForceModOptions(activeGame?.forceModLaunchOptions ?? true);
    setRequiredArgsText((activeGame?.requiredModArgs ?? []).join(" "));
    setRequiredDllsText((activeGame?.requiredDllOverrides ?? []).join(", "));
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
      title: "Select directory to scan for Unreal Engine games",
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
      const reqArgs = requiredArgsText
        .split(/\s+/)
        .map((s) => s.trim())
        .filter(Boolean);
      const reqDlls = requiredDllsText
        .split(/[,\s;]+/)
        .map((s) => s.trim())
        .filter(Boolean);

      await onUpdateGameSettings({
        gameId: activeGame.id,
        customLaunchCommand: customLaunchCmd.trim() || null,
        launchArgs: launchArgs.trim(),
        gamebananaId: parsedGb && !Number.isNaN(parsedGb) ? parsedGb : null,
        launchMode,
        forceModLaunchOptions: forceModOptions,
        requiredModArgs: reqArgs,
        requiredDllOverrides: reqDlls,
      });
    } finally {
      setSavingGame(false);
    }
  };

  return (
    <div className="p-6 space-y-6 max-w-4xl mx-auto view-enter">
      {/* Themes */}
      <section className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 space-y-4">
        <h3 className="text-sm font-medium text-[var(--text-primary)]">
          Appearance
        </h3>

        <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
          {THEMES.map((t) => {
            const active = settings.theme === t.id;
            return (
              <button
                key={t.id}
                onClick={() => onUpdateSettings({ ...settings, theme: t.id })}
                className={`p-4 rounded-lg border text-left transition-colors duration-150 cursor-pointer ${
                  active
                    ? "bg-[var(--bg-elevated)] border-[var(--accent-indicator)]"
                    : "bg-[var(--bg-base)] border-[var(--border-subtle)] hover:bg-[var(--bg-elevated)]/60"
                }`}
              >
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-1.5">
                    {t.swatches.map((hex, i) => (
                      <span
                        key={i}
                        className="w-3.5 h-3.5 rounded-sm border border-white/15"
                        style={{ backgroundColor: hex }}
                      />
                    ))}
                  </div>
                  {active && (
                    <Check className="w-4 h-4 text-[var(--accent-text)]" strokeWidth={1.5} />
                  )}
                </div>
                <div className="text-sm font-medium text-[var(--text-primary)] mt-3">
                  {t.name}
                </div>
                <div className="text-xs text-[var(--text-muted)] mt-1 leading-snug">
                  {t.description}
                </div>
              </button>
            );
          })}
        </div>
      </section>

      {/* Steam & Custom Game Scan Directories */}
      <section className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 space-y-4">
        <div className="flex items-center justify-between gap-3">
          <h3 className="text-sm font-medium text-[var(--text-primary)]">
            Game detection
          </h3>
          <button
            onClick={onRescanGames}
            className="h-8 px-3 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
          >
            <RefreshCw className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
            <span>Rescan</span>
          </button>
        </div>

        <div className="space-y-2">
          <div className="text-xs text-[var(--text-muted)]">
            Detected Steam libraries
          </div>
          {detectedSteamRoots.length === 0 ? (
            <div className="text-xs text-[var(--text-muted)] bg-[var(--bg-base)] px-3 py-2.5 rounded-lg border border-[var(--border-subtle)]">
              No default Steam directory found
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
            <div className="text-xs text-[var(--text-muted)]">
              Custom scan directories
            </div>
            <button
              onClick={addScanDir}
              className="flex items-center gap-1 text-xs font-medium text-[var(--accent-text)] hover:underline cursor-pointer"
            >
              <Plus className="w-4 h-4" strokeWidth={1.5} />
              <span>Add folder</span>
            </button>
          </div>

          {settings.customScanDirs.length === 0 ? (
            <div className="text-xs text-[var(--text-muted)] bg-[var(--bg-base)] px-3 py-2.5 rounded-lg border border-[var(--border-subtle)]">
              No custom directories added
            </div>
          ) : (
            <div className="space-y-1.5">
              {settings.customScanDirs.map((dir) => (
                <div
                  key={dir}
                  className="h-9 px-3 flex items-center justify-between gap-2 bg-[var(--bg-base)] rounded-lg border border-[var(--border-subtle)]"
                >
                  <span className="text-xs font-mono text-[var(--text-primary)] truncate">
                    {dir}
                  </span>
                  <button
                    onClick={() => removeScanDir(dir)}
                    className="w-7 h-7 rounded-md flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--danger)] transition-colors duration-150 cursor-pointer"
                  >
                    <Trash2 className="w-4 h-4" strokeWidth={1.5} />
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      </section>

      {/* Deployment & General Preferences */}
      <section className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 space-y-4">
        <h3 className="text-sm font-medium text-[var(--text-primary)]">
          Deployment
        </h3>

        <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
          {(
            [
              ["copy", "Copy files", "Safest across NTFS, ext4, and btrfs drives"],
              ["hardlink", "Hardlink", "Zero extra disk space on the same filesystem"],
              ["symlink", "Symlink", "Fast symbolic links for Proton and UE4/UE5"],
            ] as [DeployMode, string, string][]
          ).map(([mode, title, desc]) => (
            <button
              key={mode}
              onClick={() => onUpdateSettings({ ...settings, deployMode: mode })}
              className={`p-3.5 rounded-lg border text-left cursor-pointer transition-colors duration-150 ${
                settings.deployMode === mode
                  ? "bg-[var(--bg-elevated)] border-[var(--accent-indicator)]"
                  : "bg-[var(--bg-base)] border-[var(--border-subtle)] hover:bg-[var(--bg-elevated)]/60"
              }`}
            >
              <div className="text-xs font-medium text-[var(--text-primary)]">{title}</div>
              <div className="text-xs text-[var(--text-muted)] mt-1 leading-snug">{desc}</div>
            </button>
          ))}
        </div>

        <div className="space-y-2">
          <label className="flex items-center justify-between gap-3 p-3.5 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] cursor-pointer">
            <div>
              <div className="text-xs font-medium text-[var(--text-primary)]">
                Auto-deploy on modded launch
              </div>
              <div className="text-xs text-[var(--text-muted)] mt-0.5">
                Rebuilds ~mods, .sig files, and UE4SS/SZModLib before starting the game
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

          <label className="flex items-center justify-between gap-3 p-3.5 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] cursor-pointer">
            <div>
              <div className="text-xs font-medium text-[var(--text-primary)]">
                Show NSFW submissions in Browse mods
              </div>
              <div className="text-xs text-[var(--text-muted)] mt-0.5">
                Hidden by default in GameBanana search results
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

        <div className="flex items-center justify-between gap-3 pt-2 border-t border-[var(--border-subtle)] flex-wrap">
          <div className="text-xs text-[var(--text-muted)] font-mono truncate">
            {storageDir || "~/.local/share/unverum-linux/mods"}
          </div>
          <div className="flex items-center gap-2">
            {storageDir && (
              <button
                onClick={() => onOpenPath(storageDir)}
                className="h-8 px-3 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
              >
                <FolderOpen className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
                <span>Open storage</span>
              </button>
            )}
            <button
              onClick={onRegisterProtocol}
              className="h-8 px-3 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] flex items-center gap-2 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
            >
              <Link2 className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
              <span>
                {protocolStatus?.registered ? "Re-register unverum://" : "Register unverum://"}
              </span>
            </button>
          </div>
        </div>
      </section>

      {/* Per-Game Launch & Mod Enforcement */}
      {activeGame && (
        <section className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 space-y-4">
          <h3 className="text-sm font-medium text-[var(--text-primary)]">
            Game settings · {activeGame.name}
          </h3>

          <form onSubmit={handleSaveGameConfig} className="space-y-4">
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-[var(--text-muted)] mb-1.5">
                  Modded launch mode
                </label>
                <select
                  value={launchMode}
                  onChange={(e) => setLaunchMode(e.target.value as LaunchMode)}
                  className="w-full h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] focus:outline-none focus:border-[var(--accent-indicator)]"
                >
                  <option value="auto" className="bg-[var(--bg-surface)]">
                    Auto (Steam -applaunch or Direct Proton when needed)
                  </option>
                  <option value="steamApplaunch" className="bg-[var(--bg-surface)]">
                    Steam -applaunch
                  </option>
                  <option value="directProton" className="bg-[var(--bg-surface)]">
                    Direct Proton (forced env and args)
                  </option>
                  <option value="customCommand" className="bg-[var(--bg-surface)]">
                    Custom command
                  </option>
                </select>
              </div>

              <label className="flex items-center justify-between gap-3 px-3 py-2 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] cursor-pointer self-end h-9">
                <span className="text-xs text-[var(--text-primary)] truncate">
                  Force required mod flags and DLL overrides
                </span>
                <input
                  type="checkbox"
                  checked={forceModOptions}
                  onChange={(e) => setForceModOptions(e.target.checked)}
                  className="accent-[var(--accent-primary)] w-4 h-4 cursor-pointer shrink-0"
                />
              </label>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-[var(--text-muted)] mb-1.5">
                  Forced modded arguments
                </label>
                <input
                  type="text"
                  value={requiredArgsText}
                  onChange={(e) => setRequiredArgsText(e.target.value)}
                  placeholder="-fileopenlog"
                  className="w-full h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
                />
              </div>

              <div>
                <label className="block text-xs text-[var(--text-muted)] mb-1.5">
                  Forced DLL overrides
                </label>
                <input
                  type="text"
                  value={requiredDllsText}
                  onChange={(e) => setRequiredDllsText(e.target.value)}
                  placeholder="dwmapi, dsound, xapofx1_5"
                  className="w-full h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
                />
              </div>
            </div>

            <div>
              <label className="block text-xs text-[var(--text-muted)] mb-1.5">
                Custom launch command
              </label>
              <input
                type="text"
                value={customLaunchCmd}
                onChange={(e) => setCustomLaunchCmd(e.target.value)}
                placeholder='umu-run "/path/to/game.exe"'
                className="w-full h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
              />
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-[var(--text-muted)] mb-1.5">
                  Extra launch arguments
                </label>
                <input
                  type="text"
                  value={launchArgs}
                  onChange={(e) => setLaunchArgs(e.target.value)}
                  placeholder="-dx11"
                  className="w-full h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
                />
              </div>

              <div>
                <label className="block text-xs text-[var(--text-muted)] mb-1.5">
                  GameBanana game ID
                </label>
                <input
                  type="text"
                  value={gbIdInput}
                  onChange={(e) => setGbIdInput(e.target.value)}
                  placeholder="21179"
                  className="w-full h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
                />
              </div>
            </div>

            <div className="flex justify-end pt-1">
              <button
                type="submit"
                disabled={savingGame}
                className="h-9 px-4 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] active:scale-[0.98] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)] flex items-center gap-2 text-xs font-medium text-white transition-[background-color,transform] duration-150 cursor-pointer disabled:opacity-50"
              >
                <Save className="w-4 h-4" strokeWidth={1.5} />
                <span>{savingGame ? "Saving" : "Save changes"}</span>
              </button>
            </div>
          </form>
        </section>
      )}
    </div>
  );
};
