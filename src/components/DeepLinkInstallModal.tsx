import React, { useState, useEffect } from "react";
import { X, Download, Link2, Loader2, Gamepad2 } from "lucide-react";
import type { DeepLinkResolved, InstalledGame } from "../types";
import { formatBytes } from "../lib/themes";

interface DeepLinkInstallModalProps {
  resolved: DeepLinkResolved | null;
  games: InstalledGame[];
  onClose: () => void;
  onConfirmInstall: (gameId: string) => Promise<void>;
}

export const DeepLinkInstallModal: React.FC<DeepLinkInstallModalProps> = ({
  resolved,
  games,
  onClose,
  onConfirmInstall,
}) => {
  const [selectedGameId, setSelectedGameId] = useState<string>("");
  const [installing, setInstalling] = useState(false);

  useEffect(() => {
    if (resolved) {
      setSelectedGameId(resolved.matchedGameId || games[0]?.id || "");
    }
  }, [resolved, games]);

  if (!resolved) return null;

  const { modSummary, matchedFile } = resolved;

  const handleConfirm = async () => {
    if (!selectedGameId) return;
    setInstalling(true);
    try {
      await onConfirmInstall(selectedGameId);
      onClose();
    } finally {
      setInstalling(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-lg rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-strong)] shadow-2xl overflow-hidden">
        <div className="px-5 py-4 border-b border-[var(--border-subtle)] flex items-center justify-between">
          <div className="flex items-center gap-2 text-sm font-bold text-[var(--text-primary)]">
            <Link2 className="w-4 h-4 text-[var(--accent-primary)]" />
            <span>1-Click Mod Install</span>
          </div>
          <button
            onClick={onClose}
            className="p-1 rounded-lg text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-4">
          <div className="flex gap-3.5">
            {modSummary.previewImage && (
              <img
                src={modSummary.previewImage}
                alt={modSummary.name}
                className="w-28 h-20 object-cover rounded-xl border border-[var(--border-subtle)] shrink-0"
              />
            )}
            <div className="min-w-0">
              <div className="text-sm font-bold text-[var(--text-primary)] leading-snug">
                {modSummary.name}
              </div>
              <div className="text-xs text-[var(--text-muted)] mt-1">
                by {modSummary.author} • {modSummary.category}
              </div>
              {matchedFile && (
                <div className="text-[11px] text-[var(--accent-primary)] mt-1.5 font-mono truncate">
                  {matchedFile.fileName} ({formatBytes(matchedFile.fileSize)})
                </div>
              )}
            </div>
          </div>

          <div>
            <label className="flex items-center gap-1.5 text-xs font-semibold text-[var(--text-secondary)] mb-1.5">
              <Gamepad2 className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
              <span>Install into Game</span>
            </label>
            {games.length === 0 ? (
              <div className="p-3 rounded-lg bg-red-500/10 border border-red-500/30 text-xs text-red-300">
                No games are configured yet. Add or detect a game first before installing.
              </div>
            ) : (
              <select
                value={selectedGameId}
                onChange={(e) => setSelectedGameId(e.target.value)}
                className="w-full px-3 py-2 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] focus:outline-none focus:border-[var(--accent-primary)]"
              >
                {games.map((g) => (
                  <option key={g.id} value={g.id}>
                    {g.name} ({g.engine})
                  </option>
                ))}
              </select>
            )}
          </div>
        </div>

        <div className="px-5 py-3.5 bg-[var(--bg-sidebar)]/60 border-t border-[var(--border-subtle)] flex justify-end gap-2">
          <button
            onClick={onClose}
            className="px-3.5 py-2 rounded-lg text-xs font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] cursor-pointer"
          >
            Cancel
          </button>
          <button
            disabled={!selectedGameId || !matchedFile || installing}
            onClick={handleConfirm}
            className="flex items-center gap-2 px-4 py-2 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-bold text-white disabled:opacity-50 cursor-pointer"
          >
            {installing ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Download className="w-3.5 h-3.5" />
            )}
            <span>{installing ? "Downloading..." : "Download & Install"}</span>
          </button>
        </div>
      </div>
    </div>
  );
};
