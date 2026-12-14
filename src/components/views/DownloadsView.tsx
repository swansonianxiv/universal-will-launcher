import React, { useState } from "react";
import { Download, Loader2, Trash2, ArrowRight, RotateCcw } from "lucide-react";
import type { DownloadTaskEvent, ProtocolStatus } from "../../types";
import { formatBytes } from "../../lib/themes";

interface DownloadsViewProps {
  downloads: DownloadTaskEvent[];
  onClearCompleted: () => void;
  protocolStatus: ProtocolStatus | null;
  onRegisterProtocol: () => Promise<void>;
  onHandleManualUri: (uri: string) => Promise<void>;
  canRetryDownload: (dl: DownloadTaskEvent) => boolean;
  onRetryDownload: (dl: DownloadTaskEvent) => Promise<void>;
}

export const DownloadsView: React.FC<DownloadsViewProps> = ({
  downloads,
  onClearCompleted,
  protocolStatus,
  onRegisterProtocol,
  onHandleManualUri,
  canRetryDownload,
  onRetryDownload,
}) => {
  const [manualUri, setManualUri] = useState("");
  const [resolving, setResolving] = useState(false);

  const handleSubmitUri = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!manualUri.trim()) return;
    setResolving(true);
    try {
      await onHandleManualUri(manualUri.trim());
      setManualUri("");
    } finally {
      setResolving(false);
    }
  };

  return (
    <div className="p-6 space-y-6 max-w-5xl mx-auto view-enter">
      {/* 1-Click Protocol Card */}
      <div className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 space-y-4">
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div>
            <h3 className="text-sm font-medium text-[var(--text-primary)]">
              GameBanana 1-click protocol (<code className="font-mono">unverum://</code>)
            </h3>
            <p className="text-xs text-[var(--text-secondary)] mt-1">
              Registers an XDG handler so GameBanana 1-click links open directly in Universal Will Launcher, including from an AppImage.
            </p>
          </div>

          <button
            onClick={onRegisterProtocol}
            className="h-9 px-3.5 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] text-xs font-medium text-[var(--text-primary)] shrink-0 transition-colors duration-150 cursor-pointer"
          >
            {protocolStatus?.registered ? "Re-register handler" : "Register protocol"}
          </button>
        </div>

        <div className="text-xs font-mono text-[var(--text-muted)] bg-[var(--bg-base)] px-3 py-2.5 rounded-lg border border-[var(--border-subtle)] flex items-center justify-between gap-3 flex-wrap">
          <span className="flex items-center gap-2">
            <span
              className={`w-1.5 h-1.5 rounded-full ${
                protocolStatus?.registered ? "bg-[var(--success)]" : "bg-[var(--warning)]"
              }`}
            />
            <span className="text-[var(--text-secondary)]">
              {protocolStatus?.registered ? "Registered" : "Not registered"}
            </span>
          </span>
          {protocolStatus?.desktopFilePath && (
            <span className="truncate">{protocolStatus.desktopFilePath}</span>
          )}
        </div>

        <form onSubmit={handleSubmitUri} className="space-y-2">
          <div className="flex gap-2 items-start">
            <textarea
              rows={2}
              value={manualUri}
              onChange={(e) => setManualUri(e.target.value)}
              placeholder={"Paste unverum: 1-click URI or GameBanana mod URLs (one per line for batch install)\ne.g. https://gamebanana.com/mods/543210"}
              className="flex-1 px-3 py-2 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)] resize-none"
            />
            <button
              type="submit"
              disabled={!manualUri.trim() || resolving}
              className="h-9 px-3.5 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] flex items-center gap-2 text-xs font-medium text-[var(--text-primary)] disabled:opacity-40 transition-colors duration-150 cursor-pointer shrink-0"
            >
              {resolving ? (
                <Loader2 className="w-4 h-4 animate-spin text-[var(--text-muted)]" strokeWidth={1.5} />
              ) : (
                <ArrowRight className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
              )}
              <span>Install</span>
            </button>
          </div>
        </form>
      </div>

      {/* Downloads Queue */}
      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <h3 className="text-sm font-medium text-[var(--text-primary)] tabular-nums">
            Activity ({downloads.length})
          </h3>
          {downloads.some((d) => d.status === "completed" || d.status === "failed") && (
            <button
              onClick={onClearCompleted}
              className="flex items-center gap-1.5 text-xs text-[var(--text-muted)] hover:text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
            >
              <Trash2 className="w-4 h-4" strokeWidth={1.5} />
              <span>Clear finished</span>
            </button>
          )}
        </div>

        {downloads.length === 0 ? (
          <div className="rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-12 text-center space-y-2">
            <Download className="w-6 h-6 mx-auto text-[var(--text-muted)]" strokeWidth={1.5} />
            <div className="text-sm font-medium text-[var(--text-primary)]">
              No downloads in this session
            </div>
            <p className="text-xs text-[var(--text-muted)]">
              Downloads from Browse mods or 1-click links appear here.
            </p>
          </div>
        ) : (
          <div className="space-y-2">
            {downloads.map((dl) => {
              const pct =
                dl.totalBytes > 0
                  ? Math.min(100, Math.round((dl.downloadedBytes / dl.totalBytes) * 100))
                  : dl.status === "completed"
                    ? 100
                    : 0;
              return (
                <div
                  key={dl.taskId}
                  className="p-4 rounded-xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] space-y-2.5"
                >
                  <div className="flex items-center justify-between gap-3">
                    <div className="min-w-0">
                      <div className="text-sm font-medium text-[var(--text-primary)] truncate">
                        {dl.modName}
                      </div>
                      <div className="text-xs font-mono text-[var(--text-muted)] truncate">
                        {dl.fileName}
                      </div>
                    </div>

                    <div className="flex items-center gap-2 shrink-0 text-xs font-mono tabular-nums">
                      {dl.status === "downloading" && (
                        <span className="text-[var(--accent-text)]">{pct}%</span>
                      )}
                      {dl.status === "extracting" && (
                        <span className="text-[var(--text-secondary)]">Extracting</span>
                      )}
                      {dl.status === "completed" && (
                        <span className="text-[var(--success)]">Installed</span>
                      )}
                      {dl.status === "failed" && (
                        <>
                          <span className="text-[var(--danger)]">Failed</span>
                          {canRetryDownload(dl) && (
                            <button
                              type="button"
                              onClick={() => onRetryDownload(dl)}
                              className="h-7 px-2.5 rounded-md bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] flex items-center gap-1.5 text-xs font-sans font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
                            >
                              <RotateCcw className="w-3 h-3" strokeWidth={1.5} />
                              <span>Retry</span>
                            </button>
                          )}
                        </>
                      )}
                    </div>
                  </div>

                  <div className="h-1.5 rounded bg-[var(--bg-base)] overflow-hidden">
                    <div
                      className={`h-full w-full origin-left transition-transform duration-150 ${
                        dl.status === "failed"
                          ? "bg-[var(--danger)]"
                          : dl.status === "completed"
                            ? "bg-[var(--success)]"
                            : "bg-[var(--accent-indicator)]"
                      }`}
                      style={{
                        transform: `scaleX(${(dl.status === "extracting" ? 100 : pct) / 100})`,
                      }}
                    />
                  </div>

                  <div className="flex items-center justify-between text-xs font-mono tabular-nums text-[var(--text-muted)]">
                    <span>
                      {formatBytes(dl.downloadedBytes)}
                      {dl.totalBytes > 0 ? ` / ${formatBytes(dl.totalBytes)}` : ""}
                    </span>
                    {dl.error && (
                      <span className="text-[var(--danger)] font-sans truncate max-w-md">
                        {dl.error}
                      </span>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
};
