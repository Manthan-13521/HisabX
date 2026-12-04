import { useEffect, useState, type ChangeEvent, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router-dom";
import {
  CreditCard,
  Plus,
  ArrowDownLeft,
  ArrowUpRight,
  Paperclip,
  Eye,
  ChevronLeft,
  ChevronRight,
} from "lucide-react";
import toast from "react-hot-toast";
import { AttachmentViewer } from "../components/AttachmentViewer";
import { CustomerSearchSelect } from "../components/CustomerSearchSelect";
import { DateRangePickerPopover } from "../components/DateRangePickerPopover";
import { ExportActionButtons } from "../components/ExportActionButtons";
import { Modal } from "../components/Modal";
import {
  fileToBase64,
  formatRupees,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  rupeesToPaise,
  todayIST,
} from "../lib/ipc";
import { useShortcutListener } from "../lib/shortcuts";

export function PaymentsPage() {
  const qc = useQueryClient();
  const [searchParams, setSearchParams] = useSearchParams();
  const [filterCustomerId, setFilterCustomerId] = useState("");
  const [startDate, setStartDate] = useState("");
  const [endDate, setEndDate] = useState("");
  const [page, setPage] = useState(1);
  const [showModal, setShowModal] = useState(false);

  useEffect(() => {
    if (searchParams.get("shortcut") === "new") {
      setShowModal(true);
      setSearchParams({}, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  useShortcutListener("new_payment", () => setShowModal(true));
  useShortcutListener("new_record", () => setShowModal(true));
  const [viewAttId, setViewAttId] = useState<string | null>(null);
  const [uploadingTxId, setUploadingTxId] = useState<string | null>(null);

  const [customerId, setCustomerId] = useState("");
  const [payType, setPayType] = useState<"received" | "paid">("received");
  const [method, setMethod] = useState<"cash" | "upi" | "bank">("cash");
  const [amount, setAmount] = useState("");
  const [date, setDate] = useState(todayIST());
  const [notes, setNotes] = useState("");
  const [attId, setAttId] = useState<string | undefined>();

  const hasDateFilter = Boolean(startDate || endDate);

  const payQuery = useQuery({
    queryKey: ["payments-list", filterCustomerId, page],
    queryFn: () => ipc.listPayments(filterCustomerId || undefined, page, 25),
  });

  const filteredTxQuery = useQuery({
    queryKey: ["payments-filtered", filterCustomerId, startDate, endDate, page],
    queryFn: () =>
      ipc.listTransactions({
        customerId: filterCustomerId || undefined,
        startDate: startDate || undefined,
        endDate: endDate || undefined,
        onlyPayments: true,
        page,
        limit: 25,
      }),
    enabled: hasDateFilter,
  });

  const [payIdemKey, setPayIdemKey] = useState(() => generateIdempotencyKey());
  const createMut = useMutation({
    mutationFn: () =>
      ipc.createPayment({
        customerId,
        paymentType: payType,
        paymentMethod: method,
        amountPaise: rupeesToPaise(amount),
        date,
        notes,
        receiptAttachmentId: attId,
        idempotencyKey: payIdemKey,
      }),
    onSuccess: () => {
      toast.success("Payment recorded");
      setShowModal(false);
      setCustomerId("");
      setAmount("");
      setNotes("");
      setAttId(undefined);
      setPayIdemKey(generateIdempotencyKey());
      void qc.invalidateQueries({ queryKey: ["payments-list"] });
      void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
      void qc.invalidateQueries({ queryKey: ["customers"] });
      void qc.invalidateQueries({ queryKey: ["quick-health-pulse"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const handleReceiptUpload = async (e: ChangeEvent<HTMLInputElement>, target: "modal" | string) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    try {
      if (target !== "modal") setUploadingTxId(target);
      const b64 = await fileToBase64(file);
      const info = await ipc.storeAttachmentBase64(file.name, b64);
      if (target === "modal") {
        setAttId(info.id);
        toast.success(`Attached ${info.originalFilename}`);
      } else {
        await ipc.attachReceipt(target, info.id);
        toast.success("Receipt attached to payment");
        void qc.invalidateQueries({ queryKey: ["payments-list"] });
      }
    } catch (err) {
      toast.error(parseIpcError(err));
    } finally {
      setUploadingTxId(null);
    }
  };

  const summary = payQuery.data?.summary;

  return (
    <div className="space-y-5 max-w-7xl mx-auto">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2">
            <CreditCard className="w-6 h-6 text-brand" /> Payments & Cashflow Ledger
          </h1>
          <p className="text-sm text-muted">Canonical cash & UPI receipts, disbursements & inline sale settlements</p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <div className="w-56">
            <CustomerSearchSelect
              value={filterCustomerId}
              onSelect={(c) => {
                setFilterCustomerId(c?.id || "");
                setPage(1);
              }}
              placeholder="Filter by customer..."
            />
          </div>
          <DateRangePickerPopover
            startDate={startDate}
            endDate={endDate}
            onChange={(s, e) => {
              setStartDate(s);
              setEndDate(e);
              setPage(1);
            }}
          />
          <ExportActionButtons
            onExport={(kind) => {
              const f = {
                customerId: filterCustomerId || undefined,
                startDate: startDate || undefined,
                endDate: endDate || undefined,
              };
              return kind === "xlsx"
                ? ipc.exportPaymentsRegisterXlsx(f)
                : ipc.exportPaymentsRegisterPdf(f);
            }}
          />
          <button
            onClick={() => setShowModal(true)}
            className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-emerald-600 text-white text-sm font-medium hover:bg-emerald-500"
          >
            <Plus className="w-4 h-4" /> Record Payment
          </button>
        </div>
      </div>

      {/* Summary Cards */}
      <div className="grid grid-cols-1 sm:grid-cols-3 gap-4">
        <div className="p-5 rounded-2xl bg-surface border border-border flex items-center justify-between">
          <div>
            <div className="text-xs text-muted">Total Receipts (Cash In)</div>
            <div className="text-2xl font-bold font-mono text-emerald-400 mt-1">
              {formatRupees(summary?.totalReceiptsPaise ?? 0)}
            </div>
          </div>
          <div className="p-2.5 rounded-xl bg-emerald-500/10 text-emerald-400">
            <ArrowDownLeft className="w-5 h-5" />
          </div>
        </div>
        <div className="p-5 rounded-2xl bg-surface border border-border flex items-center justify-between">
          <div>
            <div className="text-xs text-muted">Total Disbursements (Cash Out)</div>
            <div className="text-2xl font-bold font-mono text-rose-400 mt-1">
              {formatRupees(summary?.totalDisbursementsPaise ?? 0)}
            </div>
          </div>
          <div className="p-2.5 rounded-xl bg-rose-500/10 text-rose-400">
            <ArrowUpRight className="w-5 h-5" />
          </div>
        </div>
        <div className="p-5 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Net Cashflow</div>
          <div
            className={`text-2xl font-bold font-mono mt-1 ${
              (summary?.netCashflowPaise ?? 0) >= 0 ? "text-brand" : "text-rose-400"
            }`}
          >
            {formatRupees(summary?.netCashflowPaise ?? 0)}
          </div>
        </div>
      </div>

      {/* Table */}
      <div className="rounded-2xl bg-surface border border-border overflow-hidden">
        <div className="overflow-x-auto">
          <table className="w-full text-sm">
            <thead className="bg-background/60 text-xs text-muted uppercase border-b border-border">
              <tr>
                <th className="text-left px-4 py-3">Date</th>
                <th className="text-left px-4 py-3">Customer</th>
                <th className="text-left px-4 py-3">Source / Direction</th>
                <th className="text-left px-4 py-3">Method</th>
                <th className="text-left px-4 py-3">Notes</th>
                <th className="text-right px-4 py-3">Cashflow Amount</th>
                <th className="text-center px-4 py-3">Receipt</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {(hasDateFilter ? filteredTxQuery.isLoading : payQuery.isLoading) ? (
                <tr>
                  <td colSpan={7} className="p-8 text-center text-muted">Loading cashflow...</td>
                </tr>
              ) : ((hasDateFilter ? filteredTxQuery.data?.data : payQuery.data?.data) ?? []).length === 0 ? (
                <tr>
                  <td colSpan={7} className="p-8 text-center text-muted">No payment entries yet.</td>
                </tr>
              ) : (
                ((hasDateFilter ? filteredTxQuery.data?.data : payQuery.data?.data) ?? []).map((tx) => {
                  const isReceipt =
                    (tx.category === "PAYMENT" && tx.transactionType === "received") ||
                    (tx.category === "SALE" && tx.transactionType === "sent");
                  const cashAmt = tx.category === "SALE" ? tx.paidAmountPaise : tx.amountPaise;
                  return (
                    <tr key={tx.id} className="hover:bg-surface-hover/50">
                      <td className="px-4 py-3 font-mono text-xs">{tx.txDate}</td>
                      <td className="px-4 py-3 font-medium">
                        <Link to={`/customers/${tx.customerId}`} className="hover:text-brand">
                          {tx.customerName}
                        </Link>
                      </td>
                      <td className="px-4 py-3">
                        <span
                          className={`px-2 py-0.5 rounded text-xs font-medium ${
                            isReceipt ? "bg-emerald-500/15 text-emerald-400" : "bg-rose-500/15 text-rose-400"
                          }`}
                        >
                          {tx.category === "SALE"
                            ? isReceipt
                              ? "Inline Sale Receipt"
                              : "Inline Sale Disbursement"
                            : isReceipt
                              ? "Received"
                              : "Disbursed"}
                        </span>
                      </td>
                      <td className="px-4 py-3 text-xs uppercase text-muted">{tx.paymentMethod || "SALE"}</td>
                      <td className="px-4 py-3 text-xs text-muted">{tx.notes || "—"}</td>
                      <td
                        className={`px-4 py-3 text-right font-mono font-semibold ${
                          isReceipt ? "text-emerald-400" : "text-rose-400"
                        }`}
                      >
                        {isReceipt ? "+" : "-"}
                        {formatRupees(cashAmt)}
                      </td>
                      <td className="px-4 py-3 text-center">
                        {tx.receiptAttachmentId ? (
                          <button
                            onClick={() => setViewAttId(tx.receiptAttachmentId!)}
                            className="inline-flex items-center gap-1 text-xs text-brand hover:underline"
                          >
                            <Eye className="w-3.5 h-3.5" /> View
                          </button>
                        ) : (
                          <label className="inline-flex items-center gap-1 px-2 py-1 rounded bg-surface-hover text-xs cursor-pointer">
                            <Paperclip className="w-3 h-3" />
                            {uploadingTxId === tx.id ? "..." : "Attach"}
                            <input
                              type="file"
                              accept="image/*,application/pdf"
                              className="hidden"
                              onChange={(e) => void handleReceiptUpload(e, tx.id)}
                            />
                          </label>
                        )}
                      </td>
                    </tr>
                  );
                })
              )}
            </tbody>
          </table>
        </div>
        {((hasDateFilter ? filteredTxQuery.data?.totalPages : payQuery.data?.totalPages) ?? 1) > 1 && (
          <div className="px-4 py-3 border-t border-border flex items-center justify-between text-xs text-muted">
            <span>
              Page {(hasDateFilter ? filteredTxQuery.data?.page : payQuery.data?.page) ?? page} of{" "}
              {(hasDateFilter ? filteredTxQuery.data?.totalPages : payQuery.data?.totalPages) ?? 1} (
              {(hasDateFilter ? filteredTxQuery.data?.total : payQuery.data?.total) ?? 0} entries)
            </span>
            <div className="flex gap-1.5">
              <button
                disabled={page <= 1}
                onClick={() => setPage((p) => p - 1)}
                className="p-1.5 rounded-lg border border-border disabled:opacity-40 hover:bg-surface-hover"
              >
                <ChevronLeft className="w-4 h-4" />
              </button>
              <button
                disabled={page >= ((hasDateFilter ? filteredTxQuery.data?.totalPages : payQuery.data?.totalPages) ?? 1)}
                onClick={() => setPage((p) => p + 1)}
                className="p-1.5 rounded-lg border border-border disabled:opacity-40 hover:bg-surface-hover"
              >
                <ChevronRight className="w-4 h-4" />
              </button>
            </div>
          </div>
        )}
      </div>

      <Modal open={showModal} onClose={() => setShowModal(false)} title="Record Payment">
        <form onSubmit={(e: FormEvent) => { e.preventDefault(); createMut.mutate(); }} className="space-y-3.5">
          <div>
            <label className="block text-xs text-muted mb-1">Customer *</label>
            <CustomerSearchSelect
              value={customerId}
              required
              allowClear={false}
              onSelect={(c) => setCustomerId(c?.id || "")}
              placeholder="Choose customer..."
            />
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Direction</label>
              <select
                value={payType}
                onChange={(e) => setPayType(e.target.value as "received" | "paid")}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="received">Payment Received</option>
                <option value="paid">Payment Given</option>
              </select>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Method</label>
              <select
                value={method}
                onChange={(e) => setMethod(e.target.value as "cash" | "upi" | "bank")}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="cash">Cash</option>
                <option value="upi">UPI</option>
                <option value="bank">Bank Transfer</option>
              </select>
            </div>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Amount (₹) *</label>
              <input
                required
                type="number"
                step="0.01"
                min="0.01"
                value={amount}
                onChange={(e) => setAmount(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Date (IST)</label>
              <input
                type="date"
                value={date}
                onChange={(e) => setDate(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Notes</label>
            <input
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <label className="flex items-center gap-2 text-xs cursor-pointer bg-background/60 p-3 rounded-xl border border-border">
            <Paperclip className="w-4 h-4 text-brand" />
            <span>{attId ? "Receipt attached ✓" : "Attach Receipt (optional)"}</span>
            <input
              type="file"
              accept="image/*,application/pdf"
              className="hidden"
              onChange={(e) => void handleReceiptUpload(e, "modal")}
            />
          </label>
          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => setShowModal(false)} className="px-4 py-2 rounded-xl bg-surface-hover text-sm">
              Cancel
            </button>
            <button
              type="submit"
              disabled={createMut.isPending}
              className="px-4 py-2 rounded-xl bg-emerald-600 text-white text-sm font-medium"
            >
              {createMut.isPending ? "Saving..." : "Record Payment"}
            </button>
          </div>
        </form>
      </Modal>

      <AttachmentViewer attachmentId={viewAttId} onClose={() => setViewAttId(null)} />
    </div>
  );
}
