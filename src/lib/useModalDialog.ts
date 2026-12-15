import { useEffect, useRef } from "react";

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
