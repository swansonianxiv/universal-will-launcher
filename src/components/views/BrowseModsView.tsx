import React, { useState, useEffect, useCallback } from "react";
import {
  Search,
  Download,
  Heart,
  Eye,
  ChevronLeft,
  ChevronRight,
  Loader2,
  AlertCircle,
  Sparkles,
  ImageOff,
  SlidersHorizontal,
} from "lucide-react";
import type {
  AppSettings,
  GameBananaCategory,
  GameBananaFile,
  GameBananaModSummary,
  InstalledGame,
} from "../../types";
import { api } from "../../lib/tauri";
import { formatCompactNumber, formatRelativeUnix } from "../../lib/themes";
import { ModDetailModal } from "../ModDetailModal";

interface BrowseModsViewProps {
  activeGame: InstalledGame | null;
  settings: AppSettings;
  onInstallFile: (mod: GameBananaModSummary, file: GameBananaFile) => Promise<void>;
  onUpdateGameBananaId: (gbId: number) => Promise<void>;
}

export const BrowseModsView: React.FC<BrowseModsViewProps> = ({
  activeGame,
  settings,
  onInstallFile,
  onUpdateGameBananaId,
}) => {
  const [modelType, setModelType] = useState<"Mod" | "Wip" | "Sound">("Mod");
  const [sort, setSort] = useState<"recent" | "popular" | "featured" | "likes">("recent");
  const [searchInput, setSearchInput] = useState("");
  const [activeSearch, setActiveSearch] = useState("");
  const [categoryId, setCategoryId] = useState<number | null>(null);
  const [categories, setCategories] = useState<GameBananaCategory[]>([]);
  const [page, setPage] = useState(1);
  const [totalPages, setTotalPages] = useState(1);
  const [records, setRecords] = useState<GameBananaModSummary[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selectedMod, setSelectedMod] = useState<GameBananaModSummary | null>(null);
  const [installingFileId, setInstallingFileId] = useState<number | null>(null);
  const [manualGbId, setManualGbId] = useState("");

  const gbId = activeGame?.gamebananaId ?? null;

  useEffect(() => {
    setPage(1);
    setCategoryId(null);
    setSearchInput("");
    setActiveSearch("");
    setCategories([]);
  }, [activeGame?.id, modelType]);

  useEffect(() => {
    if (!gbId) return;
    api
      .gbFetchCategories(gbId, modelType)
      .then(setCategories)
      .catch(() => setCategories([]));
  }, [gbId, modelType]);

  const loadFeed = useCallback(async () => {
    if (!gbId) return;
    setLoading(true);
    setError(null);
    try {
      const res = await api.gbFetchFeed({
        gamebananaId: gbId,
        modelType,
        sort,
        page,
        perPage: 18,
        search: activeSearch.trim() || null,
        categoryId,
        includeNsfw: settings.showNsfwMods,
      });
      setRecords(res.records);
      setTotalPages(res.totalPages);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }, [gbId, modelType, sort, page, activeSearch, categoryId, settings.showNsfwMods]);

  useEffect(() => {
    loadFeed();
  }, [loadFeed]);

  if (!activeGame) {
    return (
      <div className="h-full flex items-center justify-center p-8 text-sm text-[var(--text-muted)]">
        Select or add a game first to browse GameBanana mods.
      </div>
    );
  }

  if (!gbId) {
    return (
      <div className="h-full flex items-center justify-center p-8">
        <div className="max-w-md w-full rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-6 text-center space-y-4">
          <Sparkles className="w-10 h-10 mx-auto text-[var(--accent-primary)]" />
          <div>
            <h3 className="text-base font-bold text-[var(--text-primary)]">
              Link a GameBanana Game ID
            </h3>
            <p className="text-xs text-[var(--text-muted)] mt-1.5">
              <span className="text-[var(--text-primary)] font-semibold">{activeGame.name}</span> doesn't have a GameBanana Game ID set yet. Enter its GameBanana Game ID (from the game's URL, e.g. <code className="font-mono">gamebanana.com/games/21179</code>) to browse mods directly.
            </p>
          </div>
          <form
            onSubmit={async (e) => {
              e.preventDefault();
              const num = Number(manualGbId.trim());
              if (num > 0) {
                await onUpdateGameBananaId(num);
                setManualGbId("");
              }
            }}
            className="flex gap-2"
          >
            <input
              type="text"
              value={manualGbId}
              onChange={(e) => setManualGbId(e.target.value)}
              placeholder="GameBanana Game ID (e.g. 21179)"
              className="flex-1 px-3 py-2 rounded-xl bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] focus:outline-none focus:border-[var(--accent-primary)]"
            />
            <button
              type="submit"
              className="px-4 py-2 rounded-xl bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-bold text-white cursor-pointer"
            >
              Link
            </button>
          </form>
        </div>
      </div>
    );
  }

  const handleQuickInstall = async (mod: GameBananaModSummary) => {
    if (mod.files.length === 1) {
      setInstallingFileId(mod.files[0].id);
      try {
        await onInstallFile(mod, mod.files[0]);
      } finally {
        setInstallingFileId(null);
      }
    } else {
      setSelectedMod(mod);
    }
  };

  const handleModalInstall = async (mod: GameBananaModSummary, file: GameBananaFile) => {
    setInstallingFileId(file.id);
    try {
      await onInstallFile(mod, file);
    } finally {
      setInstallingFileId(null);
    }
  };

  return (
    <div className="p-6 space-y-5 max-w-7xl mx-auto">
      {/* Search & Controls Bar */}
      <div className="flex flex-col md:flex-row md:items-center justify-between gap-3">
        <form
          onSubmit={(e) => {
            e.preventDefault();
            setPage(1);
            setCategoryId(null);
            setActiveSearch(searchInput);
          }}
          className="flex items-center gap-2 flex-1 max-w-lg"
        >
          <div className="relative flex-1">
            <Search className="w-4 h-4 text-[var(--text-muted)] absolute left-3 top-1/2 -translate-y-1/2" />
            <input
              type="text"
              value={searchInput}
              onChange={(e) => setSearchInput(e.target.value)}
              placeholder={`Search ${activeGame.shortName} mods on GameBanana...`}
              className="w-full pl-9 pr-3 py-2 rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-primary)]"
            />
          </div>
          <button
            type="submit"
            className="px-4 py-2 rounded-xl bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-bold text-white cursor-pointer"
          >
            Search
          </button>
          {activeSearch && (
            <button
              type="button"
              onClick={() => {
                setSearchInput("");
                setActiveSearch("");
                setPage(1);
              }}
              className="px-3 py-2 rounded-xl bg-[var(--bg-surface)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] text-xs text-[var(--text-secondary)] cursor-pointer"
            >
              Clear
            </button>
          )}
        </form>

        <div className="flex items-center gap-2 flex-wrap">
          {/* Type Tabs */}
          <div className="flex rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-0.5">
            {(["Mod", "Wip", "Sound"] as const).map((t) => (
              <button
                key={t}
                onClick={() => setModelType(t)}
                className={`px-3 py-1.5 rounded-lg text-xs font-semibold transition-colors cursor-pointer ${
                  modelType === t
                    ? "bg-[var(--accent-primary)] text-white"
                    : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                }`}
              >
                {t === "Mod" ? "Mods" : t === "Wip" ? "WiPs" : "Sounds"}
              </button>
            ))}
          </div>

          {/* Sort Dropdown */}
          <div className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)]">
            <SlidersHorizontal className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
            <select
              value={sort}
              onChange={(e) => {
                setSort(e.target.value as typeof sort);
                setPage(1);
              }}
              className="bg-transparent text-xs font-medium text-[var(--text-primary)] focus:outline-none cursor-pointer"
            >
              <option value="recent" className="bg-[var(--bg-surface)]">Recently Updated</option>
              <option value="popular" className="bg-[var(--bg-surface)]">Most Downloaded</option>
              <option value="likes" className="bg-[var(--bg-surface)]">Most Liked</option>
              <option value="featured" className="bg-[var(--bg-surface)]">Featured</option>
            </select>
          </div>
        </div>
      </div>

      {/* Category Chips */}
      {categories.length > 0 && !activeSearch && (
        <div className="flex items-center gap-1.5 overflow-x-auto pb-1">
          <button
            onClick={() => {
              setCategoryId(null);
              setPage(1);
            }}
            className={`px-3 py-1 rounded-full text-xs font-medium shrink-0 transition-colors cursor-pointer ${
              categoryId === null
                ? "bg-[var(--accent-primary)] text-white"
                : "bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] border border-[var(--border-subtle)]"
            }`}
          >
            All Categories
          </button>
          {categories.slice(0, 14).map((cat) => (
            <button
              key={cat.id}
              onClick={() => {
                setCategoryId(cat.id);
                setPage(1);
              }}
              className={`px-3 py-1 rounded-full text-xs font-medium shrink-0 transition-colors cursor-pointer ${
                categoryId === cat.id
                  ? "bg-[var(--accent-primary)] text-white"
                  : "bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] border border-[var(--border-subtle)]"
              }`}
            >
              {cat.name}
            </button>
          ))}
        </div>
      )}

      {/* Error State */}
      {error && (
        <div className="p-4 rounded-xl bg-red-500/10 border border-red-500/30 flex items-center justify-between gap-3 text-xs text-red-300">
          <span className="flex items-center gap-2">
            <AlertCircle className="w-4 h-4 shrink-0" />
            <span>{error}</span>
          </span>
          <button
            onClick={loadFeed}
            className="px-3 py-1 rounded-lg bg-red-500/20 hover:bg-red-500/30 text-white font-semibold cursor-pointer"
          >
            Retry
          </button>
        </div>
      )}

      {/* Loading / Grid */}
      {loading ? (
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
          {Array.from({ length: 9 }).map((_, idx) => (
            <div
              key={idx}
              className="rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] overflow-hidden animate-pulse"
            >
              <div className="aspect-video bg-[var(--bg-elevated)]" />
              <div className="p-4 space-y-2.5">
                <div className="h-4 bg-[var(--bg-elevated)] rounded w-3/4" />
                <div className="h-3 bg-[var(--bg-elevated)] rounded w-1/2" />
              </div>
            </div>
          ))}
        </div>
      ) : records.length === 0 ? (
        <div className="py-16 text-center text-sm text-[var(--text-muted)]">
          No mods found matching your criteria.
        </div>
      ) : (
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
          {records.map((mod) => {
            const busy = mod.files.some((f) => f.id === installingFileId);
            return (
              <div
                key={`${mod.modelType}-${mod.id}`}
                className="group rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] hover:border-[var(--accent-primary)]/50 overflow-hidden flex flex-col transition-all hover:shadow-[0_8px_28px_-12px_var(--accent-glow)]"
              >
                {/* Thumbnail */}
                <div
                  onClick={() => setSelectedMod(mod)}
                  className="relative aspect-video bg-[var(--bg-base)] overflow-hidden cursor-pointer"
                >
                  {mod.previewImage ? (
                    <img
                      src={mod.previewImage}
                      alt={mod.name}
                      loading="lazy"
                      className="w-full h-full object-cover group-hover:scale-105 transition-transform duration-300"
                    />
                  ) : (
                    <div className="w-full h-full flex items-center justify-center text-[var(--text-muted)]">
                      <ImageOff className="w-8 h-8 opacity-40" />
                    </div>
                  )}

                  <div className="absolute top-2.5 left-2.5 flex items-center gap-1.5">
                    <span className="px-2 py-0.5 rounded-md bg-black/75 backdrop-blur-sm text-[10px] font-semibold text-sky-300 border border-white/10">
                      {mod.category}
                    </span>
                    {mod.isNsfw && (
                      <span className="px-1.5 py-0.5 rounded-md bg-red-600/90 text-[10px] font-bold text-white">
                        NSFW
                      </span>
                    )}
                  </div>

                  {mod.dateUpdated > 0 && (
                    <span className="absolute bottom-2 right-2 px-2 py-0.5 rounded-md bg-black/70 text-[10px] text-slate-200">
                      {formatRelativeUnix(mod.dateUpdated)}
                    </span>
                  )}
                </div>

                {/* Body */}
                <div className="p-4 flex-1 flex flex-col justify-between gap-3">
                  <div>
                    <h3
                      onClick={() => setSelectedMod(mod)}
                      className="text-sm font-bold text-[var(--text-primary)] line-clamp-1 hover:text-[var(--accent-primary)] cursor-pointer"
                    >
                      {mod.name}
                    </h3>
                    <div className="text-[11px] text-[var(--text-muted)] mt-0.5 truncate">
                      by <span className="text-[var(--text-secondary)]">{mod.author}</span>
                    </div>
                    {mod.description && (
                      <p className="text-xs text-[var(--text-secondary)] mt-2 line-clamp-2 leading-relaxed">
                        {mod.description}
                      </p>
                    )}
                  </div>

                  <div className="pt-2.5 border-t border-[var(--border-subtle)] flex items-center justify-between gap-2">
                    <div className="flex items-center gap-3 text-[11px] text-[var(--text-muted)]">
                      <span className="flex items-center gap-1">
                        <Download className="w-3 h-3" />
                        {formatCompactNumber(mod.downloads)}
                      </span>
                      <span className="flex items-center gap-1">
                        <Heart className="w-3 h-3" />
                        {formatCompactNumber(mod.likes)}
                      </span>
                      <span className="flex items-center gap-1">
                        <Eye className="w-3 h-3" />
                        {formatCompactNumber(mod.views)}
                      </span>
                    </div>

                    <button
                      disabled={mod.files.length === 0 || installingFileId !== null}
                      onClick={() => handleQuickInstall(mod)}
                      className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-[11px] font-bold text-white disabled:opacity-40 cursor-pointer"
                    >
                      {busy ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <Download className="w-3.5 h-3.5" />
                      )}
                      <span>
                        {mod.files.length > 1
                          ? `Files (${mod.files.length})`
                          : mod.files.length === 1
                            ? "Install"
                            : "No Files"}
                      </span>
                    </button>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* Pagination */}
      {totalPages > 1 && (
        <div className="flex items-center justify-center gap-3 pt-2">
          <button
            disabled={page <= 1 || loading}
            onClick={() => setPage((p) => Math.max(1, p - 1))}
            className="flex items-center gap-1 px-3 py-1.5 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-xs font-medium text-[var(--text-primary)] disabled:opacity-40 cursor-pointer"
          >
            <ChevronLeft className="w-4 h-4" />
            <span>Previous</span>
          </button>
          <span className="text-xs font-semibold text-[var(--text-secondary)]">
            Page {page} of {totalPages}
          </span>
          <button
            disabled={page >= totalPages || loading}
            onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
            className="flex items-center gap-1 px-3 py-1.5 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-xs font-medium text-[var(--text-primary)] disabled:opacity-40 cursor-pointer"
          >
            <span>Next</span>
            <ChevronRight className="w-4 h-4" />
          </button>
        </div>
      )}

      <ModDetailModal
        mod={selectedMod}
        onClose={() => setSelectedMod(null)}
        onInstallFile={handleModalInstall}
        installingFileId={installingFileId}
      />
    </div>
  );
};
