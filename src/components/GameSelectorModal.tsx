import React, { useState, useEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { open } from "@tauri-apps/plugin-dialog";
import {
  X,
  RefreshCw,
  FolderPlus,
  Gamepad2,
  Check,
  Trash2,
  FolderOpen,
} from "lucide-react";
import type { GameDefinition, InstalledGame } from "../types";
import { CustomSelect } from "./CustomSelect";
import { ConfirmModal } from "./ConfirmModal";

interface GameSelectorModalProps {
  isOpen: boolean;
  onClose: () => void;
  games: InstalledGame[];
  catalog: GameDefinition[];
  activeGameId: string | null;
  onSelectGame: (gameId: string) => void;
  onRescan: () => Promise<void>;
  onAddCustomGame: (params: {
    directory: string;
    definitionId?: string | null;
    customName?: string | null;
    gamebananaId?: number | null;
  }) => Promise<void>;
  onRemoveGame: (gameId: string) => Promise<void>;
}

export const GameSelectorModal: React.FC<GameSelectorModalProps> = ({
  isOpen,
  onClose,
  games,
  catalog,
  activeGameId,
  onSelectGame,
  onRescan,
  onAddCustomGame,
  onRemoveGame,
}) => {
  const [scanning, setScanning] = useState(false);
  const [addingMode, setAddingMode] = useState(false);
  const [selectedDir, setSelectedDir] = useState("");
  const [selectedDefId, setSelectedDefId] = useState("");
  const [customName, setCustomName] = useState("");
  const [customGbId, setCustomGbId] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [confirmRemoveGame, setConfirmRemoveGame] = useState<InstalledGame | null>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    if (!isOpen) {
      setConfirmRemoveGame(null);
      return;
    }
    const mainEl = document.querySelector("main");
    const prevOverflow = mainEl?.style.overflowY ?? "";
    if (mainEl) mainEl.style.overflowY = "hidden";
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") onCloseRef.current();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      if (mainEl) mainEl.style.overflowY = prevOverflow;
    };
  }, [isOpen]);

  if (!isOpen) return null;

  const handleBrowseFolder = async () => {
    const dir = await open({
      directory: true,
      multiple: false,
      title: "Select Unreal Engine game folder",
    });
    if (typeof dir === "string") {
      setSelectedDir(dir);
    }
  };

  const handleRescan = async () => {
    setScanning(true);
    try {
      await onRescan();
    } finally {
      setScanning(false);
    }
  };

  const handleSubmitCustom = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedDir.trim()) return;
    setSubmitting(true);
    try {
      const gbIdNum = customGbId.trim() ? Number(customGbId.trim()) : null;
      await onAddCustomGame({
        directory: selectedDir.trim(),
        definitionId: selectedDefId || null,
        customName: customName.trim() || null,
        gamebananaId: gbIdNum && !Number.isNaN(gbIdNum) ? gbIdNum : null,
      });
      setAddingMode(false);
      setSelectedDir("");
      setSelectedDefId("");
      setCustomName("");
      setCustomGbId("");
      onClose();
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <>
      {createPortal(
    <div
      role="dialog"
      aria-modal="true"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      onWheel={(e) => e.stopPropagation()}
      className="fixed inset-0 z-[100] bg-black/75 flex items-center justify-center p-4"
    >
      <div className="w-full max-w-2xl rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-strong)] shadow-[0_16px_48px_rgba(0,0,0,0.5)] overflow-hidden flex flex-col max-h-[85vh]">
        {/* Header */}
        <div className="px-5 py-4 border-b border-[var(--border-subtle)] flex items-center justify-between">
          <div>
            <h2 className="text-base font-medium text-[var(--text-primary)]">
              Game library
            </h2>
            <p className="text-xs text-[var(--text-muted)] mt-0.5">
              Steam Unreal Engine installs and custom directories
            </p>
          </div>
          <button
            onClick={onClose}
            className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
          >
            <X className="w-4 h-4" strokeWidth={1.5} />
          </button>
        </div>

        {/* Actions */}
        <div className="px-5 py-3 bg-[var(--bg-sidebar)] border-b border-[var(--border-subtle)] flex items-center gap-2">
          <button
            onClick={handleRescan}
            disabled={scanning}
            className="h-8 px-3 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer disabled:opacity-50"
          >
            <RefreshCw
              className={`w-4 h-4 text-[var(--text-muted)] ${scanning ? "animate-spin" : ""}`}
              strokeWidth={1.5}
            />
            <span>{scanning ? "Scanning Steam" : "Rescan Steam"}</span>
          </button>

          <button
            onClick={() => setAddingMode((v) => !v)}
            className={`h-8 px-3 rounded-lg flex items-center gap-2 text-xs font-medium transition-colors duration-150 cursor-pointer ${
              addingMode
                ? "bg-[var(--accent-primary)] text-white"
                : "bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-[var(--text-primary)]"
            }`}
          >
            <FolderPlus className="w-4 h-4" strokeWidth={1.5} />
            <span>Add game folder</span>
          </button>
        </div>

        {/* Add Custom Game Form */}
        {addingMode && (
          <form
            onSubmit={handleSubmitCustom}
            className="p-5 bg-[var(--bg-base)] border-b border-[var(--border-subtle)] space-y-3"
          >
            <div className="text-xs font-medium text-[var(--text-secondary)]">
              Add an Unverum or custom Unreal Engine 4/5 game directory
            </div>

            <div className="flex gap-2">
              <input
                type="text"
                value={selectedDir}
                onChange={(e) => setSelectedDir(e.target.value)}
                placeholder="/path/to/game or Content/Paks"
                className="flex-1 h-9 px-3 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
              />
              <button
                type="button"
                onClick={handleBrowseFolder}
                className="h-9 px-3 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
              >
                <FolderOpen className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
                <span>Browse</span>
              </button>
            </div>

            <div className="grid grid-cols-3 gap-3">
              <div>
                <label className="block text-xs text-[var(--text-muted)] mb-1">
                  Game preset
                </label>
                <CustomSelect
                  fullWidth
                  value={selectedDefId}
                  onChange={setSelectedDefId}
                  options={[
                    { value: "", label: "Auto-detect / Generic UE" },
                    ...catalog.map((def) => ({ value: def.id, label: def.name })),
                  ]}
                />
              </div>
              <div>
                <label className="block text-xs text-[var(--text-muted)] mb-1">
                  Display name
                </label>
                <input
                  type="text"
                  value={customName}
                  onChange={(e) => setCustomName(e.target.value)}
                  placeholder="From folder"
                  className="w-full h-9 px-3 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
                />
              </div>
              <div>
                <label className="block text-xs text-[var(--text-muted)] mb-1">
                  GameBanana ID
                </label>
                <input
                  type="text"
                  value={customGbId}
                  onChange={(e) => setCustomGbId(e.target.value)}
                  placeholder="Optional"
                  className="w-full h-9 px-3 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
                />
              </div>
            </div>

            <div className="flex justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={() => setAddingMode(false)}
                className="h-8 px-3 rounded-lg text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={!selectedDir.trim() || submitting}
                className="h-8 px-4 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-medium text-white disabled:opacity-50 transition-colors duration-150 cursor-pointer"
              >
                {submitting ? "Adding" : "Add game"}
              </button>
            </div>
          </form>
        )}

        {/* Games List */}
        <div className="flex-1 overflow-y-auto p-4 space-y-2">
          {games.length === 0 ? (
            <div className="py-12 text-center space-y-2">
              <Gamepad2 className="w-6 h-6 mx-auto text-[var(--text-muted)]" strokeWidth={1.5} />
              <div className="text-sm font-medium text-[var(--text-primary)]">
                No Unreal Engine games detected
              </div>
              <p className="text-xs text-[var(--text-muted)] max-w-md mx-auto">
                Add a game folder above to point Universal Will Launcher to any Steam, Heroic, Lutris, or custom directory.
              </p>
            </div>
          ) : (
            games.map((game) => {
              const active = game.id === activeGameId;
              return (
                <div
                  key={game.id}
                  onClick={() => {
                    onSelectGame(game.id);
                    onClose();
                  }}
                  className={`p-3 rounded-xl border transition-colors duration-150 flex items-center justify-between gap-3 cursor-pointer ${
                    active
                      ? "bg-[var(--bg-elevated)] border-[var(--border-strong)]"
                      : "bg-[var(--bg-base)] border-[var(--border-subtle)] hover:bg-[var(--bg-elevated)]/60"
                  }`}
                >
                  <div className="flex items-center gap-3 min-w-0">
                    <span
                      className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                        active ? "bg-[var(--accent-indicator)]" : "bg-[var(--border-strong)]"
                      }`}
                    />
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="text-sm font-medium text-[var(--text-primary)] truncate">
                          {game.name}
                        </span>
                        <span className="text-xs font-mono text-[var(--text-muted)] shrink-0">
                          {game.engine}
                        </span>
                      </div>
                      <div className="text-xs text-[var(--text-muted)] truncate mt-0.5 font-mono">
                        {game.installDir}
                      </div>
                    </div>
                  </div>

                  <div className="flex items-center gap-2 shrink-0">
                    {active && (
                      <span className="flex items-center gap-1 text-xs font-medium text-[var(--accent-text)]">
                        <Check className="w-4 h-4" strokeWidth={1.5} /> Active
                      </span>
                    )}
                    <button
                      type="button"
                      title="Remove game from list"
                      onClick={(e) => {
                        e.stopPropagation();
                        setConfirmRemoveGame(game);
                      }}
                      className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--danger)] hover:bg-[var(--bg-hover)] transition-colors duration-150 cursor-pointer"
                    >
                      <Trash2 className="w-4 h-4" strokeWidth={1.5} />
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>
      </div>
    </div>,
        document.body,
      )}
      <ConfirmModal
        isOpen={confirmRemoveGame !== null}
        title="Remove game?"
        description={
          confirmRemoveGame
            ? `Remove "${confirmRemoveGame.name}" from Universal Will Launcher? Files on disk will not be deleted.`
            : ""
        }
        confirmLabel="Remove"
        onConfirm={async () => {
          if (confirmRemoveGame) {
            await onRemoveGame(confirmRemoveGame.id);
          }
        }}
        onCancel={() => setConfirmRemoveGame(null)}
      />
    </>
  );
};
