import React from "react";
import {
  LayoutDashboard,
  Package,
  Store,
  Layers,
  Download,
  Settings,
  Gamepad2,
  ChevronDown,
  Link2,
  CheckCircle2,
  AlertTriangle,
} from "lucide-react";
import type { InstalledGame, NavTab, ProtocolStatus } from "../types";

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  activeGame: InstalledGame | null;
  gamesCount: number;
  onOpenGameSelector: () => void;
  enabledModCount: number;
  totalModCount: number;
  conflictCount: number;
  activeDownloadCount: number;
  protocolStatus: ProtocolStatus | null;
  onRegisterProtocol: () => void;
}

export const Sidebar: React.FC<SidebarProps> = ({
  activeTab,
  onSelectTab,
  activeGame,
  gamesCount,
  onOpenGameSelector,
  enabledModCount,
  totalModCount,
  conflictCount,
  activeDownloadCount,
  protocolStatus,
  onRegisterProtocol,
}) => {
  const navBtn = (
    tab: NavTab,
    label: string,
    icon: React.ReactNode,
    badge?: React.ReactNode,
  ) => {
    const active = activeTab === tab;
    return (
      <button
        key={tab}
        onClick={() => onSelectTab(tab)}
        className={`w-full flex items-center justify-between gap-2.5 px-3 py-2 rounded-lg text-sm font-medium transition-all cursor-pointer ${
          active
            ? "bg-[var(--accent-soft)] text-[var(--accent-primary)] border border-[var(--accent-primary)]/30 shadow-[0_0_16px_-6px_var(--accent-glow)]"
            : "text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)]/60 border border-transparent"
        }`}
      >
        <span className="flex items-center gap-2.5 truncate">
          {icon}
          <span className="truncate">{label}</span>
        </span>
        {badge}
      </button>
    );
  };

  return (
    <aside className="w-64 shrink-0 h-full bg-[var(--bg-sidebar)] border-r border-[var(--border-subtle)] flex flex-col select-none">
      {/* Brand Header */}
      <div className="px-4 pt-4 pb-3 flex items-center gap-3">
        <div className="w-9 h-9 rounded-xl bg-gradient-to-br from-[var(--accent-primary)] to-blue-700 flex items-center justify-center shadow-[0_4px_14px_var(--accent-glow)] shrink-0">
          <span className="text-white font-black text-lg tracking-tight">U</span>
        </div>
        <div className="min-w-0">
          <div className="text-sm font-bold tracking-tight text-[var(--text-primary)] leading-tight truncate">
            Unverum Linux
          </div>
          <div className="text-[11px] text-[var(--text-muted)] font-medium">
            UE4 / UE5 Mod Manager
          </div>
        </div>
      </div>

      {/* Active Game Switcher */}
      <div className="px-3 pb-3">
        <button
          onClick={onOpenGameSelector}
          className="w-full text-left p-2.5 rounded-xl bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] hover:border-[var(--border-strong)] transition-all cursor-pointer group"
        >
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2.5 min-w-0">
              <div className="w-8 h-8 rounded-lg bg-[var(--accent-soft)] text-[var(--accent-primary)] flex items-center justify-center shrink-0">
                <Gamepad2 className="w-4 h-4" />
              </div>
              <div className="min-w-0">
                <div className="text-xs font-semibold text-[var(--text-primary)] truncate">
                  {activeGame ? activeGame.shortName : "No Game Selected"}
                </div>
                <div className="flex items-center gap-1.5 mt-0.5">
                  {activeGame ? (
                    <>
                      <span className="text-[10px] font-semibold px-1.5 py-0.2 rounded bg-[var(--bg-elevated)] text-[var(--accent-primary)]">
                        {activeGame.engine}
                      </span>
                      <span className="text-[10px] text-[var(--text-muted)] truncate">
                        {activeGame.source === "steam" ? "Steam" : "Custom"}
                      </span>
                    </>
                  ) : (
                    <span className="text-[10px] text-[var(--text-muted)]">
                      Click to scan or add
                    </span>
                  )}
                </div>
              </div>
            </div>
            <ChevronDown className="w-4 h-4 text-[var(--text-muted)] group-hover:text-[var(--text-primary)] shrink-0" />
          </div>
          {gamesCount > 1 && (
            <div className="mt-2 pt-1.5 border-t border-[var(--border-subtle)]/70 flex items-center justify-between text-[10px] text-[var(--text-muted)]">
              <span>{gamesCount} games detected</span>
              <span className="text-[var(--accent-primary)] font-medium">Switch</span>
            </div>
          )}
        </button>
      </div>

      {/* Navigation Sections */}
      <nav className="flex-1 overflow-y-auto px-3 space-y-5 py-1">
        <div>
          <div className="px-2.5 mb-1.5 text-[10px] font-bold uppercase tracking-wider text-[var(--text-muted)]">
            General
          </div>
          <div className="space-y-1">
            {navBtn("dashboard", "Dashboard", <LayoutDashboard className="w-4 h-4" />)}
            {navBtn(
              "downloads",
              "Downloads",
              <Download className="w-4 h-4" />,
              activeDownloadCount > 0 ? (
                <span className="px-1.5 py-0.5 text-[10px] font-bold rounded-full bg-[var(--accent-primary)] text-white animate-pulse">
                  {activeDownloadCount}
                </span>
              ) : undefined,
            )}
          </div>
        </div>

        <div>
          <div className="px-2.5 mb-1.5 text-[10px] font-bold uppercase tracking-wider text-[var(--text-muted)]">
            Mods
          </div>
          <div className="space-y-1">
            {navBtn(
              "mods",
              "My Mods",
              <Package className="w-4 h-4" />,
              <div className="flex items-center gap-1">
                {conflictCount > 0 && (
                  <span
                    title={`${conflictCount} conflict(s)`}
                    className="flex items-center text-[var(--warning)]"
                  >
                    <AlertTriangle className="w-3.5 h-3.5" />
                  </span>
                )}
                <span className="text-[11px] font-semibold px-1.5 py-0.5 rounded-md bg-[var(--bg-elevated)] text-[var(--text-secondary)]">
                  {enabledModCount}/{totalModCount}
                </span>
              </div>,
            )}
            {navBtn("browse", "Browse Mods", <Store className="w-4 h-4" />)}
            {navBtn("profiles", "Profiles", <Layers className="w-4 h-4" />)}
          </div>
        </div>

        <div>
          <div className="px-2.5 mb-1.5 text-[10px] font-bold uppercase tracking-wider text-[var(--text-muted)]">
            System
          </div>
          <div className="space-y-1">
            {navBtn("settings", "Settings", <Settings className="w-4 h-4" />)}
          </div>
        </div>
      </nav>

      {/* Bottom 1-Click Handler Pill */}
      <div className="p-3 border-t border-[var(--border-subtle)]">
        {protocolStatus?.registered ? (
          <div className="flex items-center gap-2 px-2.5 py-2 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-subtle)] text-xs text-[var(--text-secondary)]">
            <CheckCircle2 className="w-3.5 h-3.5 text-[var(--success)] shrink-0" />
            <span className="truncate">unverum:// 1-Click Ready</span>
          </div>
        ) : (
          <button
            onClick={onRegisterProtocol}
            className="w-full flex items-center justify-center gap-2 px-2.5 py-2 rounded-lg bg-[var(--accent-soft)] hover:bg-[var(--accent-primary)]/20 border border-[var(--accent-primary)]/30 text-xs font-medium text-[var(--accent-primary)] transition-colors cursor-pointer"
          >
            <Link2 className="w-3.5 h-3.5" />
            <span>Enable 1-Click Links</span>
          </button>
        )}
      </div>
    </aside>
  );
};
