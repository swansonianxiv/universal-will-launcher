import React, { useState, useMemo, useEffect } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  Search,
  Plus,
  FolderPlus,
  ArrowUp,
  ArrowDown,
  Trash2,
  FolderOpen,
  ExternalLink,
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  Package,
  Edit3,
  Check,
  X,
  GripVertical,
  Hammer,
  Tag,
  ArrowUpDown,
  Users,
  RefreshCw,
  Loader2,
  Download,
} from "lucide-react";
import type {
  GameBananaFile,
  GameBananaModSummary,
  ModConflict,
  ModItem,
  ModUpdateInfo,
} from "../../types";
import { useApp } from "../../lib/AppContext";
import { formatBytes, formatSlotIndex } from "../../lib/format";
import { CustomSelect } from "../CustomSelect";
import { ConfirmModal } from "../ConfirmModal";
import { ModDetailModal } from "../ModDetailModal";
import { Tooltip } from "../Tooltip";

const COMMON_ROOT_CATEGORIES = [
  "Skins",
  "GUIs",
  "UI",
  "Music / Audio",
  "Stages",
  "Gameplay",
  "Effects",
  "Voices",
  "Other/Misc",
];

function getModRootCategory(m: ModItem): string {
  return (
    m.rootCategory ||
    (m.hasAssetReplacements ? "Media/Audio" : m.hasUe4ss ? "UE4SS" : "Uncategorized")
  );
}

