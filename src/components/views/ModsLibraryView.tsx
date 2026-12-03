import React, { useState } from "react";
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
  Sparkles,
} from "lucide-react";
import type { InstalledGame, ModConflict, ModItem } from "../../types";
import { formatBytes, formatPriorityPrefix } from "../../lib/themes";

interface ModsLibraryViewProps {
  activeGame: InstalledGame | null;
  mods: ModItem[];
  conflicts: ModConflict[];
  onToggleMod: (modId: string, enabled: boolean) => Promise<void>;
  onToggleModPak: (modId: string, relativePath: string, enabled: boolean) => Promise<void>;
  onReorderMods: (orderedIds: string[]) => Promise<void>;
  onRenameMod: (modId: string, newName: string) => Promise<void>;
  onDeleteMod: (modId: string) => Promise<void>;
  onImportArchive: () => Promise<void>;
  onImportFolder: () => Promise<void>;
  onOpenPath: (path: string) => void;
  onDeploy: () => Promise<void>;
  isDeploying: boolean;
}

export const ModsLibraryView: React.FC<ModsLibraryViewProps> = ({
  activeGame,
  mods,
  conflicts,
  onToggleMod,
  onToggleModPak,
  onReorderMods,
  onRenameMod,
  onDeleteMod,
  onImportArchive,
  onImportFolder,
  onOpenPath,
  onDeploy,
  isDeploying,
}) => {
  const [search, setSearch] = useState("");
  const [filter, setFilter] = useState<"all" | "enabled" | "disabled" | "conflicts">("all");
  const [expandedModId, setExpandedModId] = useState<string | null>(null);
  const [editingModId, setEditingModId] = useState<string | null>(null);
  const [editingName, setEditingName] = useState("");
  const [draggedId, setDraggedId] = useState<string | null>(null);
  const [showConflictsPanel, setShowConflictsPanel] = useState(true);

  if (!activeGame) {
    return (
      <div className="h-full flex items-center justify-center p-8 text-sm text-[var(--text-muted)]">
        Select or add a game first to manage its mods.
      </div>
    );
  }

  const conflictingModIds = new Set<string>();
  conflicts.forEach((c) => {
    conflictingModIds.add(c.modAId);
    conflictingModIds.add(c.modBId);
  });

  const sortedMods = [...mods].sort((a, b) => a.priority - b.priority);

  // Map enabled mods to their exact Unverum deploy prefix (a, b, c...)
  const priorityPrefixMap = new Map<string, string>();
  let enabledIdx = 0;
  for (const m of sortedMods) {
    if (m.enabled && m.paks.some((p) => p.enabled)) {
      priorityPrefixMap.set(m.id, formatPriorityPrefix(enabledIdx));
      enabledIdx++;
    }
  }

  const filteredMods = sortedMods.filter((m) => {
    if (filter === "enabled" && !m.enabled) return false;
    if (filter === "disabled" && m.enabled) return false;
    if (filter === "conflicts" && !conflictingModIds.has(m.id)) return false;
    if (search.trim()) {
      const q = search.toLowerCase();
      return (
        m.name.toLowerCase().includes(q) ||
        (m.author && m.author.toLowerCase().includes(q)) ||
        (m.category && m.category.toLowerCase().includes(q))
      );
    }
    return true;
  });

  const moveMod = async (modId: string, delta: -1 | 1) => {
    const ids = sortedMods.map((m) => m.id);
    const idx = ids.indexOf(modId);
    const target = idx + delta;
    if (idx === -1 || target < 0 || target >= ids.length) return;
    [ids[idx], ids[target]] = [ids[target], ids[idx]];
    await onReorderMods(ids);
  };

  const handleDropOnRow = async (targetId: string) => {
    if (!draggedId || draggedId === targetId) {
      setDraggedId(null);
      return;
    }
    const ids = sortedMods.map((m) => m.id);
    const fromIdx = ids.indexOf(draggedId);
    const toIdx = ids.indexOf(targetId);
    if (fromIdx === -1 || toIdx === -1) {
      setDraggedId(null);
      return;
    }
    ids.splice(fromIdx, 1);
    ids.splice(toIdx, 0, draggedId);
    setDraggedId(null);
    await onReorderMods(ids);
  };

  const commitRename = async (modId: string) => {
    if (editingName.trim()) {
      await onRenameMod(modId, editingName.trim());
    }
    setEditingModId(null);
  };

  const canReorder = filter === "all" && search.trim() === "";

  return (
    <div className="p-6 space-y-5 max-w-6xl mx-auto">
      {/* Toolbar */}
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
        <div className="flex items-center gap-2 flex-1 max-w-md">
          <div className="relative flex-1">
            <Search className="w-4 h-4 text-[var(--text-muted)] absolute left-3 top-1/2 -translate-y-1/2" />
            <input
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search installed mods, authors, categories..."
              className="w-full pl-9 pr-3 py-2 rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-primary)]"
            />
          </div>
        </div>

        <div className="flex items-center gap-2 flex-wrap">
          <button
            onClick={onImportArchive}
            className="flex items-center gap-1.5 px-3 py-2 rounded-xl bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-bold text-white shadow-[0_2px_12px_-2px_var(--accent-glow)] cursor-pointer"
          >
            <Plus className="w-3.5 h-3.5" />
            <span>Import Archive / PAK</span>
          </button>
          <button
            onClick={onImportFolder}
            className="flex items-center gap-1.5 px-3 py-2 rounded-xl bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-xs font-semibold text-[var(--text-primary)] cursor-pointer"
          >
            <FolderPlus className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
            <span>Import Folder</span>
          </button>
          <button
            onClick={onDeploy}
            disabled={isDeploying}
            className="flex items-center gap-1.5 px-3 py-2 rounded-xl bg-[var(--accent-soft)] hover:bg-[var(--accent-primary)]/25 border border-[var(--accent-primary)]/30 text-xs font-semibold text-[var(--accent-primary)] cursor-pointer disabled:opacity-50"
          >
            <Hammer className="w-3.5 h-3.5" />
            <span>{isDeploying ? "Building..." : "Deploy to ~mods"}</span>
          </button>
        </div>
      </div>

      {/* Filter Pills + Tip */}
      <div className="flex items-center justify-between gap-3 flex-wrap">
        <div className="flex items-center gap-1.5">
          {(
            [
              ["all", `All (${mods.length})`],
              ["enabled", `Enabled (${mods.filter((m) => m.enabled).length})`],
              ["disabled", `Disabled (${mods.filter((m) => !m.enabled).length})`],
              ["conflicts", `Conflicts (${conflictingModIds.size})`],
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              onClick={() => setFilter(key)}
              className={`px-3 py-1 rounded-lg text-xs font-medium transition-colors cursor-pointer ${
                filter === key
                  ? "bg-[var(--accent-soft)] text-[var(--accent-primary)] border border-[var(--accent-primary)]/30"
                  : "bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] border border-[var(--border-subtle)]"
              }`}
            >
              {label}
            </button>
          ))}
        </div>

        <span className="text-[11px] text-[var(--text-muted)]">
          Drag rows to change load order • Drop .zip/.7z/.rar/.pak files anywhere to import
        </span>
      </div>

      {/* Conflicts Banner */}
      {conflicts.length > 0 && (
        <div className="rounded-xl bg-amber-500/10 border border-amber-500/30 overflow-hidden">
          <button
            onClick={() => setShowConflictsPanel((v) => !v)}
            className="w-full px-4 py-2.5 flex items-center justify-between text-xs font-semibold text-amber-300 cursor-pointer"
          >
            <span className="flex items-center gap-2">
              <AlertTriangle className="w-4 h-4 shrink-0" />
              <span>
                {conflicts.length} potential file conflict{conflicts.length > 1 ? "s" : ""} detected among enabled mods
              </span>
            </span>
            {showConflictsPanel ? <ChevronDown className="w-4 h-4" /> : <ChevronRight className="w-4 h-4" />}
          </button>
          {showConflictsPanel && (
            <div className="px-4 pb-3 space-y-1.5 border-t border-amber-500/20 pt-2.5">
              {conflicts.map((c, idx) => (
                <div
                  key={idx}
                  className="text-xs text-amber-200/90 flex flex-col sm:flex-row sm:items-center justify-between gap-1 bg-black/20 px-3 py-2 rounded-lg"
                >
                  <div>
                    <span className="font-semibold text-white">{c.modAName}</span>
                    <span className="text-amber-400 mx-1.5">vs</span>
                    <span className="font-semibold text-white">{c.modBName}</span>
                  </div>
                  <div className="text-[11px] font-mono text-amber-300/90 truncate">
                    {c.conflictingFiles.slice(0, 3).join(", ")}
                    {c.conflictingFiles.length > 3 ? ` +${c.conflictingFiles.length - 3} more` : ""}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {/* Mods List */}
      {filteredMods.length === 0 ? (
        <div className="rounded-2xl bg-[var(--bg-surface)] border border-dashed border-[var(--border-strong)] p-12 text-center space-y-3">
          <Sparkles className="w-10 h-10 mx-auto text-[var(--accent-primary)] opacity-60" />
          <div className="text-sm font-bold text-[var(--text-primary)]">
            {mods.length === 0 ? "Your mod library is empty" : "No mods match your filter"}
          </div>
          <p className="text-xs text-[var(--text-muted)] max-w-md mx-auto">
            {mods.length === 0
              ? "Drag & drop .zip, .7z, .rar, or .pak files into this window, click Import Archive, or install mods directly from Browse Mods."
              : "Try clearing your search query or switching filter tabs."}
          </p>
        </div>
      ) : (
        <div className="space-y-2">
          {filteredMods.map((mod, idx) => {
            const hasConflict = conflictingModIds.has(mod.id);
            const isExpanded = expandedModId === mod.id;
            const prefix = priorityPrefixMap.get(mod.id);

            return (
              <div
                key={mod.id}
                draggable={canReorder}
                onDragStart={() => setDraggedId(mod.id)}
                onDragOver={(e) => {
                  if (canReorder) e.preventDefault();
                }}
                onDrop={() => handleDropOnRow(mod.id)}
                className={`rounded-xl border transition-all ${
                  draggedId === mod.id
                    ? "opacity-40 border-[var(--accent-primary)]"
                    : mod.enabled
                      ? "bg-[var(--bg-surface)] border-[var(--border-subtle)] hover:border-[var(--border-strong)]"
                      : "bg-[var(--bg-surface)]/50 border-[var(--border-subtle)]/60 opacity-75 hover:opacity-100"
                }`}
              >
                <div className="p-3 flex items-center gap-3">
                  {/* Drag Handle + Load Order */}
                  <div className="flex items-center gap-1.5 shrink-0">
                    {canReorder && (
                      <GripVertical className="w-4 h-4 text-[var(--text-muted)] cursor-grab active:cursor-grabbing" />
                    )}
                    <div className="w-9 text-center">
                      <div className="text-[11px] font-bold text-[var(--text-secondary)]">
                        #{idx + 1}
                      </div>
                      {prefix && (
                        <div
                          title={`Unverum ~mods priority folder: ~mods/${prefix}/`}
                          className="text-[9px] font-mono text-[var(--accent-primary)]"
                        >
                          /{prefix}/
                        </div>
                      )}
                    </div>
                  </div>

                  {/* Enable Toggle Switch */}
                  <button
                    role="switch"
                    aria-checked={mod.enabled}
                    onClick={() => onToggleMod(mod.id, !mod.enabled)}
                    className={`w-10 h-5.5 rounded-full relative transition-colors shrink-0 cursor-pointer ${
                      mod.enabled
                        ? "bg-[var(--accent-primary)] shadow-[0_0_12px_var(--accent-glow)]"
                        : "bg-[var(--bg-elevated)] border border-[var(--border-strong)]"
                    }`}
                  >
                    <span
                      className={`block w-4 h-4 rounded-full bg-white shadow transition-transform absolute top-0.5 ${
                        mod.enabled ? "translate-x-5" : "translate-x-0.5"
                      }`}
                    />
                  </button>

                  {/* Thumbnail */}
                  {mod.previewUrl ? (
                    <img
                      src={mod.previewUrl}
                      alt={mod.name}
                      className="w-16 h-10 object-cover rounded-lg border border-[var(--border-subtle)] shrink-0 bg-[var(--bg-base)]"
                    />
                  ) : (
                    <div className="w-16 h-10 rounded-lg bg-[var(--bg-elevated)] border border-[var(--border-subtle)] flex items-center justify-center text-[var(--text-muted)] shrink-0">
                      <Package className="w-4 h-4" />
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
                          className="px-2 py-1 rounded bg-[var(--bg-base)] border border-[var(--accent-primary)] text-xs text-[var(--text-primary)] focus:outline-none w-64"
                        />
                        <button
                          onClick={() => commitRename(mod.id)}
                          className="p-1 text-emerald-400 hover:bg-emerald-500/15 rounded cursor-pointer"
                        >
                          <Check className="w-3.5 h-3.5" />
                        </button>
                        <button
                          onClick={() => setEditingModId(null)}
                          className="p-1 text-[var(--text-muted)] hover:bg-[var(--bg-hover)] rounded cursor-pointer"
                        >
                          <X className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    ) : (
                      <div className="flex items-center gap-2 min-w-0">
                        <span className="text-sm font-semibold text-[var(--text-primary)] truncate">
                          {mod.name}
                        </span>
                        {hasConflict && (
                          <span
                            title="Shares files with another enabled mod"
                            className="flex items-center gap-1 text-[10px] font-bold px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-400 shrink-0"
                          >
                            <AlertTriangle className="w-3 h-3" /> Conflict
                          </span>
                        )}
                      </div>
                    )}

                    <div className="flex items-center gap-2 mt-1 flex-wrap text-[11px] text-[var(--text-muted)]">
                      {mod.author && <span>by {mod.author}</span>}
                      {mod.category && (
                        <span className="px-1.5 py-0.2 rounded bg-[var(--bg-elevated)] text-[var(--text-secondary)]">
                          {mod.category}
                        </span>
                      )}
                      <span>{formatBytes(mod.sizeBytes)}</span>
                      <span>•</span>
                      <span>
                        {mod.paks.filter((p) => p.enabled).length}/{mod.paks.length} pak(s)
                      </span>
                      {mod.paks.some((p) => p.hasUtoc) && (
                        <span className="px-1.5 py-0.2 rounded bg-sky-500/15 text-sky-300 font-semibold">
                          UTOC
                        </span>
                      )}
                      {mod.hasSzModlib && (
                        <span className="px-1.5 py-0.2 rounded bg-indigo-500/15 text-indigo-300 font-semibold">
                          SZModLib
                        </span>
                      )}
                      {mod.hasUe4ss && (
                        <span className="px-1.5 py-0.2 rounded bg-purple-500/15 text-purple-300 font-semibold">
                          UE4SS
                        </span>
                      )}
                      {mod.hasAssetReplacements && (
                        <span className="px-1.5 py-0.2 rounded bg-emerald-500/15 text-emerald-300 font-semibold">
                          Media/Audio
                        </span>
                      )}
                    </div>
                  </div>

                  {/* Row Actions */}
                  <div className="flex items-center gap-1 shrink-0">
                    {mod.paks.length > 0 && (
                      <button
                        title="Configure individual PAK files"
                        onClick={() => setExpandedModId(isExpanded ? null : mod.id)}
                        className={`p-1.5 rounded-lg text-xs flex items-center gap-0.5 transition-colors cursor-pointer ${
                          isExpanded
                            ? "bg-[var(--accent-soft)] text-[var(--accent-primary)]"
                            : "text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)]"
                        }`}
                      >
                        {isExpanded ? <ChevronDown className="w-4 h-4" /> : <ChevronRight className="w-4 h-4" />}
                      </button>
                    )}

                    {canReorder && (
                      <>
                        <button
                          title="Move higher priority"
                          disabled={idx === 0}
                          onClick={() => moveMod(mod.id, -1)}
                          className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] disabled:opacity-30 cursor-pointer"
                        >
                          <ArrowUp className="w-3.5 h-3.5" />
                        </button>
                        <button
                          title="Move lower priority"
                          disabled={idx === filteredMods.length - 1}
                          onClick={() => moveMod(mod.id, 1)}
                          className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] disabled:opacity-30 cursor-pointer"
                        >
                          <ArrowDown className="w-3.5 h-3.5" />
                        </button>
                      </>
                    )}

                    <button
                      title="Rename mod"
                      onClick={() => {
                        setEditingModId(mod.id);
                        setEditingName(mod.name);
                      }}
                      className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
                    >
                      <Edit3 className="w-3.5 h-3.5" />
                    </button>

                    <button
                      title="Open mod folder"
                      onClick={() => onOpenPath(mod.folderPath)}
                      className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
                    >
                      <FolderOpen className="w-3.5 h-3.5" />
                    </button>

                    {mod.homepageUrl && (
                      <button
                        title="Open GameBanana page"
                        onClick={() => openUrl(mod.homepageUrl!)}
                        className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--accent-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
                      >
                        <ExternalLink className="w-3.5 h-3.5" />
                      </button>
                    )}

                    <button
                      title="Delete mod"
                      onClick={() => onDeleteMod(mod.id)}
                      className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--danger)] hover:bg-red-500/10 cursor-pointer"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>

                {/* Expandable PAK Selector (Unverum Configure Paks equivalent) */}
                {isExpanded && mod.paks.length > 0 && (
                  <div className="px-4 pb-3 pt-2 border-t border-[var(--border-subtle)] bg-[var(--bg-base)]/40 rounded-b-xl space-y-1.5">
                    <div className="text-[10px] font-bold uppercase tracking-wider text-[var(--text-muted)] mb-1">
                      Included PAK Archives (toggle individual variants)
                    </div>
                    {mod.paks.map((pak) => (
                      <label
                        key={pak.relativePath}
                        className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg hover:bg-[var(--bg-hover)]/50 cursor-pointer text-xs"
                      >
                        <span className="flex items-center gap-2 min-w-0">
                          <input
                            type="checkbox"
                            checked={pak.enabled}
                            onChange={(e) =>
                              onToggleModPak(mod.id, pak.relativePath, e.target.checked)
                            }
                            className="accent-[var(--accent-primary)] rounded cursor-pointer"
                          />
                          <span className="font-mono text-[11px] text-[var(--text-primary)] truncate">
                            {pak.relativePath}
                          </span>
                        </span>
                        <span className="flex items-center gap-1.5 text-[10px] text-[var(--text-muted)] shrink-0">
                          {pak.hasUtoc && (
                            <span className="px-1 py-0.2 rounded bg-sky-500/15 text-sky-300">
                              +utoc/ucas
                            </span>
                          )}
                          {pak.hasSig && (
                            <span className="px-1 py-0.2 rounded bg-emerald-500/15 text-emerald-300">
                              +sig
                            </span>
                          )}
                          <span>{formatBytes(pak.sizeBytes)}</span>
                        </span>
                      </label>
                    ))}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};
