import { useEffect, useRef } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, CheckCircle2, Loader2, RefreshCw } from "lucide-react";
import toast from "react-hot-toast";
import { ipc, parseIpcError } from "../../lib/ipc";

interface Props {
  showWhenIdle?: boolean;
}

export function MaintenanceStatusBanner({ showWhenIdle = false }: Props) {
  const qc = useQueryClient();
  const prevPhaseRef = useRef<string | null>(null);

  const { data: status } = useQuery({
    queryKey: ["maintenance-status"],
    queryFn: () => ipc.getMaintenanceStatus(),
    refetchInterval: (query) => {
      const ph = query.state.data?.phase;
      return ph === "VERIFYING" || ph === "CLEANING_ATTACHMENTS" ||
        ph === "OPTIMIZING_DATA" ||
        ph === "UPDATING_BACKUPS"
        ? 1200
        : ph === "BACKUP_CLEANUP_PENDING" ? 30000 : false;
    },
  });

  useEffect(() => {
    if (!status) return;
    const prev = prevPhaseRef.current;
    prevPhaseRef.current = status.phase;
    const wasRunning =
      prev === "VERIFYING" || prev === "CLEANING_ATTACHMENTS" ||
      prev === "OPTIMIZING_DATA" ||
      prev === "UPDATING_BACKUPS";
    if (
      wasRunning &&
      (status.phase === "COMPLETED" || (status.phase === "BACKUP_CLEANUP_PENDING" || status.phase === "RETRY_PENDING"))
    ) {
      void qc.invalidateQueries({ queryKey: ["cloud-storage-usage"] });
      void qc.invalidateQueries({ queryKey: ["cloud-overview"] });
      void qc.invalidateQueries({ queryKey: ["backups-list"] });
      void qc.invalidateQueries({ queryKey: ["pre-restores-list"] });
      void qc.invalidateQueries({ queryKey: ["diagnostics"] });
    }
  }, [status, qc]);

  const retryMut = useMutation({
    mutationFn: () => ipc.retryMaintenance(),
    onSuccess: (next) => {
      qc.setQueryData(["maintenance-status"], next);
      void qc.invalidateQueries({ queryKey: ["cloud-storage-usage"] });
      void qc.invalidateQueries({ queryKey: ["cloud-overview"] });
      void qc.invalidateQueries({ queryKey: ["backups-list"] });
      if (next.phase === "COMPLETED") {
        toast.success("Maintenance completed and sanitized backups updated");
      } else {
        toast.error(next.lastError || "Backup cleanup is still pending");
      }
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  if (!status) return null;
  if (status.phase === "IDLE" && !showWhenIdle) return null;

  const isRunning =
    status.phase === "VERIFYING" || status.phase === "CLEANING_ATTACHMENTS" ||
    status.phase === "OPTIMIZING_DATA" ||
    status.phase === "UPDATING_BACKUPS";

  if (isRunning) {
    return (
      <div
        role="status"
        aria-live="polite"
        className="p-3 rounded-xl bg-brand/10 border border-brand/30 text-xs flex flex-col gap-2"
      >
        <div className="flex items-center justify-between gap-2">
          <span className="inline-flex items-center gap-2 font-semibold text-brand">
            <Loader2 className="w-3.5 h-3.5 animate-spin" />
            {status.statusLabel}
          </span>
          <span className="text-[11px] text-muted">Automatic maintenance running...</span>
        </div>
        <progress
          aria-label="Automatic maintenance progress"
          className="w-full h-1.5 rounded-full overflow-hidden accent-brand"
        />
      </div>
    );
  }

  if ((status.phase === "BACKUP_CLEANUP_PENDING" || status.phase === "RETRY_PENDING")) {
    return (
      <div
        role="status"
        aria-live="polite"
        className="p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-xs flex flex-wrap items-center justify-between gap-2"
      >
        <div className="flex items-start gap-2 text-amber-800 dark:text-amber-300">
          <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5 text-amber-600 dark:text-amber-400" />
          <div>
            <div className="font-semibold">{status.statusLabel}</div>
            {status.lastError && (
              <div className="text-[11px] text-amber-700 dark:text-amber-200/80 mt-0.5">{status.lastError}</div>
            )}
          </div>
        </div>
        {status.phase === "RETRY_PENDING" && <button
          type="button"
          disabled={retryMut.isPending}
          onClick={() => retryMut.mutate()}
          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-amber-500/20 hover:bg-amber-500/30 text-amber-900 dark:text-amber-200 font-semibold disabled:opacity-50"
        >
          <RefreshCw className={`w-3.5 h-3.5 ${retryMut.isPending ? "animate-spin" : ""}`} />
          {retryMut.isPending ? "Retrying..." : "Retry Maintenance"}
        </button>}
      </div>
    );
  }

  if (status.phase === "COMPLETED" && status.targetCleanupGeneration > 0) {
    return (
      <div
        role="status"
        aria-live="polite"
        className="px-3 py-2 rounded-xl bg-emerald-500/10 border border-emerald-500/25 text-xs flex flex-wrap items-center justify-between gap-2 text-emerald-700 dark:text-emerald-400"
      >
        <span className="inline-flex items-center gap-1.5 font-medium">
          <CheckCircle2 className="w-3.5 h-3.5" />
          {status.statusLabel}
        </span>
        {status.completedAt && (
          <span className="text-[11px] text-muted">
            Last run: {status.completedAt.slice(0, 16).replace("T", " ")} UTC
          </span>
        )}
      </div>
    );
  }

  if (showWhenIdle) {
    return (
      <div className="px-3 py-2 rounded-xl bg-background border border-border text-xs flex items-center justify-between text-muted">
        <span>Automatic data optimization &amp; backup cleanup</span>
        <span className="font-medium text-foreground">Active (Automatic)</span>
      </div>
    );
  }

  return null;
}
