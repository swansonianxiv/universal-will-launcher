import React, { useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  FolderOpen,
  RefreshCw,
  Copy,
  Check,
  Store,
  Plus,
  Gamepad2,
  ChevronDown,
  ChevronRight,
  Terminal,
  Loader2,
  ExternalLink,
  Upload,
} from "lucide-react";
import type {
  GameHealthStatus,
  InstalledGame,
  LaunchMode,
  ModConflict,
  ModItem,
  ModProfile,
  NavTab,
} from "../../types";
import { api } from "../../lib/tauri";
import { formatBytes, formatSlotIndex } from "../../lib/themes";
import { CustomSelect } from "../CustomSelect";

interface DashboardViewProps {
  activeGame: InstalledGame | null;
  health: GameHealthStatus | null;
  mods: ModItem[];
  conflicts: ModConflict[];
  profiles: ModProfile[];
  activeProfileId: string | null;
  lastDeployLogs: string[];
  onOpenGameSelector: () => void;
  onOpenPath: (path: string) => void;
  onRescan: () => void;
  onPrepareDbfzEac: () => Promise<void>;
  onSyncSteamLaunchOptions: () => Promise<void>;
  onFixPaksModsCasing: () => Promise<void>;
  onInstallUe4ssArchive: () => Promise<void>;
  onChangeLaunchMode: (mode: LaunchMode) => Promise<void>;
  onNavigate: (tab: NavTab) => void;
  onImportMod: () => void;
}

