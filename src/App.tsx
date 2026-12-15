import React, {
  useState,
  useCallback,
  useRef,
  useEffect,
  useImperativeHandle,
  forwardRef,
} from "react";
import { X, Upload, Loader2 } from "lucide-react";
import type { ToastMessage } from "./types";
import { AppProvider, useApp } from "./lib/AppContext";
import { Sidebar } from "./components/Sidebar";
import { TopBar } from "./components/TopBar";
import { GameSelectorModal } from "./components/GameSelectorModal";
import { DeepLinkInstallModal } from "./components/DeepLinkInstallModal";
import { DashboardView } from "./components/views/DashboardView";
import { ModsLibraryView } from "./components/views/ModsLibraryView";
import { BrowseModsView } from "./components/views/BrowseModsView";
import { ProfilesView } from "./components/views/ProfilesView";
import { DownloadsView } from "./components/views/DownloadsView";
import { SettingsView } from "./components/views/SettingsView";

interface ToastHostHandle {
  push: (title: string, variant?: ToastMessage["variant"], description?: string) => void;
}

interface ManagedToast extends ToastMessage {
  closing?: boolean;
}

interface ToastTimer {
  remainingMs: number;
  startedAt: number | null;
  timeoutId: number | null;
  closing?: boolean;
}

const TOAST_DURATION_MS = 4500;
const TOAST_EXIT_MS = 200;

