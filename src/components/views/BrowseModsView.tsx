import React, { useState, useEffect, useCallback, useMemo, useRef } from "react";
import {
  Search,
  Download,
  Heart,
  Eye,
  ChevronLeft,
  ChevronRight,
  Loader2,
  AlertCircle,
  ImageOff,
  SlidersHorizontal,
  RefreshCw,
  X,
  Users,
  Music,
  Wrench,
  Layers,
  Link2,
} from "lucide-react";
import type {
  GameBananaCategory,
  GameBananaFile,
  GameBananaModSummary,
  ModItem,
} from "../../types";
import { useApp } from "../../lib/AppContext";
import { createLatestRequestGuard } from "../../lib/appStore";
import { formatCompactNumber, formatRelativeUnix } from "../../lib/format";
import { ModDetailModal } from "../ModDetailModal";
import { CustomSelect } from "../CustomSelect";

export const BrowseModsView: React.FC = () => {
  const {
    client,
    activeGame,
    activeGameMods: installedMods,
    settings,
    installGameBananaFile,
    updateGameSettings,
  } = useApp();
  const onInstallFile = (
    mod: GameBananaModSummary,
    file: GameBananaFile,
    replaceModId?: string,
  ) => installGameBananaFile(mod, file, undefined, replaceModId);
  const onUpdateGameBananaId = async (gbId: number) => {
    if (!activeGame) return;
    await updateGameSettings({ gameId: activeGame.id, gamebananaId: gbId });
  };
  const [modelType, setModelType] = useState<"Mod" | "Wip" | "Sound">("Mod");
  const [sort, setSort] = useState<"recent" | "popular" | "likes" | "featured" | "newest">(
    "recent",
  );
  const [perPage, setPerPage] = useState<number>(18);
  const [searchInput, setSearchInput] = useState("");
  const [activeSearch, setActiveSearch] = useState("");

  const [allCategories, setAllCategories] = useState<GameBananaCategory[]>([]);
  const [loadingCats, setLoadingCats] = useState(false);
  const [rootCategoryId, setRootCategoryId] = useState<number | null>(null);
  const [subCategoryId, setSubCategoryId] = useState<number | null>(null);
  const [subCategoryCounts, setSubCategoryCounts] = useState<Record<number, number>>({});
  const [subFilterQuery, setSubFilterQuery] = useState("");
  const [quickJumpQuery, setQuickJumpQuery] = useState("");
  const [showAllSubcats, setShowAllSubcats] = useState(false);

  const [hideZerospark, setHideZerospark] = useState(false);
  const [hideColorz, setHideColorz] = useState(false);

  const [page, setPage] = useState(1);
  const [totalPages, setTotalPages] = useState(1);
  const [totalRecords, setTotalRecords] = useState(0);
  const [records, setRecords] = useState<GameBananaModSummary[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selectedMod, setSelectedMod] = useState<GameBananaModSummary | null>(null);
  const [installingFileIds, setInstallingFileIds] = useState<Set<number>>(() => new Set());
  const [manualGbId, setManualGbId] = useState("");

  const catsGuardRef = useRef(createLatestRequestGuard());
  const subCountsGuardRef = useRef(createLatestRequestGuard());
  const feedGuardRef = useRef(createLatestRequestGuard());
  const avgLoadMsRef = useRef(1800);
  const [loadProgress, setLoadProgress] = useState(0);
  const [loadEtaSec, setLoadEtaSec] = useState<number | null>(null);

  const isBusyLoading = loading || loadingCats;

  useEffect(() => {
    if (!isBusyLoading) {
      setLoadProgress(0);
      setLoadEtaSec(null);
      return;
    }
    const startedAt = performance.now();
    const expectedMs = Math.max(600, avgLoadMsRef.current);
    setLoadProgress(8);
    setLoadEtaSec(Math.max(0.1, expectedMs / 1000));

    const timer = window.setInterval(() => {
      const elapsed = performance.now() - startedAt;
      const ratio = elapsed / expectedMs;
      // Smooth ease-out up to 85% within expected time, then gentle creep to 95%
      const pct =
        ratio <= 1
          ? Math.round(8 + (1 - Math.pow(1 - ratio, 2)) * 77)
          : Math.min(95, Math.round(85 + (1 - Math.exp(-(ratio - 1) * 0.7)) * 10));
      setLoadProgress(pct);
      const remSec = (expectedMs - elapsed) / 1000;
      setLoadEtaSec(remSec > 0.15 ? remSec : 0);
    }, 80);

    return () => window.clearInterval(timer);
  }, [isBusyLoading]);

  const gbId = activeGame?.gamebananaId ?? null;
  const isSparkingZero = Boolean(activeGame?.supportsSzModlib);

  useEffect(() => {
    setPage(1);
    setRootCategoryId(null);
    setSubCategoryId(null);
    setSubFilterQuery("");
    setQuickJumpQuery("");
    setShowAllSubcats(false);
    setSubCategoryCounts({});
    setAllCategories([]);
  }, [modelType]);

  const loadCategories = useCallback(async () => {
    if (!gbId) return;
    const isLatest = catsGuardRef.current.next();
    setLoadingCats(true);
    try {
      const cats = await client.gbFetchCategories(gbId, modelType);
      if (isLatest()) {
        setAllCategories(cats);
      }
    } catch {
      if (isLatest()) {
        setAllCategories([]);
      }
    } finally {
      if (isLatest()) {
        setLoadingCats(false);
      }
    }
  }, [client, gbId, modelType]);

  useEffect(() => {
    loadCategories();
  }, [loadCategories]);

  useEffect(() => {
    const isLatest = subCountsGuardRef.current.next();
    if (!rootCategoryId) {
      setSubCategoryCounts({});
      return;
    }
    client
      .gbFetchSubcategoryCounts(modelType, rootCategoryId)
      .then((counts) => {
        if (!isLatest()) return;
        const parsed: Record<number, number> = {};
        for (const [k, v] of Object.entries(counts)) {
          parsed[Number(k)] = v;
        }
        setSubCategoryCounts(parsed);
      })
      .catch(() => {
        if (isLatest()) {
          setSubCategoryCounts({});
        }
      });
  }, [client, rootCategoryId, modelType]);

  const rootCategories = useMemo(
    () => allCategories.filter((c) => c.parentId === 0),
    [allCategories],
  );

  const categoryById = useMemo(() => {
    const map = new Map<number, GameBananaCategory>();
    for (const c of allCategories) {
      map.set(c.id, c);
    }
    return map;
  }, [allCategories]);

  const subCategoriesForSelectedRoot = useMemo(() => {
    if (!rootCategoryId) return [];
    const list = allCategories.filter((c) => c.parentId === rootCategoryId);
    const q = subFilterQuery.trim().toLowerCase();
    const filtered = q ? list.filter((c) => c.name.toLowerCase().includes(q)) : list;
    return filtered.sort((a, b) => a.name.localeCompare(b.name));
  }, [allCategories, rootCategoryId, subFilterQuery]);

  const allChildCategories = useMemo(() => {
    return allCategories
      .filter((c) => c.parentId !== 0)
      .map((c) => ({
        ...c,
        parentName: categoryById.get(c.parentId)?.name ?? "Category",
      }))
      .sort((a, b) => a.name.localeCompare(b.name));
  }, [allCategories, categoryById]);

  const quickJumpMatches = useMemo(() => {
    const q = quickJumpQuery.trim().toLowerCase();
    if (!q) return [];
    return allChildCategories
      .filter(
        (c) =>
          c.name.toLowerCase().includes(q) || c.parentName.toLowerCase().includes(q),
      )
      .slice(0, 12);
  }, [allChildCategories, quickJumpQuery]);

  const loadFeed = useCallback(async () => {
    if (!gbId) return;
    const isLatest = feedGuardRef.current.next();
    const startedAt = performance.now();
    setLoading(true);
    setError(null);
    try {
      const res = await client.gbFetchFeed({
        gamebananaId: gbId,
        modelType,
        sort,
        page,
        perPage,
        search: activeSearch.trim() || null,
        categoryId: rootCategoryId,
        subCategoryId,
        includeNsfw: settings.showNsfwMods,
        hideZerospark: isSparkingZero ? hideZerospark : false,
        hideColorz: isSparkingZero ? hideColorz : false,
      });
      if (isLatest()) {
        const elapsed = performance.now() - startedAt;
        avgLoadMsRef.current = Math.min(
          10000,
          Math.max(500, avgLoadMsRef.current * 0.6 + elapsed * 0.4),
        );
        setRecords(res.records);
        setTotalPages(res.totalPages);
        setTotalRecords(res.totalRecords);
      }
    } catch (e) {
      if (isLatest()) {
        setError(String(e));
      }
    } finally {
      if (isLatest()) {
        setLoading(false);
      }
    }
  }, [
    client,
    gbId,
    modelType,
    sort,
    page,
    perPage,
    activeSearch,
    rootCategoryId,
    subCategoryId,
    settings.showNsfwMods,
    isSparkingZero,
    hideZerospark,
    hideColorz,
  ]);

  useEffect(() => {
    loadFeed();
  }, [loadFeed]);

  const installedByGbId = useMemo(() => {
    const map = new Map<number, ModItem>();
    for (const m of installedMods) {
      if (m.gamebananaModId !== null) {
        map.set(m.gamebananaModId, m);
      }
    }
    return map;
  }, [installedMods]);

  const handleCloseModal = useCallback(() => setSelectedMod(null), []);

  if (!activeGame) {
    return (
      <div className="h-full flex items-center justify-center p-8 text-sm text-[var(--text-muted)]">
        Select or add a game to browse GameBanana
      </div>
    );
  }

  if (!gbId) {
    return (
      <div className="h-full flex items-center justify-center p-8 view-enter">
        <div className="max-w-md w-full rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-6 space-y-4">
          <div className="space-y-1.5">
            <Link2 className="w-5 h-5 text-[var(--text-muted)]" strokeWidth={1.5} />
            <h3 className="text-base font-medium text-[var(--text-primary)]">
              Link a GameBanana game ID
            </h3>
            <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
              {activeGame.name} has no GameBanana ID set yet. Enter the numeric ID from its GameBanana URL (for example, <code className="font-mono">gamebanana.com/games/11534</code>).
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
              placeholder="GameBanana ID"
              className="flex-1 h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
            />
            <button
              type="submit"
              className="h-9 px-4 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-medium text-white transition-colors duration-150 cursor-pointer"
            >
              Link
            </button>
          </form>
        </div>
      </div>
    );
  }

  const installWithQueue = async (
    mod: GameBananaModSummary,
    file: GameBananaFile,
    replaceModId?: string,
  ) => {
    setInstallingFileIds((prev) => {
      const next = new Set(prev);
      next.add(file.id);
      return next;
    });
    try {
      await onInstallFile(mod, file, replaceModId);
    } finally {
      setInstallingFileIds((prev) => {
        const next = new Set(prev);
        next.delete(file.id);
        return next;
      });
    }
  };

  const handleQuickInstall = async (mod: GameBananaModSummary, installedMod: ModItem | null) => {
    if (mod.files.length === 1) {
      await installWithQueue(mod, mod.files[0], installedMod?.id);
    } else {
      setSelectedMod(mod);
    }
  };

  const handleModalInstall = async (
    mod: GameBananaModSummary,
    file: GameBananaFile,
    replaceModId?: string,
  ) => {
    await installWithQueue(mod, file, replaceModId);
  };

  const handleRefreshAll = async () => {
    await client.gbClearCache();
    await loadCategories();
    await loadFeed();
  };

  const selectedRootObj = rootCategoryId ? categoryById.get(rootCategoryId) : null;
  const selectedSubObj = subCategoryId ? categoryById.get(subCategoryId) : null;
  const visibleSubcats = showAllSubcats
    ? subCategoriesForSelectedRoot
    : subCategoriesForSelectedRoot.slice(0, 24);

  return (
    <div className="p-6 space-y-4 max-w-7xl mx-auto view-enter">
      {/* Row 1: Search, Model Type, Sort, Per Page */}
      <div className="flex flex-col lg:flex-row lg:items-center justify-between gap-3">
        <form
          onSubmit={(e) => {
            e.preventDefault();
            setPage(1);
            setActiveSearch(searchInput);
          }}
          className="flex items-center gap-2 flex-1 max-w-md"
        >
          <div className="relative flex-1">
            <Search
              className="w-4 h-4 text-[var(--text-muted)] absolute left-3 top-1/2 -translate-y-1/2"
              strokeWidth={1.5}
            />
            <input
              type="text"
              value={searchInput}
              onChange={(e) => setSearchInput(e.target.value)}
              placeholder={
                selectedSubObj
                  ? `Search ${selectedSubObj.name}`
                  : selectedRootObj
                    ? `Search ${selectedRootObj.name}`
                    : "Search GameBanana"
              }
              className="w-full h-9 pl-9 pr-3 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
            />
          </div>
          <button
            type="submit"
            className="h-9 px-3.5 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
          >
            Search
          </button>
        </form>

        <div className="flex items-center gap-2 flex-wrap">
          <div className="flex rounded-lg bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-0.5">
            {(
              [
                ["Mod", "Mods", <Layers key="m" className="w-4 h-4" strokeWidth={1.5} />],
                ["Sound", "Sounds", <Music key="s" className="w-4 h-4" strokeWidth={1.5} />],
                ["Wip", "WiPs", <Wrench key="w" className="w-4 h-4" strokeWidth={1.5} />],
              ] as const
            ).map(([t, label, icon]) => (
              <button
                key={t}
                onClick={() => setModelType(t)}
                className={`h-8 px-3 rounded-md flex items-center gap-1.5 text-xs font-medium transition-colors duration-150 cursor-pointer ${
                  modelType === t
                    ? "bg-[var(--bg-elevated)] text-[var(--text-primary)]"
                    : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                }`}
              >
                <span className={modelType === t ? "text-[var(--text-primary)]" : "text-[var(--text-muted)]"}>
                  {icon}
                </span>
                <span>{label}</span>
              </button>
            ))}
          </div>

          <CustomSelect
            value={sort}
            onChange={(v) => {
              setSort(v as typeof sort);
              setPage(1);
            }}
            align="right"
            title="Sort order"
            icon={<SlidersHorizontal className="w-4 h-4" strokeWidth={1.5} />}
            options={[
              { value: "recent", label: "Recently updated" },
              { value: "newest", label: "Newest" },
              { value: "popular", label: "Most downloaded" },
              { value: "likes", label: "Most liked" },
              { value: "featured", label: "Featured" },
            ]}
          />

          <CustomSelect
            value={String(perPage)}
            onChange={(v) => {
              setPerPage(Number(v));
              setPage(1);
            }}
            align="right"
            monospace
            title="Results per page"
            options={[
              { value: "18", label: "18 / pg" },
              { value: "30", label: "30 / pg" },
              { value: "50", label: "50 / pg" },
            ]}
          />

          <button
            onClick={handleRefreshAll}
            title="Refresh feed and categories"
            className="w-9 h-9 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
          >
            <RefreshCw
              className={`w-4 h-4 ${loading || loadingCats ? "animate-spin" : ""}`}
              strokeWidth={1.5}
            />
          </button>
        </div>
      </div>

      {/* Row 2: Categories & Characters */}
      <div className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-4 space-y-3">
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div className="flex items-center gap-2 text-xs font-medium text-[var(--text-secondary)] tabular-nums">
            <span>Categories</span>
            {loadingCats && (
              <Loader2 className="w-4 h-4 animate-spin text-[var(--text-muted)]" strokeWidth={1.5} />
            )}
            {!loadingCats && allChildCategories.length > 0 && (
              <span className="font-mono text-[var(--text-muted)]">
                {rootCategories.length} groups · {allChildCategories.length} characters
              </span>
            )}
          </div>

          {allChildCategories.length > 0 && (
            <div className="relative w-full sm:w-64">
              <Users
                className="w-4 h-4 text-[var(--text-muted)] absolute left-2.5 top-1/2 -translate-y-1/2"
                strokeWidth={1.5}
              />
              <input
                type="text"
                value={quickJumpQuery}
                onChange={(e) => setQuickJumpQuery(e.target.value)}
                placeholder="Jump to character"
                className="w-full h-8 pl-8 pr-7 rounded-md bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
              />
              {quickJumpQuery && (
                <button
                  onClick={() => setQuickJumpQuery("")}
                  className="absolute right-2 top-1/2 -translate-y-1/2 text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                >
                  <X className="w-3.5 h-3.5" strokeWidth={1.5} />
                </button>
              )}

              {quickJumpMatches.length > 0 && (
                <div className="absolute right-0 mt-1.5 w-full sm:w-72 max-h-64 overflow-y-auto rounded-xl bg-[var(--bg-surface)] border border-[var(--border-strong)] shadow-[0_8px_24px_rgba(0,0,0,0.45)] p-1 z-40">
                  {quickJumpMatches.map((c) => (
                    <button
                      key={c.id}
                      onClick={() => {
                        setRootCategoryId(c.parentId);
                        setSubCategoryId(c.id);
                        setQuickJumpQuery("");
                        setPage(1);
                      }}
                      className="w-full h-8 px-2.5 rounded-lg text-left text-xs hover:bg-[var(--bg-elevated)] flex items-center justify-between gap-2 transition-colors duration-150 cursor-pointer"
                    >
                      <span className="flex items-center gap-2 min-w-0">
                        {c.iconUrl && (
                          <img
                            src={c.iconUrl}
                            alt=""
                            className="w-4 h-4 rounded-sm object-contain shrink-0"
                          />
                        )}
                        <span className="font-medium text-[var(--text-primary)] truncate">
                          {c.name}
                        </span>
                      </span>
                      <span className="text-xs text-[var(--text-muted)] shrink-0">
                        {c.parentName}
                      </span>
                    </button>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>

        {/* Root Category Chips */}
        <div className="flex items-center gap-1.5 flex-wrap tabular-nums">
          <button
            onClick={() => {
              setRootCategoryId(null);
              setSubCategoryId(null);
              setSubFilterQuery("");
              setPage(1);
            }}
            className={`h-8 px-3 rounded-md text-xs font-medium transition-colors duration-150 cursor-pointer ${
              rootCategoryId === null
                ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] border border-[var(--accent-indicator)]"
                : "bg-[var(--bg-base)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] border border-[var(--border-subtle)]"
            }`}
          >
            All
          </button>

          {rootCategories.map((cat) => {
            const active = rootCategoryId === cat.id;
            return (
              <button
                key={cat.id}
                onClick={() => {
                  setRootCategoryId(cat.id);
                  setSubCategoryId(null);
                  setSubFilterQuery("");
                  setShowAllSubcats(false);
                  setPage(1);
                }}
                className={`h-8 px-3 rounded-md flex items-center gap-2 text-xs font-medium transition-colors duration-150 cursor-pointer ${
                  active
                    ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] border border-[var(--accent-indicator)]"
                    : "bg-[var(--bg-base)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] border border-[var(--border-subtle)]"
                }`}
              >
                {cat.iconUrl && (
                  <img
                    src={cat.iconUrl}
                    alt=""
                    className="w-4 h-4 object-contain rounded-sm"
                  />
                )}
                <span>{cat.name}</span>
                {cat.itemCount > 0 && (
                  <span className="font-mono text-[var(--text-muted)]">
                    {formatCompactNumber(cat.itemCount)}
                  </span>
                )}
              </button>
            );
          })}
        </div>

        {/* Subcategory / Character Picker */}
        {selectedRootObj && allCategories.some((c) => c.parentId === selectedRootObj.id) && (
          <div className="pt-3 border-t border-[var(--border-subtle)] space-y-2.5">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
              <div className="text-xs font-medium text-[var(--text-muted)]">
                {selectedRootObj.name} · Character or subcategory
              </div>

              {allCategories.filter((c) => c.parentId === selectedRootObj.id).length > 8 && (
                <div className="relative w-full sm:w-56">
                  <Search
                    className="w-3.5 h-3.5 text-[var(--text-muted)] absolute left-2.5 top-1/2 -translate-y-1/2"
                    strokeWidth={1.5}
                  />
                  <input
                    type="text"
                    value={subFilterQuery}
                    onChange={(e) => setSubFilterQuery(e.target.value)}
                    placeholder="Filter list"
                    className="w-full h-8 pl-8 pr-6 rounded-md bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
                  />
                  {subFilterQuery && (
                    <button
                      onClick={() => setSubFilterQuery("")}
                      className="absolute right-2 top-1/2 -translate-y-1/2 text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                    >
                      <X className="w-3.5 h-3.5" strokeWidth={1.5} />
                    </button>
                  )}
                </div>
              )}
            </div>

            <div className="flex items-center gap-1.5 flex-wrap tabular-nums">
              <button
                onClick={() => {
                  setSubCategoryId(null);
                  setPage(1);
                }}
                className={`h-8 px-2.5 rounded-md text-xs font-medium transition-colors duration-150 cursor-pointer ${
                  subCategoryId === null
                    ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] border border-[var(--border-strong)]"
                    : "bg-[var(--bg-base)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] border border-[var(--border-subtle)]"
                }`}
              >
                All {selectedRootObj.name}
              </button>

              {visibleSubcats.map((sub) => {
                const active = subCategoryId === sub.id;
                const count = subCategoryCounts[sub.id] ?? sub.itemCount;
                return (
                  <button
                    key={sub.id}
                    onClick={() => {
                      setSubCategoryId(sub.id);
                      setPage(1);
                    }}
                    className={`h-8 px-2.5 rounded-md flex items-center gap-1.5 text-xs font-medium transition-colors duration-150 cursor-pointer ${
                      active
                        ? "bg-[var(--accent-primary)] text-white"
                        : "bg-[var(--bg-base)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] border border-[var(--border-subtle)]"
                    }`}
                  >
                    {sub.iconUrl && (
                      <img
                        src={sub.iconUrl}
                        alt=""
                        className="w-4 h-4 object-contain rounded-sm"
                      />
                    )}
                    <span>{sub.name}</span>
                    {count > 0 && (
                      <span
                        className={`font-mono ${
                          active ? "text-white/80" : "text-[var(--text-muted)]"
                        }`}
                      >
                        {formatCompactNumber(count)}
                      </span>
                    )}
                  </button>
                );
              })}

              {subCategoriesForSelectedRoot.length > 24 && (
                <button
                  onClick={() => setShowAllSubcats((v) => !v)}
                  className="h-8 px-2.5 rounded-md text-xs font-medium text-[var(--accent-text)] hover:underline cursor-pointer"
                >
                  {showAllSubcats
                    ? "Show fewer"
                    : `+${subCategoriesForSelectedRoot.length - 24} more`}
                </button>
              )}
            </div>
          </div>
        )}

        {/* Active Filter Breadcrumbs & Sparking! ZERO Smart Filters */}
        {(activeSearch || selectedRootObj || selectedSubObj || isSparkingZero) && (
          <div className="pt-3 border-t border-[var(--border-subtle)] flex items-center justify-between gap-3 flex-wrap text-xs">
            <div className="flex items-center gap-2 flex-wrap">
              {selectedRootObj && (
                <span className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-[var(--text-primary)]">
                  <span>{selectedRootObj.name}</span>
                  <button
                    onClick={() => {
                      setRootCategoryId(null);
                      setSubCategoryId(null);
                      setPage(1);
                    }}
                    className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                  >
                    <X className="w-3.5 h-3.5" strokeWidth={1.5} />
                  </button>
                </span>
              )}
              {selectedSubObj && (
                <span className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded bg-[var(--bg-elevated)] border border-[var(--accent-indicator)] text-[var(--text-primary)]">
                  <span>{selectedSubObj.name}</span>
                  <button
                    onClick={() => {
                      setSubCategoryId(null);
                      setPage(1);
                    }}
                    className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                  >
                    <X className="w-3.5 h-3.5" strokeWidth={1.5} />
                  </button>
                </span>
              )}
              {activeSearch && (
                <span className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-[var(--text-primary)]">
                  <span>&ldquo;{activeSearch}&rdquo;</span>
                  <button
                    onClick={() => {
                      setSearchInput("");
                      setActiveSearch("");
                      setPage(1);
                    }}
                    className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                  >
                    <X className="w-3.5 h-3.5" strokeWidth={1.5} />
                  </button>
                </span>
              )}
              {totalRecords > 0 && (
                <span className="font-mono tabular-nums text-[var(--text-muted)]">
                  {formatCompactNumber(totalRecords)} results
                </span>
              )}
            </div>

            {isSparkingZero && (
              <div className="flex items-center gap-4 text-xs text-[var(--text-secondary)]">
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={hideZerospark}
                    onChange={(e) => {
                      setHideZerospark(e.target.checked);
                      setPage(1);
                    }}
                    className="accent-[var(--accent-primary)] cursor-pointer"
                  />
                  <span>Hide ZeroSpark JSON</span>
                </label>
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={hideColorz}
                    onChange={(e) => {
                      setHideColorz(e.target.checked);
                      setPage(1);
                    }}
                    className="accent-[var(--accent-primary)] cursor-pointer"
                  />
                  <span>Hide DBColorZ</span>
                </label>
              </div>
            )}
          </div>
        )}
      </div>

      {/* Loading Progress Bar (only visible while fetching from GameBanana) */}
      {isBusyLoading && (
        <div
          role="progressbar"
          aria-valuenow={loadProgress}
          aria-valuemin={0}
          aria-valuemax={100}
          className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] px-4 py-3 space-y-2"
        >
          <div className="flex items-center justify-between gap-3 text-xs">
            <span className="flex items-center gap-2 text-[var(--text-secondary)] truncate">
              <Loader2 className="w-3.5 h-3.5 animate-spin text-[var(--accent-text)] shrink-0" strokeWidth={1.5} />
              <span className="truncate">
                {activeSearch.trim()
                  ? `Searching "${activeSearch.trim()}"…`
                  : loadingCats && !loading
                    ? "Loading categories…"
                    : `Loading ${modelType.toLowerCase()}s (page ${page})…`}
              </span>
            </span>
            <span className="font-mono tabular-nums text-[var(--text-muted)] shrink-0">
              {loadEtaSec !== null && loadEtaSec > 0
                ? `~${loadEtaSec.toFixed(1)}s left · `
                : "Almost done · "}
              {loadProgress}%
            </span>
          </div>
          <div className="h-1.5 w-full rounded-full bg-[var(--bg-base)] overflow-hidden">
            <div
              className="h-full w-full origin-left bg-[var(--accent-indicator)] transition-transform duration-150"
              style={{ transform: `scaleX(${loadProgress / 100})` }}
            />
          </div>
        </div>
      )}

      {/* Error State */}
      {error && (
        <div className="p-4 rounded-xl bg-[var(--bg-surface)] border border-[var(--danger)]/35 flex items-center justify-between gap-3 text-xs text-[var(--danger)]">
          <span className="flex items-center gap-2">
            <AlertCircle className="w-4 h-4 shrink-0" strokeWidth={1.5} />
            <span>{error}</span>
          </span>
          <button
            onClick={loadFeed}
            className="h-8 px-3 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] text-[var(--text-primary)] font-medium cursor-pointer"
          >
            Retry
          </button>
        </div>
      )}

      {/* Loading / Mod Artwork Grid (Product Moment #1) */}
      {loading ? (
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
          {Array.from({ length: 9 }).map((_, idx) => (
            <div
              key={idx}
              className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] overflow-hidden"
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
        <div className="py-16 text-center space-y-2 rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)]">
          <div className="text-sm font-medium text-[var(--text-primary)]">
            No {modelType.toLowerCase()}s found
          </div>
          <p className="text-xs text-[var(--text-muted)]">
            Clear your search or switch category and character filters.
          </p>
        </div>
      ) : (
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
          {records.map((mod) => {
            const busy = mod.files.some((f) => installingFileIds.has(f.id));
            const installedMod = installedByGbId.get(mod.id) ?? null;
            const hasUpdate =
              installedMod !== null &&
              mod.dateUpdated > (installedMod.gamebananaDateUpdated ?? 0);
            return (
              <div
                key={`${mod.modelType}-${mod.id}`}
                className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] hover:border-[var(--border-strong)] overflow-hidden flex flex-col transition-colors duration-150"
              >
                {/* Mod Artwork Thumbnail */}
                <div
                  onClick={() => setSelectedMod(mod)}
                  className="relative aspect-video bg-[var(--bg-base)] overflow-hidden cursor-pointer border-b border-[var(--border-subtle)]"
                >
                  {mod.previewImage ? (
                    <img
                      src={mod.previewImage}
                      alt={mod.name}
                      loading="lazy"
                      decoding="async"
                      className="w-full h-full object-cover"
                    />
                  ) : (
                    <div className="w-full h-full flex items-center justify-center text-[var(--text-muted)]">
                      <ImageOff className="w-6 h-6" strokeWidth={1.5} />
                    </div>
                  )}

                  <div className="absolute top-2 left-2 flex items-center gap-1.5 max-w-[70%]">
                    <span className="px-2 py-0.5 rounded bg-black/75 text-xs text-[var(--text-primary)] truncate">
                      {mod.category}
                    </span>
                    {mod.isNsfw && (
                      <span className="px-1.5 py-0.5 rounded bg-[var(--danger)] text-xs font-medium text-white shrink-0">
                        NSFW
                      </span>
                    )}
                  </div>

                  {installedMod && (
                    <span
                      className={`absolute top-2 right-2 px-2 py-0.5 rounded text-xs font-medium shrink-0 ${
                        hasUpdate
                          ? "bg-[var(--warning)] text-black"
                          : "bg-black/80 text-[var(--success)] border border-[var(--success)]/35"
                      }`}
                    >
                      {hasUpdate ? "Update" : "Installed"}
                    </span>
                  )}

                  {mod.dateUpdated > 0 && (
                    <span className="absolute bottom-2 right-2 px-2 py-0.5 rounded bg-black/75 text-xs font-mono text-[var(--text-secondary)]">
                      {formatRelativeUnix(mod.dateUpdated)}
                    </span>
                  )}
                </div>

                {/* Card Body */}
                <div className="p-4 flex-1 flex flex-col justify-between gap-3">
                  <div>
                    <h3
                      onClick={() => setSelectedMod(mod)}
                      className="text-sm font-medium text-[var(--text-primary)] line-clamp-1 hover:text-[var(--accent-text)] transition-colors duration-150 cursor-pointer"
                    >
                      {mod.name}
                    </h3>
                    <div className="text-xs text-[var(--text-muted)] mt-0.5 truncate">
                      {mod.author}
                    </div>
                    {mod.description && (
                      <p className="text-xs text-[var(--text-secondary)] mt-2 line-clamp-2 leading-relaxed">
                        {mod.description}
                      </p>
                    )}
                  </div>

                  <div className="pt-3 border-t border-[var(--border-subtle)] flex items-center justify-between gap-2">
                    <div className="flex items-center gap-3 text-xs font-mono tabular-nums text-[var(--text-muted)]">
                      <span className="flex items-center gap-1">
                        <Download className="w-3.5 h-3.5" strokeWidth={1.5} />
                        {formatCompactNumber(mod.downloads)}
                      </span>
                      <span className="flex items-center gap-1">
                        <Heart className="w-3.5 h-3.5" strokeWidth={1.5} />
                        {formatCompactNumber(mod.likes)}
                      </span>
                      <span className="flex items-center gap-1">
                        <Eye className="w-3.5 h-3.5" strokeWidth={1.5} />
                        {formatCompactNumber(mod.views)}
                      </span>
                    </div>

                    <button
                      disabled={mod.files.length === 0 || busy}
                      onClick={() => handleQuickInstall(mod, installedMod)}
                      className="h-8 px-3 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] active:scale-[0.98] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)] flex items-center gap-1.5 text-xs font-medium text-white disabled:opacity-40 transition-[background-color,transform] duration-150 cursor-pointer tabular-nums"
                    >
                      {busy ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" strokeWidth={1.5} />
                      ) : (
                        <Download className="w-3.5 h-3.5" strokeWidth={1.5} />
                      )}
                      <span>
                        {mod.files.length > 1
                          ? `Files (${mod.files.length})`
                          : mod.files.length === 1
                            ? hasUpdate
                              ? "Update"
                              : "Install"
                            : "No files"}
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
        <div className="flex items-center justify-center gap-3 pt-2 tabular-nums">
          <button
            disabled={page <= 1 || loading}
            onClick={() => setPage((p) => Math.max(1, p - 1))}
            className="h-8 px-3 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] flex items-center gap-1.5 text-xs font-medium text-[var(--text-primary)] disabled:opacity-40 transition-colors duration-150 cursor-pointer"
          >
            <ChevronLeft className="w-4 h-4" strokeWidth={1.5} />
            <span>Previous</span>
          </button>
          <span className="text-xs font-mono text-[var(--text-secondary)]">
            {page} / {totalPages}
          </span>
          <button
            disabled={page >= totalPages || loading}
            onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
            className="h-8 px-3 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] flex items-center gap-1.5 text-xs font-medium text-[var(--text-primary)] disabled:opacity-40 transition-colors duration-150 cursor-pointer"
          >
            <span>Next</span>
            <ChevronRight className="w-4 h-4" strokeWidth={1.5} />
          </button>
        </div>
      )}

      <ModDetailModal
        mod={selectedMod}
        installedMod={selectedMod ? installedByGbId.get(selectedMod.id) ?? null : null}
        onClose={handleCloseModal}
        onInstallFile={handleModalInstall}
        installingFileIds={installingFileIds}
      />
    </div>
  );
};
