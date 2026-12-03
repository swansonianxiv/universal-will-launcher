import React, { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  X,
  RefreshCw,
  FolderPlus,
  Gamepad2,
  Check,
  Trash2,
  FolderOpen,
  Sparkles,
} from "lucide-react";
import type { GameDefinition, InstalledGame } from "../types";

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

  if (!isOpen) return null;

  const handleBrowseFolder = async () => {
    const dir = await open({
      directory: true,
      multiple: false,
      title: "Select Unreal Engine Game Folder (or Content/Paks folder)",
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
    <div className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-2xl rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-strong)] shadow-2xl overflow-hidden flex flex-col max-h-[85vh]">
        {/* Header */}
        <div className="px-5 py-4 border-b border-[var(--border-subtle)] flex items-center justify-between">
          <div>
            <h2 className="text-base font-bold text-[var(--text-primary)]">
              Game Library
            </h2>
            <p className="text-xs text-[var(--text-muted)] mt-0.5">
              Auto-detected Steam Unreal Engine games & custom directories
            </p>
          </div>
          <button
            onClick={onClose}
            className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Actions */}
        <div className="px-5 py-3 bg-[var(--bg-sidebar)]/60 border-b border-[var(--border-subtle)] flex items-center gap-2.5">
          <button
            onClick={handleRescan}
            disabled={scanning}
            className="flex items-center gap-2 px-3 py-1.5 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] text-xs font-semibold text-[var(--text-primary)] cursor-pointer disabled:opacity-50"
          >
            <RefreshCw className={`w-3.5 h-3.5 text-[var(--accent-primary)] ${scanning ? "animate-spin" : ""}`} />
            <span>{scanning ? "Scanning Steam..." : "Rescan Steam & Dirs"}</span>
          </button>

          <button
            onClick={() => setAddingMode((v) => !v)}
            className={`flex items-center gap-2 px-3 py-1.5 rounded-lg text-xs font-semibold transition-colors cursor-pointer ${
              addingMode
                ? "bg-[var(--accent-primary)] text-white"
                : "bg-[var(--accent-soft)] text-[var(--accent-primary)] hover:bg-[var(--accent-primary)]/20 border border-[var(--accent-primary)]/30"
            }`}
          >
            <FolderPlus className="w-3.5 h-3.5" />
            <span>Add Game Folder</span>
          </button>
        </div>

        {/* Add Custom Game Form */}
        {addingMode && (
          <form
            onSubmit={handleSubmitCustom}
            className="p-5 bg-[var(--bg-elevated)]/60 border-b border-[var(--border-subtle)] space-y-3"
          >
            <div className="flex items-center gap-2 text-xs font-semibold text-[var(--accent-primary)]">
              <Sparkles className="w-3.5 h-3.5" />
              <span>Add Any Unverum or Custom Unreal Engine 4/5 Game Directory</span>
            </div>

            <div className="flex gap-2">
              <input
                type="text"
                value={selectedDir}
                onChange={(e) => setSelectedDir(e.target.value)}
                placeholder="/path/to/GameFolder (or Content/Paks)"
                className="flex-1 px-3 py-2 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] focus:outline-none focus:border-[var(--accent-primary)]"
              />
              <button
                type="button"
                onClick={handleBrowseFolder}
                className="flex items-center gap-1.5 px-3 py-2 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] text-xs font-medium text-[var(--text-primary)] cursor-pointer"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                <span>Browse</span>
              </button>
            </div>

            <div className="grid grid-cols-3 gap-2.5">
              <div>
                <label className="block text-[11px] text-[var(--text-muted)] mb-1">
                  Game Preset (Optional)
                </label>
                <select
                  value={selectedDefId}
                  onChange={(e) => setSelectedDefId(e.target.value)}
                  className="w-full px-2.5 py-2 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] focus:outline-none focus:border-[var(--accent-primary)]"
                >
                  <option value="">Auto-detect / Generic UE</option>
                  {catalog.map((def) => (
                    <option key={def.id} value={def.id}>
                      {def.name}
                    </option>
                  ))}
                </select>
              </div>
              <div>
                <label className="block text-[11px] text-[var(--text-muted)] mb-1">
                  Display Name (Optional)
                </label>
                <input
                  type="text"
                  value={customName}
                  onChange={(e) => setCustomName(e.target.value)}
                  placeholder="Auto from folder"
                  className="w-full px-2.5 py-2 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] focus:outline-none focus:border-[var(--accent-primary)]"
                />
              </div>
              <div>
                <label className="block text-[11px] text-[var(--text-muted)] mb-1">
                  GameBanana ID (Optional)
                </label>
                <input
                  type="text"
                  value={customGbId}
                  onChange={(e) => setCustomGbId(e.target.value)}
                  placeholder="e.g. 21179"
                  className="w-full px-2.5 py-2 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] focus:outline-none focus:border-[var(--accent-primary)]"
                />
              </div>
            </div>

            <div className="flex justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={() => setAddingMode(false)}
                className="px-3 py-1.5 rounded-lg text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] cursor-pointer"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={!selectedDir.trim() || submitting}
                className="px-4 py-1.5 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-semibold text-white disabled:opacity-50 cursor-pointer"
              >
                {submitting ? "Adding..." : "Add Game"}
              </button>
            </div>
          </form>
        )}

        {/* Games List */}
        <div className="flex-1 overflow-y-auto p-4 space-y-2">
          {games.length === 0 ? (
            <div className="py-12 text-center space-y-2">
              <Gamepad2 className="w-10 h-10 mx-auto text-[var(--text-muted)] opacity-50" />
              <div className="text-sm font-semibold text-[var(--text-primary)]">
                No Unreal Engine games detected yet
              </div>
              <p className="text-xs text-[var(--text-muted)] max-w-md mx-auto">
                Click <span className="text-[var(--accent-primary)]">Add Game Folder</span> above to point Unverum Linux to any Steam, Heroic, Lutris, or custom game directory.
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
                  className={`p-3 rounded-xl border transition-all flex items-center justify-between gap-3 cursor-pointer ${
                    active
                      ? "bg-[var(--accent-soft)] border-[var(--accent-primary)]/50"
                      : "bg-[var(--bg-base)]/60 border-[var(--border-subtle)] hover:border-[var(--border-strong)] hover:bg-[var(--bg-elevated)]/60"
                  }`}
                >
                  <div className="flex items-center gap-3 min-w-0">
                    <div
                      className={`w-9 h-9 rounded-lg flex items-center justify-center shrink-0 ${
                        active
                          ? "bg-[var(--accent-primary)] text-white"
                          : "bg-[var(--bg-elevated)] text-[var(--accent-primary)]"
                      }`}
                    >
                      <Gamepad2 className="w-4 h-4" />
                    </div>
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="text-sm font-semibold text-[var(--text-primary)] truncate">
                          {game.name}
                        </span>
                        <span className="text-[10px] font-bold px-1.5 py-0.5 rounded bg-[var(--bg-elevated)] text-[var(--accent-primary)] shrink-0">
                          {game.engine}
                        </span>
                        {game.definitionId && (
                          <span className="text-[10px] font-medium px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-400 shrink-0">
                            Unverum Preset
                          </span>
                        )}
                      </div>
                      <div className="text-[11px] text-[var(--text-muted)] truncate mt-0.5 font-mono">
                        {game.installDir}
                      </div>
                    </div>
                  </div>

                  <div className="flex items-center gap-2 shrink-0">
                    {active && (
                      <span className="flex items-center gap-1 text-[11px] font-semibold text-[var(--accent-primary)]">
                        <Check className="w-3.5 h-3.5" /> Active
                      </span>
                    )}
                    <button
                      type="button"
                      title="Remove game from list"
                      onClick={(e) => {
                        e.stopPropagation();
                        onRemoveGame(game.id);
                      }}
                      className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--danger)] hover:bg-red-500/10 cursor-pointer"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
};