const ToastHost = forwardRef<ToastHostHandle>(function ToastHost(_props, ref) {
  const [toasts, setToasts] = useState<ManagedToast[]>([]);
  const hoveredRef = useRef(false);
  const pausedRef = useRef(false);
  const timersRef = useRef<Map<string, ToastTimer>>(new Map());

  const cancelTimer = useCallback((id: string) => {
    const entry = timersRef.current.get(id);
    if (entry?.timeoutId !== null && entry?.timeoutId !== undefined) {
      window.clearTimeout(entry.timeoutId);
      entry.timeoutId = null;
    }
  }, []);

  const dismiss = useCallback(
    (id: string) => {
      const entry = timersRef.current.get(id);
      if (entry?.closing) return;
      cancelTimer(id);
      const exitTimeout = window.setTimeout(() => {
        timersRef.current.delete(id);
        if (timersRef.current.size === 0) {
          hoveredRef.current = false;
          pausedRef.current = false;
        }
        setToasts((prev) => prev.filter((t) => t.id !== id));
      }, TOAST_EXIT_MS);
      timersRef.current.set(id, {
        remainingMs: 0,
        startedAt: null,
        timeoutId: exitTimeout,
        closing: true,
      });
      setToasts((prev) => prev.map((t) => (t.id === id ? { ...t, closing: true } : t)));
    },
    [cancelTimer],
  );

  const armTimer = useCallback(
    (id: string, entry: ToastTimer) => {
      cancelTimer(id);
      if (pausedRef.current || entry.closing) return;
      entry.startedAt = Date.now();
      entry.timeoutId = window.setTimeout(() => dismiss(id), Math.max(0, entry.remainingMs));
    },
    [cancelTimer, dismiss],
  );

  const syncPausedState = useCallback(() => {
    const nextPaused = hoveredRef.current || document.hidden;
    if (nextPaused === pausedRef.current) return;
    pausedRef.current = nextPaused;
    const now = Date.now();
    for (const [id, entry] of timersRef.current) {
      if (entry.closing) continue;
      if (nextPaused) {
        cancelTimer(id);
        const elapsed = entry.startedAt !== null ? now - entry.startedAt : 0;
        entry.remainingMs = Math.max(400, entry.remainingMs - elapsed);
        entry.startedAt = null;
      } else {
        armTimer(id, entry);
      }
    }
  }, [armTimer, cancelTimer]);

  useEffect(() => {
    const onVisibility = () => syncPausedState();
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      for (const entry of timersRef.current.values()) {
        if (entry.timeoutId !== null) window.clearTimeout(entry.timeoutId);
      }
      timersRef.current.clear();
    };
  }, [syncPausedState]);

  useImperativeHandle(
    ref,
    () => ({
      push(title, variant = "info", description) {
        const id = `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
        pausedRef.current = hoveredRef.current || document.hidden;
        const entry: ToastTimer = {
          remainingMs: TOAST_DURATION_MS,
          startedAt: null,
          timeoutId: null,
        };
        timersRef.current.set(id, entry);
        armTimer(id, entry);

        const activeIds: string[] = [];
        for (const [tid, tEntry] of timersRef.current) {
          if (!tEntry.closing) activeIds.push(tid);
        }
        for (const oldId of activeIds.slice(0, Math.max(0, activeIds.length - 5))) {
          dismiss(oldId);
        }

        setToasts((prev) => [...prev, { id, title, description, variant }]);
      },
    }),
    [armTimer, dismiss],
  );

  if (toasts.length === 0) return null;

  return (
    <div
      onMouseEnter={() => {
        hoveredRef.current = true;
        syncPausedState();
      }}
      onMouseLeave={() => {
        hoveredRef.current = false;
        syncPausedState();
      }}
      className="fixed bottom-4 right-4 z-50 flex flex-col max-w-sm w-full pointer-events-auto"
    >
      {toasts.map((t, index) => (
        <div
          key={t.id}
          data-closing={t.closing ? "true" : undefined}
          className="toast-slot"
        >
          <div
            data-closing={t.closing ? "true" : undefined}
            className={`toast-item px-1.5 -mx-1.5 ${index > 0 ? "pt-2" : "pt-1"} pb-1`}
          >
            <div className="rounded-xl px-4 py-3 bg-[var(--bg-elevated)] border border-[var(--border-strong)] shadow-[0_8px_24px_rgba(0,0,0,0.45)] flex items-start gap-2.5 text-xs">
              <span
                className={`w-1.5 h-1.5 rounded-full shrink-0 mt-1.5 ${
                  t.variant === "success"
                    ? "bg-[var(--success)]"
                    : t.variant === "error"
                      ? "bg-[var(--danger)]"
                      : t.variant === "warning"
                        ? "bg-[var(--warning)]"
                        : "bg-[var(--accent-indicator)]"
                }`}
              />
              <div className="flex-1 min-w-0">
                <div className="font-medium text-[var(--text-primary)] leading-snug">{t.title}</div>
                {t.description && (
                  <div className="text-xs text-[var(--text-secondary)] mt-0.5 break-words">
                    {t.description}
                  </div>
                )}
              </div>
              <button
                type="button"
                onClick={() => dismiss(t.id)}
                className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
              >
                <X className="w-3.5 h-3.5" strokeWidth={1.5} />
              </button>
            </div>
          </div>
        </div>
      ))}
    </div>
  );
});

const AppShell: React.FC = () => {
  const {
    booting,
    activeTab,
    activeGame,
    games,
    catalog,
    isDragHover,
    gameSelectorOpen,
    setGameSelectorOpen,
    selectGame,
    rescanGames,
    addCustomGame,
    removeGame,
    deepLinkModal,
    dismissDeepLinkModal,
    installGameBananaFile,
  } = useApp();
  const [hasVisitedBrowse, setHasVisitedBrowse] = useState(false);

  useEffect(() => {
    if (activeTab === "browse" && !hasVisitedBrowse) {
      setHasVisitedBrowse(true);
    }
  }, [activeTab, hasVisitedBrowse]);

  if (booting) {
    return (
      <div className="h-screen w-screen bg-[var(--bg-base)] flex flex-col items-center justify-center gap-3 text-[var(--text-secondary)]">
        <Loader2 className="w-5 h-5 animate-spin text-[var(--text-muted)]" strokeWidth={1.5} />
        <div className="text-xs font-medium">Scanning Steam libraries</div>
      </div>
    );
  }

  return (
    <div className="h-screen w-screen flex bg-[var(--bg-base)] text-[var(--text-primary)] overflow-hidden relative">
      {isDragHover && (
        <div className="drop-overlay fixed inset-0 z-50 bg-[var(--bg-base)]/90 border border-dashed border-[var(--accent-indicator)] m-4 rounded-xl flex flex-col items-center justify-center gap-2 pointer-events-none">
          <Upload className="w-6 h-6 text-[var(--accent-text)]" strokeWidth={1.5} />
          <div className="text-sm font-medium text-[var(--text-primary)]">
            Drop archive or folder to import
          </div>
          <div className="text-xs text-[var(--text-muted)]">
            .zip, .7z, .rar, .tar.*, .pak, or unpacked mod folders
          </div>
        </div>
      )}

      <Sidebar />

      <div className="flex-1 flex flex-col min-w-0 h-full overflow-hidden">
        <TopBar />

        <main className="flex-1 overflow-y-auto">
          {activeTab === "dashboard" && <DashboardView />}
          {activeTab === "mods" && <ModsLibraryView />}
          {hasVisitedBrowse && (
            <div className={activeTab === "browse" ? "h-full" : "hidden"}>
              <BrowseModsView key={activeGame?.id ?? "none"} />
            </div>
          )}
          {activeTab === "profiles" && <ProfilesView />}
          {activeTab === "downloads" && <DownloadsView />}
          {activeTab === "settings" && <SettingsView />}
        </main>
      </div>

      <GameSelectorModal
        isOpen={gameSelectorOpen}
        onClose={() => setGameSelectorOpen(false)}
        games={games}
        catalog={catalog}
        activeGameId={activeGame?.id ?? null}
        onSelectGame={selectGame}
        onRescan={rescanGames}
        onAddCustomGame={addCustomGame}
        onRemoveGame={removeGame}
      />

      <DeepLinkInstallModal
        resolved={deepLinkModal}
        games={games}
        onClose={dismissDeepLinkModal}
        onConfirmInstall={async (gameId, file) => {
          if (!deepLinkModal) return;
          await installGameBananaFile(deepLinkModal.modSummary, file, gameId);
        }}
      />
    </div>
  );
};

export function App() {
  const toastHostRef = useRef<ToastHostHandle>(null);
  const pushToast = useCallback(
    (title: string, variant: ToastMessage["variant"] = "info", description?: string) => {
      toastHostRef.current?.push(title, variant, description);
    },
    [],
  );

  return (
    <AppProvider pushToast={pushToast}>
      <AppShell />
      <ToastHost ref={toastHostRef} />
    </AppProvider>
  );
}

export default App;
