import { useEffect, useState, type FormEvent } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Paperclip } from "lucide-react";
import toast from "react-hot-toast";
import {
  fileToBase64,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  rupeesToPaise,
  todayIST,
  type PaymentMethod,
} from "../lib/ipc";
import { useAuth } from "../lib/auth";
import { Modal } from "./Modal";
import { CustomerSearchSelect } from "./CustomerSearchSelect";

interface PaymentTransactionModalProps {
  open: boolean;
  onClose: () => void;
  fixedCustomer?: { id: string; name: string };
  initialType?: "received" | "paid";
  onSaved?: () => void;
}

export function PaymentTransactionModal({
  open,
  onClose,
  fixedCustomer,
  initialType = "received",
  onSaved,
}: PaymentTransactionModalProps) {
  const qc = useQueryClient();
  const { profile } = useAuth();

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

  useEffect(() => {
    if (!open) return;
    setCustomerId(fixedCustomer?.id || "");
    setPaymentType(initialType);
    setPaymentMethod("upi");
    setAmount("");
    setDate(todayIST());
    setReferenceNo("");
    setNotes("");
    setReceiptId(undefined);
    setReceiptName("");
  }, [open, fixedCustomer?.id, initialType]);

  const createMutation = useMutation({
    mutationFn: () =>
      ipc.createPayment({
        customerId: fixedCustomer?.id || customerId,
        paymentType,
        paymentMethod,
        amountPaise: rupeesToPaise(amount),
        referenceNo: referenceNo.trim(),
        date,
        notes: notes.trim() || undefined,
        receiptAttachmentId: receiptId,
        idempotencyKey: generateIdempotencyKey(),
      }),
    onSuccess: () => {
      toast.success("Payment saved");
      void qc.invalidateQueries({ queryKey: ["payments-register"] });
      void qc.invalidateQueries({ queryKey: ["customers"] });
      void qc.invalidateQueries({ queryKey: ["customer-detail"] });
      void qc.invalidateQueries({ queryKey: ["customer-ledger"] });
      void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
      onSaved?.();
      onClose();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const handleUploadReceipt = async (file: File) => {
    try {
      const b64 = await fileToBase64(file);
      const att = await ipc.storeAttachmentBase64(file.name, b64);
      setReceiptId(att.id);
      setReceiptName(att.originalFilename);
      toast.success(`Attached ${att.originalFilename}`);
    } catch (err) {
      toast.error(parseIpcError(err));
    }
  };

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (!(fixedCustomer?.id || customerId) || rupeesToPaise(amount) <= 0) {
      toast.error("Customer and positive amount required");
      return;
    }
    createMutation.mutate();
  };

  return (
    <Modal open={open} onClose={onClose} title="Record Payment">
      <form onSubmit={handleSubmit} className="space-y-4">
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
            <input
              id="pay-date"
              type="date"
              required
              value={date}
              onChange={(e) => setDate(e.target.value)}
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
            disabled={createMutation.isPending}
            className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold disabled:opacity-50"
          >
            {createMutation.isPending ? "Saving..." : "Save Payment"}
          </button>
        </div>
      </form>
    </Modal>
  );
}
