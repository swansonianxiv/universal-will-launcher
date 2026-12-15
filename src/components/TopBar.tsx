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
import type { NavTab } from "../types";
import { useApp } from "../lib/AppContext";
import { useAnimatedPresence } from "../lib/useModalDialog";
import { Tooltip } from "./Tooltip";

const TAB_TITLES: Record<NavTab, string> = {
  dashboard: "Dashboard",
  mods: "My mods",
  browse: "Browse mods",
  profiles: "Profiles",
  downloads: "Downloads",
  settings: "Settings",
};

export const TopBar: React.FC = () => {
  const {
    activeTab,
    activeGame,
    activeGameProfiles: profiles,
    activeProfileId,
    switchProfile: onSwitchProfile,
    deploy: onDeploy,
    launch: onLaunch,
    isDeploying,
    isLaunching,
    enabledModCount,
    health,
  } = useApp();
  const deployUpToDate = health?.deployUpToDate;
  const [profileOpen, setProfileOpen] = useState(false);
  const dropdownRef = useRef<HTMLDivElement>(null);
  const { mounted: profileMounted, closing: profileClosing, closeImmediate: closeProfileImmediate } =
    useAnimatedPresence(profileOpen, 120);
  const needsBuild = deployUpToDate === false && enabledModCount > 0;

  useEffect(() => {
    if (!profileOpen) return;
    const onClickOutside = (e: MouseEvent) => {
      if (dropdownRef.current && !dropdownRef.current.contains(e.target as Node)) {
        setProfileOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        closeProfileImmediate();
        setProfileOpen(false);
      }
    };
    document.addEventListener("mousedown", onClickOutside);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onClickOutside);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [profileOpen, closeProfileImmediate]);

  const activeProfile = profiles.find((p) => p.id === activeProfileId) || profiles[0] || null;

  return (
    <header className="h-14 shrink-0 px-6 bg-[var(--bg-base)] border-b border-[var(--border-subtle)] flex items-center justify-between gap-4 select-none">
      {/* Left: Section title + Quick Profile Selector */}
      <div className="flex items-center gap-4 min-w-0">
        <h1 className="text-[15px] font-medium text-[var(--text-primary)] truncate">
          {TAB_TITLES[activeTab]}
        </h1>

        {activeGame && activeProfile && (
          <div className="relative" ref={dropdownRef}>
            <button
              onClick={() => setProfileOpen((v) => !v)}
              className="h-8 px-3 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
            >
              <Layers className="w-4 h-4 text-[var(--text-muted)] shrink-0" strokeWidth={1.5} />
              <span className="max-w-36 truncate">{activeProfile.name}</span>
              <ChevronDown
                className={`w-4 h-4 text-[var(--text-muted)] shrink-0 transition-transform duration-150 ease-[var(--ease-out)] ${
                  profileOpen ? "rotate-180" : ""
                }`}
                strokeWidth={1.5}
              />
            </button>

            {profileMounted && (
              <div
                data-closing={profileClosing ? "true" : undefined}
                className="popover-enter origin-top-left absolute left-0 mt-2 w-60 rounded-xl bg-[var(--bg-surface)] border border-[var(--border-strong)] shadow-[0_8px_24px_rgba(0,0,0,0.4)] p-1 z-50"
              >
                <div className="px-3 py-1.5 text-xs font-medium text-[var(--text-muted)]">
                  Switch loadout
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
                      className={`w-full h-8 px-3 rounded-lg text-left text-xs flex items-center justify-between gap-2 transition-colors duration-150 cursor-pointer ${
                        isCurrent
                          ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] font-medium"
                          : "text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)]/60"
                      }`}
                    >
                      <span className="truncate">{p.name}</span>
                      <span className="flex items-center gap-2 shrink-0 font-mono tabular-nums text-[var(--text-muted)]">
                        <span>{count}</span>
                        {isCurrent && (
                          <Check className="w-4 h-4 text-[var(--accent-text)]" strokeWidth={1.5} />
                        )}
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
      <div className="flex items-center gap-2 shrink-0">
        {activeGame && (
          <>
            <Tooltip content="Build ~mods folder and copy .sig files without launching">
              <button
                onClick={onDeploy}
                disabled={isDeploying || isLaunching}
                className={`h-9 px-3 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border flex items-center gap-2 text-xs font-medium disabled:opacity-50 cursor-pointer ${
                  needsBuild
                    ? "border-[var(--warning)]/45 text-[var(--text-primary)]"
                    : "border-[var(--border-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                }`}
              >
                {isDeploying ? (
                  <Loader2 className="w-4 h-4 animate-spin text-[var(--text-muted)]" strokeWidth={1.5} />
                ) : (
                  <Hammer className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
                )}
                {needsBuild && !isDeploying && (
                  <span className="w-1.5 h-1.5 rounded-full bg-[var(--warning)] shrink-0" />
                )}
                <span>{needsBuild ? "Build needed" : "Build"}</span>
              </button>
            </Tooltip>

            <Tooltip content="Clean ~mods and launch game vanilla">
              <button
                onClick={() => onLaunch(false)}
                disabled={isDeploying || isLaunching}
                className="h-9 px-3 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] disabled:opacity-50 cursor-pointer"
              >
                <ShieldOff className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
                <span>Vanilla</span>
              </button>
            </Tooltip>

            <button
              onClick={() => onLaunch(true)}
              disabled={isDeploying || isLaunching}
              className="h-9 px-4 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)] flex items-center gap-2 text-xs font-medium text-white disabled:opacity-50 cursor-pointer tabular-nums"
            >
              {isLaunching ? (
                <Loader2 className="w-4 h-4 animate-spin" strokeWidth={1.5} />
              ) : (
                <Play className="w-4 h-4" strokeWidth={1.5} />
              )}
              <span>
                Launch modded{enabledModCount > 0 ? ` (${enabledModCount})` : ""}
              </span>
            </button>
          </>
        )}
      </div>
    </header>
  );
};
