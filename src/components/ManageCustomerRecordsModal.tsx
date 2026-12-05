import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router-dom";
import { AlertTriangle, Lock, ShieldAlert, Trash2, Unlock } from "lucide-react";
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

interface Props {
  open: boolean;
  onClose: () => void;
  customerId: string;
  customerName: string;
  onChanged: () => void;
}

type OpKey =
  | "RESET_CUSTOMER_WITH_BALANCE"
  | "RESET_CUSTOMER_FRESH_ZERO"
  | "DELETE_CUSTOMER_BEFORE_DATE"
  | "PERMANENT_DELETE_CUSTOMER";

export function ManageCustomerRecordsModal({
  open,
  onClose,
  customerId,
  customerName,
  onChanged,
}: Props) {
  const qc = useQueryClient();
  const navigate = useNavigate();

  const [selectedOp, setSelectedOp] = useState<OpKey>("RESET_CUSTOMER_WITH_BALANCE");
  const [cutoffDate, setCutoffDate] = useState(todayIST());
  const [notes, setNotes] = useState("");
  const [holdReason, setHoldReason] = useState("");
  const [preview, setPreview] = useState<CleanupPreviewResult | null>(null);
  const [pin, setPin] = useState("");
  const [phrase, setPhrase] = useState("");
  const [ackBackup, setAckBackup] = useState(false);

  const { data: status, isLoading } = useQuery({
    queryKey: ["customer-data-status", customerId],
    queryFn: () => ipc.getCustomerDataStatus(customerId),
    enabled: open && Boolean(customerId),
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
      setPreview(null);
      void qc.invalidateQueries({ queryKey: ["customer-data-status", customerId] });
      void qc.invalidateQueries({ queryKey: ["data-management-overview"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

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
        `Cleanup complete: ${res.deletedTransactions} transactions removed (Generation #${res.cleanupGeneration})`,
      );
      setPreview(null);
      onChanged();
      void qc.invalidateQueries({ queryKey: ["customer-data-status", customerId] });
      void qc.invalidateQueries({ queryKey: ["data-management-overview"] });
      onClose();
      if (res.deletedParties > 0) {
        navigate("/customers");
      }
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const handleGeneratePreview = () => {
    setPreview(null);
    previewMut.mutate({
      operation: selectedOp,
      customerId,
      cutoffDate: selectedOp === "DELETE_CUSTOMER_BEFORE_DATE" ? cutoffDate : undefined,
      notes: notes.trim() || undefined,
    });
  };

  const handleExecute = (e: FormEvent) => {
    e.preventDefault();
    executeMut.mutate();
  };

  return (
    <Modal open={open} onClose={onClose} title={`Manage Records — ${customerName}`}>
      {isLoading || !status ? (
        <div className="py-8 text-center text-sm text-muted">Loading ledger status...</div>
      ) : (
        <div className="space-y-4">
          {/* Status Summary */}
          <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5 text-xs">
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">Current Balance</div>
              <div className="font-bold text-foreground mt-0.5">
                {formatRupees(Math.abs(status.currentDuePaise))}{" "}
                <span className="text-[11px] font-normal text-muted">
                  {status.currentDuePaise > 0
                    ? "Receivable"
                    : status.currentDuePaise < 0
                    ? "Payable"
                    : "Settled"}
                </span>
              </div>
            </div>
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">Active Entries</div>
              <div className="font-bold text-foreground mt-0.5">{status.activeTxCount}</div>
            </div>
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">GST Protected</div>
              <div className="font-bold text-foreground mt-0.5">
                {status.protectedGstTxCount}
              </div>
            </div>
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">Date Range</div>
              <div className="font-medium text-foreground mt-0.5 truncate">
                {status.oldestTxDate ? `${status.oldestTxDate} → ${status.newestTxDate}` : "None"}
              </div>
            </div>
          </div>

          {/* Legal Hold Toggle */}
          <div className="p-3 rounded-xl border border-border bg-background flex flex-col sm:flex-row sm:items-center justify-between gap-2">
            <div className="text-xs">
              <div className="font-semibold text-foreground flex items-center gap-1.5">
                {status.legalHold ? (
                  <Lock className="w-3.5 h-3.5 text-amber-500" />
                ) : (
                  <Unlock className="w-3.5 h-3.5 text-muted" />
                )}
                Legal Hold: {status.legalHold ? "ACTIVE (Deletion Blocked)" : "Off"}
              </div>
              {status.legalHold && status.legalHoldReason && (
                <div className="text-muted mt-0.5">Reason: {status.legalHoldReason}</div>
              )}
            </div>
            <div className="flex items-center gap-2">
              {!status.legalHold && (
                <input
                  type="text"
                  value={holdReason}
                  onChange={(e) => setHoldReason(e.target.value)}
                  placeholder="Hold reason (optional)"
                  className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-xs w-40"
                />
              )}
              <button
                type="button"
                disabled={holdMut.isPending}
                onClick={() => holdMut.mutate(!status.legalHold)}
                className={`px-3 py-1.5 rounded-lg text-xs font-semibold ${
                  status.legalHold
                    ? "bg-amber-600/20 text-amber-500 hover:bg-amber-600/30"
                    : "border border-border hover:bg-surface-hover text-foreground"
                }`}
              >
                {status.legalHold ? "Release Hold" : "Enable Hold"}
              </button>
            </div>
          </div>

          {/* Operation Selector */}
          <div className="space-y-2">
            <div className="text-xs font-semibold text-foreground">Select Permanent Action</div>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 text-xs">
              <button
                type="button"
                onClick={() => {
                  setSelectedOp("RESET_CUSTOMER_WITH_BALANCE");
                  setPreview(null);
                }}
                className={`p-2.5 rounded-xl border text-left transition ${
                  selectedOp === "RESET_CUSTOMER_WITH_BALANCE"
                    ? "border-brand bg-brand/10"
                    : "border-border bg-background hover:bg-surface-hover"
                }`}
              >
                <div className="font-semibold text-foreground">A. Reset Ledger (Keep Balance)</div>
                <div className="text-muted mt-0.5">
                  Deletes eligible history; carries forward exact balance as Opening Balance.
                </div>
              </button>

              <button
                type="button"
                onClick={() => {
                  setSelectedOp("RESET_CUSTOMER_FRESH_ZERO");
                  setPreview(null);
                }}
                className={`p-2.5 rounded-xl border text-left transition ${
                  selectedOp === "RESET_CUSTOMER_FRESH_ZERO"
                    ? "border-brand bg-brand/10"
                    : "border-border bg-background hover:bg-surface-hover"
                }`}
              >
                <div className="font-semibold text-foreground">B. Fresh Start (₹0.00 Only)</div>
                <div className="text-muted mt-0.5">
                  Requires ₹0.00 balance. Clears old history while preserving Annual P&L.
                </div>
              </button>

              <button
                type="button"
                onClick={() => {
                  setSelectedOp("DELETE_CUSTOMER_BEFORE_DATE");
                  setPreview(null);
                }}
                className={`p-2.5 rounded-xl border text-left transition ${
                  selectedOp === "DELETE_CUSTOMER_BEFORE_DATE"
                    ? "border-brand bg-brand/10"
                    : "border-border bg-background hover:bg-surface-hover"
                }`}
              >
                <div className="font-semibold text-foreground">C. Delete Before Cutoff Date</div>
                <div className="text-muted mt-0.5">
                  Deletes eligible entries before date & carries forward pre-cutoff balance.
                </div>
              </button>

              <button
                type="button"
                onClick={() => {
                  setSelectedOp("PERMANENT_DELETE_CUSTOMER");
                  setPreview(null);
                }}
                className={`p-2.5 rounded-xl border text-left transition ${
                  selectedOp === "PERMANENT_DELETE_CUSTOMER"
                    ? "border-rose-500 bg-rose-500/10"
                    : "border-border bg-background hover:bg-surface-hover"
                }`}
              >
                <div className="font-semibold text-rose-500 flex items-center gap-1">
                  <Trash2 className="w-3.5 h-3.5" />
                  D. Permanently Delete Party
                </div>
                <div className="text-muted mt-0.5">
                  Requires ₹0.00 balance & no GST hold. Removes party & history forever.
                </div>
              </button>
            </div>
          </div>

          {selectedOp === "DELETE_CUSTOMER_BEFORE_DATE" && (
            <div>
              <label className="block text-xs font-medium text-muted mb-1">
                Delete Entries Strictly Before Date *
              </label>
              <input
                type="date"
                value={cutoffDate}
                onChange={(e) => {
                  setCutoffDate(e.target.value);
                  setPreview(null);
                }}
                className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
              />
            </div>
          )}

          <div className="flex items-center gap-2">
            <input
              type="text"
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              placeholder="Optional audit note (e.g., Settled FY25-26 ledger reset)"
              className="flex-1 px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
            />
            <button
              type="button"
              onClick={handleGeneratePreview}
              disabled={previewMut.isPending}
              className="px-4 py-1.5 rounded-xl bg-brand text-white text-xs font-semibold hover:opacity-90 disabled:opacity-50"
            >
              {previewMut.isPending ? "Calculating..." : "Preview Impact"}
            </button>
          </div>

          {/* Preview Results */}
          {preview && (
            <div className="p-3.5 rounded-xl border border-border bg-background space-y-3 text-xs">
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
                  <span className="text-muted">Protected Skipped:</span>{" "}
                  <span className="font-bold">{preview.protectedTxSkipped}</span>
                </div>
                <div>
                  <span className="text-muted">Before Balance:</span>{" "}
                  <span className="font-bold">{formatRupees(preview.beforeBalancePaise)}</span>
                </div>
                <div>
                  <span className="text-muted">After Balance:</span>{" "}
                  <span className="font-bold text-emerald-500">
                    {formatRupees(preview.afterBalancePaise)}
                  </span>
                </div>
              </div>
              <div className="text-muted">
                Est. Space Reclaimable:{" "}
                {formatBytes(
                  preview.estimatedDbBytesReclaimable +
                    preview.estimatedAttachmentBytesReclaimable,
                )}
                . {preview.reportImpactNote}
              </div>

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
                      I understand this permanently deletes records from the active database, while
                      older local/cloud backups or previously exported files remain until replaced in
                      Settings → Data Management.
                    </span>
                  </label>

                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                    <input
                      type="password"
                      required
                      value={pin}
                      onChange={(e) => setPin(e.target.value)}
                      placeholder="Owner PIN / Password *"
                      className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                    />
                    <input
                      type="text"
                      required
                      value={phrase}
                      onChange={(e) => setPhrase(e.target.value)}
                      placeholder="Type DELETE PERMANENTLY *"
                      className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs font-mono"
                    />
                  </div>

                  <div className="flex justify-end gap-2">
                    <button
                      type="button"
                      onClick={() => setPreview(null)}
                      className="px-3 py-1.5 rounded-xl border border-border text-xs"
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
                      className="px-4 py-1.5 rounded-xl bg-rose-600 hover:bg-rose-500 text-white text-xs font-semibold disabled:opacity-50"
                    >
                      {executeMut.isPending ? "Executing..." : "Execute Permanent Cleanup"}
                    </button>
                  </div>
                </form>
              )}
            </div>
          )}
        </div>
      )}
    </Modal>
  );
}
