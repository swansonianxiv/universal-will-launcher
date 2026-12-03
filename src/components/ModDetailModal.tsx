import React, { useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  X,
  Download,
  ExternalLink,
  Heart,
  Eye,
  Calendar,
  User,
  ChevronLeft,
  ChevronRight,
  FileArchive,
  Loader2,
} from "lucide-react";
import type { GameBananaFile, GameBananaModSummary } from "../types";
import { formatBytes, formatCompactNumber, formatRelativeUnix } from "../lib/themes";

interface ModDetailModalProps {
  mod: GameBananaModSummary | null;
  onClose: () => void;
  onInstallFile: (mod: GameBananaModSummary, file: GameBananaFile) => Promise<void>;
  installingFileId: number | null;
}

export const ModDetailModal: React.FC<ModDetailModalProps> = ({
  mod,
  onClose,
  onInstallFile,
  installingFileId,
}) => {
  const [imgIdx, setImgIdx] = useState(0);

  if (!mod) return null;

  const images =
    mod.screenshots.length > 0 ? mod.screenshots : mod.previewImage ? [mod.previewImage] : [];
  const safeIdx = imgIdx < images.length ? imgIdx : 0;

  return (
    <div className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-4">
      <div className="w-full max-w-4xl max-h-[88vh] rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-strong)] shadow-[0_16px_48px_rgba(0,0,0,0.5)] overflow-hidden flex flex-col">
        {/* Top bar */}
        <div className="px-6 py-4 border-b border-[var(--border-subtle)] flex items-start justify-between gap-4">
          <div className="min-w-0">
            <div className="flex items-center gap-2 flex-wrap text-xs">
              <span className="px-2 py-0.5 rounded bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-[var(--text-secondary)]">
                {mod.category}
              </span>
              {mod.isNsfw && (
                <span className="px-2 py-0.5 rounded bg-[var(--danger)]/15 text-[var(--danger)] font-medium">
                  NSFW
                </span>
              )}
            </div>
            <h2 className="text-lg font-medium text-[var(--text-primary)] mt-1.5 leading-snug">
              {mod.name}
            </h2>
            <div className="flex items-center gap-4 mt-1.5 text-xs text-[var(--text-muted)] flex-wrap tabular-nums">
              <span className="flex items-center gap-1.5">
                <User className="w-4 h-4" strokeWidth={1.5} />
                {mod.author}
              </span>
              <span className="flex items-center gap-1.5">
                <Download className="w-4 h-4" strokeWidth={1.5} />
                {formatCompactNumber(mod.downloads)}
              </span>
              <span className="flex items-center gap-1.5">
                <Heart className="w-4 h-4" strokeWidth={1.5} />
                {formatCompactNumber(mod.likes)}
              </span>
              <span className="flex items-center gap-1.5">
                <Eye className="w-4 h-4" strokeWidth={1.5} />
                {formatCompactNumber(mod.views)}
              </span>
              {mod.dateUpdated > 0 && (
                <span className="flex items-center gap-1.5">
                  <Calendar className="w-4 h-4" strokeWidth={1.5} />
                  Updated {formatRelativeUnix(mod.dateUpdated)}
                </span>
              )}
            </div>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            {mod.profileUrl && (
              <button
                onClick={() => openUrl(mod.profileUrl)}
                className="h-8 px-3 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
              >
                <ExternalLink className="w-4 h-4" strokeWidth={1.5} />
                <span>GameBanana</span>
              </button>
            )}
            <button
              onClick={onClose}
              className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
            >
              <X className="w-4 h-4" strokeWidth={1.5} />
            </button>
          </div>
        </div>

        {/* Scrollable body */}
        <div className="flex-1 overflow-y-auto p-6 space-y-6">
          {/* Screenshot Carousel */}
          {images.length > 0 && (
            <div className="relative rounded-xl overflow-hidden bg-[var(--bg-base)] border border-[var(--border-subtle)] aspect-video max-h-96 flex items-center justify-center">
              <img
                src={images[safeIdx]}
                alt={mod.name}
                className="w-full h-full object-contain"
              />
              {images.length > 1 && (
                <>
                  <button
                    onClick={() => setImgIdx((i) => (i - 1 + images.length) % images.length)}
                    className="absolute left-3 w-8 h-8 rounded-lg bg-black/70 hover:bg-black/85 text-white flex items-center justify-center transition-colors duration-150 cursor-pointer"
                  >
                    <ChevronLeft className="w-4 h-4" strokeWidth={1.5} />
                  </button>
                  <button
                    onClick={() => setImgIdx((i) => (i + 1) % images.length)}
                    className="absolute right-3 w-8 h-8 rounded-lg bg-black/70 hover:bg-black/85 text-white flex items-center justify-center transition-colors duration-150 cursor-pointer"
                  >
                    <ChevronRight className="w-4 h-4" strokeWidth={1.5} />
                  </button>
                  <div className="absolute bottom-3 px-2.5 py-1 rounded-md bg-black/75 text-xs font-mono tabular-nums text-white">
                    {safeIdx + 1} / {images.length}
                  </div>
                </>
              )}
            </div>
          )}

          {/* Files Section */}
          <div>
            <h3 className="text-xs font-medium text-[var(--text-muted)] mb-3 tabular-nums">
              Downloadable files ({mod.files.length})
            </h3>
            {mod.files.length === 0 ? (
              <div className="p-4 rounded-xl bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-muted)]">
                No direct archive files listed on GameBanana
              </div>
            ) : (
              <div className="space-y-2">
                {mod.files.map((file) => {
                  const busy = installingFileId === file.id;
                  return (
                    <div
                      key={file.id}
                      className="p-3 rounded-xl bg-[var(--bg-base)] border border-[var(--border-subtle)] flex items-center justify-between gap-3"
                    >
                      <div className="flex items-start gap-3 min-w-0">
                        <FileArchive
                          className="w-4 h-4 text-[var(--text-muted)] shrink-0 mt-1"
                          strokeWidth={1.5}
                        />
                        <div className="min-w-0">
                          <div className="text-sm font-medium text-[var(--text-primary)] truncate">
                            {file.fileName}
                          </div>
                          {file.description && (
                            <div className="text-xs text-[var(--text-secondary)] mt-0.5">
                              {file.description}
                            </div>
                          )}
                          <div className="flex items-center gap-3 mt-1 text-xs font-mono text-[var(--text-muted)] tabular-nums">
                            <span>{formatBytes(file.fileSize)}</span>
                            <span>{formatCompactNumber(file.downloadCount)} downloads</span>
                            {file.dateAdded > 0 && <span>{formatRelativeUnix(file.dateAdded)}</span>}
                          </div>
                        </div>
                      </div>

                      <button
                        disabled={installingFileId !== null}
                        onClick={() => onInstallFile(mod, file)}
                        className="h-9 px-3.5 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] active:scale-[0.98] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)] flex items-center gap-2 text-xs font-medium text-white shrink-0 disabled:opacity-50 transition-[background-color,transform] duration-150 cursor-pointer"
                      >
                        {busy ? (
                          <Loader2 className="w-4 h-4 animate-spin" strokeWidth={1.5} />
                        ) : (
                          <Download className="w-4 h-4" strokeWidth={1.5} />
                        )}
                        <span>{busy ? "Installing" : "Install"}</span>
                      </button>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          {/* Description */}
          {(mod.description || mod.textHtml) && (
            <div>
              <h3 className="text-xs font-medium text-[var(--text-muted)] mb-2">
                Description
              </h3>
              <div className="p-4 rounded-xl bg-[var(--bg-base)] border border-[var(--border-subtle)] text-sm text-[var(--text-secondary)] leading-relaxed whitespace-pre-wrap">
                {mod.description ||
                  (mod.textHtml
                    ? mod.textHtml
                        .replace(/<br\s*\/?>/gi, "\n")
                        .replace(/<\/p>/gi, "\n\n")
                        .replace(/<[^>]+>/g, "")
                        .replace(/&nbsp;/g, " ")
                        .trim()
                    : "")}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
