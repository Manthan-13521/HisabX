import { useSyncExternalStore } from "react";
import {
  downloadExportResult,
  formatDateDDMMYYYY,
  getAuthToken,
  ipc,
  isTauriDesktopRuntime,
  onIpcSessionReset,
  parseIpcError,
  registerExportSaveHandler,
  triggerBrowserBlobDownload,
  type DownloadEntry,
  type ExportResult,
} from "./ipc";

export interface DownloadJob {
  tempId: string;
  label: string;
  status: "generating" | "failed";
  errorMessage?: string;
  startedAt: string;
}

export interface DownloadsStoreSnapshot {
  entries: DownloadEntry[];
  jobs: DownloadJob[];
  loading: boolean;
  highlightActive: boolean;
}

const HIGHLIGHT_MS = 2600;
const MAX_TRANSIENT_FAILED_JOBS = 3;

let entries: DownloadEntry[] = [];
let jobs: DownloadJob[] = [];
let loading = false;
let highlightActive = false;
let highlightTimer: ReturnType<typeof setTimeout> | null = null;
let snapshot: DownloadsStoreSnapshot = {
  entries,
  jobs,
  loading,
  highlightActive,
};

const listeners = new Set<() => void>();

function emit() {
  snapshot = {
    entries,
    jobs,
    loading,
    highlightActive,
  };
  for (const listener of listeners) {
    listener();
  }
}

function pulseHighlight() {
  highlightActive = true;
  if (highlightTimer) {
    clearTimeout(highlightTimer);
  }
  highlightTimer = setTimeout(() => {
    highlightActive = false;
    highlightTimer = null;
    emit();
  }, HIGHLIGHT_MS);
  emit();
}

export function resetDownloadsStore() {
  if (highlightTimer) {
    clearTimeout(highlightTimer);
    highlightTimer = null;
  }
  entries = [];
  jobs = [];
  loading = false;
  highlightActive = false;
  emit();
}

onIpcSessionReset(() => {
  resetDownloadsStore();
});

export function useDownloadsStore(): DownloadsStoreSnapshot {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    () => snapshot,
    () => snapshot
  );
}

export async function syncRecentDownloads(): Promise<void> {
  if (!getAuthToken()) {
    return;
  }
  loading = true;
  emit();
  try {
    const list = await ipc.listRecentDownloads();
    if (Array.isArray(list)) {
      entries = list.slice(0, 10);
    }
  } catch {
    // Ignore cleanly when unauthenticated or mocked in test harnesses
  } finally {
    loading = false;
    emit();
  }
}

export async function saveAndRegisterExport(result: ExportResult): Promise<DownloadEntry | null> {
  if (result.nativeDownload) {
    entries = result.nativeDownload.entries.slice(0, 10);
    pulseHighlight();
    return result.nativeDownload.entry;
  }

  if (isTauriDesktopRuntime()) {
    const saved = await ipc.saveAndRegisterDownload({
      filename: result.filename,
      mimeType: result.mimeType,
      dataB64: result.dataB64,
    });
    entries = saved.entries.slice(0, 10);
    pulseHighlight();
    return saved.entry;
  }

  // Fallback for mocked browser / Vitest environments
  triggerBrowserBlobDownload(result);
  const localEntry: DownloadEntry = {
    id: `local_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`,
    filename: result.filename,
    filePath: result.filename,
    mimeType: result.mimeType,
    sizeBytes: result.sizeBytes,
    downloadedAt: new Date().toISOString(),
    exists: true,
  };
  entries = [localEntry, ...entries].slice(0, 10);
  pulseHighlight();
  return localEntry;
}

registerExportSaveHandler(saveAndRegisterExport);

export function beginDownloadJob(label: string): string {
  const tempId = `dl_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`;
  jobs = [
    { tempId, label, status: "generating", startedAt: new Date().toISOString() },
    ...jobs.filter((j) => j.status === "generating" || j.status === "failed").slice(0, MAX_TRANSIENT_FAILED_JOBS + 2),
  ];
  emit();
  return tempId;
}

export function finishDownloadJobSuccess(tempId: string) {
  jobs = jobs.filter((j) => j.tempId !== tempId);
  emit();
}

export function finishDownloadJobFailure(tempId: string, err: unknown) {
  const msg = parseIpcError(err);
  jobs = jobs
    .map((j) =>
      j.tempId === tempId ? { ...j, status: "failed" as const, errorMessage: msg } : j
    )
    .slice(0, MAX_TRANSIENT_FAILED_JOBS + 2);
  emit();
}

export function dismissDownloadJob(tempId: string) {
  jobs = jobs.filter((j) => j.tempId !== tempId);
  emit();
}

export async function runTrackedExport<T>(
  label: string,
  task: () => Promise<T>,
  extractExport: (value: T) => ExportResult
): Promise<T> {
  const jobId = beginDownloadJob(label);
  try {
    const output = await task();
    const exportRes = extractExport(output);
    await downloadExportResult(exportRes);
    finishDownloadJobSuccess(jobId);
    return output;
  } catch (err) {
    finishDownloadJobFailure(jobId, err);
    throw err;
  }
}

export async function openDownloadEntry(id: string): Promise<void> {
  try {
    await ipc.openDownloadedFile(id);
  } catch (err) {
    const msg = parseIpcError(err);
    if (msg.toLowerCase().includes("unavailable")) {
      await syncRecentDownloads();
    }
    throw err;
  }
}

export async function showDownloadEntryInFolder(id: string): Promise<void> {
  try {
    await ipc.showDownloadedFileInFolder(id);
  } catch (err) {
    const msg = parseIpcError(err);
    if (msg.toLowerCase().includes("unavailable")) {
      await syncRecentDownloads();
    }
    throw err;
  }
}

export async function copyDownloadEntryToClipboard(id: string): Promise<void> {
  try {
    await ipc.copyDownloadedFileToClipboard(id);
  } catch (err) {
    const msg = parseIpcError(err);
    if (msg.toLowerCase().includes("unavailable")) {
      await syncRecentDownloads();
    }
    throw err;
  }
}

export async function openDownloadsDirectory(): Promise<void> {
  await ipc.openDownloadsFolder();
}

export async function clearAllDownloadHistory(): Promise<void> {
  await ipc.clearDownloadHistory();
  entries = [];
  jobs = jobs.filter((j) => j.status === "generating");
  emit();
}

export function formatDownloadSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 1024) {
    return `${Math.max(0, Math.round(bytes))} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${Math.round(bytes / 1024)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function formatDownloadTime(isoTimestamp: string, nowMs = Date.now()): string {
  const ts = Date.parse(isoTimestamp);
  if (!Number.isFinite(ts)) return isoTimestamp;
  const diffSec = Math.max(0, Math.floor((nowMs - ts) / 1000));
  if (diffSec < 45) return "Just now";
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) {
    return diffMin === 1 ? "1 minute ago" : `${diffMin} minutes ago`;
  }
  const dt = new Date(ts);
  const now = new Date(nowMs);
  const istOpts: Intl.DateTimeFormatOptions = {
    timeZone: "Asia/Kolkata",
    hour: "numeric",
    minute: "2-digit",
    hour12: true,
  };
  const timePart = dt.toLocaleTimeString("en-IN", istOpts).toUpperCase();
  const istDay = dt.toLocaleDateString("sv-SE", { timeZone: "Asia/Kolkata" });
  const nowDay = now.toLocaleDateString("sv-SE", { timeZone: "Asia/Kolkata" });
  if (istDay === nowDay) {
    return `Today, ${timePart}`;
  }
  return `${formatDateDDMMYYYY(istDay)}, ${timePart}`;
}
