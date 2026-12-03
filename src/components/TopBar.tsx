import React, { useState, useRef, useEffect } from "react";
import {
  Play,
  ShieldOff,
  Hammer,
  Layers,
  ChevronDown,
  Loader2,
  Check,
} from "lucide-react";
import type { InstalledGame, ModProfile, NavTab } from "../types";

interface TopBarProps {
  activeTab: NavTab;
  activeGame: InstalledGame | null;
  profiles: ModProfile[];
  activeProfileId: string | null;
  onSwitchProfile: (profileId: string) => void;
  onDeploy: () => void;
  onLaunch: (modded: boolean) => void;
  isDeploying: boolean;
  isLaunching: boolean;
  enabledModCount: number;
}

const TAB_TITLES: Record<NavTab, string> = {
  dashboard: "Dashboard",
  mods: "My Mods",
  browse: "Browse Mods",
  profiles: "Profiles & Loadouts",
  downloads: "Downloads & 1-Click Links",
  settings: "Settings",
};

export const TopBar: React.FC<TopBarProps> = ({
  activeTab,
  activeGame,
  profiles,
  activeProfileId,
  onSwitchProfile,
  onDeploy,
  onLaunch,
  isDeploying,
  isLaunching,
  enabledModCount,
}) => {
  const [profileOpen, setProfileOpen] = useState(false);
  const dropdownRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onClickOutside = (e: MouseEvent) => {
      if (dropdownRef.current && !dropdownRef.current.contains(e.target as Node)) {
        setProfileOpen(false);
      }
    };
    document.addEventListener("mousedown", onClickOutside);
    return () => document.removeEventListener("mousedown", onClickOutside);
  }, []);

  const activeProfile = profiles.find((p) => p.id === activeProfileId) || profiles[0] || null;

  return (
    <header className="h-16 shrink-0 px-6 bg-[var(--bg-sidebar)]/80 backdrop-blur-md border-b border-[var(--border-subtle)] flex items-center justify-between gap-4 select-none">
      {/* Left: Section title + Quick Profile Selector */}
      <div className="flex items-center gap-4 min-w-0">
        <h1 className="text-base font-bold text-[var(--text-primary)] tracking-tight truncate">
          {TAB_TITLES[activeTab]}
        </h1>

        {activeGame && activeProfile && (
          <div className="relative" ref={dropdownRef}>
            <button
              onClick={() => setProfileOpen((v) => !v)}
              className="flex items-center gap-2 px-3 py-1.5 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors cursor-pointer"
            >
              <Layers className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
              <span className="max-w-[140px] truncate">{activeProfile.name}</span>
              <ChevronDown className="w-3.5 h-3.5 text-[var(--text-muted)]" />
            </button>

            {profileOpen && (
              <div className="absolute left-0 mt-1.5 w-56 rounded-xl bg-[var(--bg-elevated)] border border-[var(--border-strong)] shadow-2xl py-1.5 z-50">
                <div className="px-3 py-1 text-[10px] font-bold uppercase tracking-wider text-[var(--text-muted)]">
                  Switch Loadout
                </div>
                {profiles.map((p) => {
                  const isCurrent = p.id === activeProfile.id;
                  const count = p.mods.filter((m) => m.enabled).length;
                  return (
                    <button
                      key={p.id}
                      onClick={() => {
                        setProfileOpen(false);
                        if (!isCurrent) onSwitchProfile(p.id);
                      }}
                      className={`w-full px-3 py-2 text-left text-xs flex items-center justify-between gap-2 transition-colors cursor-pointer ${
                        isCurrent
                          ? "bg-[var(--accent-soft)] text-[var(--accent-primary)] font-semibold"
                          : "text-[var(--text-primary)] hover:bg-[var(--bg-hover)]"
                      }`}
                    >
                      <span className="truncate">{p.name}</span>
                      <span className="flex items-center gap-1.5 shrink-0">
                        <span className="text-[10px] text-[var(--text-muted)]">
                          {count} active
                        </span>
                        {isCurrent && <Check className="w-3.5 h-3.5" />}
                      </span>
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        )}
      </div>

      {/* Right: Deploy + Launch Controls */}
      <div className="flex items-center gap-2.5 shrink-0">
        {activeGame && (
          <>
            <button
              onClick={onDeploy}
              disabled={isDeploying || isLaunching}
              title="Build ~mods folder and copy .sig files without launching"
              className="flex items-center gap-2 px-3.5 py-2 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] hover:border-[var(--border-strong)] text-xs font-semibold text-[var(--text-primary)] transition-all disabled:opacity-50 cursor-pointer"
            >
              {isDeploying ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin text-[var(--accent-primary)]" />
              ) : (
                <Hammer className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
              )}
              <span>Build Loadout</span>
            </button>

            <button
              onClick={() => onLaunch(false)}
              disabled={isDeploying || isLaunching}
              title="Clean ~mods and launch game vanilla"
              className="flex items-center gap-1.5 px-3 py-2 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-all disabled:opacity-50 cursor-pointer"
            >
              <ShieldOff className="w-3.5 h-3.5" />
              <span>Vanilla</span>
            </button>

            <button
              onClick={() => onLaunch(true)}
              disabled={isDeploying || isLaunching}
              className="flex items-center gap-2 px-4 py-2 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-bold text-white shadow-[0_4px_16px_-2px_var(--accent-glow)] transition-all disabled:opacity-50 cursor-pointer"
            >
              {isLaunching ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Play className="w-3.5 h-3.5 fill-current" />
              )}
              <span>
                Launch Modded
                {enabledModCount > 0 ? ` (${enabledModCount})` : ""}
              </span>
            </button>
          </>
        )}
      </div>
    </header>
  );
};
