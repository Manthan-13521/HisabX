import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ShieldAlert } from "lucide-react";
import toast from "react-hot-toast";
import { Modal } from "../common/Modal";
import { DateInput } from "../common/DateInput";
import {
  formatRupees,
  ipc,
  parseIpcError,
  todayIST,
  type CustomerFinancials,
} from "../../lib/ipc";

export type PartyCleanupMode = "reset" | "cutoff";

const progressLabels: Record<string, string> = {
  validating: "Checking confirmation and deletion safeguards…",
  snapshot: "Reading balances and financial totals before cleanup…",
  applying: "Updating the ledger and preserving required records…",
  reconciling: "Verifying balances, reports and database references before commit…",
  finalizing: "Ledger committed. Finishing local cleanup…",
};

interface Props {
  open: boolean;
  mode: PartyCleanupMode;
  onClose: () => void;
  customerId: string;
  customerName: string;
  financials: CustomerFinancials;
  onChanged: () => void;
}

function formatRecordCount(count: number): string {
  return count === 1 ? "1 record" : `${count} records`;
}

function getBalanceStatusLabel(paise: number, isSupplier: boolean): string {
  if (paise === 0) return "Settled";
  if (isSupplier) {
    return paise < 0 ? "Payable" : "Receivable";
  }
  return paise > 0 ? "Receivable" : "Payable";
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
  const [pin, setPin] = useState("");
  const [phrase, setPhrase] = useState("");
  const [ackConfirm, setAckConfirm] = useState(false);
  const [progress, setProgress] = useState("");
  const submitting = useRef(false);

  const isReset = mode === "reset";
  const operation = isReset ? "RESET_CUSTOMER_WITH_BALANCE" : "DELETE_CUSTOMER_BEFORE_DATE";
  const requiredPhrase = isReset ? "CARRY FORWARD" : "DELETE RECORDS";

  useEffect(() => {
    if (!open) return;
    setPin("");
    setPhrase("");
    setAckConfirm(false);
  }, [open, mode, customerId]);

  const {
    data: preview,
    isFetching: previewLoading,
    error: previewError,
    refetch: refreshPreview,
  } = useQuery({
    queryKey: [
      "party-cleanup-preview",
      customerId,
      operation,
      !isReset ? cutoffDate : "",
    ],
    queryFn: () =>
      ipc.previewDataCleanup({
        operation,
        customerId,
        cutoffDate: !isReset ? cutoffDate : undefined,
      }),
    enabled:
      open &&
      Boolean(customerId) &&
      (isReset || /^\d{4}-\d{2}-\d{2}$/.test(cutoffDate)),
  });

  const executeMut = useMutation({
    mutationFn: () => {
      if (!preview) throw new Error("Preview is not ready yet");
      return ipc.executeDataCleanup({
        previewId: preview.previewId,
        pin,
        confirmationPhrase: phrase.trim(),
        acknowledgeBackupCopies: ackConfirm,
      }, setProgress);
    },
    onSuccess: (res) => {
      if (res.housekeepingWarning) toast.error(res.housekeepingWarning);
      const removedCount = res.deletedTransactions + res.archivedStatutoryRecords;
      toast.success(
        isReset
          ? `Balance carried forward (${formatRecordCount(removedCount)} removed from active ledger).`
          : `Removed ${formatRecordCount(removedCount)} before ${cutoffDate}.`,
      );
      onChanged();
      void qc.invalidateQueries({
        queryKey: ["party-cleanup-preview", customerId],
        refetchType: "none",
      });
      void qc.invalidateQueries({ queryKey: ["customer-data-status", customerId] });
      void qc.invalidateQueries({ queryKey: ["maintenance-status"] });
      void qc.invalidateQueries({ queryKey: ["hisab-analysis"] });
      void qc.invalidateQueries({ queryKey: ["sales-trends"] });
      void qc.invalidateQueries({ queryKey: ["cloud-storage-usage"] });
      onClose();
    },
    onSettled: () => { submitting.current = false; },
  });

  const canSubmit = Boolean(
    preview?.canExecute && !previewError && !previewLoading && !executeMut.isPending &&
    ackConfirm && pin.trim() && phrase.trim() === requiredPhrase,
  );
  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (!canSubmit || submitting.current) return;
    submitting.current = true;
    setProgress("");
    executeMut.mutate();
  };

  const dismiss = () => {
    if (submitting.current || executeMut.isPending) return;
    executeMut.reset();
    onClose();
  };

  const modalTitle = isReset ? "Carry Forward Balance" : "Delete Records Before Date";
  const recordsToRemove = preview
    ? preview.transactionsToDelete + preview.statutoryRecordsToArchive
    : 0;
  const recordsText = formatRecordCount(recordsToRemove);
  const carryBalancePaise = preview?.afterBalancePaise ?? financials.currentBalancePaise;
  const balanceStatus = getBalanceStatusLabel(carryBalancePaise, isSupplier);

  const statutoryArchiveNotice =
    preview && preview.statutoryRecordsToArchive > 0
      ? isReset
        ? `Statutory records will be retained where required (${preview.statutoryRecordsToArchive} archived${preview.transactionsToDelete > 0 ? `, ${preview.transactionsToDelete} permanently deleted` : ""}).`
        : `Statutory records are retained where required (${preview.statutoryRecordsToArchive} archived${preview.transactionsToDelete > 0 ? `, ${preview.transactionsToDelete} permanently deleted` : ""}).`
      : null;

  return (
    <Modal open={open} onClose={dismiss} title={modalTitle} maxWidthClass="max-w-md" skipDirtyCheck>
      <form onSubmit={handleSubmit} className="space-y-3 text-xs">
        <div className="space-y-2.5">
          <div>
            <div className="text-[11px] text-muted">{partyLabel}</div>
            <div className="text-sm font-semibold text-foreground">{customerName}</div>
          </div>

          {isReset ? (
            <div>
              <div className="text-[11px] text-muted">
                Balance to carry forward ({balanceStatus})
              </div>
              <div className="text-lg font-bold tabular-nums text-foreground">
                {formatRupees(Math.abs(carryBalancePaise))}
              </div>
            </div>
          ) : (
            <div className="flex items-center justify-between gap-3">
              <label htmlFor={cutoffInputId} className="text-xs font-medium text-muted">
                Select cutoff date
              </label>
              <DateInput
                id={cutoffInputId}
                value={cutoffDate}
                onChange={setCutoffDate}
                disabled={executeMut.isPending}
                className="w-36 px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
              />
            </div>
          )}

          <div>
            <div className="text-[11px] text-muted">Records to remove</div>
            <div className="text-sm font-semibold text-foreground">
              {previewLoading ? "Calculating..." : preview ? recordsText : "—"}
            </div>
          </div>
        </div>

        {previewError || (open && executeMut.error) ? (
          <div className="p-2.5 rounded-xl bg-rose-500/10 border border-rose-500/30 text-rose-400">
            <p role="alert">{parseIpcError(previewError ?? executeMut.error)}</p>
            <button
              type="button"
              disabled={previewLoading || executeMut.isPending}
              onClick={() => {
                setPin("");
                setPhrase("");
                setAckConfirm(false);
                executeMut.reset();
                void refreshPreview();
              }}
              className="mt-2 underline disabled:opacity-50"
            >
              Refresh preview
            </button>
          </div>
        ) : preview && preview.blockers.length > 0 ? (
          <div className="p-2.5 rounded-xl bg-rose-500/10 border border-rose-500/30 text-rose-400 space-y-1">
            <div className="font-semibold flex items-center gap-1.5">
              <ShieldAlert className="w-3.5 h-3.5 shrink-0" />
              <span>Action blocked</span>
            </div>
            {preview.blockers.map((b, i) => (
              <div key={i}>{b}</div>
            ))}
          </div>
        ) : null}

        {(!isReset || statutoryArchiveNotice) && (
          <div className="text-[11px] text-muted leading-relaxed">
            {!isReset && "Outstanding balance and business analysis totals remain unchanged."}
            {!isReset && statutoryArchiveNotice ? " " : ""}
            {statutoryArchiveNotice}
          </div>
        )}

        {preview && preview.canExecute && (
          <div className="space-y-2.5 pt-2 border-t border-border">
            <label className="flex items-start gap-2 text-foreground cursor-pointer">
              <input
                type="checkbox"
                checked={ackConfirm}
                disabled={executeMut.isPending}
                onChange={(e) => setAckConfirm(e.target.checked)}
                className="mt-0.5 accent-brand"
              />
              <span>
                {isReset
                  ? `I confirm carrying forward this ${isSupplier ? "supplier" : "customer"}’s balance and removing ${recordsText} from the ledger.`
                  : `I confirm removing ${recordsText} before the selected date.`}
              </span>
            </label>

            <div>
              <label htmlFor={pinInputId} className="block text-[11px] text-muted mb-1">
                Owner PIN / Password
              </label>
              <input
                id={pinInputId}
                type="password"
                required
                disabled={executeMut.isPending}
                value={pin}
                onChange={(e) => setPin(e.target.value)}
                placeholder="Enter PIN / password"
                className="w-full px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
              />
            </div>

            <div>
              <label htmlFor={phraseInputId} className="block text-[11px] text-muted mb-1">
                Type <span className="font-mono font-bold text-foreground">{requiredPhrase}</span>{" "}
                to confirm
              </label>
              <input
                id={phraseInputId}
                type="text"
                required
                disabled={executeMut.isPending}
                value={phrase}
                onChange={(e) => setPhrase(e.target.value)}
                placeholder={requiredPhrase}
                className="w-full px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs font-mono text-foreground"
              />
            </div>
          </div>
        )}

        {executeMut.isPending && (
          <p role="status" className="text-[11px] text-muted">
            {progressLabels[progress] ?? "Waiting for the cleanup worker…"}
          </p>
        )}

        <div className="flex items-center justify-end gap-2 pt-2">
          <button
            type="button"
            onClick={dismiss}
            disabled={executeMut.isPending}
            className="px-3.5 py-1.5 rounded-xl border border-border bg-surface hover:bg-surface-hover text-foreground font-medium"
          >
            Cancel
          </button>
          {(!preview || preview.canExecute) && (
            <button
              type="submit"
              disabled={!canSubmit}
              className="px-4 py-1.5 rounded-xl bg-rose-600 hover:bg-rose-500 text-white font-semibold disabled:opacity-50"
            >
              {executeMut.isPending
                ? isReset
                  ? "Carrying Forward..."
                  : "Deleting..."
                : isReset
                ? "Carry Forward"
                : "Delete Records"}
            </button>
          )}
        </div>
      </form>
    </Modal>
  );
}
