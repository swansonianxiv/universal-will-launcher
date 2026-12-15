import React, { useState, useRef, useEffect } from "react";
import { ChevronDown, Check } from "lucide-react";
import { useAnimatedPresence } from "../lib/useModalDialog";

export interface SelectOption {
  value: string;
  label: string;
}

interface CustomSelectProps {
  value: string;
  onChange: (value: string) => void;
  options: SelectOption[];
  icon?: React.ReactNode;
  title?: string;
  align?: "left" | "right";
  size?: "sm" | "md";
  monospace?: boolean;
  fullWidth?: boolean;
  className?: string;
  placeholder?: string;
}

export const CustomSelect: React.FC<CustomSelectProps> = ({
  value,
  onChange,
  options,
  icon,
  title,
  align = "left",
  size = "md",
  monospace = false,
  fullWidth = false,
  className = "",
  placeholder = "Select",
}) => {
  const [open, setOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);
  const { mounted, closing, closeImmediate } = useAnimatedPresence(open, 120);

  useEffect(() => {
    if (!open) return;
    const handleMouseDown = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        closeImmediate();
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", handleMouseDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("mousedown", handleMouseDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [open, closeImmediate]);

  const selected = options.find((o) => o.value === value);
  const heightClass = size === "sm" ? "h-8" : "h-9";

  return (
    <div
      ref={containerRef}
      className={`relative ${fullWidth ? "w-full" : "inline-block"} ${className}`}
    >
      <button
        type="button"
        title={title}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className={`${fullWidth ? "w-full justify-between" : ""} ${heightClass} px-3 rounded-lg bg-[var(--bg-surface)] hover:bg-[var(--bg-elevated)] border ${
          open ? "border-[var(--accent-indicator)]" : "border-[var(--border-subtle)]"
        } flex items-center gap-2 text-xs font-medium text-[var(--text-primary)] transition-colors duration-150 cursor-pointer select-none ${
          monospace ? "font-mono tabular-nums" : ""
        }`}
      >
        <span className="flex items-center gap-2 min-w-0">
          {icon && (
            <span className="text-[var(--text-muted)] shrink-0 flex items-center">
              {icon}
            </span>
          )}
          <span className="truncate">{selected ? selected.label : placeholder}</span>
        </span>
        <ChevronDown
          className={`w-4 h-4 text-[var(--text-muted)] shrink-0 transition-transform duration-150 ease-[var(--ease-out)] ${
            open ? "rotate-180" : ""
          }`}
          strokeWidth={1.5}
        />
      </button>

      {mounted && (
        <div
          role="listbox"
          data-closing={closing ? "true" : undefined}
          className={`popover-enter absolute ${
            align === "right" ? "right-0 origin-top-right" : "left-0 origin-top-left"
          } mt-1.5 min-w-full w-max max-w-80 max-h-64 overflow-y-auto overscroll-contain rounded-xl bg-[var(--bg-surface)] border border-[var(--border-strong)] shadow-[0_12px_32px_rgba(0,0,0,0.55)] p-1 z-[90]`}
        >
          {options.map((opt) => {
            const isSelected = opt.value === value;
            return (
              <button
                key={opt.value}
                type="button"
                role="option"
                aria-selected={isSelected}
                onClick={() => {
                  onChange(opt.value);
                  setOpen(false);
                }}
                className={`w-full min-h-8 px-2.5 py-1.5 rounded-lg text-left text-xs flex items-center justify-between gap-3 transition-colors duration-150 cursor-pointer ${
                  monospace ? "font-mono tabular-nums" : ""
                } ${
                  isSelected
                    ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] font-medium"
                    : "text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)]/60"
                }`}
              >
                <span className="truncate">{opt.label}</span>
                {isSelected && (
                  <Check
                    className="w-4 h-4 text-[var(--accent-text)] shrink-0"
                    strokeWidth={1.5}
                  />
                )}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
};
