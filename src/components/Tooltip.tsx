import React, { useState, useRef, useEffect, useLayoutEffect, useCallback } from "react";
import { createPortal } from "react-dom";

interface TooltipProps {
  content: string;
  side?: "top" | "bottom";
  children: React.ReactElement;
}

const OPEN_DELAY_MS = 400;
const SKIP_DELAY_WINDOW_MS = 350;
const VIEWPORT_PADDING = 12;

let openCount = 0;
let lastClosedAt = 0;

interface TooltipCoords {
  top: number;
  left: number;
  originX: number | null;
}

export const Tooltip: React.FC<TooltipProps> = ({
  content,
  side = "bottom",
  children,
}) => {
  const [visible, setVisible] = useState(false);
  const [instant, setInstant] = useState(false);
  const [coords, setCoords] = useState<TooltipCoords | null>(null);
  const triggerRef = useRef<HTMLSpanElement>(null);
  const tooltipRef = useRef<HTMLDivElement>(null);
  const timerRef = useRef<number | null>(null);
  const wasOpenRef = useRef(false);

  const clearTimer = useCallback(() => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  const updateInitialPosition = useCallback(() => {
    const el = triggerRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const centerX = rect.left + rect.width / 2;
    const top = side === "top" ? rect.top - 8 : rect.bottom + 8;
    setCoords({ top, left: centerX, originX: null });
  }, [side]);

  useLayoutEffect(() => {
    if (!visible) return;
    const trigger = triggerRef.current;
    const bubble = tooltipRef.current;
    if (!trigger || !bubble) return;
    const rect = trigger.getBoundingClientRect();
    const halfWidth = bubble.offsetWidth / 2;
    const centerX = rect.left + rect.width / 2;
    const minX = halfWidth + VIEWPORT_PADDING;
    const maxX = Math.max(minX, window.innerWidth - halfWidth - VIEWPORT_PADDING);
    const clampedX = Math.max(minX, Math.min(maxX, centerX));
    const top = side === "top" ? rect.top - 8 : rect.bottom + 8;
    const originX = Math.max(8, Math.min(bubble.offsetWidth - 8, centerX - (clampedX - halfWidth)));
    setCoords({ top, left: clampedX, originX });
  }, [visible, side, content]);

  const openNow = useCallback(
    (isInstant: boolean) => {
      updateInitialPosition();
      setInstant(isInstant);
      if (!wasOpenRef.current) {
        openCount += 1;
        wasOpenRef.current = true;
      }
      setVisible(true);
    },
    [updateInitialPosition],
  );

  const show = useCallback(() => {
    clearTimer();
    const skipDelay = openCount > 0 || Date.now() - lastClosedAt < SKIP_DELAY_WINDOW_MS;
    if (skipDelay) {
      openNow(true);
      return;
    }
    timerRef.current = window.setTimeout(() => {
      timerRef.current = null;
      openNow(false);
    }, OPEN_DELAY_MS);
  }, [clearTimer, openNow]);

  const hide = useCallback(() => {
    clearTimer();
    if (wasOpenRef.current) {
      openCount = Math.max(0, openCount - 1);
      lastClosedAt = Date.now();
      wasOpenRef.current = false;
    }
    setVisible(false);
  }, [clearTimer]);

  useEffect(() => {
    return () => {
      clearTimer();
      if (wasOpenRef.current) {
        openCount = Math.max(0, openCount - 1);
        wasOpenRef.current = false;
      }
    };
  }, [clearTimer]);

  return (
    <span
      ref={triggerRef}
      onMouseEnter={show}
      onMouseLeave={hide}
      onFocus={show}
      onBlur={hide}
      onPointerDown={hide}
      className="inline-flex"
    >
      {children}
      {visible &&
        coords &&
        createPortal(
          <div
            ref={tooltipRef}
            role="tooltip"
            data-side={side}
            data-instant={instant ? "true" : undefined}
            style={{
              top: coords.top,
              left: coords.left,
              translate: side === "top" ? "-50% -100%" : "-50% 0",
              transformOrigin:
                coords.originX !== null
                  ? `${coords.originX}px ${side === "top" ? "100%" : "0%"}`
                  : side === "top"
                    ? "50% 100%"
                    : "50% 0%",
            }}
            className="tooltip-bubble fixed z-[140] pointer-events-none px-2.5 py-1.5 rounded-lg bg-[var(--bg-elevated)] border border-[var(--border-strong)] shadow-[0_8px_24px_rgba(0,0,0,0.45)] text-[11px] font-medium text-[var(--text-primary)] whitespace-nowrap"
          >
            {content}
          </div>,
          document.body,
        )}
    </span>
  );
};
