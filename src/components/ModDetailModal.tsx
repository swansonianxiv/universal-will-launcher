import React, { useState, useEffect, useRef } from "react";
import { createPortal } from "react-dom";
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
import type { GameBananaFile, GameBananaModSummary, ModItem } from "../types";
import { formatBytes, formatCompactNumber, formatRelativeUnix } from "../lib/format";
import { useAnimatedPresence, useModalDialog } from "../lib/useModalDialog";

interface ModDetailModalProps {
  mod: GameBananaModSummary | null;
  installedMod?: ModItem | null;
  onClose: () => void;
  onInstallFile: (
    mod: GameBananaModSummary,
    file: GameBananaFile,
    replaceModId?: string,
  ) => Promise<void>;
  installingFileIds: Set<number>;
}

interface ModLink {
  url: string;
  label: string;
}

const NAMED_ENTITIES: Record<string, string> = {
  nbsp: " ",
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
  mdash: "—",
  ndash: "–",
  rsquo: "’",
  lsquo: "‘",
  rdquo: "”",
  ldquo: "“",
  hellip: "…",
};

function decodeHtmlEntities(input: string): string {
  return input
    .replace(/&#x([0-9a-f]+);/gi, (_, hex: string) => {
      const code = Number.parseInt(hex, 16);
      return Number.isFinite(code) && code > 0 && code <= 0x10ffff
        ? String.fromCodePoint(code)
        : _;
    })
    .replace(/&#(\d+);/g, (_, dec: string) => {
      const code = Number.parseInt(dec, 10);
      return Number.isFinite(code) && code > 0 && code <= 0x10ffff
        ? String.fromCodePoint(code)
        : _;
    })
    .replace(/&([a-z]+);/gi, (full, name: string) => {
      return NAMED_ENTITIES[name.toLowerCase()] ?? full;
    });
}

function formatModText(html: string): { text: string; links: ModLink[] } {
  const links: ModLink[] = [];
  const seenUrls = new Set<string>();

  const withLinks = html.replace(
    /<a\b[^>]*\bhref\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))[^>]*>([\s\S]*?)<\/a>/gi,
    (_match, q1: string, q2: string, q3: string, innerHtml: string) => {
      const rawUrl = decodeHtmlEntities((q1 || q2 || q3 || "").trim());
      const cleanLabel = decodeHtmlEntities(innerHtml.replace(/<[^>]+>/g, "").trim());
      if (/^https?:\/\//i.test(rawUrl) && !seenUrls.has(rawUrl)) {
        seenUrls.add(rawUrl);
        links.push({ url: rawUrl, label: cleanLabel || rawUrl });
      }
      return cleanLabel || rawUrl;
    },
  );

  const stripped = withLinks
    .replace(/<br\s*\/?>/gi, "\n")
    .replace(/<\/(p|div|li|h1|h2|h3|h4)>/gi, "\n")
    .replace(/<li>/gi, "• ")
    .replace(/<[^>]+>/g, "");

  const text = decodeHtmlEntities(stripped)
    .replace(/\n{3,}/g, "\n\n")
    .trim();

  return { text, links };
}

