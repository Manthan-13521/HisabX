import { useEffect, useRef, useState, type FormEvent } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Paperclip } from "lucide-react";
import toast from "react-hot-toast";
import {
  fileToBase64,
  formatDateDDMMYYYY,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  rupeesToPaise,
  todayIST,
  type CreatePaymentInput,
  type DuplicatePaymentCheckResult,
  type PaymentMethod,
  type TransactionRecord,
} from "../../lib/ipc";
import { useAuth } from "../../lib/auth";
import { Modal } from "../common/Modal";
import { CustomerSearchSelect } from "../common/CustomerSearchSelect";
import { DateInput } from "../common/DateInput";

interface PaymentTransactionModalProps {
  open: boolean;
  onClose: () => void;
  fixedCustomer?: { id: string; name: string };
  initialType?: "received" | "paid";
  editingTransaction?: TransactionRecord | null;
  onSaved?: () => void;
}

export function PaymentTransactionModal({
  open,
  onClose,
  fixedCustomer,
  initialType = "received",
  editingTransaction = null,
  onSaved,
}: PaymentTransactionModalProps) {
  const qc = useQueryClient();
  const { profile } = useAuth();
  const isEditing = Boolean(editingTransaction);

  const paymentMethods = (profile?.paymentMethods?.length
    ? profile.paymentMethods
    : ["cash", "bank", "upi", "cheque", "other"]) as PaymentMethod[];

  const [customerId, setCustomerId] = useState(fixedCustomer?.id || "");
  const [paymentType, setPaymentType] = useState<"received" | "paid">(initialType);
  const [paymentMethod, setPaymentMethod] = useState<PaymentMethod>("upi");
  const [amount, setAmount] = useState("");
  const [date, setDate] = useState(todayIST());
  const [referenceNo, setReferenceNo] = useState("");
  const [notes, setNotes] = useState("");
  const [receiptId, setReceiptId] = useState<string | undefined>(undefined);
  const [receiptName, setReceiptName] = useState("");
  const [keepOriginalReceipt, setKeepOriginalReceipt] = useState(false);
  const [dupAttNotice, setDupAttNotice] = useState<string | null>(null);
  const [duplicateReview, setDuplicateReview] = useState<{
    draftKey: string;
    warning: DuplicatePaymentCheckResult;
  } | null>(null);
  const [checkingDuplicate, setCheckingDuplicate] = useState(false);
  const posting = useRef(false);
  const lastAttempt = useRef<{ draftKey: string; idempotencyKey: string } | null>(null);
  const draft = {
    customerId: fixedCustomer?.id || customerId,
    paymentType,
    paymentMethod,
    amountPaise: rupeesToPaise(amount),
    referenceNo: referenceNo.trim(),
    date,
    notes: notes.trim() || undefined,
    receiptAttachmentId: receiptId,
  };
  const draftKey = JSON.stringify(draft);
  const dupPayWarning = duplicateReview?.draftKey === draftKey ? duplicateReview.warning : null;

  useEffect(() => {
    if (!open) return;
    if (editingTransaction) {
      setCustomerId(editingTransaction.customerId);
      setPaymentType(editingTransaction.transactionType === "received" ? "received" : "paid");
      setPaymentMethod((editingTransaction.paymentMethod as PaymentMethod) || "upi");
      setAmount(
        editingTransaction.amountPaise > 0
          ? (editingTransaction.amountPaise / 100).toFixed(2).replace(/\.?0+$/, "")
          : ""
      );
      setDate(editingTransaction.txDate);
      setReferenceNo(editingTransaction.referenceNo || "");
      setNotes(editingTransaction.notes || "");
      setReceiptId(editingTransaction.receiptAttachmentId || undefined);
      setReceiptName(editingTransaction.receiptAttachmentId ? "Existing receipt attached" : "");
      setKeepOriginalReceipt(false);
      setDupAttNotice(null);
      setDuplicateReview(null);
      lastAttempt.current = null;
      return;
    }
    setCustomerId(fixedCustomer?.id || "");
    setPaymentType(initialType);
    setPaymentMethod("upi");
    setAmount("");
    setDate(todayIST());
    setReferenceNo("");
    setNotes("");
    setReceiptId(undefined);
    setReceiptName("");
    setKeepOriginalReceipt(false);
    setDupAttNotice(null);
    setDuplicateReview(null);
    lastAttempt.current = null;
  }, [open, fixedCustomer?.id, initialType, editingTransaction]);

  const invalidateRelated = (customerId: string) => {
    void qc.invalidateQueries({ queryKey: ["entry-activity"] });
    void qc.invalidateQueries({ queryKey: ["payments-register"] });
    void qc.invalidateQueries({ queryKey: ["customers"] });
    for (const id of new Set([customerId, editingTransaction?.customerId])) {
      if (!id) continue;
      void qc.invalidateQueries({ queryKey: ["customer-detail", id] });
      void qc.invalidateQueries({ queryKey: ["customer-ledger", id] });
    }
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    void qc.invalidateQueries({ queryKey: ["hisab-analysis"] });
    void qc.invalidateQueries({ queryKey: ["cloud-storage-usage"] });
    void qc.invalidateQueries({ queryKey: ["cloud-overview"] });
  };

  const createMutation = useMutation({
    mutationFn: (input: CreatePaymentInput) => ipc.createPayment(input),
    onSuccess: (posting) => {
      toast.success("Payment saved");
      invalidateRelated(posting.customerId);
      onSaved?.();
      onClose();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const updateMutation = useMutation({
    mutationFn: (allowDuplicate: boolean) =>
      ipc.updatePayment({
        txId: editingTransaction!.id,
        expectedRevision: editingTransaction!.revision,
        customerId: draft.customerId,
        paymentType: draft.paymentType,
        paymentMethod: draft.paymentMethod,
        amountPaise: draft.amountPaise,
        referenceNo: draft.referenceNo,
        date: draft.date,
        notes: draft.notes,
        receiptAttachmentId: draft.receiptAttachmentId,
        allowDuplicate,
      }),
    onSuccess: (posting) => {
      toast.success("Payment updated");
      invalidateRelated(posting.customerId);
      onSaved?.();
      onClose();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const handleUploadReceipt = async (file: File) => {
    try {
      const b64 = await fileToBase64(file);
      const dupHits = await ipc.checkAttachmentDuplicates(b64).catch(() => []);
      if (dupHits.length > 0) {
        const hit = dupHits[0];
        setDupAttNotice(
          hit.matchKind === "EXACT_SHA256"
            ? `Identical file already stored (${hit.originalFilename}); reusing single physical copy.`
            : `Visually similar image detected (${hit.originalFilename}, distance ${hit.hammingDistance}). Verify this is not a duplicate payment screenshot.`,
        );
      } else {
        setDupAttNotice(null);
      }
      const att = await ipc.storeAttachmentBase64(file.name, b64, keepOriginalReceipt);
      setReceiptId(att.id);
      setReceiptName(att.originalFilename);
      toast.success(`Attached ${att.originalFilename}`);
    } catch (err) {
      toast.error(parseIpcError(err));
    }
  };

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (posting.current) return;
    if (!draft.customerId || draft.amountPaise <= 0) {
      toast.error("Customer and positive amount required");
      return;
    }
    posting.current = true;
    setCheckingDuplicate(true);
    try {
      if (!dupPayWarning) {
        const warning = await ipc.checkDuplicatePayment({
          customerId: draft.customerId,
          amountPaise: draft.amountPaise,
          txDate: draft.date,
          referenceNo: draft.referenceNo || undefined,
          attachmentId: draft.receiptAttachmentId,
          excludeTxId: editingTransaction?.id,
        }).catch(() => null);
        if (warning?.hasPotentialDuplicate) {
          setDuplicateReview({ draftKey, warning });
          return;
        }
      }
      if (editingTransaction) {
        await updateMutation
          .mutateAsync(Boolean(dupPayWarning))
          .catch(() => { /* The mutation displays the backend error. */ });
        return;
      }
      if (lastAttempt.current?.draftKey !== draftKey) {
        lastAttempt.current = { draftKey, idempotencyKey: generateIdempotencyKey() };
      }
      await createMutation.mutateAsync({
        ...draft,
        idempotencyKey: lastAttempt.current.idempotencyKey,
        allowDuplicate: Boolean(dupPayWarning),
      }).catch(() => { /* The mutation displays the backend error. */ });
    } finally {
      posting.current = false;
      setCheckingDuplicate(false);
    }
  };

  const isSaving = createMutation.isPending || updateMutation.isPending;

  return (
    <Modal open={open} onClose={onClose} title={isEditing ? "Edit Payment" : "Record Payment"}>
      <form onSubmit={handleSubmit}>
        <fieldset disabled={checkingDuplicate || isSaving} className="min-w-0 space-y-4">
        <div>
          <span className="block text-xs text-muted mb-1">Customer *</span>
          {fixedCustomer ? (
            <div
              className="w-full px-3 py-2 rounded-xl bg-background border border-border text-sm font-medium text-foreground truncate"
              title={fixedCustomer.name}
            >
              {fixedCustomer.name}
            </div>
          ) : (
            <CustomerSearchSelect
              value={customerId}
              initialLabel={editingTransaction?.customerName}
              required
              onSelect={(c) => setCustomerId(c?.id || "")}
            />
          )}
        </div>

        <div className="grid grid-cols-2 gap-3">
          <div>
            <label htmlFor="pay-type" className="block text-xs text-muted mb-1">
              Payment Type *
            </label>
            <select
              id="pay-type"
              value={paymentType}
              onChange={(e) => setPaymentType(e.target.value as "received" | "paid")}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
            >
              <option value="received">Payment Received (Customer paid us)</option>
              <option value="paid">Payment Given (We paid customer)</option>
            </select>
          </div>
          <div>
            <label htmlFor="pay-method" className="block text-xs text-muted mb-1">
              Payment Method *
            </label>
            <select
              id="pay-method"
              value={paymentMethod}
              onChange={(e) => setPaymentMethod(e.target.value as PaymentMethod)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
            >
              {paymentMethods.map((m) => (
                <option key={m} value={m}>
                  {m.toUpperCase()}
                </option>
              ))}
            </select>
          </div>
        </div>

        <div className="grid grid-cols-2 gap-3">
          <div>
            <label htmlFor="pay-amt" className="block text-xs text-muted mb-1">
              Amount (₹) *
            </label>
            <input
              id="pay-amt"
              type="text"
              inputMode="decimal"
              required
              value={amount}
              onChange={(e) => setAmount(e.target.value)}
              placeholder="0.00"
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
            />
          </div>
          <div>
            <label htmlFor="pay-date" className="block text-xs text-muted mb-1">
              Date *
            </label>
            <DateInput
              id="pay-date"
              required
              value={date}
              onChange={setDate}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
            />
          </div>
        </div>

        <div className="grid grid-cols-2 gap-3">
          <div>
            <label htmlFor="pay-ref" className="block text-xs text-muted mb-1">
              Reference No.
            </label>
            <input
              id="pay-ref"
              type="text"
              value={referenceNo}
              onChange={(e) => setReferenceNo(e.target.value)}
              placeholder="UTR / Cheque #"
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
            />
          </div>
          <div>
            <label htmlFor="pay-notes" className="block text-xs text-muted mb-1">
              Notes
            </label>
            <input
              id="pay-notes"
              type="text"
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              placeholder="Remarks"
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
            />
          </div>
        </div>

        <label className="inline-flex items-center gap-2 px-3 py-2 rounded-xl border border-border bg-background text-xs cursor-pointer">
          <Paperclip className="w-3.5 h-3.5 text-brand" />
          <span>{receiptName || "Attach payment proof / receipt"}</span>
          <input
            type="file"
            accept="image/png,image/jpeg,image/webp,image/gif,application/pdf"
            className="hidden"
            onChange={(e) => {
              const f = e.target.files?.[0];
              if (f) void handleUploadReceipt(f);
              e.target.value = "";
            }}
          />
        </label>
        <label className="inline-flex items-center gap-1.5 text-xs text-muted">
          <input type="checkbox" checked={keepOriginalReceipt} onChange={(e) => setKeepOriginalReceipt(e.target.checked)} />
          Keep original
        </label>

        {dupAttNotice && (
          <div className="p-2.5 rounded-xl bg-amber-500/10 border border-amber-500/30 text-amber-500 text-xs">
            {dupAttNotice}
          </div>
        )}

        {dupPayWarning && (
          <div className="p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-xs space-y-1.5">
            <div className="font-semibold text-amber-500">
              Possible Duplicate Payment Detected
              {dupPayWarning.hasExactUtrMatch ? " (Exact UTR / Reference Match)" : ""}
            </div>
            {dupPayWarning.historicalFingerprintMatch && (
              <div className="text-amber-500">
                Matches a previously recorded &amp; cleaned-up payment fingerprint.
              </div>
            )}
            {dupPayWarning.candidates.map((c) => (
              <div key={c.txId} className="text-foreground">
                • {formatDateDDMMYYYY(c.txDate)} — {c.customerName} — {c.matchReason}{" "}
                {c.referenceNo ? `(Ref: ${c.referenceNo})` : ""}
              </div>
            ))}
            <div className="text-muted">
              Click &quot;Confirm Separate Payment&quot; below to save anyway, or Cancel to review.
            </div>
          </div>
        )}

        <div className="flex justify-end gap-2 pt-2">
          <button
            type="button"
            onClick={onClose}
            className="px-4 py-2 rounded-xl border border-border text-sm"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={isSaving}
            className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold disabled:opacity-50"
          >
            {isSaving
              ? "Saving..."
              : checkingDuplicate
              ? "Checking..."
              : dupPayWarning
              ? "Confirm Separate Payment"
              : isEditing
              ? "Save Changes"
              : "Save Payment"}
          </button>
        </div>
        </fieldset>
      </form>
    </Modal>
  );
}
