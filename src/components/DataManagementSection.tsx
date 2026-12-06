import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  CalendarClock,
  Database,
  HardDrive,
  RefreshCw,
  ShieldAlert,
  Sparkles,
  Trash2,
} from "lucide-react";
import toast from "react-hot-toast";
import { Modal } from "./Modal";
import {
  formatBytes,
  formatRupees,
  ipc,
  parseIpcError,
  todayIST,
  type CleanupPreviewRequest,
  type CleanupPreviewResult,
} from "../lib/ipc";

type GlobalOp =
  | "DELETE_RECORDS_BEFORE_DATE"
  | "CLOSE_FINANCIAL_PERIOD"
  | "CLEAN_SETTLED_PARTIES";

export function DataManagementSection() {
  const qc = useQueryClient();

  const { data: overview, isLoading } = useQuery({
    queryKey: ["data-management-overview"],
    queryFn: () => ipc.getDataManagementOverview(),
  });

  const { data: policy } = useQuery({
    queryKey: ["retention-policy-snapshot"],
    queryFn: () => ipc.getRetentionPolicy(),
  });

  const [activeOp, setActiveOp] = useState<GlobalOp | null>(null);
  const [cutoffDate, setCutoffDate] = useState(todayIST());
  const [periodKey, setPeriodKey] = useState("FY2024-25");
  const [periodLabel, setPeriodLabel] = useState("FY 2024-25");
  const [periodStart, setPeriodStart] = useState("2024-04-01");
  const [periodEnd, setPeriodEnd] = useState("2025-03-31");
  const [notes, setNotes] = useState("");
  const [preview, setPreview] = useState<CleanupPreviewResult | null>(null);
  const [pin, setPin] = useState("");
  const [phrase, setPhrase] = useState("");
  const [ackBackup, setAckBackup] = useState(false);

  // Sanitized backup replacement modal
  const [sanitizeOpen, setSanitizeOpen] = useState(false);
  const [sanitizePin, setSanitizePin] = useState("");
  const [sanitizeIncludeCloud, setSanitizeIncludeCloud] = useState(true);

  const invalidateAll = () => {
    void qc.invalidateQueries();
  };

  const previewMut = useMutation({
    mutationFn: (req: CleanupPreviewRequest) => ipc.previewDataCleanup(req),
    onSuccess: (res) => {
      setPreview(res);
      setPin("");
      setPhrase("");
      setAckBackup(false);
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const executeMut = useMutation({
    mutationFn: () => {
      if (!preview) throw new Error("Generate preview first");
      return ipc.executeDataCleanup({
        previewId: preview.previewId,
        pin,
        confirmationPhrase: phrase.trim(),
        acknowledgeBackupCopies: ackBackup,
      });
    },
    onSuccess: (res) => {
      toast.success(
        `Deleted ${res.deletedTransactions} tx, ${res.deletedExpenses} expenses, ${res.deletedParties} parties (Gen #${res.cleanupGeneration})`,
      );
      setPreview(null);
      setActiveOp(null);
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const cleanFilesMut = useMutation({
    mutationFn: () => ipc.cleanUnnecessaryFiles(),
    onSuccess: (res) => {
      toast.success(
        `Cleaned ${res.pendingFilesDeleted + res.orphanFilesDeleted} files, ${res.expiredSessionsDeleted} expired sessions (${formatBytes(res.bytesReclaimed)} reclaimed)`,
      );
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const optimizeMut = useMutation({
    mutationFn: () => ipc.optimizeDatabase(),
    onSuccess: (res) => {
      toast.success(
        `Database optimized: ${formatBytes(res.beforeDbBytes)} → ${formatBytes(res.afterDbBytes)} (${formatBytes(res.reclaimedBytes)} reclaimed)`,
      );
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const sanitizeBackupsMut = useMutation({
    mutationFn: () => ipc.replaceBackupsWithSanitized(sanitizePin, sanitizeIncludeCloud),
    onSuccess: (res) => {
      toast.success(
        `Created sanitized backup ${res.local.newBackupId}; removed ${res.local.removedLocalBackups} old local + ${res.local.removedPreRestores} pre-restore backup(s).`,
      );
      for (const warning of res.cloud?.warnings ?? []) {
        toast(warning, { duration: 9000 });
      }
      setSanitizeOpen(false);
      setSanitizePin("");
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const openOpModal = (op: GlobalOp) => {
    setActiveOp(op);
    setPreview(null);
    setNotes("");
  };

  const handlePreview = () => {
    if (!activeOp) return;
    previewMut.mutate({
      operation: activeOp,
      cutoffDate:
        activeOp === "DELETE_RECORDS_BEFORE_DATE" || activeOp === "CLEAN_SETTLED_PARTIES"
          ? cutoffDate || undefined
          : undefined,
      periodKey: activeOp === "CLOSE_FINANCIAL_PERIOD" ? periodKey : undefined,
      periodLabel: activeOp === "CLOSE_FINANCIAL_PERIOD" ? periodLabel : undefined,
      startDate: activeOp === "CLOSE_FINANCIAL_PERIOD" ? periodStart : undefined,
      endDate: activeOp === "CLOSE_FINANCIAL_PERIOD" ? periodEnd : undefined,
      notes: notes.trim() || undefined,
    });
  };

  const handleExecute = (e: FormEvent) => {
    e.preventDefault();
    executeMut.mutate();
  };

  return (
    <div className="p-5 rounded-2xl bg-surface border border-border space-y-5">
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
        <div>
          <h2 className="text-base font-bold text-foreground flex items-center gap-2">
            <HardDrive className="w-4 h-4 text-brand" />
            Smart Data Management & 20-Year Lifecycle
          </h2>
          <p className="text-xs text-muted mt-0.5">
            Permanently delete old records, close financial periods, reclaim SQLite space, and
            sanitize backups while preserving balances, Trial Balance, P&L, and Cash Flow.
          </p>
        </div>
        {overview && (
          <div className="text-xs px-3 py-1 rounded-full bg-background border border-border text-muted">
            Cleanup Generation: <span className="font-bold text-foreground">#{overview.cleanupGeneration}</span>
          </div>
        )}
      </div>

      {isLoading || !overview ? (
        <div className="py-6 text-center text-xs text-muted">Calculating storage footprint...</div>
      ) : (
        <>
          {/* Storage Breakdown Cards */}
          <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-2.5 text-xs">
            <div className="p-3 rounded-xl bg-background border border-border">
              <div className="text-muted">SQLite DB (+WAL)</div>
              <div className="font-bold text-sm text-foreground mt-0.5">
                {formatBytes(overview.dbSizeBytes + overview.walSizeBytes)}
              </div>
              <div className="text-[11px] text-muted mt-0.5">
                Reclaimable: {formatBytes(overview.reclaimableBytes)}
              </div>
            </div>
            <div className="p-3 rounded-xl bg-background border border-border">
              <div className="text-muted">Attachments</div>
              <div className="font-bold text-sm text-foreground mt-0.5">
                {formatBytes(overview.attachmentsBytes)}
              </div>
              <div className="text-[11px] text-muted mt-0.5">{overview.counts?.attachments ?? 0} files</div>
            </div>
            <div className="p-3 rounded-xl bg-background border border-border">
              <div className="text-muted">Local Backups</div>
              <div className="font-bold text-sm text-foreground mt-0.5">
                {formatBytes(overview.backupsBytes)}
              </div>
              <div className="text-[11px] text-muted mt-0.5">
                Temp: {formatBytes(overview.tempBytes)}
              </div>
            </div>
            <div className="p-3 rounded-xl bg-background border border-border">
              <div className="text-muted">Active Records</div>
              <div className="font-bold text-sm text-foreground mt-0.5">
                {overview.counts.transactions} tx / {overview.counts.expenses} exp
              </div>
              <div className="text-[11px] text-muted mt-0.5">
                {overview.counts.customers} parties ({overview.counts.zeroBalanceParties} settled)
              </div>
            </div>
            <div className="p-3 rounded-xl bg-background border border-border">
              <div className="text-muted">Statutory Protected</div>
              <div className="font-bold text-sm text-foreground mt-0.5">
                {overview.protectedGstInvoicesCount} GST / {overview.legalHoldPartiesCount} Holds
              </div>
              <div className="text-[11px] text-muted mt-0.5">
                {overview.counts.historicalTxSummaries + overview.counts.historicalExpenseSummaries} daily summaries
              </div>
            </div>
            <div className="p-3 rounded-xl bg-background border border-border">
              <div className="text-muted">Total Local Size</div>
              <div className="font-bold text-sm text-brand mt-0.5">
                {formatBytes(overview.totalStorageBytes)}
              </div>
              <div className="text-[11px] text-muted mt-0.5 truncate">
                {overview.oldestTxDate ? `From ${overview.oldestTxDate}` : "Fresh database"}
              </div>
            </div>
          </div>

          {/* Action Buttons */}
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              onClick={() => openOpModal("DELETE_RECORDS_BEFORE_DATE")}
              className="inline-flex items-center gap-1.5 px-3 py-2 rounded-xl bg-rose-600/15 text-rose-500 hover:bg-rose-600/25 text-xs font-semibold"
            >
              <Trash2 className="w-3.5 h-3.5" />
              Delete Records Before Date
            </button>
            <button
              type="button"
              onClick={() => openOpModal("CLOSE_FINANCIAL_PERIOD")}
              className="inline-flex items-center gap-1.5 px-3 py-2 rounded-xl bg-brand/15 text-brand hover:bg-brand/25 text-xs font-semibold"
            >
              <CalendarClock className="w-3.5 h-3.5" />
              Close Financial Year / Period
            </button>
            <button
              type="button"
              onClick={() => openOpModal("CLEAN_SETTLED_PARTIES")}
              className="inline-flex items-center gap-1.5 px-3 py-2 rounded-xl border border-border bg-background hover:bg-surface-hover text-xs font-medium text-foreground"
            >
              <Trash2 className="w-3.5 h-3.5" />
              Clean Settled Parties
            </button>
            <button
              type="button"
              disabled={cleanFilesMut.isPending}
              onClick={() => cleanFilesMut.mutate()}
              className="inline-flex items-center gap-1.5 px-3 py-2 rounded-xl border border-border bg-background hover:bg-surface-hover text-xs font-medium text-foreground disabled:opacity-50"
            >
              <Sparkles className="w-3.5 h-3.5 text-amber-500" />
              {cleanFilesMut.isPending ? "Cleaning..." : "Clean Unnecessary Files"}
            </button>
            <button
              type="button"
              disabled={optimizeMut.isPending}
              onClick={() => optimizeMut.mutate()}
              className="inline-flex items-center gap-1.5 px-3 py-2 rounded-xl border border-border bg-background hover:bg-surface-hover text-xs font-medium text-foreground disabled:opacity-50"
            >
              <Database className="w-3.5 h-3.5 text-emerald-500" />
              {optimizeMut.isPending ? "Compacting..." : "Optimize Database (VACUUM)"}
            </button>
            <button
              type="button"
              onClick={() => setSanitizeOpen(true)}
              className="inline-flex items-center gap-1.5 px-3 py-2 rounded-xl border border-amber-500/40 bg-amber-500/10 hover:bg-amber-500/20 text-amber-500 text-xs font-semibold"
            >
              <RefreshCw className="w-3.5 h-3.5" />
              Replace Backups with Sanitized Backup
            </button>
          </div>

          {policy && (
            <div className="p-3 rounded-xl bg-background border border-border text-xs flex flex-wrap items-center justify-between gap-2">
              <div className="text-muted">
                <span className="font-semibold text-foreground">Statutory Policy:</span>{" "}
                {policy.entityType} | GST: {policy.gstRegistrationType}{" "}
                {policy.effectiveStatutoryCutoffDate
                  ? `(Protected from ${policy.effectiveStatutoryCutoffDate} onward)`
                  : "(No statutory date lock)"}
              </div>
              <div className="text-muted">
                Backup Limits: {policy.localBackupLimitCombined} Local Combined ·{" "}
                {policy.googleDriveBackupLimit} Drive · {policy.r2BackupLimit} R2
              </div>
            </div>
          )}

          {/* Closed Periods & Audit History */}
          <div className="grid grid-cols-1 lg:grid-cols-2 gap-4 text-xs">
            <div className="p-3.5 rounded-xl bg-background border border-border space-y-2">
              <div className="font-semibold text-foreground">
                Closed Financial Periods ({overview.closedPeriods.length})
              </div>
              {overview.closedPeriods.length === 0 ? (
                <div className="text-muted">No financial periods closed yet.</div>
              ) : (
                <div className="space-y-1.5 max-h-44 overflow-y-auto">
                  {overview.closedPeriods.map((cp) => (
                    <div
                      key={cp.id}
                      className="p-2 rounded-lg border border-border bg-surface flex items-center justify-between gap-2"
                    >
                      <div>
                        <div className="font-semibold text-foreground">
                          {cp.label} ({cp.startDate} → {cp.endDate})
                        </div>
                        <div className="text-muted">
                          Sales: {formatRupees(cp.totalSalesPaise)} | Exp:{" "}
                          {formatRupees(cp.totalExpensesPaise)}
                        </div>
                      </div>
                      <span className="px-2 py-0.5 rounded-full bg-emerald-500/15 text-emerald-500 font-semibold">
                        LOCKED
                      </span>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="p-3.5 rounded-xl bg-background border border-border space-y-2">
              <div className="font-semibold text-foreground">
                Cleanup Audit History ({overview.recentAudits.length})
              </div>
              {overview.recentAudits.length === 0 ? (
                <div className="text-muted">No permanent cleanup operations recorded yet.</div>
              ) : (
                <div className="space-y-1.5 max-h-44 overflow-y-auto">
                  {overview.recentAudits.map((a) => (
                    <div
                      key={a.id}
                      className="p-2 rounded-lg border border-border bg-surface flex items-center justify-between gap-2"
                    >
                      <div className="min-w-0">
                        <div className="font-semibold text-foreground truncate">{a.scopeLabel}</div>
                        <div className="text-muted">
                          Deleted: {a.recordsDeleted} | Protected: {a.recordsProtected} | Gen #
                          {a.cleanupGeneration}
                        </div>
                      </div>
                      <div className="text-[11px] text-muted shrink-0">
                        {a.executedAt.slice(0, 10)}
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>
        </>
      )}

      {/* Operation Preview & Execute Modal */}
      <Modal
        open={Boolean(activeOp)}
        onClose={() => setActiveOp(null)}
        title={
          activeOp === "CLOSE_FINANCIAL_PERIOD"
            ? "Close Financial Year / Period"
            : activeOp === "CLEAN_SETTLED_PARTIES"
            ? "Clean Settled Zero-Balance Parties"
            : "Delete Historical Records Before Date"
        }
      >
        <div className="space-y-3 text-xs">
          {activeOp === "DELETE_RECORDS_BEFORE_DATE" && (
            <div>
              <label className="block font-medium text-muted mb-1">
                Delete Eligible Records Strictly Before Date *
              </label>
              <input
                type="date"
                value={cutoffDate}
                onChange={(e) => {
                  setCutoffDate(e.target.value);
                  setPreview(null);
                }}
                className="px-3 py-1.5 rounded-xl bg-input border border-input-border"
              />
            </div>
          )}

          {activeOp === "CLEAN_SETTLED_PARTIES" && (
            <div>
              <label className="block font-medium text-muted mb-1">
                Require No Activity On or After Date (Optional)
              </label>
              <input
                type="date"
                value={cutoffDate}
                onChange={(e) => {
                  setCutoffDate(e.target.value);
                  setPreview(null);
                }}
                className="px-3 py-1.5 rounded-xl bg-input border border-input-border"
              />
            </div>
          )}

          {activeOp === "CLOSE_FINANCIAL_PERIOD" && (
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
              <div>
                <label className="block font-medium text-muted mb-1">Period Key *</label>
                <input
                  type="text"
                  value={periodKey}
                  onChange={(e) => {
                    setPeriodKey(e.target.value);
                    setPreview(null);
                  }}
                  placeholder="FY2024-25"
                  className="w-full px-3 py-1.5 rounded-xl bg-input border border-input-border"
                />
              </div>
              <div>
                <label className="block font-medium text-muted mb-1">Display Label *</label>
                <input
                  type="text"
                  value={periodLabel}
                  onChange={(e) => {
                    setPeriodLabel(e.target.value);
                    setPreview(null);
                  }}
                  placeholder="FY 2024-25"
                  className="w-full px-3 py-1.5 rounded-xl bg-input border border-input-border"
                />
              </div>
              <div>
                <label className="block font-medium text-muted mb-1">Start Date *</label>
                <input
                  type="date"
                  value={periodStart}
                  onChange={(e) => {
                    setPeriodStart(e.target.value);
                    setPreview(null);
                  }}
                  className="w-full px-3 py-1.5 rounded-xl bg-input border border-input-border"
                />
              </div>
              <div>
                <label className="block font-medium text-muted mb-1">End Date *</label>
                <input
                  type="date"
                  value={periodEnd}
                  onChange={(e) => {
                    setPeriodEnd(e.target.value);
                    setPreview(null);
                  }}
                  className="w-full px-3 py-1.5 rounded-xl bg-input border border-input-border"
                />
              </div>
            </div>
          )}

          <div className="flex items-center gap-2">
            <input
              type="text"
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              placeholder="Optional audit notes"
              className="flex-1 px-3 py-1.5 rounded-xl bg-input border border-input-border"
            />
            <button
              type="button"
              onClick={handlePreview}
              disabled={previewMut.isPending}
              className="px-4 py-1.5 rounded-xl bg-brand text-white font-semibold hover:opacity-90 disabled:opacity-50"
            >
              {previewMut.isPending ? "Calculating..." : "Preview Impact"}
            </button>
          </div>

          {preview && (
            <div className="p-3.5 rounded-xl border border-border bg-background space-y-3">
              <div className="font-semibold text-foreground">{preview.scopeLabel}</div>

              {preview.blockers.length > 0 && (
                <div className="p-2.5 rounded-lg bg-rose-500/10 border border-rose-500/30 text-rose-500 space-y-1">
                  <div className="font-semibold flex items-center gap-1.5">
                    <ShieldAlert className="w-4 h-4" />
                    Blocked
                  </div>
                  {preview.blockers.map((b, i) => (
                    <div key={i}>• {b}</div>
                  ))}
                </div>
              )}

              {preview.warnings.length > 0 && (
                <div className="p-2.5 rounded-lg bg-amber-500/10 border border-amber-500/30 text-amber-500 space-y-1">
                  {preview.warnings.map((w, i) => (
                    <div key={i}>• {w}</div>
                  ))}
                </div>
              )}

              <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
                <div>
                  <span className="text-muted">Transactions:</span>{" "}
                  <span className="font-bold">{preview.transactionsToDelete}</span>
                </div>
                <div>
                  <span className="text-muted">Expenses:</span>{" "}
                  <span className="font-bold">{preview.expensesToDelete}</span>
                </div>
                <div>
                  <span className="text-muted">Parties:</span>{" "}
                  <span className="font-bold">{preview.partiesToDelete}</span>
                </div>
                <div>
                  <span className="text-muted">Protected Skipped:</span>{" "}
                  <span className="font-bold">{preview.protectedTxSkipped}</span>
                </div>
              </div>
              <div className="text-muted">{preview.reportImpactNote}</div>

              {preview.canExecute && (
                <form onSubmit={handleExecute} className="space-y-2.5 pt-2 border-t border-border">
                  <label className="flex items-start gap-2 text-amber-500 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={ackBackup}
                      onChange={(e) => setAckBackup(e.target.checked)}
                      className="mt-0.5"
                    />
                    <span>
                      <AlertTriangle className="w-3.5 h-3.5 inline mr-1" />
                      I understand deleted records are removed permanently from the active database,
                      while earlier backups/exports remain untouched until replaced.
                    </span>
                  </label>

                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                    <input
                      type="password"
                      required
                      value={pin}
                      onChange={(e) => setPin(e.target.value)}
                      placeholder="Owner PIN / Password *"
                      className="px-3 py-1.5 rounded-xl bg-input border border-input-border"
                    />
                    <input
                      type="text"
                      required
                      value={phrase}
                      onChange={(e) => setPhrase(e.target.value)}
                      placeholder="Type DELETE PERMANENTLY *"
                      className="px-3 py-1.5 rounded-xl bg-input border border-input-border font-mono"
                    />
                  </div>

                  <div className="flex justify-end gap-2">
                    <button
                      type="button"
                      onClick={() => setPreview(null)}
                      className="px-3 py-1.5 rounded-xl border border-border"
                    >
                      Cancel
                    </button>
                    <button
                      type="submit"
                      disabled={
                        !ackBackup ||
                        !pin.trim() ||
                        phrase.trim() !== "DELETE PERMANENTLY" ||
                        executeMut.isPending
                      }
                      className="px-4 py-1.5 rounded-xl bg-rose-600 hover:bg-rose-500 text-white font-semibold disabled:opacity-50"
                    >
                      {executeMut.isPending ? "Executing..." : "Execute Permanent Cleanup"}
                    </button>
                  </div>
                </form>
              )}
            </div>
          )}
        </div>
      </Modal>

      {/* Replace Backups with Sanitized Backup Modal */}
      <Modal
        open={sanitizeOpen}
        onClose={() => setSanitizeOpen(false)}
        title="Replace Backups with Sanitized Backup"
      >
        <form
          onSubmit={(e) => {
            e.preventDefault();
            sanitizeBackupsMut.mutate();
          }}
          className="space-y-3 text-xs"
        >
          <p className="text-muted">
            Creates a fresh post-cleanup backup first, then deletes older local backups and
            pre-restore snapshots (and optionally older cloud backups) so deleted records do not
            remain in backup rotation.
          </p>
          <label className="flex items-center gap-2 cursor-pointer text-foreground">
            <input
              type="checkbox"
              checked={sanitizeIncludeCloud}
              onChange={(e) => setSanitizeIncludeCloud(e.target.checked)}
            />
            Also upload sanitized backup & remove older managed cloud backups (Drive / R2)
          </label>
          <input
            type="password"
            required
            value={sanitizePin}
            onChange={(e) => setSanitizePin(e.target.value)}
            placeholder="Enter Owner PIN / Password *"
            className="w-full px-3 py-2 rounded-xl bg-input border border-input-border"
          />
          <div className="flex justify-end gap-2 pt-1">
            <button
              type="button"
              onClick={() => setSanitizeOpen(false)}
              className="px-3 py-1.5 rounded-xl border border-border"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={!sanitizePin.trim() || sanitizeBackupsMut.isPending}
              className="px-4 py-1.5 rounded-xl bg-amber-600 hover:bg-amber-500 text-white font-semibold disabled:opacity-50"
            >
              {sanitizeBackupsMut.isPending ? "Replacing Backups..." : "Replace Backups"}
            </button>
          </div>
        </form>
      </Modal>
    </div>
  );
}
