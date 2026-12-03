import React, { useState, useEffect } from "react";
import { X, Download, Link2, Loader2 } from "lucide-react";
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
    <div className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-4">
      <div className="w-full max-w-lg rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-strong)] shadow-[0_16px_48px_rgba(0,0,0,0.5)] overflow-hidden">
        <div className="px-5 py-4 border-b border-[var(--border-subtle)] flex items-center justify-between">
          <div className="flex items-center gap-2 text-sm font-medium text-[var(--text-primary)]">
            <Link2 className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
            <span>1-click mod install</span>
          </div>
          <button
            onClick={onClose}
            className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
          >
            <X className="w-4 h-4" strokeWidth={1.5} />
          </button>
        </div>

        <div className="p-5 space-y-4">
          <div className="flex gap-4">
            {modSummary.previewImage && (
              <img
                src={modSummary.previewImage}
                alt={modSummary.name}
                className="w-28 h-20 object-cover rounded-lg border border-[var(--border-subtle)] shrink-0"
              />
            )}
            <div className="min-w-0">
              <div className="text-sm font-medium text-[var(--text-primary)] leading-snug">
                {modSummary.name}
              </div>
              <div className="text-xs text-[var(--text-muted)] mt-1">
                {modSummary.author} · {modSummary.category}
              </div>
              {matchedFile && (
                <div className="text-xs text-[var(--text-secondary)] mt-1.5 font-mono truncate tabular-nums">
                  {matchedFile.fileName} ({formatBytes(matchedFile.fileSize)})
                </div>
              )}
            </div>
          </div>

          <div>
            <label className="block text-xs font-medium text-[var(--text-secondary)] mb-1.5">
              Target game
            </label>
            {games.length === 0 ? (
              <div className="p-3 rounded-lg bg-[var(--danger)]/10 border border-[var(--danger)]/25 text-xs text-[var(--danger)]">
                Add or detect a game before installing mods
              </div>
            ) : (
              <select
                value={selectedGameId}
                onChange={(e) => setSelectedGameId(e.target.value)}
                className="w-full h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] focus:outline-none focus:border-[var(--accent-indicator)]"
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

        <div className="px-5 py-3 bg-[var(--bg-sidebar)] border-t border-[var(--border-subtle)] flex justify-end gap-2">
          <button
            onClick={onClose}
            className="h-9 px-3 rounded-lg text-xs font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
          >
            Cancel
          </button>
          <button
            disabled={!selectedGameId || !matchedFile || installing}
            onClick={handleConfirm}
            className="h-9 px-4 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] active:scale-[0.98] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)] flex items-center gap-2 text-xs font-medium text-white disabled:opacity-50 transition-[background-color,transform] duration-150 cursor-pointer"
          >
            {installing ? (
              <Loader2 className="w-4 h-4 animate-spin" strokeWidth={1.5} />
            ) : (
              <Download className="w-4 h-4" strokeWidth={1.5} />
            )}
            <span>{installing ? "Downloading" : "Download and install"}</span>
          </button>
        </div>
      </div>
    </div>
  );
};
