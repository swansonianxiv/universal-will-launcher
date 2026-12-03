import React, { useState } from "react";
import {
  Download,
  CheckCircle2,
  XCircle,
  Loader2,
  Link2,
  Trash2,
  ArrowRight,
} from "lucide-react";
import type { DownloadTaskEvent, ProtocolStatus } from "../../types";
import { formatBytes } from "../../lib/themes";

interface DownloadsViewProps {
  downloads: DownloadTaskEvent[];
  onClearCompleted: () => void;
  protocolStatus: ProtocolStatus | null;
  onRegisterProtocol: () => Promise<void>;
  onHandleManualUri: (uri: string) => Promise<void>;
}

export const DownloadsView: React.FC<DownloadsViewProps> = ({
  downloads,
  onClearCompleted,
  protocolStatus,
  onRegisterProtocol,
  onHandleManualUri,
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
    <div className="p-6 space-y-6 max-w-5xl mx-auto">
      {/* 1-Click unverum:// Protocol Card */}
      <div className="rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-subtle)] p-5 space-y-4">
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div className="flex items-start gap-3">
            <div className="w-10 h-10 rounded-xl bg-[var(--accent-soft)] text-[var(--accent-primary)] flex items-center justify-center shrink-0">
              <Link2 className="w-5 h-5" />
            </div>
            <div>
              <h3 className="text-sm font-bold text-[var(--text-primary)]">
                GameBanana 1-Click Install Protocol (<code className="font-mono text-[var(--accent-primary)]">unverum://</code>)
              </h3>
              <p className="text-xs text-[var(--text-secondary)] mt-0.5">
                Registers an XDG desktop handler so clicking "Unverum 1-Click Install" on GameBanana opens straight into this Linux app (works with AppImages automatically!).
              </p>
            </div>
          </div>

          <button
            onClick={onRegisterProtocol}
            className="px-4 py-2 rounded-xl bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-bold text-white shrink-0 cursor-pointer"
          >
            {protocolStatus?.registered ? "Re-register Handler" : "Register Protocol"}
          </button>
        </div>

        <div className="text-[11px] font-mono text-[var(--text-muted)] bg-[var(--bg-base)] px-3 py-2 rounded-lg border border-[var(--border-subtle)] flex items-center justify-between gap-2 flex-wrap">
          <span>
            Status:{" "}
            <strong className={protocolStatus?.registered ? "text-emerald-400" : "text-amber-400"}>
              {protocolStatus?.registered ? "Registered" : "Not Registered"}
            </strong>
          </span>
          {protocolStatus?.desktopFilePath && (
            <span className="truncate">{protocolStatus.desktopFilePath}</span>
          )}
        </div>

        {/* Manual unverum: link paste box */}
        <form onSubmit={handleSubmitUri} className="flex gap-2">
          <input
            type="text"
            value={manualUri}
            onChange={(e) => setManualUri(e.target.value)}
            placeholder="Paste an unverum:https://gamebanana.com/mmdl/...,Mod,... 1-click link manually"
            className="flex-1 px-3 py-2 rounded-xl bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-primary)]"
          />
          <button
            type="submit"
            disabled={!manualUri.trim() || resolving}
            className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] text-xs font-semibold text-[var(--text-primary)] disabled:opacity-40 cursor-pointer"
          >
            {resolving ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <ArrowRight className="w-3.5 h-3.5" />}
            <span>Install Link</span>
          </button>
        </form>
      </div>

      {/* Downloads Queue */}
      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <h3 className="text-sm font-bold text-[var(--text-primary)]">
            Download Activity ({downloads.length})
          </h3>
          {downloads.some((d) => d.status === "completed" || d.status === "failed") && (
            <button
              onClick={onClearCompleted}
              className="flex items-center gap-1.5 text-xs text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>Clear Finished</span>
            </button>
          )}
        </div>

        {downloads.length === 0 ? (
          <div className="rounded-2xl bg-[var(--bg-surface)] border border-dashed border-[var(--border-strong)] p-12 text-center space-y-2">
            <Download className="w-9 h-9 mx-auto text-[var(--text-muted)] opacity-50" />
            <div className="text-sm font-semibold text-[var(--text-primary)]">
              No downloads in this session
            </div>
            <p className="text-xs text-[var(--text-muted)]">
              Mods downloaded from Browse Mods or via GameBanana 1-Click links will show real-time progress here.
            </p>
          </div>
        ) : (
          <div className="space-y-2.5">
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
                      <div className="text-sm font-semibold text-[var(--text-primary)] truncate">
                        {dl.modName}
                      </div>
                      <div className="text-[11px] font-mono text-[var(--text-muted)] truncate">
                        {dl.fileName}
                      </div>
                    </div>

                    <div className="flex items-center gap-2 shrink-0 text-xs font-semibold">
                      {dl.status === "downloading" && (
                        <span className="flex items-center gap-1.5 text-[var(--accent-primary)]">
                          <Loader2 className="w-3.5 h-3.5 animate-spin" />
                          {pct}%
                        </span>
                      )}
                      {dl.status === "extracting" && (
                        <span className="flex items-center gap-1.5 text-sky-400">
                          <Loader2 className="w-3.5 h-3.5 animate-spin" />
                          Extracting...
                        </span>
                      )}
                      {dl.status === "completed" && (
                        <span className="flex items-center gap-1 text-emerald-400">
                          <CheckCircle2 className="w-4 h-4" />
                          Installed
                        </span>
                      )}
                      {dl.status === "failed" && (
                        <span className="flex items-center gap-1 text-red-400">
                          <XCircle className="w-4 h-4" />
                          Failed
                        </span>
                      )}
                    </div>
                  </div>

                  {/* Progress bar */}
                  <div className="h-2 rounded-full bg-[var(--bg-base)] overflow-hidden">
                    <div
                      className={`h-full transition-all duration-150 ${
                        dl.status === "failed"
                          ? "bg-red-500"
                          : dl.status === "completed"
                            ? "bg-emerald-500"
                            : "bg-[var(--accent-primary)]"
                      }`}
                      style={{ width: `${dl.status === "extracting" ? 100 : pct}%` }}
                    />
                  </div>

                  <div className="flex items-center justify-between text-[11px] text-[var(--text-muted)]">
                    <span>
                      {formatBytes(dl.downloadedBytes)}
                      {dl.totalBytes > 0 ? ` / ${formatBytes(dl.totalBytes)}` : ""}
                    </span>
                    {dl.error && <span className="text-red-400 truncate max-w-md">{dl.error}</span>}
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
