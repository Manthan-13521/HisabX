import { useEffect, useRef, useState } from "react";
import {
  Check,
  Copy,
  Download,
  File,
  FileJson,
  FileSpreadsheet,
  FileText,
  FolderOpen,
  Loader2,
  X,
} from "lucide-react";
import toast from "react-hot-toast";
import {
  clearAllDownloadHistory,
  copyDownloadEntryToClipboard,
  dismissDownloadJob,
  formatDownloadSize,
  formatDownloadTime,
  openDownloadEntry,
  openDownloadsDirectory,
  showDownloadEntryInFolder,
  syncRecentDownloads,
  useDownloadsStore,
} from "../../lib/downloads";
import { parseIpcError, type DownloadEntry } from "../../lib/ipc";

function FileTypeIcon({ filename, mimeType }: { filename: string; mimeType: string }) {
  const lower = filename.toLowerCase();
  if (lower.endsWith(".pdf") || mimeType.includes("pdf")) {
    return <FileText className="w-4 h-4 text-rose-500 shrink-0" />;
  }
  if (lower.endsWith(".xlsx") || mimeType.includes("spreadsheet")) {
    return <FileSpreadsheet className="w-4 h-4 text-emerald-500 shrink-0" />;
  }
  if (lower.endsWith(".json") || mimeType.includes("json")) {
    return <FileJson className="w-4 h-4 text-amber-500 shrink-0" />;
  }
  return <File className="w-4 h-4 text-brand shrink-0" />;
}

