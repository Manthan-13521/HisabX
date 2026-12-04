import { useEffect, useMemo, useState, type FormEvent } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { FileCheck, Loader2, Paperclip, Plus, Search } from "lucide-react";
import toast from "react-hot-toast";
import {
  fileToBase64,
  formatRupees,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  rupeesToPaise,
  todayIST,
  type PaymentMethod,
} from "../lib/ipc";
import { resolveDatePreset, type DatePresetKey } from "../lib/ledgerDisplay";
import { useAuth } from "../lib/auth";
import { Modal } from "../components/Modal";
import { CustomerSearchSelect } from "../components/CustomerSearchSelect";
import { ExportActionButtons } from "../components/ExportActionButtons";
import { AttachmentViewer } from "../components/AttachmentViewer";

export function PaymentsPage() {
  const navigate = useNavigate();
  const [searchParams, setSearchParams] = useSearchParams();
  const qc = useQueryClient();
  const { profile } = useAuth();
  const fyStart = profile?.financialYearStartMonth || 4;

  const [customerIdFilter, setCustomerIdFilter] = useState("");
  const [typeFilter, setTypeFilter] = useState("");
  const [methodFilter, setMethodFilter] = useState("");
  const [datePreset, setDatePreset] = useState<DatePresetKey>("all");
  const [customStart, setCustomStart] = useState("");
  const [customEnd, setCustomEnd] = useState("");
  const [search, setSearch] = useState("");
  const [page, setPage] = useState(1);

  const [viewerAttachmentId, setViewerAttachmentId] = useState<string | null>(null);

  // New Payment Modal
  const [open, setOpen] = useState(false);
  const [customerId, setCustomerId] = useState("");
  const [paymentType, setPaymentType] = useState<"received" | "paid">("received");
  const [paymentMethod, setPaymentMethod] = useState<PaymentMethod>("upi");
  const [amount, setAmount] = useState("");
  const [date, setDate] = useState(todayIST());
  const [referenceNo, setReferenceNo] = useState("");
  const [notes, setNotes] = useState("");
  const [receiptId, setReceiptId] = useState<string | undefined>(undefined);
  const [receiptName, setReceiptName] = useState("");

  useEffect(() => {
    if (searchParams.get("shortcut") === "new") {
      setOpen(true);
      setSearchParams({}, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  const dateRange = useMemo(() => {
    if (datePreset === "custom") {
      return {
        startDate: customStart || undefined,
        endDate: customEnd || undefined,
      };
    }
    const r = resolveDatePreset(datePreset, fyStart);
    return {
      startDate: r.startDate || undefined,
      endDate: r.endDate || undefined,
    };
  }, [datePreset, customStart, customEnd, fyStart]);

  const filter = useMemo(
    () => ({
      customerId: customerIdFilter || undefined,
      transactionType: typeFilter || undefined,
      paymentMethod: methodFilter || undefined,
      startDate: dateRange.startDate,
      endDate: dateRange.endDate,
      search: search.trim() || undefined,
      includeReversed: false,
      page,
      limit: 50,
    }),
    [customerIdFilter, typeFilter, methodFilter, dateRange, search, page]
  );

  const { data: resp, isLoading } = useQuery({
    queryKey: ["payments-register", filter],
    queryFn: () => ipc.listPayments(filter),
  });

  const paymentMethods = (profile?.paymentMethods?.length
    ? profile.paymentMethods
    : ["cash", "bank", "upi", "cheque", "other"]) as PaymentMethod[];

  const createMutation = useMutation({
    mutationFn: () =>
      ipc.createPayment({
        customerId,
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
      setOpen(false);
      setCustomerId("");
      setAmount("");
      setReferenceNo("");
      setNotes("");
      setReceiptId(undefined);
      setReceiptName("");
      void qc.invalidateQueries({ queryKey: ["payments-register"] });
      void qc.invalidateQueries({ queryKey: ["customers"] });
      void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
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
    if (!customerId) {
      toast.error("Please select a customer");
      return;
    }
    if (rupeesToPaise(amount) <= 0) {
      toast.error("Enter a positive payment amount");
      return;
    }
    createMutation.mutate();
  };

  const rows = resp?.data ?? [];
  const summary = resp?.summary;

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-foreground">Payments</h1>
          <p className="text-sm text-muted">
            Track money received and money paid across Cash, Bank, UPI, Cheque & Other methods
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <ExportActionButtons
            onExport={(kind) =>
              kind === "xlsx"
                ? ipc.exportPaymentsRegisterXlsx(filter)
                : ipc.exportPaymentsRegisterPdf(filter)
            }
          />
          <button
            type="button"
            onClick={() => setOpen(true)}
            className="inline-flex items-center gap-2 px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold hover:opacity-90"
          >
            <Plus className="w-4 h-4" />
            Record Payment
          </button>
        </div>
      </div>

      {/* Summary Cards */}
      {summary && (
        <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div className="p-4 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Payments Received</div>
            <div className="text-xl font-bold text-emerald-500 tabular-nums mt-0.5">
              {formatRupees(summary.totalReceiptsPaise)}
            </div>
          </div>
          <div className="p-4 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Payments Given</div>
            <div className="text-xl font-bold text-amber-500 tabular-nums mt-0.5">
              {formatRupees(summary.totalDisbursementsPaise)}
            </div>
          </div>
          <div className="p-4 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Net Cashflow</div>
            <div
              className={`text-xl font-bold tabular-nums mt-0.5 ${
                summary.netCashflowPaise >= 0 ? "text-emerald-500" : "text-rose-500"
              }`}
            >
              {formatRupees(summary.netCashflowPaise)}
            </div>
          </div>
        </div>
      )}

      {/* Filters */}
      <div className="p-4 rounded-2xl bg-surface border border-border space-y-3">
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-5 gap-2.5">
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-muted absolute left-3 top-2.5" />
            <input
              type="search"
              value={search}
              onChange={(e) => {
                setSearch(e.target.value);
                setPage(1);
              }}
              placeholder="Search reference or notes..."
              className="w-full pl-8 pr-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
            />
          </div>

          <CustomerSearchSelect
            value={customerIdFilter}
            onSelect={(c) => {
              setCustomerIdFilter(c?.id || "");
              setPage(1);
            }}
            placeholder="All Customers"
          />

          <select
            aria-label="Filter by payment type"
            value={typeFilter}
            onChange={(e) => {
              setTypeFilter(e.target.value);
              setPage(1);
            }}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
          >
            <option value="">All Payment Types</option>
            <option value="PAYMENT_RECEIVED">Payments Received</option>
            <option value="PAYMENT_GIVEN">Payments Given</option>
          </select>

          <select
            aria-label="Filter by payment method"
            value={methodFilter}
            onChange={(e) => {
              setMethodFilter(e.target.value);
              setPage(1);
            }}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
          >
            <option value="">All Methods</option>
            {paymentMethods.map((m) => (
              <option key={m} value={m}>
                {m.toUpperCase()}
              </option>
            ))}
          </select>

          <select
            aria-label="Filter by date range"
            value={datePreset}
            onChange={(e) => {
              setDatePreset(e.target.value as DatePresetKey);
              setPage(1);
            }}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
          >
            <option value="all">All Time</option>
            <option value="today">Today</option>
            <option value="yesterday">Yesterday</option>
            <option value="this_week">This Week</option>
            <option value="this_month">This Month</option>
            <option value="this_fy">This Financial Year</option>
            <option value="custom">Custom Range</option>
          </select>
        </div>

        {datePreset === "custom" && (
          <div className="flex flex-wrap gap-3 pt-1">
            <input
              type="date"
              value={customStart}
              onChange={(e) => setCustomStart(e.target.value)}
              className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-xs"
            />
            <input
              type="date"
              value={customEnd}
              onChange={(e) => setCustomEnd(e.target.value)}
              className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-xs"
            />
          </div>
        )}
      </div>

      {/* Table: Date | Customer | Payment Type | Payment Method | Reference | Amount | Receipt */}
      <div className="bg-surface border border-border rounded-2xl overflow-hidden">
        <div tabIndex={0} role="region" aria-label="Payments register" className="table-wrapper">
          <table className="w-full text-sm text-left">
            <thead className="bg-surface-hover/80 text-xs text-muted uppercase">
              <tr>
                <th className="px-4 py-3 font-semibold">Date</th>
                <th className="px-4 py-3 font-semibold">Customer</th>
                <th className="px-4 py-3 font-semibold">Payment Type</th>
                <th className="px-4 py-3 font-semibold">Payment Method</th>
                <th className="px-4 py-3 font-semibold">Reference</th>
                <th className="px-4 py-3 font-semibold text-right">Amount</th>
                <th className="px-4 py-3 font-semibold text-right">Receipt</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border-subtle">
              {isLoading ? (
                <tr>
                  <td colSpan={7} className="px-4 py-10 text-center text-muted">
                    <Loader2 className="w-4 h-4 animate-spin inline mr-2 text-brand" />
                    Loading payments...
                  </td>
                </tr>
              ) : rows.length === 0 ? (
                <tr>
                  <td colSpan={7} className="px-4 py-10 text-center text-muted">
                    No payment records matched.
                  </td>
                </tr>
              ) : (
                rows.map((tx) => {
                  const isSaleInline = tx.category === "SALE";
                  const isIn =
                    (tx.category === "PAYMENT" && tx.transactionType === "received") ||
                    (tx.category === "SALE" && tx.transactionType === "sent");
                  const amt = isSaleInline ? tx.paidAmountPaise : tx.amountPaise;
                  const typeLabel = isSaleInline
                    ? isIn
                      ? "Payment Received (Inline Sale)"
                      : "Payment Given (Inline)"
                    : isIn
                    ? "Payment Received"
                    : "Payment Given";
                  return (
                    <tr key={tx.id} className="hover:bg-surface-hover/50">
                      <td className="px-4 py-2.5 text-muted whitespace-nowrap">{tx.txDate}</td>
                      <td
                        onClick={() => navigate(`/customers/${tx.customerId}`)}
                        className="px-4 py-2.5 font-medium text-foreground cursor-pointer hover:underline"
                      >
                        {tx.customerName}
                      </td>
                      <td className="px-4 py-2.5 text-xs">
                        <span
                          className={`px-2 py-0.5 rounded-full border ${
                            isIn
                              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-500"
                              : "border-amber-500/30 bg-amber-500/10 text-amber-500"
                          }`}
                        >
                          {typeLabel}
                        </span>
                      </td>
                      <td className="px-4 py-2.5 text-xs uppercase text-muted">
                        {tx.paymentMethod || "—"}
                      </td>
                      <td className="px-4 py-2.5 text-muted text-xs">
                        {tx.referenceNo || tx.notes || "—"}
                      </td>
                      <td
                        className={`px-4 py-2.5 text-right font-semibold tabular-nums ${
                          isIn ? "text-emerald-500" : "text-amber-500"
                        }`}
                      >
                        {formatRupees(amt)}
                      </td>
                      <td className="px-4 py-2.5 text-right">
                        {tx.receiptAttachmentId ? (
                          <button
                            type="button"
                            onClick={() => setViewerAttachmentId(tx.receiptAttachmentId!)}
                            className="inline-flex items-center gap-1 px-2 py-1 rounded-lg bg-emerald-500/10 text-emerald-500 text-xs"
                          >
                            <FileCheck className="w-3.5 h-3.5" /> View
                          </button>
                        ) : (
                          <span className="text-muted text-xs">—</span>
                        )}
                      </td>
                    </tr>
                  );
                })
              )}
            </tbody>
          </table>
        </div>
      </div>

      {/* Record Payment Modal */}
      <Modal open={open} onClose={() => setOpen(false)} title="Record Payment">
        <form onSubmit={handleSubmit} className="space-y-4">
          <div>
            <span className="block text-xs text-muted mb-1">Customer *</span>
            <CustomerSearchSelect
              value={customerId}
              required
              onSelect={(c) => setCustomerId(c?.id || "")}
            />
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
              onClick={() => setOpen(false)}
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

      {viewerAttachmentId && (
        <AttachmentViewer
          attachmentId={viewerAttachmentId}
          onClose={() => setViewerAttachmentId(null)}
        />
      )}
    </div>
  );
}