export const ModDetailModal: React.FC<ModDetailModalProps> = ({
  mod: modProp,
  installedMod = null,
  onClose,
  onInstallFile,
  installingFileIds,
}) => {
  const [imgIdx, setImgIdx] = useState(0);
  const [imgLoading, setImgLoading] = useState(false);
  const dialogRef = useRef<HTMLDivElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const lastModRef = useRef<GameBananaModSummary | null>(modProp);
  if (modProp) lastModRef.current = modProp;
  const { mounted, closing, closeImmediate } = useAnimatedPresence(modProp !== null, 140);
  const mod = modProp ?? (closing ? lastModRef.current : null);

  const images = mod
    ? mod.screenshots.length > 0
      ? mod.screenshots
      : mod.previewImage
        ? [mod.previewImage]
        : []
    : [];
  const safeIdx = imgIdx < images.length ? imgIdx : 0;
  const currentImgUrl = images[safeIdx] ?? null;

  useModalDialog(modProp !== null, () => {
    closeImmediate();
    onClose();
  });

  // Reset carousel and focus only when switching to a different mod (not when parent re-renders)
  useEffect(() => {
    if (!modProp) return;
    setImgIdx(0);
    setImgLoading(false);
    if (bodyRef.current) {
      bodyRef.current.scrollTop = 0;
    }
    dialogRef.current?.focus();

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "ArrowLeft" && images.length > 1) {
        e.preventDefault();
        setImgLoading(true);
        setImgIdx((i) => (i - 1 + images.length) % images.length);
      } else if (e.key === "ArrowRight" && images.length > 1) {
        e.preventDefault();
        setImgLoading(true);
        setImgIdx((i) => (i + 1) % images.length);
      }
    };
    window.addEventListener("keydown", onKeyDown);

    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [modProp?.id, modProp?.modelType, images.length]);

  // Preload adjacent screenshots so next/prev switches immediately
  useEffect(() => {
    if (images.length <= 1) return;
    const nextUrl = images[(safeIdx + 1) % images.length];
    const prevUrl = images[(safeIdx - 1 + images.length) % images.length];
    for (const url of [nextUrl, prevUrl]) {
      const preload = new Image();
      preload.src = url;
    }
  }, [safeIdx, images]);

  if (!mounted || !mod) return null;

  const parsedDesc = mod.textHtml ? formatModText(mod.textHtml) : { text: "", links: [] };
  const fullText = parsedDesc.text;
  const referencedLinks = parsedDesc.links;
  const shortDesc = mod.description ? decodeHtmlEntities(mod.description.trim()) : "";
  const showShortAndFull =
    Boolean(shortDesc) && Boolean(fullText) && !fullText.includes(shortDesc);
  const hasUpdate =
    installedMod !== null && mod.dateUpdated > (installedMod.gamebananaDateUpdated ?? 0);

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-label={mod.name}
      data-closing={closing ? "true" : undefined}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      onWheel={(e) => e.stopPropagation()}
      className="modal-backdrop fixed inset-0 z-[100] bg-black/75 flex items-center justify-center p-6 overflow-hidden"
    >
      <div
        ref={dialogRef}
        tabIndex={-1}
        data-closing={closing ? "true" : undefined}
        className="modal-panel w-full max-w-4xl h-[86vh] max-h-[860px] rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-strong)] shadow-[0_20px_60px_rgba(0,0,0,0.65)] overflow-hidden flex flex-col focus:outline-none"
      >
        {/* Fixed Header */}
        <div className="px-6 py-4 border-b border-[var(--border-subtle)] flex items-start justify-between gap-4 shrink-0 bg-[var(--bg-surface)]">
          <div className="min-w-0">
            <div className="flex items-center gap-2 flex-wrap text-xs">
              <span className="px-2 py-0.5 rounded bg-[var(--bg-elevated)] border border-[var(--border-subtle)] text-[var(--text-secondary)]">
                {mod.category}
              </span>
              {installedMod && (
                <span
                  className={`px-2 py-0.5 rounded font-medium ${
                    hasUpdate
                      ? "bg-[var(--warning)]/20 text-[var(--warning)]"
                      : "bg-[var(--success)]/15 text-[var(--success)]"
                  }`}
                >
                  {hasUpdate ? "Update available" : "Installed"}
                </span>
              )}
              {mod.isNsfw && (
                <span className="px-2 py-0.5 rounded bg-[var(--danger)]/15 text-[var(--danger)] font-medium">
                  NSFW
                </span>
              )}
            </div>
            <h2 className="text-lg font-medium text-[var(--text-primary)] mt-1.5 leading-snug break-words">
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
              title="Close (Esc)"
              className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
            >
              <X className="w-4 h-4" strokeWidth={1.5} />
            </button>
          </div>
        </div>

        {/* Independently Scrollable Body (locked to modal, never scrolls background) */}
        <div
          ref={bodyRef}
          className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-6 space-y-6"
        >
          {/* Screenshot Carousel */}
          {currentImgUrl && (
            <div className="relative rounded-xl overflow-hidden bg-[var(--bg-base)] border border-[var(--border-subtle)] aspect-video max-h-80 flex items-center justify-center">
              {imgLoading && (
                <Loader2
                  className="w-5 h-5 animate-spin text-[var(--text-muted)] absolute z-10"
                  strokeWidth={1.5}
                />
              )}
              <img
                ref={(el) => {
                  if (el?.complete && el.naturalWidth > 0) setImgLoading(false);
                }}
                src={currentImgUrl}
                alt={`${mod.name} (${safeIdx + 1}/${images.length})`}
                onLoad={() => setImgLoading(false)}
                onError={() => setImgLoading(false)}
                data-loading={imgLoading ? "true" : undefined}
                className="carousel-image w-full h-full object-contain"
              />
              {images.length > 1 && (
                <>
                  <button
                    type="button"
                    aria-label="Previous image"
                    onClick={(e) => {
                      e.stopPropagation();
                      setImgLoading(true);
                      setImgIdx((i) => (i - 1 + images.length) % images.length);
                    }}
                    className="absolute left-3 w-8 h-8 rounded-lg bg-black/75 hover:bg-black/90 text-white flex items-center justify-center transition-colors duration-150 cursor-pointer"
                  >
                    <ChevronLeft className="w-4 h-4" strokeWidth={1.5} />
                  </button>
                  <button
                    type="button"
                    aria-label="Next image"
                    onClick={(e) => {
                      e.stopPropagation();
                      setImgLoading(true);
                      setImgIdx((i) => (i + 1) % images.length);
                    }}
                    className="absolute right-3 w-8 h-8 rounded-lg bg-black/75 hover:bg-black/90 text-white flex items-center justify-center transition-colors duration-150 cursor-pointer"
                  >
                    <ChevronRight className="w-4 h-4" strokeWidth={1.5} />
                  </button>
                  <div className="absolute bottom-3 px-2.5 py-1 rounded-md bg-black/80 text-xs font-mono tabular-nums text-white">
                    {safeIdx + 1} / {images.length}
                  </div>
                </>
              )}
            </div>
          )}

          {/* Description */}
          {(shortDesc || fullText || referencedLinks.length > 0) && (
            <div>
              <h3 className="text-xs font-medium text-[var(--text-muted)] mb-2">
                Description
              </h3>
              <div className="p-4 rounded-xl bg-[var(--bg-base)] border border-[var(--border-subtle)] text-sm text-[var(--text-primary)] leading-relaxed whitespace-pre-wrap break-words space-y-3">
                {showShortAndFull && (
                  <p className="text-[var(--text-secondary)]">{shortDesc}</p>
                )}
                {(fullText || shortDesc) && <div>{fullText || shortDesc}</div>}
                {referencedLinks.length > 0 && (
                  <div className="pt-3 border-t border-[var(--border-subtle)] space-y-2">
                    <div className="text-xs font-medium text-[var(--text-muted)]">
                      Referenced links
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {referencedLinks.map((link) => (
                        <button
                          key={link.url}
                          type="button"
                          title={link.url}
                          onClick={() => openUrl(link.url)}
                          className="h-7 px-2.5 rounded-md bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-subtle)] flex items-center gap-1.5 text-xs text-[var(--accent-text)] hover:underline max-w-full cursor-pointer"
                        >
                          <ExternalLink className="w-3 h-3 shrink-0" strokeWidth={1.5} />
                          <span className="truncate">{link.label}</span>
                        </button>
                      ))}
                    </div>
                  </div>
                )}
              </div>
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
                  const busy = installingFileIds.has(file.id);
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
                            <div className="text-xs text-[var(--text-secondary)] mt-0.5 break-words">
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
                        disabled={busy}
                        onClick={() => onInstallFile(mod, file, hasUpdate ? installedMod?.id : undefined)}
                        className="h-9 px-3.5 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)] flex items-center gap-2 text-xs font-medium text-white shrink-0 disabled:opacity-50 cursor-pointer"
                      >
                        {busy ? (
                          <Loader2 className="w-4 h-4 animate-spin" strokeWidth={1.5} />
                        ) : (
                          <Download className="w-4 h-4" strokeWidth={1.5} />
                        )}
                        <span>{busy ? "Installing" : hasUpdate ? "Update" : "Install"}</span>
                      </button>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>,
    document.body,
  );
};
