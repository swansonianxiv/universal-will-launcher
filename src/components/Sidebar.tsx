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
} from "lucide-react";
import type { NavTab } from "../types";
import { useApp } from "../lib/AppContext";
import { Tooltip } from "./Tooltip";

export const Sidebar: React.FC = () => {
  const {
    appVersion,
    activeTab,
    setActiveTab: onSelectTab,
    activeGame,
    games,
    setGameSelectorOpen,
    enabledModCount,
    activeGameMods,
    conflicts,
    activeDownloadCount,
  } = useApp();
  const gamesCount = games.length;
  const totalModCount = activeGameMods.length;
  const conflictCount = conflicts.length;
  const onOpenGameSelector = () => setGameSelectorOpen(true);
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
        data-press="subtle"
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
          className="w-6 h-6 rounded-md bg-[var(--bg-base)] border border-[var(--border-strong)] flex items-center justify-center shrink-0"
        >
          <svg
            viewBox="112 136 288 276"
            className="w-4 h-4 text-white"
            fill="currentColor"
          >
            <path d="M128 150.5 L159 172 L159 268.5 C159 322 202 365.5 256 365.5 C310 365.5 353 322 353 268.5 L353 172 L384 150.5 L384 268.5 C384 339 326.5 396.5 256 396.5 C185.5 396.5 128 339 128 268.5 Z" />
            <path d="M178 218 L208 239 L208 264.5 C208 282 215 291 219 294.5 L256 264.5 L293 294.5 C297 291 304 282 304 264.5 L304 239 L334 218 L334 266 C334 301 314 323 291 332.5 L256 304.5 L221 332.5 C198 323 178 301 178 266 Z" />
          </svg>
        </div>
        <div className="flex items-baseline gap-2 min-w-0">
          <span className="text-[14px] font-medium text-[var(--text-primary)] truncate">
            Universal Will
          </span>
          {appVersion && (
            <span className="text-[11px] font-mono text-[var(--text-muted)] shrink-0">
              v{appVersion}
            </span>
          )}
        </div>
      </div>

      {/* Active Game Switcher */}
      <div className="p-4 pb-2">
        <button
          data-press="subtle"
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
                  <Tooltip content={`${conflictCount} pak conflict${conflictCount === 1 ? "" : "s"}`} side="top">
                    <span className="w-1.5 h-1.5 rounded-full bg-[var(--warning)]" />
                  </Tooltip>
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
    </aside>
  );
};
