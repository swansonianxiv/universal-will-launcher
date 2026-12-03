import React, { useState } from "react";
import {
  FolderOpen,
  RefreshCw,
  CheckCircle2,
  AlertTriangle,
  ShieldAlert,
  Copy,
  Check,
  Package,
  Layers,
  HardDrive,
  Sparkles,
  Wrench,
  Store,
  Plus,
} from "lucide-react";
import type {
  GameHealthStatus,
  InstalledGame,
  ModConflict,
  ModItem,
  ModProfile,
  NavTab,
} from "../../types";
import { formatBytes } from "../../lib/themes";

interface DashboardViewProps {
  activeGame: InstalledGame | null;
  health: GameHealthStatus | null;
  mods: ModItem[];
  conflicts: ModConflict[];
  profiles: ModProfile[];
  activeProfileId: string | null;
  onOpenGameSelector: () => void;
  onOpenPath: (path: string) => void;
  onRescan: () => void;
  onPrepareDbfzEac: () => Promise<void>;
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
  onOpenGameSelector,
  onOpenPath,
  onRescan,
  onPrepareDbfzEac,
  onNavigate,
  onImportMod,
}) => {
  const [copiedHint, setCopiedHint] = useState(false);
  const [patchingEac, setPatchingEac] = useState(false);

  if (!activeGame) {
    return (
      <div className="h-full flex items-center justify-center p-8">
        <div className="max-w-lg w-full rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-8 text-center space-y-5">
          <div className="w-16 h-16 mx-auto rounded-2xl bg-[var(--accent-soft)] text-[var(--accent-primary)] flex items-center justify-center">
            <Sparkles className="w-8 h-8" />
          </div>
          <div>
            <h2 className="text-xl font-bold text-[var(--text-primary)]">
              Welcome to Unverum Linux
            </h2>
            <p className="text-sm text-[var(--text-secondary)] mt-2 leading-relaxed">
              No supported Steam Unreal Engine games were automatically found in your default Steam libraries yet. You can rescan or point directly to any game directory (Steam, Heroic, Lutris, or custom).
            </p>
          </div>
          <div className="flex items-center justify-center gap-3 pt-1">
            <button
              onClick={onRescan}
              className="flex items-center gap-2 px-4 py-2.5 rounded-xl bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] text-xs font-semibold text-[var(--text-primary)] cursor-pointer"
            >
              <RefreshCw className="w-4 h-4 text-[var(--accent-primary)]" />
              <span>Rescan Steam</span>
            </button>
            <button
              onClick={onOpenGameSelector}
              className="flex items-center gap-2 px-5 py-2.5 rounded-xl bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-bold text-white shadow-[0_4px_16px_var(--accent-glow)] cursor-pointer"
            >
              <Plus className="w-4 h-4" />
              <span>Add Game Directory</span>
            </button>
          </div>
        </div>
      </div>
    );
  }

  const enabledMods = mods.filter((m) => m.enabled);
  const totalBytes = mods.reduce((acc, m) => acc + m.sizeBytes, 0);
  const activeProfile = profiles.find((p) => p.id === activeProfileId);

  const handleCopyHint = async () => {
    if (!activeGame.protonLaunchHint) return;
    try {
      await navigator.clipboard.writeText(activeGame.protonLaunchHint);
      setCopiedHint(true);
      setTimeout(() => setCopiedHint(false), 2000);
    } catch {
      // ignore clipboard failure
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

  return (
    <div className="p-6 space-y-6 max-w-6xl mx-auto">
      {/* Hero Banner */}
      <div className="rounded-2xl bg-gradient-to-br from-[var(--bg-surface)] via-[var(--bg-surface)] to-[var(--accent-soft)] border border-[var(--border-subtle)] p-6">
        <div className="flex flex-col md:flex-row md:items-center justify-between gap-4">
          <div className="min-w-0 space-y-1.5">
            <div className="flex items-center gap-2 flex-wrap">
              <span className="text-[11px] font-bold px-2 py-0.5 rounded-md bg-[var(--accent-primary)]/20 text-[var(--accent-primary)] border border-[var(--accent-primary)]/30">
                {activeGame.engine}
              </span>
              <span className="text-[11px] font-semibold px-2 py-0.5 rounded-md bg-[var(--bg-elevated)] text-[var(--text-secondary)]">
                {activeGame.source === "steam"
                  ? `Steam App ${activeGame.steamAppId ?? ""}`
                  : "Custom Directory"}
              </span>
              {activeGame.gamebananaId && (
                <span className="text-[11px] font-semibold px-2 py-0.5 rounded-md bg-[var(--bg-elevated)] text-[var(--text-secondary)]">
                  GameBanana #{activeGame.gamebananaId}
                </span>
              )}
            </div>
            <h2 className="text-2xl font-extrabold text-[var(--text-primary)] tracking-tight">
              {activeGame.name}
            </h2>
            <p className="text-xs font-mono text-[var(--text-muted)] truncate">
              {activeGame.installDir}
            </p>
          </div>

          <div className="flex items-center gap-2 flex-wrap shrink-0">
            <button
              onClick={() => onOpenPath(activeGame.installDir)}
              className="flex items-center gap-1.5 px-3 py-2 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] text-xs font-medium text-[var(--text-primary)] cursor-pointer"
            >
              <FolderOpen className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
              <span>Game Folder</span>
            </button>
            <button
              onClick={() => onOpenPath(activeGame.modsDeployDir)}
              className="flex items-center gap-1.5 px-3 py-2 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] text-xs font-medium text-[var(--text-primary)] cursor-pointer"
            >
              <FolderOpen className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
              <span>~mods Folder</span>
            </button>
            <button
              onClick={onImportMod}
              className="flex items-center gap-1.5 px-3 py-2 rounded-lg bg-[var(--accent-soft)] hover:bg-[var(--accent-primary)]/25 border border-[var(--accent-primary)]/30 text-xs font-semibold text-[var(--accent-primary)] cursor-pointer"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>Import Mod</span>
            </button>
          </div>
        </div>

        {/* Stat Strip */}
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-3 mt-5">
          <div
            onClick={() => onNavigate("mods")}
            className="p-3.5 rounded-xl bg-[var(--bg-base)]/70 border border-[var(--border-subtle)] hover:border-[var(--accent-primary)]/40 transition-colors cursor-pointer"
          >
            <div className="flex items-center justify-between text-[var(--text-muted)] text-xs">
              <span>Active Mods</span>
              <Package className="w-4 h-4 text-[var(--accent-primary)]" />
            </div>
            <div className="text-xl font-bold text-[var(--text-primary)] mt-1">
              {enabledMods.length}
              <span className="text-xs font-normal text-[var(--text-muted)]">
                {" "}
                / {mods.length} installed
              </span>
            </div>
          </div>

          <div
            onClick={() => onNavigate("profiles")}
            className="p-3.5 rounded-xl bg-[var(--bg-base)]/70 border border-[var(--border-subtle)] hover:border-[var(--accent-primary)]/40 transition-colors cursor-pointer"
          >
            <div className="flex items-center justify-between text-[var(--text-muted)] text-xs">
              <span>Active Profile</span>
              <Layers className="w-4 h-4 text-[var(--accent-primary)]" />
            </div>
            <div className="text-base font-bold text-[var(--text-primary)] mt-1.5 truncate">
              {activeProfile?.name ?? "Default"}
            </div>
          </div>

          <div className="p-3.5 rounded-xl bg-[var(--bg-base)]/70 border border-[var(--border-subtle)]">
            <div className="flex items-center justify-between text-[var(--text-muted)] text-xs">
              <span>Deployed PAKs</span>
              <HardDrive className="w-4 h-4 text-[var(--accent-primary)]" />
            </div>
            <div className="text-xl font-bold text-[var(--text-primary)] mt-1">
              {health?.deployedModCount ?? 0}
              <span className="text-xs font-normal text-[var(--text-muted)]">
                {" "}
                ({formatBytes(totalBytes)})
              </span>
            </div>
          </div>

          <div
            onClick={() => onNavigate("mods")}
            className="p-3.5 rounded-xl bg-[var(--bg-base)]/70 border border-[var(--border-subtle)] hover:border-[var(--border-strong)] transition-colors cursor-pointer"
          >
            <div className="flex items-center justify-between text-[var(--text-muted)] text-xs">
              <span>Conflicts</span>
              {conflicts.length > 0 ? (
                <AlertTriangle className="w-4 h-4 text-[var(--warning)]" />
              ) : (
                <CheckCircle2 className="w-4 h-4 text-[var(--success)]" />
              )}
            </div>
            <div className="text-xl font-bold text-[var(--text-primary)] mt-1">
              {conflicts.length === 0 ? (
                <span className="text-emerald-400">Clean</span>
              ) : (
                <span className="text-amber-400">{conflicts.length}</span>
              )}
            </div>
          </div>
        </div>
      </div>

      {/* Main 2-column grid */}
      <div className="grid grid-cols-1 lg:grid-cols-5 gap-6">
        {/* Linux Readiness & Launch Helpers */}
        <div className="lg:col-span-3 rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 space-y-4">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Wrench className="w-4 h-4 text-[var(--accent-primary)]" />
              <h3 className="text-sm font-bold text-[var(--text-primary)]">
                Linux Readiness & Launch Helpers
              </h3>
            </div>
            <span className="text-[11px] text-emerald-400 font-medium">
              Native Linux • No Protontricks / .NET
            </span>
          </div>

          {/* Health Pills */}
          <div className="grid grid-cols-2 gap-2.5">
            <StatusTile
              ok={Boolean(health?.paksExists)}
              label="Content/Paks"
              detail={health?.paksExists ? "Verified" : "Missing"}
            />
            <StatusTile
              ok={!activeGame.usesSig || Boolean(health?.defaultSigFound)}
              label="Base .sig Auto-Copy"
              detail={
                activeGame.usesSig
                  ? health?.defaultSigFound
                    ? health.defaultSigName || "Found"
                    : "Not found"
                  : "Not required"
              }
            />
            {activeGame.supportsUe4ss && (
              <StatusTile
                ok={Boolean(health?.ue4ssInstalled)}
                neutral={!health?.ue4ssInstalled}
                label="UE4SS Loader"
                detail={health?.ue4ssInstalled ? "Installed in Win64" : "Optional (Not installed)"}
              />
            )}
            {activeGame.supportsSzModlib && (
              <StatusTile
                ok={Boolean(health?.szModlibInstalled)}
                neutral={!health?.szModlibInstalled}
                label="SZModLib / ZeroSpark"
                detail={health?.szModlibInstalled ? "Detected" : "Optional (Install via Browse)"}
              />
            )}
            {activeGame.usesUtoc && (
              <StatusTile
                ok={Boolean(health?.asiLoaderInstalled)}
                neutral={!health?.asiLoaderInstalled}
                label="UTOC / ASI Bypass"
                detail={health?.asiLoaderInstalled ? "DLL/plugins present" : "Only needed for UTOC mods"}
              />
            )}
            {activeGame.hasEac && activeGame.definitionId === "dbfz" && (
              <StatusTile
                ok={Boolean(health?.dbfzEacBypassReady)}
                label="DBFZ EAC Offline Binary"
                detail={health?.dbfzEacBypassReady ? "Ready" : "Needs 1-click setup"}
              />
            )}
          </div>

          {/* DBFZ EAC helper button */}
          {activeGame.definitionId === "dbfz" && !health?.dbfzEacBypassReady && (
            <div className="p-3.5 rounded-xl bg-amber-500/10 border border-amber-500/30 flex items-center justify-between gap-3">
              <div className="flex items-start gap-2.5">
                <ShieldAlert className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />
                <div className="text-xs text-amber-200">
                  DBFZ requires <code className="font-mono">RED-Win64-Shipping-eac-nop-loaded.exe</code> for offline modded play.
                </div>
              </div>
              <button
                onClick={handleDbfzEac}
                disabled={patchingEac}
                className="px-3 py-1.5 rounded-lg bg-amber-500 hover:bg-amber-400 text-xs font-bold text-slate-950 shrink-0 cursor-pointer disabled:opacity-50"
              >
                {patchingEac ? "Creating..." : "Prepare EAC Bypass"}
              </button>
            </div>
          )}

          {/* Proton Steam Launch Options Hint */}
          {activeGame.protonLaunchHint && (
            <div className="p-3.5 rounded-xl bg-[var(--bg-base)] border border-[var(--border-subtle)] space-y-2">
              <div className="flex items-center justify-between gap-2">
                <span className="text-[11px] font-bold uppercase tracking-wider text-[var(--text-muted)]">
                  Recommended Steam Launch Options (Proton)
                </span>
                <button
                  onClick={handleCopyHint}
                  className="flex items-center gap-1 text-[11px] font-semibold text-[var(--accent-primary)] hover:underline cursor-pointer"
                >
                  {copiedHint ? (
                    <>
                      <Check className="w-3 h-3" /> Copied
                    </>
                  ) : (
                    <>
                      <Copy className="w-3 h-3" /> Copy
                    </>
                  )}
                </button>
              </div>
              <code className="block text-xs font-mono text-sky-300 bg-[var(--bg-sidebar)] px-3 py-2 rounded-lg border border-[var(--border-subtle)] break-all">
                {activeGame.protonLaunchHint}
              </code>
            </div>
          )}

          {activeGame.notes && (
            <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
              {activeGame.notes}
            </p>
          )}

          {health && health.warnings.length > 0 && (
            <div className="space-y-1.5">
              {health.warnings.map((w, i) => (
                <div
                  key={i}
                  className="flex items-start gap-2 text-xs text-amber-300 bg-amber-500/10 border border-amber-500/20 px-3 py-2 rounded-lg"
                >
                  <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
                  <span>{w}</span>
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Quick Actions & Recent Mods */}
        <div className="lg:col-span-2 rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 flex flex-col justify-between gap-4">
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-bold text-[var(--text-primary)]">
                Recent Mods
              </h3>
              <button
                onClick={() => onNavigate("mods")}
                className="text-xs font-medium text-[var(--accent-primary)] hover:underline cursor-pointer"
              >
                Manage All
              </button>
            </div>

            {mods.length === 0 ? (
              <div className="py-8 text-center space-y-2.5 rounded-xl bg-[var(--bg-base)]/50 border border-dashed border-[var(--border-strong)]">
                <Package className="w-8 h-8 mx-auto text-[var(--text-muted)] opacity-60" />
                <div className="text-xs font-semibold text-[var(--text-primary)]">
                  No mods installed for {activeGame.shortName}
                </div>
                <p className="text-[11px] text-[var(--text-muted)] px-4">
                  Browse GameBanana directly inside Unverum Linux or drop any .zip / .7z / .rar / .pak archive here.
                </p>
              </div>
            ) : (
              <div className="space-y-2">
                {mods.slice(0, 5).map((m) => (
                  <div
                    key={m.id}
                    className="p-2.5 rounded-xl bg-[var(--bg-base)]/70 border border-[var(--border-subtle)] flex items-center justify-between gap-2.5"
                  >
                    <div className="flex items-center gap-2.5 min-w-0">
                      <span
                        className={`w-2 h-2 rounded-full shrink-0 ${
                          m.enabled ? "bg-[var(--accent-primary)] shadow-[0_0_8px_var(--accent-primary)]" : "bg-[var(--text-muted)]/40"
                        }`}
                      />
                      <div className="min-w-0">
                        <div className="text-xs font-semibold text-[var(--text-primary)] truncate">
                          {m.name}
                        </div>
                        <div className="text-[10px] text-[var(--text-muted)] truncate">
                          {m.paks.length} pak(s) • {formatBytes(m.sizeBytes)}
                        </div>
                      </div>
                    </div>
                    <span className="text-[10px] font-semibold px-1.5 py-0.5 rounded bg-[var(--bg-elevated)] text-[var(--text-secondary)] shrink-0">
                      {m.enabled ? "ON" : "OFF"}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </div>

          <button
            onClick={() => onNavigate("browse")}
            className="w-full flex items-center justify-center gap-2 py-2.5 rounded-xl bg-[var(--accent-soft)] hover:bg-[var(--accent-primary)]/25 border border-[var(--accent-primary)]/30 text-xs font-bold text-[var(--accent-primary)] transition-colors cursor-pointer"
          >
            <Store className="w-4 h-4" />
            <span>Browse GameBanana Mods</span>
          </button>
        </div>
      </div>
    </div>
  );
};

const StatusTile: React.FC<{
  ok: boolean;
  neutral?: boolean;
  label: string;
  detail: string;
}> = ({ ok, neutral, label, detail }) => (
  <div className="p-3 rounded-xl bg-[var(--bg-base)]/70 border border-[var(--border-subtle)] flex items-start gap-2.5">
    {ok ? (
      <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
    ) : neutral ? (
      <div className="w-4 h-4 rounded-full border-2 border-[var(--text-muted)]/40 shrink-0 mt-0.5" />
    ) : (
      <AlertTriangle className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />
    )}
    <div className="min-w-0">
      <div className="text-xs font-semibold text-[var(--text-primary)]">{label}</div>
      <div className="text-[11px] text-[var(--text-muted)] truncate mt-0.5">{detail}</div>
    </div>
  </div>
);
