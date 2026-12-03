import React, { useState } from "react";
import {
  Layers,
  Plus,
  Check,
  Trash2,
  Edit3,
  Copy,
  X,
} from "lucide-react";
import type { InstalledGame, ModProfile } from "../../types";

interface ProfilesViewProps {
  activeGame: InstalledGame | null;
  profiles: ModProfile[];
  activeProfileId: string | null;
  onCreateProfile: (name: string, description: string, copyFromCurrent: boolean) => Promise<void>;
  onSwitchProfile: (profileId: string) => Promise<void>;
  onRenameProfile: (profileId: string, name: string, description: string) => Promise<void>;
  onDeleteProfile: (profileId: string) => Promise<void>;
}

export const ProfilesView: React.FC<ProfilesViewProps> = ({
  activeGame,
  profiles,
  activeProfileId,
  onCreateProfile,
  onSwitchProfile,
  onRenameProfile,
  onDeleteProfile,
}) => {
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [copyCurrent, setCopyCurrent] = useState(true);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState("");
  const [editDesc, setEditDesc] = useState("");

  if (!activeGame) {
    return (
      <div className="h-full flex items-center justify-center p-8 text-sm text-[var(--text-muted)]">
        Select or add a game first to manage mod profiles.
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
    <div className="p-6 space-y-6 max-w-5xl mx-auto">
      <div className="flex items-center justify-between gap-4">
        <div>
          <h2 className="text-base font-bold text-[var(--text-primary)]">
            Mod Profiles for {activeGame.name}
          </h2>
          <p className="text-xs text-[var(--text-muted)] mt-0.5">
            Save separate loadouts (e.g. Online-Safe Cosmetics, Offline Overhauls, Tournament) and switch in one click.
          </p>
        </div>

        <button
          onClick={() => setCreating((v) => !v)}
          className="flex items-center gap-2 px-4 py-2 rounded-xl bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-bold text-white shadow-[0_4px_14px_-2px_var(--accent-glow)] cursor-pointer"
        >
          <Plus className="w-4 h-4" />
          <span>New Profile</span>
        </button>
      </div>

      {creating && (
        <form
          onSubmit={handleCreate}
          className="p-5 rounded-2xl bg-[var(--bg-surface)] border border-[var(--accent-primary)]/40 space-y-4"
        >
          <div className="flex items-center justify-between">
            <h3 className="text-sm font-bold text-[var(--text-primary)]">
              Create New Profile
            </h3>
            <button
              type="button"
              onClick={() => setCreating(false)}
              className="p-1 text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              <X className="w-4 h-4" />
            </button>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label className="block text-[11px] font-semibold text-[var(--text-secondary)] mb-1">
                Profile Name
              </label>
              <input
                type="text"
                autoFocus
                required
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="e.g. Online Safe, Tournament, Chaos Pack"
                className="w-full px-3 py-2 rounded-xl bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] focus:outline-none focus:border-[var(--accent-primary)]"
              />
            </div>
            <div>
              <label className="block text-[11px] font-semibold text-[var(--text-secondary)] mb-1">
                Description (Optional)
              </label>
              <input
                type="text"
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                placeholder="Cosmetic skins and music only"
                className="w-full px-3 py-2 rounded-xl bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] focus:outline-none focus:border-[var(--accent-primary)]"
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
            <span>Clone currently enabled mods and load order into this profile</span>
          </label>

          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setCreating(false)}
              className="px-3.5 py-2 rounded-lg text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] cursor-pointer"
            >
              Cancel
            </button>
            <button
              type="submit"
              className="px-4 py-2 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-bold text-white cursor-pointer"
            >
              Create & Activate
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
              className={`p-5 rounded-2xl border transition-all flex flex-col justify-between gap-4 ${
                isActive
                  ? "bg-[var(--accent-soft)] border-[var(--accent-primary)]/50 shadow-[0_6px_24px_-12px_var(--accent-glow)]"
                  : "bg-[var(--bg-surface)] border-[var(--border-subtle)] hover:border-[var(--border-strong)]"
              }`}
            >
              {isEditing ? (
                <div className="space-y-2.5">
                  <input
                    type="text"
                    value={editName}
                    onChange={(e) => setEditName(e.target.value)}
                    className="w-full px-3 py-1.5 rounded-lg bg-[var(--bg-base)] border border-[var(--accent-primary)] text-xs text-[var(--text-primary)] focus:outline-none"
                  />
                  <input
                    type="text"
                    value={editDesc}
                    onChange={(e) => setEditDesc(e.target.value)}
                    placeholder="Description"
                    className="w-full px-3 py-1.5 rounded-lg bg-[var(--bg-base)] border border-[var(--border-subtle)] text-xs text-[var(--text-primary)] focus:outline-none"
                  />
                  <div className="flex justify-end gap-1.5">
                    <button
                      onClick={() => setEditingId(null)}
                      className="px-2.5 py-1 rounded-lg text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] cursor-pointer"
                    >
                      Cancel
                    </button>
                    <button
                      onClick={() => handleSaveEdit(profile.id)}
                      className="px-3 py-1 rounded-lg bg-[var(--accent-primary)] text-xs font-bold text-white cursor-pointer"
                    >
                      Save
                    </button>
                  </div>
                </div>
              ) : (
                <div className="flex items-start justify-between gap-3">
                  <div className="flex items-start gap-3 min-w-0">
                    <div
                      className={`w-10 h-10 rounded-xl flex items-center justify-center shrink-0 ${
                        isActive
                          ? "bg-[var(--accent-primary)] text-white"
                          : "bg-[var(--bg-elevated)] text-[var(--accent-primary)]"
                      }`}
                    >
                      <Layers className="w-5 h-5" />
                    </div>
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <h3 className="text-sm font-bold text-[var(--text-primary)] truncate">
                          {profile.name}
                        </h3>
                        {isActive && (
                          <span className="px-2 py-0.5 rounded-full bg-[var(--accent-primary)] text-[10px] font-bold text-white">
                            Active
                          </span>
                        )}
                      </div>
                      <p className="text-xs text-[var(--text-secondary)] mt-1">
                        {profile.description || "Custom mod loadout"}
                      </p>
                      <div className="text-[11px] text-[var(--text-muted)] mt-2">
                        {enabledCount} active mod{enabledCount === 1 ? "" : "s"}
                      </div>
                    </div>
                  </div>
                </div>
              )}

              <div className="pt-3 border-t border-[var(--border-subtle)] flex items-center justify-between gap-2">
                {!isActive ? (
                  <button
                    onClick={() => onSwitchProfile(profile.id)}
                    className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-[var(--accent-primary)] hover:bg-[var(--accent-hover)] text-xs font-bold text-white cursor-pointer"
                  >
                    <Check className="w-3.5 h-3.5" />
                    <span>Activate</span>
                  </button>
                ) : (
                  <span className="text-[11px] font-medium text-[var(--accent-primary)]">
                    Currently loaded
                  </span>
                )}

                <div className="flex items-center gap-1">
                  <button
                    title="Duplicate profile"
                    onClick={() =>
                      onCreateProfile(
                        `${profile.name} Copy`,
                        profile.description,
                        true,
                      )
                    }
                    className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
                  >
                    <Copy className="w-3.5 h-3.5" />
                  </button>
                  <button
                    title="Rename profile"
                    onClick={() => {
                      setEditingId(profile.id);
                      setEditName(profile.name);
                      setEditDesc(profile.description);
                    }}
                    className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
                  >
                    <Edit3 className="w-3.5 h-3.5" />
                  </button>
                  {profiles.length > 1 && (
                    <button
                      title="Delete profile"
                      onClick={() => onDeleteProfile(profile.id)}
                      className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--danger)] hover:bg-red-500/10 cursor-pointer"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  )}
                </div>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
};
