import React, { useState, useEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { X, Download, Link2, Loader2 } from "lucide-react";
import type { DeepLinkResolved, GameBananaFile, InstalledGame } from "../types";
import { formatBytes } from "../lib/themes";
import { CustomSelect } from "./CustomSelect";

interface DeepLinkInstallModalProps {
  resolved: DeepLinkResolved | null;
  games: InstalledGame[];
  onClose: () => void;
  onConfirmInstall: (gameId: string, file: GameBananaFile) => Promise<void>;
}

export const DeepLinkInstallModal: React.FC<DeepLinkInstallModalProps> = ({
  resolved,
  games,
  onClose,
  onConfirmInstall,
}) => {
  const [selectedGameId, setSelectedGameId] = useState<string>("");
  const [selectedFileId, setSelectedFileId] = useState<number>(0);
  const [installing, setInstalling] = useState(false);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    if (resolved) {
      setSelectedGameId(resolved.matchedGameId || games[0]?.id || "");
      setSelectedFileId(resolved.matchedFile?.id ?? resolved.modSummary.files[0]?.id ?? 0);
    }
  }, [resolved, games]);

  useEffect(() => {
    if (!resolved) return;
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
  }, [resolved]);

  if (!resolved) return null;

  const { modSummary, matchedFile } = resolved;
  const selectedFile =
    modSummary.files.find((f) => f.id === selectedFileId) ??
    matchedFile ??
    modSummary.files[0] ??
    null;

  const handleConfirm = async () => {
    if (!selectedGameId || !selectedFile) return;
    setInstalling(true);
    try {
      await onConfirmInstall(selectedGameId, selectedFile);
      onClose();
    } finally {
      setInstalling(false);
    }
  };

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      onWheel={(e) => e.stopPropagation()}
      className="fixed inset-0 z-[100] bg-black/75 flex items-center justify-center p-4"
    >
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
              {selectedFile && (
                <div className="text-xs text-[var(--text-secondary)] mt-1.5 font-mono truncate tabular-nums">
                  {selectedFile.fileName} ({formatBytes(selectedFile.fileSize)})
                </div>
              )}
            </div>
          </div>

          {modSummary.files.length > 1 && (
            <div>
              <label className="block text-xs font-medium text-[var(--text-secondary)] mb-1.5">
                File ({modSummary.files.length} available)
              </label>
              <CustomSelect
                fullWidth
                monospace
                value={String(selectedFile?.id ?? selectedFileId)}
                onChange={(v) => setSelectedFileId(Number(v))}
                options={modSummary.files.map((f) => ({
                  value: String(f.id),
                  label: `${f.fileName} (${formatBytes(f.fileSize)})`,
                }))}
              />
            </div>
          )}

          <div>
            <label className="block text-xs font-medium text-[var(--text-secondary)] mb-1.5">
              Target game
            </label>
            {games.length === 0 ? (
              <div className="p-3 rounded-lg bg-[var(--danger)]/10 border border-[var(--danger)]/25 text-xs text-[var(--danger)]">
                Add or detect a game before installing mods
              </div>
            ) : (
              <CustomSelect
                fullWidth
                value={selectedGameId}
                onChange={setSelectedGameId}
                options={games.map((g) => ({
                  value: g.id,
                  label: `${g.name} (${g.engine})`,
                }))}
              />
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
            disabled={!selectedGameId || !selectedFile || installing}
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
    </div>,
    document.body,
  );
};
