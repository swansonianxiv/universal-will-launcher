import { useCallback, useEffect, useRef, useState } from "react";

type CloseHandler = () => void;

const escapeStack: CloseHandler[] = [];
let scrollLockCount = 0;
let savedMainOverflow = "";
let escapeListenerAttached = false;

function handleGlobalKeyDown(e: KeyboardEvent) {
  if (e.key !== "Escape" || escapeStack.length === 0) return;
  const top = escapeStack[escapeStack.length - 1];
  e.stopPropagation();
  top();
}

function acquireScrollLock() {
  const mainEl = document.querySelector("main");
  if (scrollLockCount === 0 && mainEl) {
    savedMainOverflow = mainEl.style.overflowY;
    mainEl.style.overflowY = "hidden";
  }
  scrollLockCount++;
}

function releaseScrollLock() {
  scrollLockCount = Math.max(0, scrollLockCount - 1);
  if (scrollLockCount === 0) {
    const mainEl = document.querySelector("main");
    if (mainEl) {
      mainEl.style.overflowY = savedMainOverflow;
    }
  }
}

/**
 * Keeps an element mounted for `exitMs` while `closing` is true so CSS transitions
 * can play an asymmetric pointer-dismiss exit, while `closeImmediate()` bypasses the
 * exit delay for keyboard (`Escape`) dismissal.
 */
export function useAnimatedPresence(open: boolean, exitMs: number) {
  const [mounted, setMounted] = useState(open);
  const [closing, setClosing] = useState(false);
  const timerRef = useRef<number | null>(null);
  const skipNextExitRef = useRef(false);

  const clearTimer = useCallback(() => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  const closeImmediate = useCallback(() => {
    clearTimer();
    skipNextExitRef.current = true;
    setClosing(false);
    setMounted(false);
  }, [clearTimer]);

  useEffect(() => {
    clearTimer();
    if (open) {
      skipNextExitRef.current = false;
      setClosing(false);
      setMounted(true);
      return;
    }
    if (!mounted) return;
    if (skipNextExitRef.current) {
      skipNextExitRef.current = false;
      setClosing(false);
      setMounted(false);
      return;
    }
    setClosing(true);
    timerRef.current = window.setTimeout(() => {
      timerRef.current = null;
      setClosing(false);
      setMounted(false);
    }, exitMs);
  }, [open, mounted, exitMs, clearTimer]);

  useEffect(() => clearTimer, [clearTimer]);

  return { mounted, closing, closeImmediate };
}

/**
 * Shared dialog lifecycle: reference-counted `<main>` scroll lock + LIFO Escape-key stack
 * so nested modals (e.g. ConfirmModal inside GameSelectorModal) close in stack order.
 */
export function useModalDialog(isOpen: boolean, onClose: () => void) {
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    if (!isOpen) return;

    acquireScrollLock();
    const entry: CloseHandler = () => onCloseRef.current();
    escapeStack.push(entry);

    if (!escapeListenerAttached) {
      window.addEventListener("keydown", handleGlobalKeyDown, true);
      escapeListenerAttached = true;
    }

    return () => {
      const idx = escapeStack.lastIndexOf(entry);
      if (idx !== -1) escapeStack.splice(idx, 1);
      if (escapeStack.length === 0 && escapeListenerAttached) {
        window.removeEventListener("keydown", handleGlobalKeyDown, true);
        escapeListenerAttached = false;
      }
      releaseScrollLock();
    };
  }, [isOpen]);
}