export function DownloadsDropdown() {
  const { entries, jobs, loading, highlightActive } = useDownloadsStore();
  const [open, setOpen] = useState(false);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [busyActionId, setBusyActionId] = useState<string | null>(null);
  const containerRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    void syncRecentDownloads();
  }, []);

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  const generatingCount = jobs.filter((j) => j.status === "generating").length;

  const toggleOpen = () => {
    const next = !open;
    setOpen(next);
    if (next) {
      void syncRecentDownloads();
    }
  };

  const handleOpenFile = async (entry: DownloadEntry) => {
    if (!entry.exists) {
      toast.error("File unavailable. It may have been moved or deleted.");
      return;
    }
    setBusyActionId(entry.id);
    try {
      await openDownloadEntry(entry.id);
    } catch (err) {
      toast.error(parseIpcError(err));
    } finally {
      setBusyActionId(null);
    }
  };

  const handleCopyFile = async (entry: DownloadEntry) => {
    if (!entry.exists) {
      toast.error("File unavailable. It may have been moved or deleted.");
      return;
    }
    setBusyActionId(entry.id);
    try {
      await copyDownloadEntryToClipboard(entry.id);
      setCopiedId(entry.id);
      toast.success("File copied to clipboard");
      setTimeout(() => {
        setCopiedId((prev) => (prev === entry.id ? null : prev));
      }, 1800);
    } catch (err) {
      toast.error(parseIpcError(err));
    } finally {
      setBusyActionId(null);
    }
  };

  const handleShowInFolder = async (entry: DownloadEntry) => {
    if (!entry.exists) {
      toast.error("File unavailable. It may have been moved or deleted.");
      return;
    }
    setBusyActionId(entry.id);
    try {
      await showDownloadEntryInFolder(entry.id);
    } catch (err) {
      toast.error(parseIpcError(err));
    } finally {
      setBusyActionId(null);
    }
  };

  const handleOpenFolder = async () => {
    try {
      await openDownloadsDirectory();
    } catch (err) {
      toast.error(parseIpcError(err));
    }
  };

  const handleClearHistory = async () => {
    try {
      await clearAllDownloadHistory();
      toast.success("Download history cleared");
    } catch (err) {
      toast.error(parseIpcError(err));
    }
  };

  return (
    <div ref={containerRef} className="relative">
      <button
        type="button"
        onClick={toggleOpen}
        aria-expanded={open}
        aria-haspopup="dialog"
        title="Recent Downloads"
        className={`flex items-center gap-1.5 px-2.5 py-1.5 rounded-xl border text-xs transition-all ${
          highlightActive
            ? "bg-emerald-500/15 border-emerald-500/50 text-emerald-500 ring-2 ring-emerald-500/30 font-semibold"
            : open
              ? "bg-brand/15 border-brand/40 text-foreground"
              : "bg-surface-hover hover:bg-brand/15 text-muted hover:text-foreground border-border"
        }`}
      >
        {generatingCount > 0 ? (
          <Loader2 className="w-3.5 h-3.5 text-brand animate-spin" />
        ) : (
          <Download
            className={`w-3.5 h-3.5 ${highlightActive ? "text-emerald-500" : "text-brand"}`}
          />
        )}
        <span>Downloads</span>
      </button>

      {open && (
        <div
          role="dialog"
          aria-label="Recent Downloads"
          className="absolute right-0 mt-2 w-[360px] sm:w-[400px] rounded-2xl bg-surface border border-border shadow-2xl z-50 overflow-hidden"
        >
          <div className="px-4 py-3 border-b border-border flex items-center justify-between gap-2">
            <div>
              <h3 className="text-sm font-semibold text-foreground leading-tight">
                Recent Downloads
              </h3>
              <p className="text-[11px] text-muted">Latest 10 files</p>
            </div>
            {loading && <Loader2 className="w-3.5 h-3.5 text-muted animate-spin" />}
          </div>

          <div className="max-h-[340px] overflow-y-auto custom-scrollbar divide-y divide-border/70">
            {jobs.map((job) => (
              <div
                key={job.tempId}
                className="px-3.5 py-2.5 flex items-center justify-between gap-2 bg-surface-hover/40"
              >
                <div className="flex items-center gap-2.5 min-w-0">
                  {job.status === "generating" ? (
                    <Loader2 className="w-4 h-4 text-brand animate-spin shrink-0" />
                  ) : (
                    <FileText className="w-4 h-4 text-rose-500 shrink-0" />
                  )}
                  <div className="min-w-0">
                    <p className="text-xs font-medium text-foreground truncate">{job.label}</p>
                    {job.status === "generating" ? (
                      <p className="text-[11px] text-brand font-medium">Generating report…</p>
                    ) : (
                      <p className="text-[11px] text-rose-500 truncate">
                        Failed{job.errorMessage ? ` · ${job.errorMessage}` : ""}
                      </p>
                    )}
                  </div>
                </div>
                {job.status === "failed" && (
                  <button
                    type="button"
                    onClick={() => dismissDownloadJob(job.tempId)}
                    title="Dismiss"
                    aria-label="Dismiss failed export notice"
                    className="p-1 rounded-lg text-muted hover:text-foreground hover:bg-surface-hover shrink-0"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                )}
              </div>
            ))}

            {entries.length === 0 && jobs.length === 0 && (
              <div className="px-4 py-7 text-center text-xs text-muted">
                No recent exports yet. Exported PDF, Excel, and JSON files appear here.
              </div>
            )}

            {entries.map((entry) => {
              const isBusy = busyActionId === entry.id;
              const isCopied = copiedId === entry.id;
              return (
                <div
                  key={entry.id}
                  className="px-3.5 py-2.5 flex items-center justify-between gap-2 hover:bg-surface-hover/50 transition-colors"
                >
                  <div className="flex items-start gap-2.5 min-w-0 flex-1">
                    <div className="mt-0.5">
                      <FileTypeIcon filename={entry.filename} mimeType={entry.mimeType} />
                    </div>
                    <div className="min-w-0 flex-1">
                      <button
                        type="button"
                        disabled={!entry.exists || isBusy}
                        onClick={() => void handleOpenFile(entry)}
                        title={
                          entry.exists
                            ? `Open ${entry.filename}`
                            : "File unavailable (moved or deleted)"
                        }
                        className={`text-left text-xs font-medium truncate block max-w-full ${
                          entry.exists
                            ? "text-foreground hover:text-brand hover:underline cursor-pointer"
                            : "text-muted line-through cursor-not-allowed"
                        }`}
                      >
                        {entry.filename}
                      </button>
                      <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-[11px] text-muted">
                        <span>{formatDownloadSize(entry.sizeBytes)}</span>
                        <span>·</span>
                        <span>{formatDownloadTime(entry.downloadedAt)}</span>
                      </div>
                      <span
                        className={`inline-block mt-0.5 text-[10px] font-medium ${
                          entry.exists ? "text-emerald-500" : "text-rose-500"
                        }`}
                      >
                        {entry.exists ? "Downloaded" : "File unavailable"}
                      </span>
                    </div>
                  </div>

                  {entry.exists && (
                    <div className="flex items-center gap-1 shrink-0">
                      <button
                        type="button"
                        disabled={isBusy}
                        onClick={() => void handleCopyFile(entry)}
                        aria-label={`Copy ${entry.filename} to clipboard`}
                        title="Copy file to clipboard (paste into WhatsApp or Explorer)"
                        className="p-1.5 rounded-lg text-muted hover:text-foreground hover:bg-surface-hover border border-transparent hover:border-border disabled:opacity-50"
                      >
                        {isCopied ? (
                          <Check className="w-3.5 h-3.5 text-emerald-500" />
                        ) : (
                          <Copy className="w-3.5 h-3.5" />
                        )}
                      </button>
                      <button
                        type="button"
                        disabled={isBusy}
                        onClick={() => void handleShowInFolder(entry)}
                        aria-label={`Show ${entry.filename} in folder`}
                        title="Show in Windows File Explorer"
                        className="p-1.5 rounded-lg text-muted hover:text-foreground hover:bg-surface-hover border border-transparent hover:border-border disabled:opacity-50"
                      >
                        <FolderOpen className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  )}
                </div>
              );
            })}
          </div>

          <div className="px-3.5 py-2.5 border-t border-border bg-surface-hover/30 flex items-center justify-between gap-2 text-xs">
            <button
              type="button"
              onClick={() => void handleOpenFolder()}
              className="inline-flex items-center gap-1.5 text-brand hover:underline font-medium"
            >
              <FolderOpen className="w-3.5 h-3.5" />
              <span>Open Downloads Folder</span>
            </button>
            <button
              type="button"
              disabled={entries.length === 0 && jobs.length === 0}
              onClick={() => void handleClearHistory()}
              className="text-muted hover:text-foreground disabled:opacity-40 disabled:cursor-not-allowed"
            >
              Clear history
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
