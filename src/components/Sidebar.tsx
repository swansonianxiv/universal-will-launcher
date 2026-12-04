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
    meta?: React.ReactNode,
  ) => {
    const active = activeTab === tab;
    return (
      <button
        key={tab}
        onClick={() => onSelectTab(tab)}
        className={`relative w-full h-9 px-3 rounded-lg flex items-center justify-between gap-2 text-sm font-medium transition-colors duration-150 cursor-pointer ${
          active
            ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-[inset_0_1px_0_rgba(255,255,255,0.06)]"
            : "text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-surface)]"
        }`}
      >
        {active && (
          <span
            aria-hidden="true"
            className="absolute left-0 top-2 bottom-2 w-0.5 rounded-r bg-[var(--accent-indicator)]"
          />
        )}
        <span className="flex items-center gap-2.5 min-w-0">
          <span
            className={`w-4 h-4 flex items-center justify-center shrink-0 ${
              active ? "text-[var(--text-primary)]" : "text-[var(--text-muted)]"
            }`}
          >
            {icon}
          </span>
          <span className="truncate">{label}</span>
        </span>
        {meta}
      </button>
    );
  };

  return (
    <aside className="w-64 shrink-0 h-full bg-[var(--bg-sidebar)] border-r border-[var(--border-subtle)] flex flex-col select-none">
      {/* Brand */}
      <div className="h-14 px-4 flex items-center gap-2.5 border-b border-[var(--border-subtle)]">
        <div
          aria-hidden="true"
          className="w-6 h-6 rounded-md bg-[var(--accent-primary)] flex items-center justify-center shrink-0"
        >
          <span className="text-white font-semibold text-[11px] leading-none">UW</span>
        </div>
        <div className="flex items-baseline gap-2 min-w-0">
          <span className="text-[14px] font-medium text-[var(--text-primary)] truncate">
            Universal Will
          </span>
          <span className="text-[11px] font-mono text-[var(--text-muted)] shrink-0">v0.1.1</span>
        </div>
      </div>

      {/* Active Game Switcher */}
      <div className="p-4 pb-2">
        <button
          onClick={onOpenGameSelector}
          className="w-full text-left p-3 rounded-xl bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] transition-colors duration-150 cursor-pointer"
        >
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2.5 min-w-0">
              <Gamepad2 className="w-4 h-4 text-[var(--text-muted)] shrink-0" strokeWidth={1.5} />
              <div className="min-w-0">
                <div className="text-sm font-medium text-[var(--text-primary)] truncate">
                  {activeGame ? activeGame.shortName : "Select a game"}
                </div>
                <div className="flex items-center gap-2 mt-0.5 text-xs text-[var(--text-muted)]">
                  {activeGame ? (
                    <>
                      <span className="font-mono">{activeGame.engine}</span>
                      <span>·</span>
                      <span className="truncate">
                        {activeGame.source === "steam" ? "Steam" : "Custom"}
                      </span>
                    </>
                  ) : (
                    <span>Scan Steam or add folder</span>
                  )}
                </div>
              </div>
            </div>
            <ChevronDown className="w-4 h-4 text-[var(--text-muted)] shrink-0" strokeWidth={1.5} />
          </div>
          {gamesCount > 1 && (
            <div className="mt-2 pt-2 border-t border-[var(--border-subtle)] flex items-center justify-between text-xs text-[var(--text-muted)] tabular-nums">
              <span>{gamesCount} detected</span>
              <span className="text-[var(--accent-text)]">Switch</span>
            </div>
          )}
        </button>
      </div>

      {/* Navigation */}
      <nav className="flex-1 overflow-y-auto px-4 pb-4">
        <div className="mt-4">
          <div className="px-3 mb-2 text-xs font-medium text-[var(--text-muted)]">
            General
          </div>
          <div className="space-y-1">
            {navBtn(
              "dashboard",
              "Dashboard",
              <LayoutDashboard className="w-4 h-4" strokeWidth={1.5} />,
            )}
            {navBtn(
              "downloads",
              "Downloads",
              <Download className="w-4 h-4" strokeWidth={1.5} />,
              activeDownloadCount > 0 ? (
                <span className="flex items-center gap-1.5 text-xs font-mono tabular-nums text-[var(--accent-text)]">
                  <span className="w-1.5 h-1.5 rounded-full bg-[var(--accent-indicator)]" />
                  {activeDownloadCount}
                </span>
              ) : undefined,
            )}
          </div>
        </div>

        <div className="mt-6">
          <div className="px-3 mb-2 text-xs font-medium text-[var(--text-muted)]">
            Mods
          </div>
          <div className="space-y-1">
            {navBtn(
              "mods",
              "My mods",
              <Package className="w-4 h-4" strokeWidth={1.5} />,
              <span className="flex items-center gap-2 text-xs font-mono tabular-nums text-[var(--text-muted)]">
                {conflictCount > 0 && (
                  <span
                    title={`${conflictCount} conflict(s)`}
                    className="w-1.5 h-1.5 rounded-full bg-[var(--warning)]"
                  />
                )}
                <span>
                  {enabledModCount}/{totalModCount}
                </span>
              </span>,
            )}
            {navBtn(
              "browse",
              "Browse mods",
              <Store className="w-4 h-4" strokeWidth={1.5} />,
            )}
            {navBtn(
              "profiles",
              "Profiles",
              <Layers className="w-4 h-4" strokeWidth={1.5} />,
            )}
          </div>
        </div>

        <div className="mt-6">
          <div className="px-3 mb-2 text-xs font-medium text-[var(--text-muted)]">
            System
          </div>
          <div className="space-y-1">
            {navBtn(
              "settings",
              "Settings",
              <Settings className="w-4 h-4" strokeWidth={1.5} />,
            )}
          </div>
        </div>
      </nav>

      {/* Protocol Status Footer */}
      <div className="p-4 border-t border-[var(--border-subtle)]">
        {protocolStatus?.registered ? (
          <div className="h-8 px-3 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs text-[var(--text-secondary)]">
            <span className="w-1.5 h-1.5 rounded-full bg-[var(--accent-indicator)] shrink-0" />
            <span className="font-mono truncate">unverum:// ready</span>
          </div>
        ) : (
          <button
            onClick={onRegisterProtocol}
            className="w-full h-8 px-3 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
          >
            <Link2 className="w-4 h-4 text-[var(--text-muted)] shrink-0" strokeWidth={1.5} />
            <span className="truncate">Enable 1-click links</span>
          </button>
        )}
      </div>
    </aside>
  );
};
