import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, Lock, ShieldAlert, Trash2, Unlock } from "lucide-react";
import toast from "react-hot-toast";
import { Modal } from "../common/Modal";
import { DateInput } from "../common/DateInput";
import {
  formatRupees,
  ipc,
  parseIpcError,
  todayIST,
  type CleanupPreviewRequest,
  type CleanupPreviewResult,
} from "../../lib/ipc";

interface Props {
  open: boolean;
  onClose: () => void;
  labourId: string;
  workerName: string;
  onChanged: () => void;
}

type WorkerOp =
  | "RESET_WORKER_LEDGER"
  | "DELETE_WORKER_BEFORE_DATE"
  | "PERMANENT_DELETE_WORKER";

export function ManageWorkerRecordsModal({
  open,
  onClose,
  labourId,
  workerName,
  onChanged,
}: Props) {
  const qc = useQueryClient();
  const [selectedOp, setSelectedOp] = useState<WorkerOp>("RESET_WORKER_LEDGER");
  const [cutoffDate, setCutoffDate] = useState(todayIST());
  const [notes, setNotes] = useState("");
  const [holdReason, setHoldReason] = useState("");
  const [preview, setPreview] = useState<CleanupPreviewResult | null>(null);
  const [pin, setPin] = useState("");
  const [phrase, setPhrase] = useState("");
  const [ackBackup, setAckBackup] = useState(false);

  const { data: status, isLoading } = useQuery({
    queryKey: ["worker-data-status", labourId],
    queryFn: () => ipc.getWorkerDataStatus(labourId),
    enabled: open && Boolean(labourId),
  });

  const holdMut = useMutation({
    mutationFn: (nextHold: boolean) =>
      ipc.toggleWorkerLegalHold(
        labourId,
        nextHold,
        nextHold ? holdReason.trim() || "Worker dispute / audit hold" : "",
      ),
    onSuccess: (_res, nextHold) => {
      toast.success(nextHold ? "Worker Legal Hold enabled" : "Worker Legal Hold removed");
      setPreview(null);
      void qc.invalidateQueries({ queryKey: ["worker-data-status", labourId] });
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
      if (res.housekeepingWarning) toast.error(res.housekeepingWarning);
      toast.success(`Worker cleanup complete (${res.deletedTransactions} records removed)`);
      setPreview(null);
      onChanged();
      onClose();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const handlePreview = () => {
    setPreview(null);
    previewMut.mutate({
      operation: selectedOp,
      customerId: labourId,
      cutoffDate: selectedOp === "DELETE_WORKER_BEFORE_DATE" ? cutoffDate : undefined,
      notes: notes.trim() || undefined,
    });
  };

  const handleExecute = (e: FormEvent) => {
    e.preventDefault();
    executeMut.mutate();
  };

  return (
    <Modal open={open} onClose={onClose} title={`Manage Worker Records — ${workerName}`}>
      {isLoading || !status ? (
        <div className="py-6 text-center text-xs text-muted">Loading worker status...</div>
      ) : (
        <div className="space-y-4 text-xs">
          <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">Wages Due</div>
              <div className="font-bold text-foreground mt-0.5">
                {formatRupees(status.outstandingWagesPaise)}
              </div>
            </div>
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">Advance Balance</div>
              <div className="font-bold text-amber-500 mt-0.5">
                {formatRupees(status.availableAdvancePaise)}
              </div>
            </div>
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">Payments / Adv</div>
              <div className="font-bold text-foreground mt-0.5">
                {status.paymentCount} / {status.advanceCount}
              </div>
            </div>
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">Attendance Rows</div>
              <div className="font-bold text-foreground mt-0.5">{status.attendanceCount}</div>
            </div>
          </div>

          <div className="p-3 rounded-xl border border-border bg-background flex flex-wrap items-center justify-between gap-2">
            <div className="font-semibold text-foreground flex items-center gap-1.5">
              {status.legalHold ? (
                <Lock className="w-3.5 h-3.5 text-amber-500" />
              ) : (
                <Unlock className="w-3.5 h-3.5 text-muted" />
              )}
              Legal Hold: {status.legalHold ? "ACTIVE" : "Off"}
            </div>
            <div className="flex items-center gap-2">
              {!status.legalHold && (
                <input
                  type="text"
                  value={holdReason}
                  onChange={(e) => setHoldReason(e.target.value)}
                  placeholder="Hold reason"
                  className="px-2 py-1 rounded-lg bg-input border border-input-border w-36"
                />
              )}
              <button
                type="button"
                disabled={holdMut.isPending}
                onClick={() => holdMut.mutate(!status.legalHold)}
                className="px-3 py-1 rounded-lg border border-border hover:bg-surface-hover font-semibold"
              >
                {status.legalHold ? "Release Hold" : "Enable Hold"}
              </button>
            </div>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
            <button
              type="button"
              onClick={() => {
                setSelectedOp("RESET_WORKER_LEDGER");
                setPreview(null);
              }}
              className={`p-2.5 rounded-xl border text-left ${
                selectedOp === "RESET_WORKER_LEDGER"
                  ? "border-brand bg-brand/10"
                  : "border-border bg-background"
              }`}
            >
              <div className="font-semibold">Reset Worker Ledger</div>
              <div className="text-muted mt-0.5">Preserves wages due or advance carry-forward.</div>
            </button>
            <button
              type="button"
              onClick={() => {
                setSelectedOp("DELETE_WORKER_BEFORE_DATE");
                setPreview(null);
              }}
              className={`p-2.5 rounded-xl border text-left ${
                selectedOp === "DELETE_WORKER_BEFORE_DATE"
                  ? "border-brand bg-brand/10"
                  : "border-border bg-background"
              }`}
            >
              <div className="font-semibold">Delete Before Date</div>
              <div className="text-muted mt-0.5">Deletes pre-cutoff history &amp; carries forward.</div>
            </button>
            <button
              type="button"
              onClick={() => {
                setSelectedOp("PERMANENT_DELETE_WORKER");
                setPreview(null);
              }}
              className={`p-2.5 rounded-xl border text-left ${
                selectedOp === "PERMANENT_DELETE_WORKER"
                  ? "border-rose-500 bg-rose-500/10"
                  : "border-border bg-background"
              }`}
            >
              <div className="font-semibold text-rose-500 flex items-center gap-1">
                <Trash2 className="w-3.5 h-3.5" />
                Delete Worker
              </div>
              <div className="text-muted mt-0.5">Requires ₹0.00 wages &amp; ₹0.00 advance.</div>
            </button>
          </div>

          {selectedOp === "DELETE_WORKER_BEFORE_DATE" && (
            <DateInput
              value={cutoffDate}
              onChange={(iso) => {
                setCutoffDate(iso);
                setPreview(null);
              }}
              className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
            />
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
              className="px-4 py-1.5 rounded-xl bg-brand text-white font-semibold"
            >
              {previewMut.isPending ? "Calculating..." : "Preview Impact"}
            </button>
          </div>

          {preview && (
            <div className="p-3 rounded-xl border border-border bg-background space-y-2.5">
              <div className="font-semibold">{preview.scopeLabel}</div>
              {preview.blockers.length > 0 && (
                <div className="p-2 rounded-lg bg-rose-500/10 border border-rose-500/30 text-rose-500">
                  <ShieldAlert className="w-3.5 h-3.5 inline mr-1" />
                  {preview.blockers.join(" ")}
                </div>
              )}
              <div className="text-muted">
                Records to remove: {preview.transactionsToDelete} | Net balance preserved:{" "}
                {formatRupees(preview.afterBalancePaise)}
              </div>
              {preview.canExecute && (
                <form onSubmit={handleExecute} className="space-y-2 pt-2 border-t border-border">
                  <label className="flex items-start gap-2 text-amber-500 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={ackBackup}
                      onChange={(e) => setAckBackup(e.target.checked)}
                      className="mt-0.5"
                    />
                    <span>
                      <AlertTriangle className="w-3.5 h-3.5 inline mr-1" />
                      I understand this permanently deletes worker records from the active DB.
                    </span>
                  </label>
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                    <input
                      type="password"
                      required
                      value={pin}
                      onChange={(e) => setPin(e.target.value)}
                      placeholder="Owner PIN *"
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
                      type="submit"
                      disabled={
                        !ackBackup ||
                        !pin.trim() ||
                        phrase.trim() !== "DELETE PERMANENTLY" ||
                        executeMut.isPending
                      }
                      className="px-4 py-1.5 rounded-xl bg-rose-600 text-white font-semibold disabled:opacity-50"
                    >
                      {executeMut.isPending ? "Executing..." : "Execute Cleanup"}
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
