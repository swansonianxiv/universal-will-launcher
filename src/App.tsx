import React, { useState, useCallback, useRef, useImperativeHandle, forwardRef } from "react";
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

const ToastHost = forwardRef<ToastHostHandle>(function ToastHost(_props, ref) {
  const [toasts, setToasts] = useState<ToastMessage[]>([]);

  useImperativeHandle(
    ref,
    () => ({
      push(title, variant = "info", description) {
        const id = `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
        setToasts((prev) => [...prev.slice(-4), { id, title, description, variant }]);
        window.setTimeout(() => {
          setToasts((prev) => prev.filter((t) => t.id !== id));
        }, 4500);
      },
    }),
    [],
  );

  return (
    <div className="fixed bottom-4 right-4 z-50 flex flex-col gap-2 max-w-sm w-full pointer-events-none">
      {toasts.map((t) => (
        <div
          key={t.id}
          className="pointer-events-auto rounded-xl px-4 py-3 bg-[var(--bg-elevated)] border border-[var(--border-strong)] shadow-[0_8px_24px_rgba(0,0,0,0.45)] flex items-start gap-2.5 text-xs"
        >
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
            onClick={() => setToasts((prev) => prev.filter((x) => x.id !== t.id))}
            className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            <X className="w-3.5 h-3.5" strokeWidth={1.5} />
          </button>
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
        <div className="fixed inset-0 z-50 bg-[var(--bg-base)]/90 border border-dashed border-[var(--accent-indicator)] m-4 rounded-xl flex flex-col items-center justify-center gap-2 pointer-events-none">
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
          <div className={activeTab === "browse" ? "h-full" : "hidden"}>
            <BrowseModsView key={activeGame?.id ?? "none"} />
          </div>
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
