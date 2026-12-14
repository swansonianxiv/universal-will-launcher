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
import { CustomSelect } from "../CustomSelect";

interface SettingsViewProps {
  settings: AppSettings;
  activeGame: InstalledGame | null;
  sameFilesystemForHardlink: boolean;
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
    protonOverride?: string | null;
    useGamemode?: boolean;
    useMangohud?: boolean;
    extraEnv?: string;
  }) => Promise<void>;
  onRescanGames: () => Promise<void>;
  onRegisterProtocol: () => Promise<void>;
  onOpenPath: (path: string) => void;
}

export const SettingsView: React.FC<SettingsViewProps> = ({
  settings,
  activeGame,
  sameFilesystemForHardlink,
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
  const [availableProtons, setAvailableProtons] = useState<string[]>([]);
  const [protonOverride, setProtonOverride] = useState(activeGame?.protonOverride ?? "");
  const [useGamemode, setUseGamemode] = useState(activeGame?.useGamemode ?? false);
  const [useMangohud, setUseMangohud] = useState(activeGame?.useMangohud ?? false);
  const [extraEnv, setExtraEnv] = useState(activeGame?.extraEnv ?? "");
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
    setProtonOverride(activeGame?.protonOverride ?? "");
    setUseGamemode(activeGame?.useGamemode ?? false);
    setUseMangohud(activeGame?.useMangohud ?? false);
    setExtraEnv(activeGame?.extraEnv ?? "");
  }, [activeGame]);

  useEffect(() => {
    api.listAvailableProtons().then(setAvailableProtons).catch(() => {});
  }, []);

  useEffect(() => {
    api.getModsStorageDir().then(setStorageDir).catch(() => {});
  }, [settings.customModsDir]);

  const changeModsStorageDir = async () => {
    const dir = await open({
      directory: true,
      multiple: false,
      title: "Select mod storage directory",
    });
    if (typeof dir === "string") {
      await onUpdateSettings({ ...settings, customModsDir: dir });
    }
  };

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
        protonOverride: protonOverride || null,
        useGamemode,
        useMangohud,
        extraEnv: extraEnv.trim(),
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

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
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

        {settings.theme === "materia" && (
          <label className="flex items-center justify-between gap-3 p-3.5 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] cursor-pointer">
            <div>
              <div className="text-xs font-medium text-[var(--text-primary)]">
                Mute Materia menu SFX
              </div>
              <div className="text-xs text-[var(--text-muted)] mt-0.5">
                Silence retro hover and confirm sound cues for the Materia theme
              </div>
            </div>
            <input
              type="checkbox"
              checked={settings.muteThemeSfx}
              onChange={(e) =>
                onUpdateSettings({ ...settings, muteThemeSfx: e.target.checked })
              }
              className="accent-[var(--accent-primary)] w-4 h-4 cursor-pointer"
            />
          </label>
        )}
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
              {mode === "hardlink" && !sameFilesystemForHardlink && (
                <div className="text-[11px] text-[var(--warning)] mt-1.5 leading-snug">
                  Active game is on another drive — Hardlink will copy unless mod storage is on the same filesystem
                </div>
              )}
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
          <div className="flex items-center gap-2 flex-wrap">
            <button
              type="button"
              onClick={changeModsStorageDir}
              className="h-8 px-3 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
            >
              Change folder
            </button>
            {settings.customModsDir && (
              <button
                type="button"
                onClick={() => onUpdateSettings({ ...settings, customModsDir: null })}
                className="h-8 px-3 rounded-lg bg-[var(--bg-base)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
              >
                Reset
              </button>
            )}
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
                <CustomSelect
                  fullWidth
                  value={launchMode}
                  onChange={(v) => setLaunchMode(v as LaunchMode)}
                  options={[
                    { value: "auto", label: "Auto (Steam -applaunch or Direct Proton when needed)" },
                    { value: "steamApplaunch", label: "Steam -applaunch" },
                    { value: "directProton", label: "Direct Proton (forced env and args)" },
                    { value: "customCommand", label: "Custom command" },
                  ]}
                />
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

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-[var(--text-muted)] mb-1.5">
                  Proton version
                </label>
                <CustomSelect
                  fullWidth
                  value={protonOverride}
                  onChange={setProtonOverride}
                  options={[
                    { value: "", label: "Auto (Steam / newest Proton)" },
                    ...(protonOverride && !availableProtons.includes(protonOverride)
                      ? [{ value: protonOverride, label: protonOverride }]
                      : []),
                    ...availableProtons.map((p) => ({ value: p, label: p })),
                  ]}
                />
              </div>

              <div>
                <label className="block text-xs text-[var(--text-muted)] mb-1.5">
                  Extra environment variables
                </label>
                <input
                  type="text"
                  value={extraEnv}
                  onChange={(e) => setExtraEnv(e.target.value)}
                  placeholder="PROTON_ENABLE_NVAPI=1 DXVK_HUD=fps"
                  className="w-full h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
                />
              </div>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <label className="flex items-center justify-between gap-3 px-3 py-2 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] cursor-pointer h-9">
                <span className="text-xs text-[var(--text-primary)] truncate">
                  GameMode (<code className="font-mono">gamemoderun</code>)
                </span>
                <input
                  type="checkbox"
                  checked={useGamemode}
                  onChange={(e) => setUseGamemode(e.target.checked)}
                  className="accent-[var(--accent-primary)] w-4 h-4 cursor-pointer shrink-0"
                />
              </label>

              <label className="flex items-center justify-between gap-3 px-3 py-2 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] cursor-pointer h-9">
                <span className="text-xs text-[var(--text-primary)] truncate">
                  MangoHud (<code className="font-mono">mangohud</code>)
                </span>
                <input
                  type="checkbox"
                  checked={useMangohud}
                  onChange={(e) => setUseMangohud(e.target.checked)}
                  className="accent-[var(--accent-primary)] w-4 h-4 cursor-pointer shrink-0"
                />
              </label>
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
