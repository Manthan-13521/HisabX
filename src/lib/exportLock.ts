import { useSyncExternalStore } from "react";

let activeExports = 0;
const listeners = new Set<() => void>();

function notify() {
  for (const listener of listeners) {
    listener();
  }
}

export function isGlobalExportActive(): boolean {
  return activeExports > 0;
}

export function tryAcquireGlobalExport(): boolean {
  if (activeExports > 0) {
    return false;
  }
  activeExports += 1;
  notify();
  return true;
}

export function releaseGlobalExport(): void {
  if (activeExports > 0) {
    activeExports -= 1;
    notify();
  }
}

export function useGlobalExportActive(): boolean {
  return useSyncExternalStore(
    (onStoreChange) => {
      listeners.add(onStoreChange);
      return () => {
        listeners.delete(onStoreChange);
      };
    },
    () => activeExports > 0,
    () => false,
  );
}
