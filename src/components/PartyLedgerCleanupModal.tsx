import { useEffect, useId, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  CalendarX2,
  Lock,
  RotateCcw,
  ShieldAlert,
  Unlock,
} from "lucide-react";
import toast from "react-hot-toast";
import { Modal } from "./Modal";
import {
  formatBytes,
  formatRupees,
  ipc,
  parseIpcError,
  todayIST,
  type CustomerFinancials,
} from "../lib/ipc";

export type PartyCleanupMode = "reset" | "cutoff";

interface Props {
  open: boolean;
  mode: PartyCleanupMode;
  onClose: () => void;
  customerId: string;
  customerName: string;
  financials: CustomerFinancials;
  onChanged: () => void;
}

function formatPartyBalance(paise: number, isSupplier: boolean): string {
  const abs = formatRupees(Math.abs(paise));
  if (paise === 0) return `${abs} (Settled)`;
  if (isSupplier) {
    return paise < 0
      ? `${abs} (Supplier Payable)`
      : `${abs} (Supplier Advance / Receivable)`;
  }
  return paise > 0
    ? `${abs} (Outstanding Receivable)`
    : `${abs} (Customer Advance / Credit)`;
}

export function PartyLedgerCleanupModal({
  open,
  mode,
  onClose,
  customerId,
  customerName,
  financials,
  onChanged,
}: Props) {
  const qc = useQueryClient();
  const cutoffInputId = useId();
  const pinInputId = useId();
  const phraseInputId = useId();

  const isSupplier =
    (financials.productReceivedPaise > 0 && financials.productSentPaise === 0) ||
    (financials.currentBalancePaise < 0 &&
      financials.productReceivedPaise >= financials.productSentPaise);
  const partyLabel = isSupplier ? "Supplier" : "Customer";

  const [cutoffDate, setCutoffDate] = useState(todayIST());
  const [holdReason, setHoldReason] = useState("");
  const [pin, setPin] = useState("");
  const [phrase, setPhrase] = useState("");
  const [ackBackup, setAckBackup] = useState(false);

  const operation =
    mode === "reset" ? "RESET_CUSTOMER_WITH_BALANCE" : "DELETE_CUSTOMER_BEFORE_DATE";

  useEffect(() => {
    if (!open) return;
    setPin("");
    setPhrase("");
    setAckBackup(false);
  }, [open, mode, customerId]);

  const { data: status, isLoading: statusLoading } = useQuery({
    queryKey: ["customer-data-status", customerId],
    queryFn: () => ipc.getCustomerDataStatus(customerId),
    enabled: open && Boolean(customerId),
  });

  const {
    data: preview,
    isLoading: previewLoading,
    error: previewError,
    refetch: refetchPreview,
  } = useQuery({
    queryKey: [
      "party-cleanup-preview",
      customerId,
      operation,
      mode === "cutoff" ? cutoffDate : "",
      status?.legalHold ?? false,
    ],
    queryFn: () =>
      ipc.previewDataCleanup({
        operation,
        customerId,
        cutoffDate: mode === "cutoff" ? cutoffDate : undefined,
      }),
    enabled:
      open &&
      Boolean(customerId) &&
      (mode === "reset" || /^\d{4}-\d{2}-\d{2}$/.test(cutoffDate)),
  });

  const holdMut = useMutation({
    mutationFn: (nextHold: boolean) =>
      ipc.toggleCustomerLegalHold(
        customerId,
        nextHold,
        nextHold ? holdReason.trim() || "Statutory / dispute hold" : "",
      ),
    onSuccess: (_res, nextHold) => {
      toast.success(nextHold ? "Legal Hold enabled" : "Legal Hold removed");
      void qc.invalidateQueries({ queryKey: ["customer-data-status", customerId] });
      void refetchPreview();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const executeMut = useMutation({
    mutationFn: () => {
      if (!preview) throw new Error("Deletion preview is not ready yet");
      return ipc.executeDataCleanup({
        previewId: preview.previewId,
        pin,
        confirmationPhrase: phrase.trim(),
        acknowledgeBackupCopies: ackBackup,
      });
    },
    onSuccess: (res) => {
      const parts: string[] = [];
      if (res.deletedTransactions > 0) {
        parts.push(`${res.deletedTransactions} record(s) permanently deleted`);
      }
      if (res.archivedStatutoryRecords > 0) {
        parts.push(
          `${res.archivedStatutoryRecords} record(s) moved to statutory archive (attachments preserved)`,
        );
      }
      if (res.protectedRecordsRetained > 0) {
        parts.push(`${res.protectedRecordsRetained} linked record(s) retained`);
      }
      const detail = parts.length > 0 ? parts.join("; ") : "Balance carried forward";
      toast.success(
        `${mode === "reset" ? "Carry Forward Balance" : "Delete Records Before Date"} complete: ${detail}. Running automatic optimization & backup update.`,
      );
      onChanged();
      void qc.invalidateQueries({ queryKey: ["customer-data-status", customerId] });
      void qc.invalidateQueries({ queryKey: ["maintenance-status"] });
      void qc.invalidateQueries({ queryKey: ["hisab-analysis"] });
      void qc.invalidateQueries({ queryKey: ["cloud-storage-usage"] });
      onClose();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    executeMut.mutate();
  };

  const modalTitle =
    mode === "reset"
      ? `Carry Forward Balance`
      : `Delete Records Before Date`;

  const estReductionBytes = preview
    ? preview.estimatedDbBytesReclaimable + preview.estimatedAttachmentBytesReclaimable
    : 0;

  return (
    <Modal open={open} onClose={onClose} title={modalTitle} skipDirtyCheck>
      <div className="space-y-4 text-xs">
        {/* Selected Party & Legal Hold Status */}
        <div className="p-3 rounded-xl bg-background border border-border flex flex-wrap items-center justify-between gap-2">
          <div>
            <div className="text-muted">{partyLabel}</div>
            <div className="font-bold text-sm text-foreground">{customerName}</div>
            <div className="text-[11px] text-muted mt-0.5">
              Active Entries: {statusLoading ? "..." : status?.activeTxCount ?? 0}
              {status?.oldestTxDate
                ? ` • ${status.oldestTxDate} → ${status.newestTxDate}`
                : ""}
            </div>
          </div>

          {status && (
            <div className="flex items-center gap-2">
              {!status.legalHold && (
                <input
                  type="text"
                  value={holdReason}
                  onChange={(e) => setHoldReason(e.target.value)}
                  placeholder="Hold reason (opt)"
                  aria-label="Legal hold reason"
                  className="px-2 py-1 rounded-lg bg-input border border-input-border text-xs w-32"
                />
              )}
              <button
                type="button"
                disabled={holdMut.isPending}
                onClick={() => holdMut.mutate(!status.legalHold)}
                className={`inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-[11px] font-semibold ${
                  status.legalHold
                    ? "bg-amber-500/20 text-amber-400 hover:bg-amber-500/30"
                    : "border border-border hover:bg-surface-hover text-muted hover:text-foreground"
                }`}
              >
                {status.legalHold ? (
                  <>
                    <Lock className="w-3 h-3" /> Legal Hold On (Release)
                  </>
                ) : (
                  <>
                    <Unlock className="w-3 h-3" /> Legal Hold
                  </>
                )}
              </button>
            </div>
          )}
        </div>

        {/* Mode-Specific Controls */}
        {mode === "cutoff" ? (
          <div className="p-3 rounded-xl bg-background border border-border space-y-1.5">
            <label htmlFor={cutoffInputId} className="block font-semibold text-foreground">
              Delete Eligible Records Strictly Before Date *
            </label>
            <div className="flex flex-wrap items-center gap-3">
              <input
                id={cutoffInputId}
                type="date"
                value={cutoffDate}
                onChange={(e) => setCutoffDate(e.target.value)}
                className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
              />
              <span className="text-[11px] text-muted">
                All transactions on and after {cutoffDate || "this date"} are preserved.
                {isSupplier
                  ? " Purchase and payment totals remain unchanged."
                  : " Sales and payment counters remain unchanged."}
              </span>
            </div>
          </div>
        ) : (
          <div className="p-3 rounded-xl bg-background border border-border text-[11px] text-muted flex items-start gap-2">
            <RotateCcw className="w-3.5 h-3.5 shrink-0 mt-0.5 text-brand" />
            <span>
              Clears eligible detailed ledger history for this {partyLabel.toLowerCase()} only,
              resets {partyLabel.toLowerCase()} page counters to ₹0, and posts a single{" "}
              <strong className="text-foreground">Balance Carried Forward</strong> entry so
              outstanding {isSupplier ? "payable/advance" : "due/advance"} and Business Analysis
              totals stay exact.
            </span>
          </div>
        )}

        {/* Deletion Preview */}
        {previewLoading ? (
          <div className="p-4 rounded-xl border border-border bg-background text-center text-muted">
            Calculating deletion preview &amp; statutory protections...
          </div>
        ) : previewError ? (
          <div className="p-3 rounded-xl bg-rose-500/10 border border-rose-500/30 text-rose-400">
            {parseIpcError(previewError)}
          </div>
        ) : preview ? (
          <div className="p-3.5 rounded-xl border border-border bg-background space-y-3">
            {preview.blockers.length > 0 && (
              <div className="p-2.5 rounded-lg bg-rose-500/10 border border-rose-500/30 text-rose-400 space-y-1">
                <div className="font-semibold flex items-center gap-1.5">
                  <ShieldAlert className="w-4 h-4" />
                  Deletion Blocked
                </div>
                {preview.blockers.map((b, i) => (
                  <div key={i}>• {b}</div>
                ))}
              </div>
            )}

            {preview.warnings.length > 0 && (
              <div className="p-2.5 rounded-lg bg-amber-500/10 border border-amber-500/30 text-amber-300 space-y-1">
                <div className="font-semibold">Statutory Retention &amp; Cleanup Summary</div>
                {preview.warnings.map((w, i) => (
                  <div key={i}>• {w}</div>
                ))}
              </div>
            )}

            <div className="grid grid-cols-2 gap-2.5">
              <div className="p-2.5 rounded-lg bg-surface border border-border">
                <div className="text-[11px] text-muted">Selected {partyLabel}</div>
                <div className="font-semibold text-foreground truncate">{customerName}</div>
              </div>
              <div className="p-2.5 rounded-lg bg-surface border border-border">
                <div className="text-[11px] text-muted">Records to Permanently Delete</div>
                <div className="font-bold text-rose-400">
                  {preview.transactionsToDelete} record(s)
                </div>
              </div>
              <div className="p-2.5 rounded-lg bg-surface border border-border">
                <div className="text-[11px] text-muted">Legally Archived Records (Statutory)</div>
                <div className="font-bold text-amber-400">
                  {preview.statutoryRecordsToArchive} archived • {preview.protectedTxSkipped} active kept
                </div>
              </div>
              <div className="p-2.5 rounded-lg bg-surface border border-border">
                <div className="text-[11px] text-muted">Est. Attachment &amp; Storage Reduction</div>
                <div className="font-semibold text-foreground">
                  {preview.attachmentsToUnreference} attachment(s) • {formatBytes(estReductionBytes)}
                </div>
              </div>
              <div className="p-2.5 rounded-lg bg-surface border border-border">
                <div className="text-[11px] text-muted">Balance Before</div>
                <div className="font-semibold text-foreground">
                  {formatPartyBalance(preview.beforeBalancePaise, isSupplier)}
                </div>
              </div>
              <div className="p-2.5 rounded-lg bg-surface border border-border">
                <div className="text-[11px] text-muted">Balance After (Carried Forward)</div>
                <div className="font-semibold text-emerald-400">
                  {formatPartyBalance(preview.afterBalancePaise, isSupplier)}
                </div>
              </div>
            </div>

            <div className="p-2.5 rounded-lg bg-emerald-500/10 border border-emerald-500/25 text-emerald-300 text-[11px]">
              <strong>Financial Totals Unchanged:</strong> Business Analysis (FY, Calendar Year,
              P&amp;L, Cash Flow, Trial Balance), and all other customers &amp; suppliers remain
              100% unchanged. Unreferenced attachments, database optimization, and sanitized backups
              will update automatically.
            </div>

            {preview.canExecute && (
              <form onSubmit={handleSubmit} className="space-y-3 pt-2 border-t border-border">
                <label className="flex items-start gap-2 text-amber-300 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={ackBackup}
                    onChange={(e) => setAckBackup(e.target.checked)}
                    className="mt-0.5 accent-brand"
                  />
                  <span>
                    <AlertTriangle className="w-3.5 h-3.5 inline mr-1" />
                    I understand eligible detailed records and unreferenced attachments cannot be
                    recovered after permanent cleanup and managed backup replacement complete.
                  </span>
                </label>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                  <div>
                    <label htmlFor={pinInputId} className="block text-[11px] text-muted mb-1">
                      Owner PIN / Password *
                    </label>
                    <input
                      id={pinInputId}
                      type="password"
                      required
                      value={pin}
                      onChange={(e) => setPin(e.target.value)}
                      placeholder="Enter PIN / password"
                      className="w-full px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                    />
                  </div>
                  <div>
                    <label htmlFor={phraseInputId} className="block text-[11px] text-muted mb-1">
                      Type <span className="font-mono font-bold text-foreground">DELETE PERMANENTLY</span> *
                    </label>
                    <input
                      id={phraseInputId}
                      type="text"
                      required
                      value={phrase}
                      onChange={(e) => setPhrase(e.target.value)}
                      placeholder="DELETE PERMANENTLY"
                      className="w-full px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs font-mono"
                    />
                  </div>
                </div>

                <div className="flex items-center justify-end gap-2 pt-1">
                  <button
                    type="button"
                    onClick={onClose}
                    disabled={executeMut.isPending}
                    className="px-3.5 py-1.5 rounded-xl border border-border bg-surface hover:bg-surface-hover text-foreground font-medium"
                  >
                    Cancel
                  </button>
                  <button
                    type="submit"
                    disabled={
                      executeMut.isPending ||
                      !ackBackup ||
                      !pin.trim() ||
                      phrase.trim() !== "DELETE PERMANENTLY"
                    }
                    className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-xl bg-rose-600 hover:bg-rose-500 text-white font-semibold disabled:opacity-50"
                  >
                    {mode === "reset" ? (
                      <RotateCcw className="w-3.5 h-3.5" />
                    ) : (
                      <CalendarX2 className="w-3.5 h-3.5" />
                    )}
                    {executeMut.isPending
                      ? mode === "reset"
                        ? "Carrying Balance Forward..."
                        : "Deleting & Carrying Balance..."
                      : mode === "reset"
                      ? "Confirm Carry Forward Balance"
                      : "Confirm Delete Before Date"}
                  </button>
                </div>
              </form>
            )}
          </div>
        ) : null}
      </div>
    </Modal>
  );
}
