import React, { useState } from "react";
import { createPortal } from "react-dom";
import { AlertTriangle, X } from "lucide-react";
import { useAnimatedPresence, useModalDialog } from "../lib/useModalDialog";

interface ConfirmModalProps {
  isOpen: boolean;
  title: string;
  description: string;
  confirmLabel?: string;
  onConfirm: () => void | Promise<void>;
  onCancel: () => void;
}

export const ConfirmModal: React.FC<ConfirmModalProps> = ({
  isOpen,
  title,
  description,
  confirmLabel = "Delete",
  onConfirm,
  onCancel,
}) => {
  const [confirming, setConfirming] = useState(false);
  const { mounted, closing, closeImmediate } = useAnimatedPresence(isOpen, 140);
  useModalDialog(isOpen, () => {
    if (confirming) return;
    closeImmediate();
    onCancel();
  });

  if (!mounted) return null;

  const handleConfirm = async () => {
    if (confirming) return;
    setConfirming(true);
    try {
      await onConfirm();
      onCancel();
    } finally {
      setConfirming(false);
    }
  };

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      data-closing={closing ? "true" : undefined}
      onClick={(e) => {
        if (e.target === e.currentTarget && !confirming) onCancel();
      }}
      onWheel={(e) => e.stopPropagation()}
      className="modal-backdrop fixed inset-0 z-[110] bg-black/75 flex items-center justify-center p-4"
    >
      <div
        data-closing={closing ? "true" : undefined}
        className="modal-panel w-full max-w-md rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-strong)] shadow-[0_16px_48px_rgba(0,0,0,0.5)] overflow-hidden"
      >
        <div className="px-5 py-4 border-b border-[var(--border-subtle)] flex items-center justify-between">
          <div className="flex items-center gap-2 text-sm font-medium text-[var(--text-primary)]">
            <AlertTriangle className="w-4 h-4 text-[var(--danger)] shrink-0" strokeWidth={1.5} />
            <span>{title}</span>
          </div>
          <button
            type="button"
            disabled={confirming}
            onClick={onCancel}
            className="w-8 h-8 rounded-lg flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] disabled:opacity-50 transition-colors duration-150 cursor-pointer"
          >
            <X className="w-4 h-4" strokeWidth={1.5} />
          </button>
        </div>

        <div className="p-5 text-xs text-[var(--text-secondary)] leading-relaxed">
          {description}
        </div>

        <div className="px-5 py-3 bg-[var(--bg-sidebar)] border-t border-[var(--border-subtle)] flex justify-end gap-2">
          <button
            type="button"
            disabled={confirming}
            onClick={onCancel}
            className="h-9 px-3 rounded-lg text-xs font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)] disabled:opacity-50 transition-colors duration-150 cursor-pointer"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={confirming}
            onClick={handleConfirm}
            className="h-9 px-4 rounded-lg bg-[var(--danger)] hover:bg-[var(--danger)]/90 text-xs font-medium text-white disabled:opacity-50 cursor-pointer"
          >
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
};