export const DashboardView: React.FC<DashboardViewProps> = ({
  activeGame,
  health,
  mods,
  conflicts,
  profiles,
  activeProfileId,
  lastDeployLogs,
  onOpenGameSelector,
  onOpenPath,
  onRescan,
  onPrepareDbfzEac,
  onSyncSteamLaunchOptions,
  onFixPaksModsCasing,
  onInstallUe4ssArchive,
  onChangeLaunchMode,
  onNavigate,
  onImportMod,
}) => {
  const [copiedOpts, setCopiedOpts] = useState(false);
  const [patchingEac, setPatchingEac] = useState(false);
  const [syncingSteam, setSyncingSteam] = useState(false);
  const [fixingCasing, setFixingCasing] = useState(false);
  const [installingUe4ss, setInstallingUe4ss] = useState(false);
  const [showDiagnostics, setShowDiagnostics] = useState(false);
  const [launchLog, setLaunchLog] = useState<string | null>(null);
  const [loadingLog, setLoadingLog] = useState(false);
  const [copiedDiag, setCopiedDiag] = useState(false);

  if (!activeGame) {
    return (
      <div className="h-full flex items-center justify-center p-8 view-enter">
        <div className="max-w-md w-full rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-6 space-y-5">
          <div className="space-y-2">
            <Gamepad2 className="w-5 h-5 text-[var(--text-muted)]" strokeWidth={1.5} />
            <h2 className="text-lg font-medium text-[var(--text-primary)]">
              No Unreal Engine games detected
            </h2>
            <p className="text-sm text-[var(--text-secondary)] leading-relaxed">
              No supported Steam installs were found in your default Steam libraries. Rescan or point directly to a game directory from Steam, Heroic, or Lutris.
            </p>
          </div>
          <div className="flex items-center gap-2 pt-1">
            <button
              onClick={onOpenGameSelector}
              className="h-9 px-4 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] active:scale-[0.98] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)] flex items-center gap-2 text-xs font-medium text-white transition-[background-color,transform] duration-150 cursor-pointer"
            >
              <Plus className="w-4 h-4" strokeWidth={1.5} />
              <span>Add game directory</span>
            </button>
            <button
              onClick={onRescan}
              className="h-9 px-3 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
            >
              <RefreshCw className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
              <span>Rescan Steam</span>
            </button>
          </div>
        </div>
      </div>
    );
  }

  const enabledMods = mods.filter((m) => m.enabled);
  const totalBytes = mods.reduce((acc, m) => acc + m.sizeBytes, 0);
  const activeProfile = profiles.find((p) => p.id === activeProfileId);
  const plan = health?.launchPlan ?? null;

  const handleCopySteamOpts = async () => {
    const text = plan?.steamLaunchOptionsLine || activeGame.protonLaunchHint;
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      setCopiedOpts(true);
      setTimeout(() => setCopiedOpts(false), 2000);
    } catch {
      // ignore
    }
  };

  const handleDbfzEac = async () => {
    setPatchingEac(true);
    try {
      await onPrepareDbfzEac();
    } finally {
      setPatchingEac(false);
    }
  };

  const handleSyncSteam = async () => {
    setSyncingSteam(true);
    try {
      await onSyncSteamLaunchOptions();
    } finally {
      setSyncingSteam(false);
    }
  };

  const handleLoadLaunchLog = async () => {
    setLoadingLog(true);
    try {
      const text = await api.getLastLaunchLog();
      setLaunchLog(text);
    } catch (e) {
      setLaunchLog(`Failed loading launch log: ${String(e)}`);
    } finally {
      setLoadingLog(false);
    }
  };

  const handleCopyDiagnostics = async () => {
    let currentLaunchLog = launchLog;
    if (currentLaunchLog === null) {
      try {
        currentLaunchLog = await api.getLastLaunchLog();
        setLaunchLog(currentLaunchLog);
      } catch {
        currentLaunchLog = "";
      }
    }
    const sections = [
      `Game: ${activeGame.name} (${activeGame.engine})`,
      `Install dir: ${activeGame.installDir}`,
      `Mods dir: ${activeGame.modsDeployDir}`,
      `Launch mode: ${activeGame.launchMode}`,
      `Deploy up to date: ${health ? String(health.deployUpToDate) : "unknown"}`,
      `Command preview: ${plan?.commandPreview ?? "n/a"}`,
      `Warnings:\n${health && health.warnings.length > 0 ? health.warnings.join("\n") : "(none)"}`,
      `Last deploy logs:\n${lastDeployLogs.length > 0 ? lastDeployLogs.join("\n") : "(none)"}`,
      `Last Proton launch log:\n${currentLaunchLog || "(none)"}`,
    ];
    try {
      await navigator.clipboard.writeText(sections.join("\n\n"));
      setCopiedDiag(true);
      setTimeout(() => setCopiedDiag(false), 2000);
    } catch {
      // ignore
    }
  };

  return (
    <div className="p-6 space-y-6 max-w-6xl mx-auto view-enter">
      {/* Game Header */}
      <div className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-6">
        <div className="flex flex-col md:flex-row md:items-start justify-between gap-4">
          <div className="min-w-0 space-y-1.5">
            <div className="flex items-center gap-2 flex-wrap text-xs font-mono text-[var(--text-muted)]">
              <span>{activeGame.engine}</span>
              <span>·</span>
              <span>
                {activeGame.source === "steam"
                  ? `Steam ${activeGame.steamAppId ?? ""}`
                  : "Custom directory"}
              </span>
              {activeGame.gamebananaId && (
                <>
                  <span>·</span>
                  <span>GameBanana #{activeGame.gamebananaId}</span>
                </>
              )}
            </div>
            <h2 className="text-2xl font-medium text-[var(--text-primary)] leading-tight">
              {activeGame.name}
            </h2>
            <p className="text-xs font-mono text-[var(--text-muted)] truncate">
              {activeGame.installDir}
            </p>
          </div>

          <div className="flex items-center gap-2 flex-wrap shrink-0">
            <button
              onClick={() => onOpenPath(activeGame.installDir)}
              className="h-9 px-3 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
            >
              <FolderOpen className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
              <span>Game folder</span>
            </button>
            <button
              onClick={() => onOpenPath(activeGame.modsDeployDir)}
              className="h-9 px-3 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
            >
              <FolderOpen className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
              <span>~mods</span>
            </button>
            <button
              onClick={onImportMod}
              className="h-9 px-3 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] flex items-center gap-2 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
            >
              <Plus className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
              <span>Import mod</span>
            </button>
          </div>
        </div>

        {/* Compact Numbers-Only Stat Strip */}
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-3 mt-6 pt-5 border-t border-[var(--border-subtle)]">
          <button
            onClick={() => onNavigate("mods")}
            className="text-left p-4 rounded-lg bg-[var(--bg-base)] hover:bg-[var(--bg-elevated)]/60 border border-[var(--border-subtle)] transition-colors duration-150 cursor-pointer"
          >
            <div className="text-xs text-[var(--text-muted)]">Active mods</div>
            <div className="text-2xl font-medium text-[var(--text-primary)] mt-1.5 tabular-nums leading-none">
              {enabledMods.length}
            </div>
            <div className="text-xs text-[var(--text-muted)] mt-1.5 tabular-nums">
              {mods.length} installed
            </div>
          </button>

          <button
            onClick={() => onNavigate("profiles")}
            className="text-left p-4 rounded-lg bg-[var(--bg-base)] hover:bg-[var(--bg-elevated)]/60 border border-[var(--border-subtle)] transition-colors duration-150 cursor-pointer"
          >
            <div className="text-xs text-[var(--text-muted)]">Loadout</div>
            <div className="text-lg font-medium text-[var(--text-primary)] mt-2 truncate leading-none">
              {activeProfile?.name ?? "Default"}
            </div>
            <div className="text-xs text-[var(--text-muted)] mt-2 tabular-nums">
              {profiles.length} {profiles.length === 1 ? "profile" : "profiles"}
            </div>
          </button>

          <div className="p-4 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)]">
            <div className="text-xs text-[var(--text-muted)]">Deployed paks</div>
            <div className="text-2xl font-medium text-[var(--text-primary)] mt-1.5 tabular-nums leading-none">
              {health?.deployedModCount ?? 0}
            </div>
            <div className="text-xs font-mono text-[var(--text-muted)] mt-1.5 tabular-nums">
              {formatBytes(totalBytes)}
            </div>
          </div>

          <button
            onClick={() => onNavigate("mods")}
            className="text-left p-4 rounded-lg bg-[var(--bg-base)] hover:bg-[var(--bg-elevated)]/60 border border-[var(--border-subtle)] transition-colors duration-150 cursor-pointer"
          >
            <div className="text-xs text-[var(--text-muted)]">Conflicts</div>
            <div
              className={`text-2xl font-medium mt-1.5 tabular-nums leading-none ${
                conflicts.length > 0 ? "text-[var(--warning)]" : "text-[var(--text-primary)]"
              }`}
            >
              {conflicts.length}
            </div>
            <div className="text-xs text-[var(--text-muted)] mt-1.5">
              {conflicts.length === 0 ? "No overlaps" : "Review load order"}
            </div>
          </button>
        </div>
      </div>

      {/* Main 2-column grid (3/5 + 2/5 asymmetric rhythm) */}
      <div className="grid grid-cols-1 lg:grid-cols-5 gap-6">
        {/* Forced Launch Diagnostic & Readiness */}
        <div className="lg:col-span-3 rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 space-y-5">
          <div className="flex items-center justify-between gap-3 flex-wrap">
            <h3 className="text-sm font-medium text-[var(--text-primary)]">
              Launch diagnostic
            </h3>
            <CustomSelect
              size="sm"
              align="right"
              title="Modded launch strategy"
              value={activeGame.launchMode}
              onChange={(v) => onChangeLaunchMode(v as LaunchMode)}
              options={[
                { value: "auto", label: "Auto" },
                { value: "steamApplaunch", label: "Steam -applaunch" },
                { value: "directProton", label: "Direct Proton" },
                { value: "customCommand", label: "Custom command" },
              ]}
            />
          </div>

          {/* Terminal-Grade Forced Command Readout (Product Moment) */}
          {plan && (
            <div className="rounded-lg bg-[var(--bg-sidebar)] border border-[var(--border-strong)] p-4 space-y-3">
              <div className="flex items-center justify-between gap-2 flex-wrap">
                <span className="flex items-center gap-2 text-xs font-medium text-[var(--text-primary)]">
                  <span className="w-1.5 h-1.5 rounded-full bg-[var(--accent-indicator)]" />
                  <span>Forced modded command</span>
                </span>
                <span className="text-xs font-mono text-[var(--text-muted)]">
                  {plan.effectiveMode}
                  {plan.detectedProtonName ? ` · ${plan.detectedProtonName}` : ""}
                </span>
              </div>

              <code className="block text-xs font-mono text-[var(--text-primary)] bg-[var(--bg-base)] px-3 py-2.5 rounded-md border border-[var(--border-subtle)] break-all leading-relaxed">
                {plan.commandPreview}
              </code>

              <div className="text-xs text-[var(--text-secondary)]">
                {plan.reason}
              </div>

              {(plan.forcedArgs.length > 0 || plan.effectiveDllOverrides.length > 0) && (
                <div className="flex items-center gap-2 flex-wrap">
                  {plan.forcedArgs.map((arg) => (
                    <span
                      key={arg}
                      className="px-2 py-0.5 rounded bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)]"
                    >
                      {arg}
                    </span>
                  ))}
                  {plan.effectiveDllOverrides.map((dll) => (
                    <span
                      key={dll}
                      className="px-2 py-0.5 rounded bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--accent-text)]"
                    >
                      {dll}=n,b
                    </span>
                  ))}
                </div>
              )}

              {activeGame.steamAppId && (
                <div className="pt-3 border-t border-[var(--border-subtle)] flex items-center justify-between gap-2 flex-wrap">
                  <span className="text-xs text-[var(--text-muted)]">
                    {plan.steamLocalconfigSynced
                      ? "Steam Launch Options synced"
                      : "Steam Launch Options not synced"}
                  </span>
                  <div className="flex items-center gap-2">
                    <button
                      onClick={handleCopySteamOpts}
                      className="h-8 px-2.5 rounded-md bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] flex items-center gap-1.5 text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
                    >
                      {copiedOpts ? (
                        <Check className="w-4 h-4 text-[var(--success)]" strokeWidth={1.5} />
                      ) : (
                        <Copy className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
                      )}
                      <span>{copiedOpts ? "Copied" : "Copy Steam options"}</span>
                    </button>
                    <button
                      onClick={handleSyncSteam}
                      disabled={syncingSteam}
                      className="h-8 px-3 rounded-md bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer disabled:opacity-50"
                    >
                      {syncingSteam ? "Syncing" : "Sync to Steam"}
                    </button>
                  </div>
                </div>
              )}
            </div>
          )}

          {/* Environment Checks */}
          <div className="grid grid-cols-2 gap-3">
            <StatusRow
              state={health?.paksExists ? "ok" : "warn"}
              label="Content/Paks"
              detail={health?.paksExists ? "Verified" : "Missing"}
            />
            <StatusRow
              state={!activeGame.usesSig || health?.defaultSigFound ? "ok" : "warn"}
              label="Base .sig file"
              detail={
                activeGame.usesSig
                  ? health?.defaultSigFound
                    ? health.defaultSigName || "Found"
                    : "Not found"
                  : "Not required"
              }
            />
            {activeGame.supportsUe4ss && (
              <StatusRow
                state={health?.ue4ssInstalled ? "ok" : "neutral"}
                label="UE4SS"
                detail={health?.ue4ssInstalled ? "Detected in Win64" : "Optional"}
              />
            )}
            {activeGame.supportsSzModlib && (
              <StatusRow
                state={health?.szModlibInstalled ? "ok" : "neutral"}
                label="SZModLib"
                detail={health?.szModlibInstalled ? "Detected" : "Optional"}
              />
            )}
            {activeGame.usesUtoc && (
              <StatusRow
                state={health?.asiLoaderInstalled ? "ok" : "neutral"}
                label="UTOC / ASI bypass"
                detail={health?.asiLoaderInstalled ? "Detected in Win64" : "Only for UTOC mods"}
              />
            )}
            {activeGame.hasEac && activeGame.definitionId === "dbfz" && (
              <StatusRow
                state={health?.dbfzEacBypassReady ? "ok" : "warn"}
                label="DBFZ EAC binary"
                detail={health?.dbfzEacBypassReady ? "Ready" : "Not prepared"}
              />
            )}
          </div>

          {(activeGame.supportsUe4ss || activeGame.usesUtoc) && (
            <div className="p-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] flex items-center justify-between gap-3 flex-wrap">
              <div className="text-xs text-[var(--text-secondary)]">
                UE4SS / ASI loader tools for{" "}
                <span className="font-mono text-[var(--text-primary)]">Binaries/Win64</span>
              </div>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  disabled={installingUe4ss}
                  onClick={async () => {
                    setInstallingUe4ss(true);
                    try {
                      await onInstallUe4ssArchive();
                    } finally {
                      setInstallingUe4ss(false);
                    }
                  }}
                  className="h-8 px-3 rounded-md bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] flex items-center gap-1.5 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer disabled:opacity-50"
                >
                  {installingUe4ss ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" strokeWidth={1.5} />
                  ) : (
                    <Upload className="w-3.5 h-3.5 text-[var(--text-muted)]" strokeWidth={1.5} />
                  )}
                  <span>{installingUe4ss ? "Installing" : "Install UE4SS / ASI zip"}</span>
                </button>
                <button
                  type="button"
                  onClick={() => openUrl("https://github.com/UE4SS-RE/RE-UE4SS/releases")}
                  className="h-8 px-3 rounded-md bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] flex items-center gap-1.5 text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
                >
                  <ExternalLink className="w-3.5 h-3.5 text-[var(--text-muted)]" strokeWidth={1.5} />
                  <span>Get UE4SS</span>
                </button>
              </div>
            </div>
          )}

          {activeGame.definitionId === "dbfz" && !health?.dbfzEacBypassReady && (
            <div className="p-3 rounded-lg bg-[var(--bg-base)] border border-[var(--warning)]/30 flex items-center justify-between gap-3">
              <div className="text-xs text-[var(--text-secondary)]">
                DBFZ offline modding requires{" "}
                <code className="font-mono text-[var(--text-primary)]">
                  RED-Win64-Shipping-eac-nop-loaded.exe
                </code>
              </div>
              <button
                onClick={handleDbfzEac}
                disabled={patchingEac}
                className="h-8 px-3 rounded-md bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] text-xs font-medium text-[var(--text-primary)] shrink-0 transition-colors duration-150 cursor-pointer disabled:opacity-50"
              >
                {patchingEac ? "Creating" : "Prepare binary"}
              </button>
            </div>
          )}

          {((health && health.warnings.length > 0) || health?.hasCaseConflictModsDir) && (
            <div className="space-y-2">
              {health?.hasCaseConflictModsDir && (
                <div className="flex items-center justify-between gap-3 text-xs text-[var(--warning)] bg-[var(--bg-base)] border border-[var(--warning)]/30 px-3 py-2.5 rounded-lg">
                  <span className="flex items-center gap-2.5">
                    <span className="w-1.5 h-1.5 rounded-full bg-[var(--warning)] shrink-0" />
                    <span>
                      Case-conflicting mods folder detected in <code className="font-mono">Content/Paks</code> (expected <code className="font-mono">~mods</code>)
                    </span>
                  </span>
                  <button
                    type="button"
                    disabled={fixingCasing}
                    onClick={async () => {
                      setFixingCasing(true);
                      try {
                        await onFixPaksModsCasing();
                      } finally {
                        setFixingCasing(false);
                      }
                    }}
                    className="h-7 px-2.5 rounded-md bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] text-xs font-medium text-[var(--text-primary)] shrink-0 transition-colors duration-150 cursor-pointer disabled:opacity-50"
                  >
                    {fixingCasing ? "Fixing" : "Fix ~mods casing"}
                  </button>
                </div>
              )}
              {health?.warnings.map((w, i) => (
                <div
                  key={i}
                  className="flex items-start gap-2.5 text-xs text-[var(--warning)] bg-[var(--bg-base)] border border-[var(--warning)]/25 px-3 py-2.5 rounded-lg"
                >
                  <span className="w-1.5 h-1.5 rounded-full bg-[var(--warning)] shrink-0 mt-1.5" />
                  <span>{w}</span>
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Load Order Snapshot */}
        <div className="lg:col-span-2 rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 flex flex-col justify-between gap-4">
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-medium text-[var(--text-primary)]">
                Load order
              </h3>
              <button
                onClick={() => onNavigate("mods")}
                className="text-xs font-medium text-[var(--accent-text)] hover:underline cursor-pointer"
              >
                Manage all
              </button>
            </div>

            {mods.length === 0 ? (
              <div className="py-10 px-4 text-center space-y-2 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)]">
                <div className="text-sm font-medium text-[var(--text-primary)]">
                  No mods installed
                </div>
                <p className="text-xs text-[var(--text-muted)]">
                  Browse GameBanana by character or type, or drop an archive onto this window.
                </p>
              </div>
            ) : (
              <div className="divide-y divide-[var(--border-subtle)] rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] overflow-hidden">
                {mods.slice(0, 7).map((m) => (
                  <div
                    key={m.id}
                    className="h-11 px-3 flex items-center justify-between gap-3"
                  >
                    <div className="flex items-center gap-2.5 min-w-0">
                      <span className="text-xs font-mono tabular-nums text-[var(--text-muted)] w-6 shrink-0">
                        #{formatSlotIndex(m.priority)}
                      </span>
                      <span
                        className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                          m.enabled ? "bg-[var(--accent-indicator)]" : "bg-[var(--border-strong)]"
                        }`}
                      />
                      <div className="min-w-0">
                        <div className="text-xs font-medium text-[var(--text-primary)] truncate">
                          {m.name}
                        </div>
                        <div className="text-xs text-[var(--text-muted)] truncate">
                          {m.category || `${m.paks.length} pak`}
                        </div>
                      </div>
                    </div>
                    <span className="text-xs font-mono tabular-nums text-[var(--text-muted)] shrink-0">
                      {formatBytes(m.sizeBytes)}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </div>

          <button
            onClick={() => onNavigate("browse")}
            className="w-full h-9 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] flex items-center justify-center gap-2 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
          >
            <Store className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
            <span>Browse GameBanana</span>
          </button>
        </div>
      </div>

      {/* Collapsible Diagnostics & Logs */}
      <div className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] overflow-hidden">
        <div className="px-5 py-3.5 flex items-center justify-between gap-3 flex-wrap">
          <button
            type="button"
            onClick={() => setShowDiagnostics((v) => !v)}
            className="flex items-center gap-2 text-sm font-medium text-[var(--text-primary)] cursor-pointer"
          >
            <Terminal className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
            <span>Diagnostics &amp; logs</span>
            {showDiagnostics ? (
              <ChevronDown className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
            ) : (
              <ChevronRight className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
            )}
          </button>

          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={loadingLog}
              onClick={async () => {
                setShowDiagnostics(true);
                await handleLoadLaunchLog();
              }}
              className="h-8 px-3 rounded-lg bg-[var(--bg-base)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] flex items-center gap-1.5 text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] disabled:opacity-50 transition-colors duration-150 cursor-pointer"
            >
              {loadingLog && (
                <Loader2 className="w-3.5 h-3.5 animate-spin" strokeWidth={1.5} />
              )}
              <span>Load Proton launch log</span>
            </button>
            <button
              type="button"
              onClick={handleCopyDiagnostics}
              className="h-8 px-3 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] flex items-center gap-1.5 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
            >
              {copiedDiag ? (
                <Check className="w-3.5 h-3.5 text-[var(--success)]" strokeWidth={1.5} />
              ) : (
                <Copy className="w-3.5 h-3.5 text-[var(--text-muted)]" strokeWidth={1.5} />
              )}
              <span>{copiedDiag ? "Copied" : "Copy diagnostics"}</span>
            </button>
          </div>
        </div>

        {showDiagnostics && (
          <div className="px-5 pb-5 pt-4 border-t border-[var(--border-subtle)] grid grid-cols-1 lg:grid-cols-2 gap-4">
            <div className="space-y-2">
              <div className="text-xs font-medium text-[var(--text-secondary)]">
                Last build logs ({lastDeployLogs.length})
              </div>
              <pre className="p-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-[11px] font-mono text-[var(--text-secondary)] max-h-56 overflow-y-auto whitespace-pre-wrap break-all leading-relaxed">
                {lastDeployLogs.length > 0
                  ? lastDeployLogs.join("\n")
                  : "Run Build to record deploy logs for this session."}
              </pre>
            </div>
            <div className="space-y-2">
              <div className="text-xs font-medium text-[var(--text-secondary)]">
                Last Proton launch log
              </div>
              <pre className="p-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-[11px] font-mono text-[var(--text-secondary)] max-h-56 overflow-y-auto whitespace-pre-wrap break-all leading-relaxed">
                {launchLog === null
                  ? 'Click "Load Proton launch log" to inspect the latest Proton output.'
                  : launchLog || "No Proton launch log recorded yet."}
              </pre>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};

const StatusRow: React.FC<{
  state: "ok" | "warn" | "neutral";
  label: string;
  detail: string;
}> = ({ state, label, detail }) => (
  <div className="p-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] flex items-start gap-2.5">
    <span
      className={`w-1.5 h-1.5 rounded-full shrink-0 mt-1.5 ${
        state === "ok"
          ? "bg-[var(--success)]"
          : state === "warn"
            ? "bg-[var(--warning)]"
            : "bg-[var(--border-strong)]"
      }`}
    />
    <div className="min-w-0">
      <div className="text-xs font-medium text-[var(--text-primary)]">{label}</div>
      <div className="text-xs text-[var(--text-muted)] truncate mt-0.5 font-mono">{detail}</div>
    </div>
  </div>
);
