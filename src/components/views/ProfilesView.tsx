import React, { useState, useEffect } from "react";
import {
  Plus,
  Check,
  Trash2,
  Edit3,
  Copy,
  X,
  Share2,
  Download,
  AlertTriangle,
  Loader2,
} from "lucide-react";
import type {
  ImportedProfileResult,
  InstalledGame,
  MissingSharedMod,
  ModProfile,
} from "../../types";
import { ConfirmModal } from "../ConfirmModal";

interface ProfilesViewProps {
  activeGame: InstalledGame | null;
  profiles: ModProfile[];
  activeProfileId: string | null;
  onCreateProfile: (
    name: string,
    description: string,
    copyFromCurrent: boolean,
    sourceProfileId?: string | null,
  ) => Promise<void>;
  onSwitchProfile: (profileId: string) => Promise<void>;
  onRenameProfile: (profileId: string, name: string, description: string) => Promise<void>;
  onDeleteProfile: (profileId: string) => Promise<void>;
  onExportProfileCode: (profileId: string) => Promise<void>;
  onImportProfileCode: (code: string) => Promise<ImportedProfileResult | undefined>;
  onDownloadMissingMods: (profileId: string, items: MissingSharedMod[]) => Promise<number[]>;
}

export const ProfilesView: React.FC<ProfilesViewProps> = ({
  activeGame,
  profiles,
  activeProfileId,
  onCreateProfile,
  onSwitchProfile,
  onRenameProfile,
  onDeleteProfile,
  onExportProfileCode,
  onImportProfileCode,
  onDownloadMissingMods,
}) => {
  const [creating, setCreating] = useState(false);
  const [importing, setImporting] = useState(false);
  const [importCode, setImportCode] = useState("");
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [copyCurrent, setCopyCurrent] = useState(true);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState("");
  const [editDesc, setEditDesc] = useState("");
  const [confirmDeleteProfile, setConfirmDeleteProfile] = useState<ModProfile | null>(null);
  const [importResult, setImportResult] = useState<ImportedProfileResult | null>(null);
  const [downloadingMissing, setDownloadingMissing] = useState(false);

  useEffect(() => {
    setImportResult(null);
  }, [activeGame?.id]);

  if (!activeGame) {
    return (
      <div className="h-full flex items-center justify-center p-8 text-sm text-[var(--text-muted)]">
        Select or add a game to manage profiles
      </div>
    );
  }

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim()) return;
    await onCreateProfile(name.trim(), description.trim(), copyCurrent);
    setName("");
    setDescription("");
    setCopyCurrent(true);
    setCreating(false);
  };

  const handleSaveEdit = async (profileId: string) => {
    if (!editName.trim()) return;
    await onRenameProfile(profileId, editName.trim(), editDesc.trim());
    setEditingId(null);
  };

  return (
    <div className="p-6 space-y-6 max-w-5xl mx-auto view-enter">
      <div className="flex items-center justify-between gap-4">
        <div>
          <h2 className="text-base font-medium text-[var(--text-primary)]">
            Loadouts · {activeGame.name}
          </h2>
          <p className="text-xs text-[var(--text-muted)] mt-0.5">
            Keep separate mod configurations such as online-safe cosmetics and offline packs
          </p>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <button
            onClick={() => {
              setImporting((v) => !v);
              setCreating(false);
            }}
            className="h-9 px-3.5 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border border-[var(--border-strong)] flex items-center gap-2 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
          >
            <Download className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
            <span>Import code</span>
          </button>
          <button
            onClick={() => {
              setCreating((v) => !v);
              setImporting(false);
            }}
            className="h-9 px-4 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] active:scale-[0.98] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)] flex items-center gap-2 text-xs font-medium text-white transition-[background-color,transform] duration-150 cursor-pointer"
          >
            <Plus className="w-4 h-4" strokeWidth={1.5} />
            <span>New profile</span>
          </button>
        </div>
      </div>

      {importing && (
        <form
          onSubmit={async (e) => {
            e.preventDefault();
            if (!importCode.trim()) return;
            try {
              const res = await onImportProfileCode(importCode.trim());
              setImportCode("");
              setImporting(false);
              if (res && (res.missingModDetails.length > 0 || res.gameMismatch)) {
                setImportResult(res);
              } else {
                setImportResult(null);
              }
            } catch {
              // toast already shown by parent
            }
          }}
          className="p-5 rounded-xl bg-[var(--bg-surface)] border border-[var(--border-strong)] space-y-3"
        >
          <div className="flex items-center justify-between">
            <h3 className="text-sm font-medium text-[var(--text-primary)]">
              Import loadout share code
            </h3>
            <button
              type="button"
              onClick={() => setImporting(false)}
              className="w-7 h-7 rounded-md flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] cursor-pointer"
            >
              <X className="w-4 h-4" strokeWidth={1.5} />
            </button>
          </div>
          <p className="text-xs text-[var(--text-muted)]">
            Paste a <code className="font-mono">uwl1:...</code> code exported from Universal Will Launcher to match installed mods and apply their load order.
          </p>
          <div className="flex gap-2">
            <input
              type="text"
              autoFocus
              value={importCode}
              onChange={(e) => setImportCode(e.target.value)}
              placeholder="uwl1:eyJuYW1lIjoi..."
              className="flex-1 h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs font-mono text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
            />
            <button
              type="submit"
              disabled={!importCode.trim()}
              className="h-9 px-4 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] disabled:opacity-40 text-xs font-medium text-white cursor-pointer"
            >
              Import
            </button>
          </div>
        </form>
      )}

      {importResult && (
        <div className="p-5 rounded-xl bg-[var(--bg-surface)] border border-[var(--warning)]/40 space-y-3">
          <div className="flex items-start justify-between gap-3">
            <div className="flex items-center gap-2 text-sm font-medium text-[var(--text-primary)]">
              <AlertTriangle className="w-4 h-4 text-[var(--warning)] shrink-0" strokeWidth={1.5} />
              <span>Imported &ldquo;{importResult.profile.name}&rdquo;</span>
            </div>
            <button
              type="button"
              onClick={() => setImportResult(null)}
              className="w-7 h-7 rounded-md flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] cursor-pointer"
            >
              <X className="w-4 h-4" strokeWidth={1.5} />
            </button>
          </div>

          {importResult.gameMismatch && (
            <div className="px-3 py-2 rounded-lg bg-[var(--warning)]/10 border border-[var(--warning)]/30 text-xs text-[var(--warning)]">
              Game mismatch: share code was exported from{" "}
              <span className="font-mono">{importResult.sourceGameId || "another game"}</span>,
              while the active game is <span className="font-mono">{activeGame.id}</span>.
            </div>
          )}

          {importResult.missingModDetails.length > 0 && (
            <div className="space-y-2.5">
              <div className="text-xs text-[var(--text-secondary)]">
                {importResult.missingModDetails.length} mod
                {importResult.missingModDetails.length === 1 ? "" : "s"} not installed locally:
              </div>
              <div className="flex flex-wrap gap-1.5">
                {importResult.missingModDetails.map((m, idx) => (
                  <span
                    key={`${m.name}-${idx}`}
                    className="px-2 py-1 rounded-md bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)]"
                  >
                    {m.name}
                    {m.gbId === null && (
                      <span className="ml-1.5 text-[11px] text-[var(--text-muted)]">(local)</span>
                    )}
                  </span>
                ))}
              </div>
              {(() => {
                const downloadable = importResult.missingModDetails.filter(
                  (m): m is MissingSharedMod & { gbId: number } => m.gbId !== null,
                );
                if (downloadable.length === 0) return null;
                return (
                  <div className="pt-1 flex items-center justify-end">
                    <button
                      type="button"
                      disabled={downloadingMissing}
                      onClick={async () => {
                        setDownloadingMissing(true);
                        try {
                          const downloadedGbIds = await onDownloadMissingMods(
                            importResult.profile.id,
                            downloadable,
                          );
                          const doneSet = new Set(downloadedGbIds);
                          setImportResult((prev) => {
                            if (!prev) return null;
                            const remaining = prev.missingModDetails.filter(
                              (m) => m.gbId === null || !doneSet.has(m.gbId),
                            );
                            if (remaining.length === 0 && !prev.gameMismatch) return null;
                            return { ...prev, missingModDetails: remaining };
                          });
                        } finally {
                          setDownloadingMissing(false);
                        }
                      }}
                      className="h-8 px-3.5 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] disabled:opacity-50 text-xs font-medium text-white flex items-center gap-2 transition-colors duration-150 cursor-pointer"
                    >
                      {downloadingMissing ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" strokeWidth={1.5} />
                      ) : (
                        <Download className="w-3.5 h-3.5" strokeWidth={1.5} />
                      )}
                      <span>
                        {downloadingMissing
                          ? "Downloading"
                          : `Download ${downloadable.length} from GameBanana`}
                      </span>
                    </button>
                  </div>
                );
              })()}
            </div>
          )}
        </div>
      )}

      {creating && (
        <form
          onSubmit={handleCreate}
          className="p-5 rounded-xl bg-[var(--bg-surface)] border border-[var(--border-strong)] space-y-4"
        >
          <div className="flex items-center justify-between">
            <h3 className="text-sm font-medium text-[var(--text-primary)]">
              Create profile
            </h3>
            <button
              type="button"
              onClick={() => setCreating(false)}
              className="w-7 h-7 rounded-md flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] cursor-pointer"
            >
              <X className="w-4 h-4" strokeWidth={1.5} />
            </button>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-[var(--text-muted)] mb-1.5">
                Name
              </label>
              <input
                type="text"
                autoFocus
                required
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="Online safe"
                className="w-full h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
              />
            </div>
            <div>
              <label className="block text-xs text-[var(--text-muted)] mb-1.5">
                Description
              </label>
              <input
                type="text"
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                placeholder="Optional note"
                className="w-full h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent-indicator)]"
              />
            </div>
          </div>

          <label className="flex items-center gap-2 text-xs text-[var(--text-secondary)] cursor-pointer">
            <input
              type="checkbox"
              checked={copyCurrent}
              onChange={(e) => setCopyCurrent(e.target.checked)}
              className="accent-[var(--accent-primary)] cursor-pointer"
            />
            <span>Clone currently enabled mods and load order</span>
          </label>

          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setCreating(false)}
              className="h-8 px-3 rounded-lg text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)] transition-colors duration-150 cursor-pointer"
            >
              Cancel
            </button>
            <button
              type="submit"
              className="h-8 px-4 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-medium text-white transition-colors duration-150 cursor-pointer"
            >
              Create
            </button>
          </div>
        </form>
      )}

      <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
        {profiles.map((profile) => {
          const isActive = profile.id === activeProfileId;
          const enabledCount = profile.mods.filter((m) => m.enabled).length;
          const isEditing = editingId === profile.id;

          return (
            <div
              key={profile.id}
              className={`p-5 rounded-xl border transition-colors duration-150 flex flex-col justify-between gap-4 ${
                isActive
                  ? "bg-[var(--bg-elevated)] border-[var(--accent-indicator)]"
                  : "bg-[var(--bg-surface)] border-[var(--border-subtle)] hover:border-[var(--border-strong)]"
              }`}
            >
              {isEditing ? (
                <div className="space-y-2.5">
                  <input
                    type="text"
                    value={editName}
                    onChange={(e) => setEditName(e.target.value)}
                    className="w-full h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--accent-indicator)] text-xs text-[var(--text-primary)] focus:outline-none"
                  />
                  <input
                    type="text"
                    value={editDesc}
                    onChange={(e) => setEditDesc(e.target.value)}
                    placeholder="Description"
                    className="w-full h-9 px-3 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] focus:outline-none"
                  />
                  <div className="flex justify-end gap-2">
                    <button
                      onClick={() => setEditingId(null)}
                      className="h-8 px-2.5 rounded-lg text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] cursor-pointer"
                    >
                      Cancel
                    </button>
                    <button
                      onClick={() => handleSaveEdit(profile.id)}
                      className="h-8 px-3 rounded-lg bg-[var(--accent-primary)] text-xs font-medium text-white cursor-pointer"
                    >
                      Save
                    </button>
                  </div>
                </div>
              ) : (
                <div className="min-w-0 space-y-1.5">
                  <div className="flex items-center gap-2">
                    <span
                      className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                        isActive ? "bg-[var(--accent-indicator)]" : "bg-[var(--border-strong)]"
                      }`}
                    />
                    <h3 className="text-sm font-medium text-[var(--text-primary)] truncate">
                      {profile.name}
                    </h3>
                    {isActive && (
                      <span className="text-xs font-mono text-[var(--accent-text)]">Active</span>
                    )}
                  </div>
                  <p className="text-xs text-[var(--text-secondary)]">
                    {profile.description || "Custom mod loadout"}
                  </p>
                  <div className="text-xs font-mono tabular-nums text-[var(--text-muted)] pt-1">
                    {enabledCount} active mod{enabledCount === 1 ? "" : "s"}
                  </div>
                </div>
              )}

              <div className="pt-3 border-t border-[var(--border-subtle)] flex items-center justify-between gap-2">
                {!isActive ? (
                  <button
                    onClick={() => onSwitchProfile(profile.id)}
                    className="h-8 px-3 rounded-lg bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] flex items-center gap-1.5 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer"
                  >
                    <Check className="w-4 h-4 text-[var(--text-muted)]" strokeWidth={1.5} />
                    <span>Activate</span>
                  </button>
                ) : (
                  <span className="text-xs text-[var(--text-muted)]">Current loadout</span>
                )}

                <div className="flex items-center gap-1">
                  <button
                    title="Copy uwl1: share code"
                    onClick={() => onExportProfileCode(profile.id)}
                    className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] transition-colors duration-150 cursor-pointer"
                  >
                    <Share2 className="w-4 h-4" strokeWidth={1.5} />
                  </button>
                  <button
                    title="Duplicate"
                    onClick={() =>
                      onCreateProfile(`${profile.name} copy`, profile.description, true, profile.id)
                    }
                    className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] transition-colors duration-150 cursor-pointer"
                  >
                    <Copy className="w-4 h-4" strokeWidth={1.5} />
                  </button>
                  <button
                    title="Edit"
                    onClick={() => {
                      setEditingId(profile.id);
                      setEditName(profile.name);
                      setEditDesc(profile.description);
                    }}
                    className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] transition-colors duration-150 cursor-pointer"
                  >
                    <Edit3 className="w-4 h-4" strokeWidth={1.5} />
                  </button>
                  {profiles.length > 1 && (
                    <button
                      title="Delete"
                      onClick={() => setConfirmDeleteProfile(profile)}
                      className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--danger)] hover:bg-[var(--bg-hover)] transition-colors duration-150 cursor-pointer"
                    >
                      <Trash2 className="w-4 h-4" strokeWidth={1.5} />
                    </button>
                  )}
                </div>
              </div>
            </div>
          );
        })}
      </div>

      <ConfirmModal
        isOpen={confirmDeleteProfile !== null}
        title="Delete profile?"
        description={
          confirmDeleteProfile
            ? `Delete profile "${confirmDeleteProfile.name}"? Installed mod files will not be deleted.`
            : ""
        }
        onConfirm={async () => {
          if (confirmDeleteProfile) {
            await onDeleteProfile(confirmDeleteProfile.id);
          }
        }}
        onCancel={() => setConfirmDeleteProfile(null)}
      />
    </div>
  );
};