export const ModsLibraryView: React.FC = () => {
  const {
    activeGame,
    activeGameMods: mods,
    deploySlots,
    conflicts,
    toggleMod: onToggleMod,
    toggleModPak: onToggleModPak,
    reorderMods: onReorderMods,
    renameMod: onRenameMod,
    updateModCategories: onUpdateModCategories,
    deleteMod: onDeleteMod,
    bulkSetModsEnabled: onBulkSetModsEnabled,
    bulkDeleteMods: onBulkDeleteMods,
    importArchive: onImportArchive,
    importFolder: onImportFolder,
    openPath: onOpenPath,
    deploy: onDeploy,
    checkModUpdates: onCheckUpdates,
    installGameBananaFile,
    isDeploying,
  } = useApp();
  const onUpdateModFile = (
    mod: GameBananaModSummary,
    file: GameBananaFile,
    replaceModId: string,
  ) => installGameBananaFile(mod, file, undefined, replaceModId);
  const [search, setSearch] = useState("");
  const [statusFilter, setStatusFilter] = useState<"all" | "enabled" | "disabled" | "conflicts">(
    "all",
  );
  const [categoryFilter, setCategoryFilter] = useState<string>("all");
  const [characterFilter, setCharacterFilter] = useState<string>("all");
  const [sortBy, setSortBy] = useState<"priority" | "name" | "category" | "size" | "recent">(
    "priority",
  );

  const [expandedModId, setExpandedModId] = useState<string | null>(null);
  const [editingModId, setEditingModId] = useState<string | null>(null);
  const [editingName, setEditingName] = useState("");
  const [taggingModId, setTaggingModId] = useState<string | null>(null);
  const [tagRoot, setTagRoot] = useState("");
  const [tagSub, setTagSub] = useState("");
  const [draggedId, setDraggedId] = useState<string | null>(null);
  const [dragOver, setDragOver] = useState<{ id: string; edge: "above" | "below" } | null>(null);
  const [showConflictsPanel, setShowConflictsPanel] = useState(true);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(() => new Set());
  const [confirmDelete, setConfirmDelete] = useState<
    { kind: "single"; mod: ModItem } | { kind: "bulk"; ids: string[] } | null
  >(null);
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [updates, setUpdates] = useState<ModUpdateInfo[]>([]);
  const [updatingModIds, setUpdatingModIds] = useState<Set<string>>(() => new Set());
  const [installingFileIds, setInstallingFileIds] = useState<Set<number>>(() => new Set());
  const [detailUpdate, setDetailUpdate] = useState<ModUpdateInfo | null>(null);

  useEffect(() => {
    setSelectedIds(new Set());
    setUpdates([]);
    setDetailUpdate(null);
  }, [activeGame?.id]);

  const conflictingModIds = useMemo(() => {
    const set = new Set<string>();
    conflicts.forEach((c) => {
      set.add(c.modAId);
      set.add(c.modBId);
    });
    return set;
  }, [conflicts]);

  const availableRootCategories = useMemo(() => {
    const counts = new Map<string, number>();
    for (const m of mods) {
      const root = getModRootCategory(m);
      counts.set(root, (counts.get(root) || 0) + 1);
    }
    return Array.from(counts.entries()).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  }, [mods]);

  const availableCharacters = useMemo(() => {
    const counts = new Map<string, number>();
    for (const m of mods) {
      if (categoryFilter !== "all" && getModRootCategory(m) !== categoryFilter) {
        continue;
      }
      if (m.subCategory) {
        counts.set(m.subCategory, (counts.get(m.subCategory) || 0) + 1);
      }
    }
    return Array.from(counts.entries()).sort((a, b) => a[0].localeCompare(b[0]));
  }, [mods, categoryFilter]);

  const prioritySortedMods = useMemo(
    () => [...mods].sort((a, b) => a.priority - b.priority),
    [mods],
  );

  const { enabledCount, disabledCount } = useMemo(() => {
    let enabled = 0;
    for (const m of prioritySortedMods) {
      if (m.enabled) enabled++;
    }
    return {
      enabledCount: enabled,
      disabledCount: prioritySortedMods.length - enabled,
    };
  }, [prioritySortedMods]);

  const filteredMods = useMemo(() => {
    const q = search.trim().toLowerCase();
    return prioritySortedMods
      .filter((m) => {
        if (statusFilter === "enabled" && !m.enabled) return false;
        if (statusFilter === "disabled" && m.enabled) return false;
        if (statusFilter === "conflicts" && !conflictingModIds.has(m.id)) return false;

        if (categoryFilter !== "all" && getModRootCategory(m) !== categoryFilter) {
          return false;
        }
        if (characterFilter !== "all" && m.subCategory !== characterFilter) return false;

        if (q) {
          return (
            m.name.toLowerCase().includes(q) ||
            (m.author && m.author.toLowerCase().includes(q)) ||
            (m.category && m.category.toLowerCase().includes(q)) ||
            (m.rootCategory && m.rootCategory.toLowerCase().includes(q)) ||
            (m.subCategory && m.subCategory.toLowerCase().includes(q))
          );
        }
        return true;
      })
      .sort((a, b) => {
        switch (sortBy) {
          case "name":
            return a.name.localeCompare(b.name);
          case "category":
            return (
              (a.category || "zzz").localeCompare(b.category || "zzz") ||
              a.name.localeCompare(b.name)
            );
          case "size":
            return b.sizeBytes - a.sizeBytes;
          case "recent":
            return b.installedAt.localeCompare(a.installedAt);
          default:
            return a.priority - b.priority;
        }
      });
  }, [
    prioritySortedMods,
    statusFilter,
    conflictingModIds,
    categoryFilter,
    characterFilter,
    search,
    sortBy,
  ]);

  const modIdSet = useMemo(() => new Set(mods.map((m) => m.id)), [mods]);
  const selectedArray = useMemo(
    () => Array.from(selectedIds).filter((id) => modIdSet.has(id)),
    [selectedIds, modIdSet],
  );
  const allVisibleSelected = useMemo(
    () => filteredMods.length > 0 && filteredMods.every((m) => selectedIds.has(m.id)),
    [filteredMods, selectedIds],
  );

  if (!activeGame) {
    return (
      <div className="h-full flex items-center justify-center p-8 text-sm text-[var(--text-muted)]">
        Select or add a game to manage mods
      </div>
    );
  }

  const moveModToTop = async (modId: string) => {
    const ids = prioritySortedMods.map((m) => m.id).filter((id) => id !== modId);
    await onReorderMods([modId, ...ids]);
  };

  const toggleSelect = (modId: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(modId)) next.delete(modId);
      else next.add(modId);
      return next;
    });
  };

  const moveMod = async (modId: string, delta: -1 | 1) => {
    const ids = prioritySortedMods.map((m) => m.id);
    const idx = ids.indexOf(modId);
    const target = idx + delta;
    if (idx === -1 || target < 0 || target >= ids.length) return;
    [ids[idx], ids[target]] = [ids[target], ids[idx]];
    await onReorderMods(ids);
  };

  const handleDropOnRow = async (targetId: string, edge: "above" | "below") => {
    if (!draggedId || draggedId === targetId || !canReorder) {
      setDraggedId(null);
      setDragOver(null);
      return;
    }
    const ids = prioritySortedMods.map((m) => m.id);
    const fromIdx = ids.indexOf(draggedId);
    if (fromIdx === -1 || !ids.includes(targetId)) {
      setDraggedId(null);
      setDragOver(null);
      return;
    }
    ids.splice(fromIdx, 1);
    const targetIdxAfterRemove = ids.indexOf(targetId);
    const insertAt = edge === "above" ? targetIdxAfterRemove : targetIdxAfterRemove + 1;
    ids.splice(insertAt, 0, draggedId);
    setDraggedId(null);
    setDragOver(null);
    await onReorderMods(ids);
  };

  const commitRename = async (modId: string) => {
    if (editingName.trim()) {
      await onRenameMod(modId, editingName.trim());
    }
    setEditingModId(null);
  };

  const commitTagging = async (modId: string) => {
    await onUpdateModCategories(modId, tagRoot.trim() || null, tagSub.trim() || null);
    setTaggingModId(null);
  };

  const handleCheckUpdates = async () => {
    setCheckingUpdates(true);
    try {
      const found = await onCheckUpdates();
      setUpdates(found);
    } finally {
      setCheckingUpdates(false);
    }
  };

  const runUpdate = async (
    info: ModUpdateInfo,
    file: GameBananaFile,
    replaceModId = info.modId,
  ) => {
    setUpdatingModIds((prev) => new Set(prev).add(replaceModId));
    setInstallingFileIds((prev) => new Set(prev).add(file.id));
    try {
      await onUpdateModFile(info.modSummary, file, replaceModId);
      setUpdates((prev) => prev.filter((u) => u.modId !== info.modId));
    } finally {
      setUpdatingModIds((prev) => {
        const next = new Set(prev);
        next.delete(replaceModId);
        return next;
      });
      setInstallingFileIds((prev) => {
        const next = new Set(prev);
        next.delete(file.id);
        return next;
      });
    }
  };

  const canReorder =
    sortBy === "priority" &&
    statusFilter === "all" &&
    categoryFilter === "all" &&
    characterFilter === "all" &&
    search.trim() === "";

  return (
    <div className="p-6 space-y-4 max-w-6xl mx-auto">
      {/* Toolbar */}
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
        <div className="relative flex-1 max-w-sm">
          <Search
            className="w-4 h-4 text-[var(--text-muted)] absolute left-3 top-1/2 -translate-y-1/2"
            strokeWidth={1.5}
          />
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Search mods"
            className="w-full h-9 pl-9 pr-3 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
          />
        </div>

        <div className="flex items-center gap-2 flex-wrap">
          <button
            onClick={onImportArchive}
            className="h-9 px-3.5 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)] flex items-center gap-2 text-xs font-medium text-white cursor-pointer"
          >
            <Plus className="w-4 h-4" strokeWidth={1.5} />
            <span>Import archive</span>
          </button>
          <button
            onClick={onImportFolder}
            className="h-9 px-3 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
          >
            <FolderPlus className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
            <span>Import folder</span>
          </button>
          <button
            onClick={handleCheckUpdates}
            disabled={checkingUpdates || mods.length === 0}
            className="h-9 px-3 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer disabled:opacity-50"
          >
            {checkingUpdates ? (
              <Loader2 className="w-4 h-4 animate-spin text-[var(--text-muted)]" strokeWidth={1.5} />
            ) : (
              <RefreshCw className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
            )}
            <span>{checkingUpdates ? "Checking" : "Check updates"}</span>
          </button>
          <button
            onClick={onDeploy}
            disabled={isDeploying}
            className="h-9 px-3 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-strong)] flex items-center gap-2 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer disabled:opacity-50"
          >
            <Hammer className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
            <span>{isDeploying ? "Building" : "Deploy"}</span>
          </button>
        </div>
      </div>

      {/* Filter & Sort Bar */}
      <div className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-3 space-y-3">
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <div className="flex items-center gap-1 flex-wrap tabular-nums">
            {(
              [
                ["all", `All (${mods.length})`],
                ["enabled", `Enabled (${enabledCount})`],
                ["disabled", `Disabled (${disabledCount})`],
                ["conflicts", `Conflicts (${conflictingModIds.size})`],
              ] as const
            ).map(([key, label]) => (
              <button
                key={key}
                onClick={() => setStatusFilter(key)}
                className={`h-8 px-3 rounded-md text-xs font-medium transition-colors duration-150 cursor-pointer ${
                  statusFilter === key
                    ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] border border-[var(--border-strong)]"
                    : "text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-base)] border border-transparent"
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          <div className="flex items-center gap-2 flex-wrap">
            {availableCharacters.length > 0 && (
              <CustomSelect
                size="sm"
                align="right"
                value={characterFilter}
                onChange={setCharacterFilter}
                icon={<Users className="w-4 h-4" strokeWidth={1.5} />}
                options={[
                  { value: "all", label: "All characters" },
                  ...availableCharacters.map(([name, cnt]) => ({
                    value: name,
                    label: `${name} (${cnt})`,
                  })),
                ]}
              />
            )}

            <CustomSelect
              size="sm"
              align="right"
              value={sortBy}
              onChange={(v) => setSortBy(v as typeof sortBy)}
              icon={<ArrowUpDown className="w-4 h-4" strokeWidth={1.5} />}
              options={[
                { value: "priority", label: "Load order" },
                { value: "category", label: "Category" },
                { value: "name", label: "Name" },
                { value: "size", label: "Size" },
                { value: "recent", label: "Recently added" },
              ]}
            />
          </div>
        </div>

        {availableRootCategories.length > 0 && (
          <div className="flex items-center gap-1.5 flex-wrap pt-2.5 border-t border-[var(--border-subtle)] tabular-nums">
            <span className="text-xs text-[var(--text-muted)] mr-1">Type</span>
            <button
              onClick={() => {
                setCategoryFilter("all");
                setCharacterFilter("all");
              }}
              className={`h-7 px-2.5 rounded-md text-xs font-medium cursor-pointer transition-colors duration-150 ${
                categoryFilter === "all"
                  ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] border border-[var(--border-strong)]"
                  : "text-[var(--text-secondary)] hover:text-[var(--text-primary)] border border-transparent"
              }`}
            >
              All
            </button>
            {availableRootCategories.map(([cat, count]) => (
              <button
                key={cat}
                onClick={() => {
                  setCategoryFilter(cat);
                  setCharacterFilter("all");
                }}
                className={`h-7 px-2.5 rounded-md text-xs font-medium cursor-pointer transition-colors duration-150 ${
                  categoryFilter === cat
                    ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] border border-[var(--border-strong)]"
                    : "text-[var(--text-secondary)] hover:text-[var(--text-primary)] border border-transparent"
                }`}
              >
                {cat} ({count})
              </button>
            ))}
          </div>
        )}

        {/* Batch selection & quick toggle strip */}
        {filteredMods.length > 0 && (
          <div className="flex items-center justify-between gap-2 flex-wrap pt-2.5 border-t border-[var(--border-subtle)] text-xs">
            <div className="flex items-center gap-2 tabular-nums">
              <button
                onClick={() => {
                  if (allVisibleSelected) {
                    setSelectedIds(new Set());
                  } else {
                    setSelectedIds(new Set(filteredMods.map((m) => m.id)));
                  }
                }}
                className="h-7 px-2.5 rounded-md bg-[var(--bg-base)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
              >
                {allVisibleSelected
                  ? "Unselect visible"
                  : `Select visible (${filteredMods.length})`}
              </button>
              {selectedArray.length > 0 && (
                <span className="font-mono text-[var(--text-muted)]">
                  {selectedArray.length} selected
                </span>
              )}
            </div>

            <div className="flex items-center gap-1.5 flex-wrap">
              {selectedArray.length > 0 ? (
                <>
                  <button
                    onClick={async () => {
                      await onBulkSetModsEnabled(selectedArray, true);
                      setSelectedIds(new Set());
                    }}
                    className="h-7 px-2.5 rounded-md bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] text-[var(--text-primary)] font-medium cursor-pointer"
                  >
                    Enable selected
                  </button>
                  <button
                    onClick={async () => {
                      await onBulkSetModsEnabled(selectedArray, false);
                      setSelectedIds(new Set());
                    }}
                    className="h-7 px-2.5 rounded-md bg-[var(--bg-base)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
                  >
                    Disable selected
                  </button>
                  <button
                    onClick={() => setConfirmDelete({ kind: "bulk", ids: selectedArray })}
                    className="h-7 px-2.5 rounded-md bg-[var(--bg-base)] hover:bg-[var(--danger)]/15 border border-[var(--danger)]/35 text-[var(--danger)] cursor-pointer"
                  >
                    Delete selected
                  </button>
                </>
              ) : (
                <>
                  <button
                    onClick={() =>
                      onBulkSetModsEnabled(
                        filteredMods.map((m) => m.id),
                        true,
                      )
                    }
                    className="h-7 px-2.5 rounded-md text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
                  >
                    Enable visible
                  </button>
                  <button
                    onClick={() =>
                      onBulkSetModsEnabled(
                        filteredMods.map((m) => m.id),
                        false,
                      )
                    }
                    className="h-7 px-2.5 rounded-md text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
                  >
                    Disable visible
                  </button>
                </>
              )}
            </div>
          </div>
        )}
      </div>

      {/* Mod Updates Banner */}
      {updates.length > 0 && (
        <div className="rounded-xl bg-[var(--bg-surface)] border border-[var(--accent-indicator)]/40 overflow-hidden">
          <div className="h-10 px-4 flex items-center justify-between text-xs font-medium text-[var(--accent-text)]">
            <span className="flex items-center gap-2 tabular-nums">
              <Download className="w-4 h-4 shrink-0" strokeWidth={1.5} />
              <span>
                {updates.length} mod update{updates.length === 1 ? "" : "s"} available
              </span>
            </span>
            <button
              onClick={() => setUpdates([])}
              className="w-7 h-7 rounded-md flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] cursor-pointer"
            >
              <X className="w-4 h-4" strokeWidth={1.5} />
            </button>
          </div>
          <div className="px-4 pb-3 space-y-2 border-t border-[var(--border-subtle)] pt-3">
            {updates.map((u) => {
              const busy = updatingModIds.has(u.modId);
              const singleFile = u.modSummary.files.length === 1;
              return (
                <div
                  key={u.modId}
                  className="text-xs flex items-center justify-between gap-3 bg-[var(--bg-base)] px-3 py-2 rounded-lg border border-[var(--border-subtle)]"
                >
                  <div className="min-w-0">
                    <div className="font-medium text-[var(--text-primary)] truncate">
                      {u.modName}
                    </div>
                    <div className="text-[11px] text-[var(--text-muted)] truncate">
                      {u.modSummary.author} · {u.modSummary.files.length} file
                      {u.modSummary.files.length === 1 ? "" : "s"}
                    </div>
                  </div>
                  <button
                    disabled={busy}
                    onClick={() => {
                      if (singleFile) {
                        void runUpdate(u, u.modSummary.files[0]);
                      } else {
                        setDetailUpdate(u);
                      }
                    }}
                    className="h-7 px-3 rounded-md bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-white font-medium flex items-center gap-1.5 shrink-0 disabled:opacity-50 transition-colors duration-150 cursor-pointer"
                  >
                    {busy ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" strokeWidth={1.5} />
                    ) : (
                      <Download className="w-3.5 h-3.5" strokeWidth={1.5} />
                    )}
                    <span>{busy ? "Updating" : singleFile ? "Update" : "Choose file"}</span>
                  </button>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* Conflicts Banner */}
      {conflicts.length > 0 && (
        <div className="rounded-xl bg-[var(--bg-surface)] border border-[var(--warning)]/30 overflow-hidden">
          <button
            onClick={() => setShowConflictsPanel((v) => !v)}
            className="w-full h-10 px-4 flex items-center justify-between text-xs font-medium text-[var(--warning)] cursor-pointer"
          >
            <span className="flex items-center gap-2 tabular-nums">
              <AlertTriangle className="w-4 h-4 shrink-0" strokeWidth={1.5} />
              <span>
                {conflicts.length} file conflict{conflicts.length > 1 ? "s" : ""} across enabled mods
              </span>
            </span>
            {showConflictsPanel ? (
              <ChevronDown className="w-4 h-4" strokeWidth={1.5} />
            ) : (
              <ChevronRight className="w-4 h-4" strokeWidth={1.5} />
            )}
          </button>
          {showConflictsPanel && (
            <div className="px-4 pb-3 space-y-2 border-t border-[var(--border-subtle)] pt-3">
              {conflicts.map((c, idx) => (
                <div
                  key={idx}
                  className="text-xs text-[var(--text-secondary)] flex flex-col lg:flex-row lg:items-center justify-between gap-2 bg-[var(--bg-base)] px-3 py-2 rounded-lg border border-[var(--border-subtle)]"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5 flex-wrap">
                      <span className="font-medium text-[var(--text-primary)]">{c.modAName}</span>
                      <span className="text-[var(--text-muted)]">vs</span>
                      <span className="font-medium text-[var(--text-primary)]">{c.modBName}</span>
                    </div>
                    <div className="text-[11px] font-mono text-[var(--text-muted)] truncate mt-0.5">
                      {c.conflictingFiles.slice(0, 3).join(", ")}
                      {c.conflictingFiles.length > 3 ? ` +${c.conflictingFiles.length - 3}` : ""}
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5 shrink-0 flex-wrap">
                    <button
                      onClick={() => moveModToTop(c.modAId)}
                      title={`Move "${c.modAName}" to top priority`}
                      className="h-7 px-2 rounded bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] text-[11px] text-[var(--text-primary)] cursor-pointer"
                    >
                      Top A
                    </button>
                    <button
                      onClick={() => onToggleMod(c.modAId, false)}
                      title={`Disable "${c.modAName}"`}
                      className="h-7 px-2 rounded bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-[11px] text-[var(--text-secondary)] cursor-pointer"
                    >
                      Disable A
                    </button>
                    <button
                      onClick={() => moveModToTop(c.modBId)}
                      title={`Move "${c.modBName}" to top priority`}
                      className="h-7 px-2 rounded bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] text-[11px] text-[var(--text-primary)] cursor-pointer"
                    >
                      Top B
                    </button>
                    <button
                      onClick={() => onToggleMod(c.modBId, false)}
                      title={`Disable "${c.modBName}"`}
                      className="h-7 px-2 rounded bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-[11px] text-[var(--text-secondary)] cursor-pointer"
                    >
                      Disable B
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {/* Mods List */}
      {filteredMods.length === 0 ? (
        <div className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-12 text-center space-y-2">
          <Package className="w-6 h-6 mx-auto text-[var(--text-muted)]" strokeWidth={1.5} />
          <div className="text-sm font-medium text-[var(--text-primary)]">
            {mods.length === 0 ? "No mods installed" : "No mods match your filters"}
          </div>
          <p className="text-xs text-[var(--text-muted)] max-w-md mx-auto">
            {mods.length === 0
              ? "Drop .zip, .7z, .rar, .tar.*, or .pak files onto this window, import an archive, or install from Browse mods."
              : "Clear your search or reset the type and character filters."}
          </p>
        </div>
      ) : (
        <div className="space-y-2">
          {filteredMods.map((mod, idx) => {
            const hasConflict = conflictingModIds.has(mod.id);
            const isExpanded = expandedModId === mod.id;
            const isTagging = taggingModId === mod.id;
            const prefix = deploySlots[mod.id];

            const dropEdge =
              dragOver && dragOver.id === mod.id && draggedId && draggedId !== mod.id
                ? dragOver.edge
                : null;

            return (
              <div
                key={mod.id}
                draggable={canReorder}
                onDragStart={() => setDraggedId(mod.id)}
                onDragEnd={() => {
                  setDraggedId(null);
                  setDragOver(null);
                }}
                onDragOver={(e) => {
                  if (!canReorder || !draggedId || draggedId === mod.id) return;
                  e.preventDefault();
                  const rect = e.currentTarget.getBoundingClientRect();
                  const edge: "above" | "below" =
                    e.clientY - rect.top < rect.height / 2 ? "above" : "below";
                  setDragOver((prev) =>
                    prev?.id === mod.id && prev.edge === edge ? prev : { id: mod.id, edge },
                  );
                }}
                onDragLeave={(e) => {
                  if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
                    setDragOver((prev) => (prev?.id === mod.id ? null : prev));
                  }
                }}
                onDrop={() => handleDropOnRow(mod.id, dropEdge ?? "below")}
                className={`relative rounded-xl border transition-colors duration-150 ${
                  draggedId === mod.id
                    ? "opacity-40 border-[var(--accent-indicator)]"
                    : mod.enabled
                      ? "bg-[var(--bg-surface)] border-[var(--border-subtle)] hover:border-[var(--border-strong)]"
                      : "bg-[var(--bg-surface)]/50 border-[var(--border-subtle)] opacity-75 hover:opacity-100"
                }`}
              >
                {dropEdge && (
                  <div
                    aria-hidden="true"
                    className={`pointer-events-none absolute left-2 right-2 h-0.5 rounded-full bg-[var(--accent-indicator)] z-20 ${
                      dropEdge === "above" ? "-top-[5px]" : "-bottom-[5px]"
                    }`}
                  />
                )}
                <div className="p-3 flex items-center gap-3">
                  {/* Selection Checkbox */}
                  <input
                    type="checkbox"
                    aria-label={`Select ${mod.name}`}
                    checked={selectedIds.has(mod.id)}
                    onChange={() => toggleSelect(mod.id)}
                    className="accent-[var(--accent-primary)] shrink-0 cursor-pointer"
                  />

                  {/* Signature Load-Order Slot Keycap */}
                  <div className="flex items-center gap-2 shrink-0">
                    {canReorder && (
                      <GripVertical
                        className="w-4 h-4 text-[var(--text-muted)] cursor-grab active:cursor-grabbing"
                        strokeWidth={1.5}
                      />
                    )}
                    <Tooltip
                      content={prefix ? `Deploys to ~mods/${prefix}/` : "Disabled slot"}
                      side="top"
                    >
                      <div className="w-14 px-1.5 py-1 rounded bg-[var(--bg-base)] border border-[var(--border-subtle)] text-center font-mono text-xs tabular-nums leading-tight">
                        <div className="text-[var(--text-secondary)]">
                          #{formatSlotIndex(mod.priority)}
                        </div>
                        <div className="text-[var(--text-muted)]">
                          {prefix ? `/${prefix}/` : "—"}
                        </div>
                      </div>
                    </Tooltip>
                  </div>

                  {/* Flat Toggle Switch */}
                  <button
                    role="switch"
                    aria-checked={mod.enabled}
                    onClick={() => onToggleMod(mod.id, !mod.enabled)}
                    className={`w-9 h-5 rounded-full relative border shrink-0 cursor-pointer ${
                      mod.enabled
                        ? "bg-[var(--accent-primary)] border-transparent"
                        : "bg-[var(--bg-elevated)] border-[var(--border-strong)]"
                    }`}
                  >
                    <span
                      className={`block w-3.5 h-3.5 rounded-full bg-white absolute top-0.5 ${
                        mod.enabled ? "translate-x-[18px]" : "translate-x-0.5"
                      }`}
                    />
                  </button>

                  {/* Thumbnail */}
                  {mod.previewUrl ? (
                    <img
                      src={mod.previewUrl}
                      alt={mod.name}
                      loading="lazy"
                      decoding="async"
                      className="w-16 h-10 object-cover rounded-md border border-[var(--border-subtle)] shrink-0 bg-[var(--bg-base)]"
                    />
                  ) : (
                    <div className="w-16 h-10 rounded-md bg-[var(--bg-base)] border border-[var(--border-subtle)] flex items-center justify-center text-[var(--text-muted)] shrink-0">
                      <Package className="w-4 h-4" strokeWidth={1.5} />
                    </div>
                  )}

                  {/* Mod Name & Metadata */}
                  <div className="flex-1 min-w-0">
                    {editingModId === mod.id ? (
                      <div className="flex items-center gap-1.5">
                        <input
                          type="text"
                          autoFocus
                          value={editingName}
                          onChange={(e) => setEditingName(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") commitRename(mod.id);
                            if (e.key === "Escape") setEditingModId(null);
                          }}
                          className="h-8 px-2.5 rounded-md bg-[var(--bg-base)] border border-[var(--accent-indicator)] text-xs text-[var(--text-primary)] focus:outline-none w-full max-w-64"
                        />
                        <button
                          onClick={() => commitRename(mod.id)}
                          className="w-7 h-7 rounded-md flex items-center justify-center text-[var(--success)] hover:bg-[var(--bg-elevated)] cursor-pointer"
                        >
                          <Check className="w-4 h-4" strokeWidth={1.5} />
                        </button>
                        <button
                          onClick={() => setEditingModId(null)}
                          className="w-7 h-7 rounded-md flex items-center justify-center text-[var(--text-muted)] hover:bg-[var(--bg-elevated)] cursor-pointer"
                        >
                          <X className="w-4 h-4" strokeWidth={1.5} />
                        </button>
                      </div>
                    ) : (
                      <div className="flex items-center gap-2 min-w-0">
                        <span className="text-sm font-medium text-[var(--text-primary)] truncate">
                          {mod.name}
                        </span>
                        {hasConflict && (
                          <span className="px-1.5 py-0.5 rounded bg-[var(--warning)]/15 text-[var(--warning)] text-xs font-medium shrink-0">
                            Conflict
                          </span>
                        )}
                      </div>
                    )}

                    <div className="flex items-center gap-2 mt-1 flex-wrap text-xs text-[var(--text-muted)] tabular-nums">
                      {mod.author && <span>{mod.author}</span>}
                      {mod.rootCategory && (
                        <button
                          onClick={() => setCategoryFilter(mod.rootCategory!)}
                          className="px-1.5 py-0.5 rounded bg-[var(--bg-elevated)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
                        >
                          {mod.rootCategory}
                        </button>
                      )}
                      {mod.subCategory && (
                        <button
                          onClick={() => setCharacterFilter(mod.subCategory!)}
                          className="px-1.5 py-0.5 rounded bg-[var(--bg-base)] border border-[var(--border-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
                        >
                          {mod.subCategory}
                        </button>
                      )}
                      <span className="font-mono">{formatBytes(mod.sizeBytes)}</span>
                      <span>·</span>
                      <span className="font-mono">
                        {mod.paks.filter((p) => p.enabled).length}/{mod.paks.length} pak
                      </span>
                      {mod.paks.some((p) => p.hasUtoc) && (
                        <span className="px-1.5 py-0.5 rounded bg-[var(--bg-base)] border border-[var(--border-subtle)] font-mono text-[var(--text-secondary)]">
                          UTOC
                        </span>
                      )}
                      {mod.hasSzModlib && (
                        <span className="px-1.5 py-0.5 rounded bg-[var(--bg-base)] border border-[var(--border-subtle)] font-mono text-[var(--text-secondary)]">
                          SZModLib
                        </span>
                      )}
                      {mod.hasUe4ss && (
                        <span className="px-1.5 py-0.5 rounded bg-[var(--bg-base)] border border-[var(--border-subtle)] font-mono text-[var(--text-secondary)]">
                          UE4SS
                        </span>
                      )}
                      {mod.hasAssetReplacements && (
                        <span className="px-1.5 py-0.5 rounded bg-[var(--bg-base)] border border-[var(--border-subtle)] font-mono text-[var(--text-secondary)]">
                          Media
                        </span>
                      )}
                    </div>
                  </div>

                  {/* Row Actions */}
                  <div className="flex items-center gap-1 shrink-0">
                    {mod.paks.length > 0 && (
                      <button
                        title="Configure pak files"
                        onClick={() => setExpandedModId(isExpanded ? null : mod.id)}
                        className={`w-8 h-8 rounded-lg flex items-center justify-center transition-colors duration-150 cursor-pointer ${
                          isExpanded
                            ? "bg-[var(--bg-elevated)] text-[var(--text-primary)]"
                            : "text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)]"
                        }`}
                      >
                        <ChevronRight
                          className={`w-4 h-4 transition-transform duration-150 ease-[var(--ease-out)] ${
                            isExpanded ? "rotate-90" : ""
                          }`}
                          strokeWidth={1.5}
                        />
                      </button>
                    )}

                    {canReorder && (
                      <>
                        <button
                          title="Move up"
                          disabled={idx === 0}
                          onClick={() => moveMod(mod.id, -1)}
                          className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] disabled:opacity-30 transition-colors duration-150 cursor-pointer"
                        >
                          <ArrowUp className="w-4 h-4" strokeWidth={1.5} />
                        </button>
                        <button
                          title="Move down"
                          disabled={idx === filteredMods.length - 1}
                          onClick={() => moveMod(mod.id, 1)}
                          className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] disabled:opacity-30 transition-colors duration-150 cursor-pointer"
                        >
                          <ArrowDown className="w-4 h-4" strokeWidth={1.5} />
                        </button>
                      </>
                    )}

                    <button
                      title="Edit category and character tag"
                      onClick={() => {
                        if (isTagging) {
                          setTaggingModId(null);
                        } else {
                          setTaggingModId(mod.id);
                          setTagRoot(mod.rootCategory || "");
                          setTagSub(mod.subCategory || "");
                        }
                      }}
                      className={`w-8 h-8 rounded-lg flex items-center justify-center transition-colors duration-150 cursor-pointer ${
                        isTagging
                          ? "bg-[var(--bg-elevated)] text-[var(--text-primary)]"
                          : "text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)]"
                      }`}
                    >
                      <Tag className="w-4 h-4" strokeWidth={1.5} />
                    </button>

                    <button
                      title="Rename"
                      onClick={() => {
                        setEditingModId(mod.id);
                        setEditingName(mod.name);
                      }}
                      className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
                    >
                      <Edit3 className="w-4 h-4" strokeWidth={1.5} />
                    </button>

                    <button
                      title="Open folder"
                      onClick={() => onOpenPath(mod.folderPath)}
                      className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
                    >
                      <FolderOpen className="w-4 h-4" strokeWidth={1.5} />
                    </button>

                    {mod.homepageUrl && (
                      <button
                        title="Open GameBanana page"
                        onClick={() => openUrl(mod.homepageUrl!)}
                        className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
                      >
                        <ExternalLink className="w-4 h-4" strokeWidth={1.5} />
                      </button>
                    )}

                    <button
                      title="Delete"
                      onClick={() => setConfirmDelete({ kind: "single", mod })}
                      className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--danger)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
                    >
                      <Trash2 className="w-4 h-4" strokeWidth={1.5} />
                    </button>
                  </div>
                </div>

                {/* Inline Tag Editor */}
                {isTagging && (
                  <div className="drawer-reveal">
                    <div className="px-4 py-3 border-t border-[var(--border-subtle)] bg-[var(--bg-base)] flex flex-col sm:flex-row sm:items-center gap-2 text-xs">
                      <div className="flex items-center gap-2 flex-1">
                        <input
                          type="text"
                          list="common-root-cats"
                          value={tagRoot}
                          onChange={(e) => setTagRoot(e.target.value)}
                          placeholder="Type (Skins, GUIs, Music)"
                          className="flex-1 h-8 px-3 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
                        />
                        <datalist id="common-root-cats">
                          {COMMON_ROOT_CATEGORIES.map((c) => (
                            <option key={c} value={c} />
                          ))}
                        </datalist>
                        <input
                          type="text"
                          value={tagSub}
                          onChange={(e) => setTagSub(e.target.value)}
                          placeholder="Character or subcategory"
                          className="flex-1 h-8 px-3 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
                        />
                      </div>
                      <div className="flex items-center gap-2 shrink-0">
                        <button
                          onClick={() => commitTagging(mod.id)}
                          className="h-8 px-3 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-white font-medium transition-colors duration-150 cursor-pointer"
                        >
                          Save tag
                        </button>
                        <button
                          onClick={() => setTaggingModId(null)}
                          className="h-8 px-2.5 rounded-lg text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
                        >
                          Cancel
                        </button>
                      </div>
                    </div>
                  </div>
                )}

                {/* Expandable PAK Drawer */}
                {isExpanded && mod.paks.length > 0 && (
                  <div className="drawer-reveal">
                    <div className="px-4 py-3 border-t border-[var(--border-subtle)] bg-[var(--bg-base)] rounded-b-xl space-y-1.5">
                      <div className="text-xs font-medium text-[var(--text-muted)] mb-1">
                        Included pak files
                      </div>
                      {mod.paks.map((pak) => (
                        <label
                          key={pak.relativePath}
                          className="h-8 px-2.5 rounded-md hover:bg-[var(--bg-surface)] flex items-center justify-between gap-2 cursor-pointer text-xs transition-colors duration-150"
                        >
                          <span className="flex items-center gap-2.5 min-w-0">
                            <input
                              type="checkbox"
                              checked={pak.enabled}
                              onChange={(e) =>
                                onToggleModPak(mod.id, pak.relativePath, e.target.checked)
                              }
                              className="accent-[var(--accent-primary)] cursor-pointer"
                            />
                            <span className="font-mono text-[var(--text-primary)] truncate">
                              {pak.relativePath}
                            </span>
                          </span>
                          <span className="flex items-center gap-2 font-mono text-[var(--text-muted)] shrink-0 tabular-nums">
                            {pak.hasUtoc && <span>+utoc</span>}
                            {pak.hasSig && <span>+sig</span>}
                            <span>{formatBytes(pak.sizeBytes)}</span>
                          </span>
                        </label>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      <ModDetailModal
        mod={detailUpdate?.modSummary ?? null}
        installedMod={
          detailUpdate ? (mods.find((m) => m.id === detailUpdate.modId) ?? null) : null
        }
        onClose={() => setDetailUpdate(null)}
        onInstallFile={async (_mod, file, replaceModId) => {
          if (!detailUpdate) return;
          await runUpdate(detailUpdate, file, replaceModId ?? detailUpdate.modId);
          setDetailUpdate(null);
        }}
        installingFileIds={installingFileIds}
      />

      <ConfirmModal
        isOpen={confirmDelete !== null}
        title={
          confirmDelete?.kind === "bulk"
            ? `Delete ${confirmDelete.ids.length} selected mod${confirmDelete.ids.length === 1 ? "" : "s"}?`
            : "Delete mod?"
        }
        description={
          confirmDelete?.kind === "bulk"
            ? `Permanently delete ${confirmDelete.ids.length} selected mod${confirmDelete.ids.length === 1 ? "" : "s"} and their files from disk?`
            : confirmDelete?.kind === "single"
              ? `Permanently delete "${confirmDelete.mod.name}" and its files from disk?`
              : ""
        }
        onConfirm={async () => {
          if (!confirmDelete) return;
          if (confirmDelete.kind === "single") {
            await onDeleteMod(confirmDelete.mod.id);
          } else {
            await onBulkDeleteMods(confirmDelete.ids);
            setSelectedIds(new Set());
          }
        }}
        onCancel={() => setConfirmDelete(null)}
      />
    </div>
  );
};
