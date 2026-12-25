import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { useSearchParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  CheckCircle2,
  FileCheck,
  Loader2,
  Paperclip,
  Plus,
  RotateCcw,
  Search,
} from "lucide-react";
import toast from "react-hot-toast";
import {
  fileToBase64,
  formatDateDDMMYYYY,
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
import { Modal } from "../components/common/Modal";
import { ExportActionButtons } from "../components/common/ExportActionButtons";
import { AttachmentViewer } from "../components/common/AttachmentViewer";
import { DateInput } from "../components/common/DateInput";
import { PaginationBar } from "../components/common/PaginationBar";
import { useDebouncedValue } from "../hooks/useDebouncedValue";

export function ExpensesPage() {
  const [searchParams, setSearchParams] = useSearchParams();
  const qc = useQueryClient();
  const { profile } = useAuth();
  const fyStart = profile?.financialYearStartMonth || 4;

  const [datePreset, setDatePreset] = useState<DatePresetKey>("this_month");
  const [customStart, setCustomStart] = useState("");
  const [customEnd, setCustomEnd] = useState("");
  const [catFilter, setCatFilter] = useState("");
  const [methodFilter, setMethodFilter] = useState("");
  const [paidFilter, setPaidFilter] = useState<"" | "paid" | "unpaid">("");
  const [search, setSearch] = useState("");
  const debouncedSearch = useDebouncedValue(search, 280);
  const [page, setPage] = useState(1);
  const [limit, setLimit] = useState(50);

  const [viewerAttachmentId, setViewerAttachmentId] = useState<string | null>(null);
  const [confirmReverseId, setConfirmReverseId] = useState<string | null>(null);
  const submitLockRef = useRef(false);
  const [draftIdempotencyKey, setDraftIdempotencyKey] = useState(() => generateIdempotencyKey());

  // Add Expense Modal
  const [open, setOpen] = useState(false);
  const [expenseDate, setExpenseDate] = useState(todayIST());
  const [category, setCategory] = useState("Transport");
  const [customCatName, setCustomCatName] = useState("");
  const [description, setDescription] = useState("");
  const [amount, setAmount] = useState("");
  const [paymentMethod, setPaymentMethod] = useState<PaymentMethod>("cash");
  const [isPaid, setIsPaid] = useState(true);
  const [vendorName, setVendorName] = useState("");
  const [notes, setNotes] = useState("");
  const [receiptId, setReceiptId] = useState<string | undefined>(undefined);
  const [receiptName, setReceiptName] = useState("");
  const [keepOriginalReceipt, setKeepOriginalReceipt] = useState(false);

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
      startDate: dateRange.startDate,
      endDate: dateRange.endDate,
      category: catFilter || undefined,
      paymentMethod: methodFilter || undefined,
      isPaid: paidFilter === "" ? undefined : paidFilter === "paid",
      search: debouncedSearch.trim() || undefined,
      page,
      limit,
    }),
    [dateRange, catFilter, methodFilter, paidFilter, debouncedSearch, page, limit]
  );

  const { data: categories = [] } = useQuery({
    queryKey: ["expense-categories"],
    queryFn: () => ipc.listExpenseCategories(),
  });

  const { data: resp, isLoading, isFetching } = useQuery({
    queryKey: ["expenses-list", filter],
    queryFn: () => ipc.listExpenses(filter),
  });

  const createCatMutation = useMutation({
    mutationFn: (name: string) => ipc.createExpenseCategory(name),
    onSuccess: (created) => {
      toast.success(`Category "${created.name}" added`);
      setCategory(created.name);
      setCustomCatName("");
      void qc.invalidateQueries({ queryKey: ["expense-categories"] });
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const createMutation = useMutation({
    mutationFn: () =>
      ipc.createExpense({
        expenseDate,
        category,
        description: description.trim(),
        amountPaise: rupeesToPaise(amount),
        paymentMethod,
        isPaid,
        vendorName: vendorName.trim() || undefined,
        receiptAttachmentId: receiptId,
        notes: notes.trim() || undefined,
        idempotencyKey: draftIdempotencyKey,
      }),
    onSuccess: () => {
      toast.success("Expense recorded");
      setOpen(false);
      setDescription("");
      setAmount("");
      setVendorName("");
      setNotes("");
      setIsPaid(true);
      setReceiptId(undefined);
      setReceiptName("");
      setKeepOriginalReceipt(false);
      setDraftIdempotencyKey(generateIdempotencyKey());
      void qc.invalidateQueries({ queryKey: ["expenses-list"] });
      void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
      void qc.invalidateQueries({ queryKey: ["hisab-analysis"] });
      void qc.invalidateQueries({ queryKey: ["cloud-storage-usage"] });
      void qc.invalidateQueries({ queryKey: ["cloud-overview"] });
    },
    onError: (err) => toast.error(parseIpcError(err)),
    onSettled: () => {
      submitLockRef.current = false;
    },
  });

  const markPaidMutation = useMutation({
    mutationFn: (expenseId: string) => ipc.markExpensePaid(expenseId, undefined, todayIST()),
    onSuccess: () => {
      toast.success("Expense marked Paid");
      void qc.invalidateQueries({ queryKey: ["expenses-list"] });
      void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
      void qc.invalidateQueries({ queryKey: ["hisab-analysis"] });
      void qc.invalidateQueries({ queryKey: ["cloud-storage-usage"] });
      void qc.invalidateQueries({ queryKey: ["cloud-overview"] });
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const reverseMutation = useMutation({
    mutationFn: (expenseId: string) => ipc.reverseExpense(expenseId, "Removed by user"),
    onSuccess: () => {
      toast.success("Expense reversed");
      void qc.invalidateQueries({ queryKey: ["expenses-list"] });
      void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
      void qc.invalidateQueries({ queryKey: ["hisab-analysis"] });
      void qc.invalidateQueries({ queryKey: ["cloud-storage-usage"] });
      void qc.invalidateQueries({ queryKey: ["cloud-overview"] });
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const handleUploadReceipt = async (file: File) => {
    try {
      const b64 = await fileToBase64(file);
      const att = await ipc.storeAttachmentBase64(file.name, b64, keepOriginalReceipt);
      setReceiptId(att.id);
      setReceiptName(att.originalFilename);
      toast.success(`Attached ${att.originalFilename}`);
    } catch (err) {
      toast.error(parseIpcError(err));
    }
  };

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (submitLockRef.current || createMutation.isPending) return;
    if (!description.trim() || rupeesToPaise(amount) <= 0) {
      toast.error("Description and positive amount are required");
      return;
    }
    submitLockRef.current = true;
    createMutation.mutate();
  };

  const paymentMethods = (profile?.paymentMethods?.length
    ? profile.paymentMethods
    : ["cash", "bank", "upi", "cheque", "other"]) as PaymentMethod[];

  const rows = resp?.expenses ?? [];

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-foreground">Business Expenses</h1>
          <p className="text-sm text-muted">
            Track daily operating expenses with customizable categories, paid/unpaid status & receipts
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <ExportActionButtons
            onExport={(kind) =>
              kind === "xlsx"
                ? ipc.exportExpensesRegisterXlsx(filter)
                : ipc.exportExpensesRegisterPdf(filter)
            }
          />
          <button
            type="button"
            onClick={() => {
              setDraftIdempotencyKey(generateIdempotencyKey());
              setOpen(true);
            }}
            className="inline-flex items-center gap-2 px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold hover:opacity-90"
          >
            <Plus className="w-4 h-4" />
            Add Expense
          </button>
        </div>
      </div>

      {/* Summary Cards */}
      {resp && (
        <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div className="p-4 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Total Expenses ({resp.totalCount})</div>
            <div className="text-xl font-bold tabular-nums text-foreground mt-0.5">
              {formatRupees(resp.totalAmountPaise)}
            </div>
            {(resp.historicalTotalAmountPaise ?? 0) > 0 && (
              <div className="text-[11px] text-muted mt-0.5">
                + {formatRupees(resp.historicalTotalAmountPaise ?? 0)} summarized ({resp.historicalCount ?? 0}) ={" "}
                <span className="font-semibold text-foreground">
                  {formatRupees(resp.totalAmountPaise + (resp.historicalTotalAmountPaise ?? 0))}
                </span>
              </div>
            )}
          </div>
          <div className="p-4 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Paid Out</div>
            <div className="text-xl font-bold tabular-nums text-emerald-700 dark:text-emerald-400 mt-0.5">
              {formatRupees(resp.paidAmountPaise)}
            </div>
            {(resp.historicalPaidAmountPaise ?? 0) > 0 && (
              <div className="text-[11px] text-muted mt-0.5">
                + {formatRupees(resp.historicalPaidAmountPaise ?? 0)} summarized ={" "}
                <span className="font-semibold text-foreground">
                  {formatRupees(resp.paidAmountPaise + (resp.historicalPaidAmountPaise ?? 0))}
                </span>
              </div>
            )}
          </div>
          <div className="p-4 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Unpaid / Pending</div>
            <div className="text-xl font-bold tabular-nums text-amber-700 dark:text-amber-400 mt-0.5">
              {formatRupees(resp.unpaidAmountPaise)}
            </div>
          </div>
        </div>
      )}

      {/* Filters */}
      <div className="p-4 rounded-2xl bg-surface border border-border space-y-3">
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-[1.5fr_repeat(4,minmax(0,1fr))] gap-2.5">
          <div className="relative min-w-0">
            <Search className="w-3.5 h-3.5 text-muted absolute left-3 top-2.5" />
            <input
              type="search"
              value={search}
              onChange={(e) => {
                setSearch(e.target.value);
                setPage(1);
              }}
              placeholder="Search description, vendor..."
              className="w-full pl-8 pr-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
            />
          </div>

          <select
            aria-label="Filter by category"
            value={catFilter}
            onChange={(e) => {
              setCatFilter(e.target.value);
              setPage(1);
            }}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
          >
            <option value="">All Categories</option>
            {categories.map((c) => (
              <option key={c.id} value={c.name}>
                {c.name}
              </option>
            ))}
          </select>

          <select
            aria-label="Filter by payment method"
            value={methodFilter}
            onChange={(e) => {
              setMethodFilter(e.target.value);
              setPage(1);
            }}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
          >
            <option value="">All Methods</option>
            {paymentMethods.map((m) => (
              <option key={m} value={m}>
                {m.toUpperCase()}
              </option>
            ))}
          </select>

          <select
            aria-label="Filter by paid status"
            value={paidFilter}
            onChange={(e) => {
              setPaidFilter(e.target.value as "" | "paid" | "unpaid");
              setPage(1);
            }}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
          >
            <option value="">Paid & Unpaid</option>
            <option value="paid">Paid Only</option>
            <option value="unpaid">Unpaid Only</option>
          </select>

          <select
            aria-label="Filter by date range"
            value={datePreset}
            onChange={(e) => {
              setDatePreset(e.target.value as DatePresetKey);
              setPage(1);
            }}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
          >
            <option value="all">All Time</option>
            <option value="today">Today</option>
            <option value="this_week">This Week</option>
            <option value="this_month">This Month</option>
            <option value="this_fy">This Financial Year</option>
            <option value="custom">Custom Range</option>
          </select>
        </div>

        {datePreset === "custom" && (
          <div className="flex flex-wrap gap-3 pt-1">
            <DateInput
              value={customStart}
              onChange={(v) => {
                setCustomStart(v);
                setPage(1);
              }}
              ariaLabel="From date"
              className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-xs"
            />
            <DateInput
              value={customEnd}
              onChange={(v) => {
                setCustomEnd(v);
                setPage(1);
              }}
              ariaLabel="To date"
              className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-xs"
            />
          </div>
        )}
      </div>

      {/* Expenses Table */}
      <div className="bg-surface border border-border rounded-2xl overflow-hidden">
        <div tabIndex={0} role="region" aria-label="Expenses list" className="table-wrapper">
          <table className="w-full text-sm text-left">
            <thead className="bg-surface-hover/80 text-xs text-muted uppercase">
              <tr>
                <th className="px-4 py-3 font-semibold">Date</th>
                <th className="px-4 py-3 font-semibold">Category</th>
                <th className="px-4 py-3 font-semibold">Description / Vendor</th>
                <th className="px-4 py-3 font-semibold">Method</th>
                <th className="px-4 py-3 font-semibold">Status</th>
                <th className="px-4 py-3 font-semibold text-right">Amount</th>
                <th className="px-4 py-3 font-semibold text-right">Actions</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border-subtle">
              {isLoading ? (
                <tr>
                  <td colSpan={7} className="px-4 py-10 text-center text-muted">
                    <Loader2 className="w-4 h-4 animate-spin inline mr-2 text-brand" />
                    Loading expenses...
                  </td>
                </tr>
              ) : rows.length === 0 ? (
                <tr>
                  <td colSpan={7} className="px-4 py-10 text-center text-muted">
                    No business expenses recorded for these filters.
                  </td>
                </tr>
              ) : (
                rows.map((e) => (
                  <tr key={e.id} className="hover:bg-surface-hover/50">
                    <td className="px-4 py-2.5 text-muted whitespace-nowrap">{formatDateDDMMYYYY(e.expenseDate)}</td>
                    <td className="px-4 py-2.5">
                      <span className="text-xs px-2 py-0.5 rounded-full bg-background border border-border">
                        {e.category}
                      </span>
                    </td>
                    <td className="px-4 py-2.5">
                      <div className="font-medium text-foreground">{e.description}</div>
                      {(e.vendorName || e.notes) && (
                        <div className="text-xs text-muted">
                          {[e.vendorName, e.notes].filter(Boolean).join(" • ")}
                        </div>
                      )}
                    </td>
                    <td className="px-4 py-2.5 text-xs uppercase text-muted">{e.paymentMethod}</td>
                    <td className="px-4 py-2.5 text-xs">
                      {e.isPaid ? (
                        <span className="text-emerald-500 font-medium">Paid</span>
                      ) : (
                        <button
                          type="button"
                          onClick={() => markPaidMutation.mutate(e.id)}
                          className="inline-flex items-center gap-1 px-2 py-0.5 rounded-lg bg-amber-500/15 text-amber-500 hover:bg-amber-500/25 font-medium"
                        >
                          <CheckCircle2 className="w-3 h-3" /> Unpaid (Mark Paid)
                        </button>
                      )}
                    </td>
                    <td className="px-4 py-2.5 text-right font-semibold tabular-nums">
                      {formatRupees(e.amountPaise)}
                    </td>
                    <td className="px-4 py-2.5 text-right whitespace-nowrap">
                      <div className="inline-flex items-center gap-1.5">
                        {e.receiptAttachmentId && (
                          <button
                            type="button"
                            onClick={() => setViewerAttachmentId(e.receiptAttachmentId!)}
                            className="p-1.5 rounded-lg bg-emerald-500/10 text-emerald-500"
                            title="View Receipt"
                          >
                            <FileCheck className="w-3.5 h-3.5" />
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => setConfirmReverseId(e.id)}
                          title="Reverse expense"
                          className="p-1.5 rounded-lg text-muted hover:text-rose-500 hover:bg-rose-500/10"
                        >
                          <RotateCcw className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
        {resp && (
          <PaginationBar
            page={page}
            limit={limit}
            total={resp.totalCount}
            totalPages={Math.max(1, Math.ceil((resp.totalCount || 0) / limit))}
            itemLabel="expenses"
            isFetching={isFetching}
            onPageChange={(nextPage) => setPage(nextPage)}
            onLimitChange={(nextLimit) => {
              setLimit(nextLimit);
              setPage(1);
            }}
          />
        )}
      </div>

      {/* Add Expense Modal */}
      <Modal open={open} onClose={() => setOpen(false)} title="Add Business Expense">
        <form onSubmit={handleSubmit} className="space-y-4">
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label htmlFor="exp-date" className="block text-xs text-muted mb-1">
                Date *
              </label>
              <DateInput
                id="exp-date"
                required
                value={expenseDate}
                onChange={setExpenseDate}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="exp-cat" className="block text-xs text-muted mb-1">
                Category *
              </label>
              <select
                id="exp-cat"
                value={category}
                onChange={(e) => setCategory(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                {categories.map((c) => (
                  <option key={c.id} value={c.name}>
                    {c.name}
                  </option>
                ))}
              </select>
            </div>
          </div>

          <div className="flex gap-2">
            <input
              type="text"
              value={customCatName}
              onChange={(e) => setCustomCatName(e.target.value)}
              placeholder="Or add new custom category..."
              className="flex-1 px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
            />
            <button
              type="button"
              disabled={!customCatName.trim() || createCatMutation.isPending}
              onClick={() => createCatMutation.mutate(customCatName.trim())}
              className="px-3 py-1.5 rounded-xl border border-border bg-surface hover:bg-surface-hover text-xs font-medium"
            >
              Add Category
            </button>
          </div>

          <div>
            <label htmlFor="exp-desc" className="block text-xs text-muted mb-1">
              Description *
            </label>
            <input
              id="exp-desc"
              type="text"
              required
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              placeholder="Office rent, courier charge, diesel..."
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label htmlFor="exp-amt" className="block text-xs text-muted mb-1">
                Amount (₹) *
              </label>
              <input
                id="exp-amt"
                type="text"
                inputMode="decimal"
                required
                value={amount}
                onChange={(e) => setAmount(e.target.value)}
                placeholder="0.00"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="exp-method" className="block text-xs text-muted mb-1">
                Payment Method *
              </label>
              <select
                id="exp-method"
                value={paymentMethod}
                onChange={(e) => setPaymentMethod(e.target.value as PaymentMethod)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                {paymentMethods.map((m) => (
                  <option key={m} value={m}>
                    {m.toUpperCase()}
                  </option>
                ))}
              </select>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3 items-center">
            <div>
              <label htmlFor="exp-vendor" className="block text-xs text-muted mb-1">
                Payee / Vendor Name
              </label>
              <input
                id="exp-vendor"
                type="text"
                value={vendorName}
                onChange={(e) => setVendorName(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <label className="flex items-center gap-2 text-sm text-foreground pt-4 cursor-pointer">
              <input
                type="checkbox"
                checked={isPaid}
                onChange={(e) => setIsPaid(e.target.checked)}
                className="rounded border-input-border accent-brand"
              />
              Already Paid (Cash Out Now)
            </label>
          </div>

          <div className="grid grid-cols-2 gap-3 items-center">
            <input
              type="text"
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              placeholder="Optional notes"
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
            <label className="inline-flex items-center gap-2 px-3 py-2 rounded-xl border border-border bg-background text-xs cursor-pointer">
              <Paperclip className="w-3.5 h-3.5 text-brand" />
              <span className="truncate">{receiptName || "Attach receipt"}</span>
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
          </div>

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
              Save Expense
            </button>
          </div>
        </form>
      </Modal>

      <Modal
        open={!!confirmReverseId}
        onClose={() => setConfirmReverseId(null)}
        title="Confirm Reverse Expense"
        maxWidthClass="max-w-sm"
        skipDirtyCheck
      >
        <div className="space-y-4 text-sm">
          <p className="text-muted">
            Reverse this expense entry? A balancing reversal will be posted to the ledger and cannot be undone.
          </p>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setConfirmReverseId(null)}
              className="px-3.5 py-1.5 rounded-xl border border-border text-xs"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={reverseMutation.isPending}
              onClick={() => {
                if (!confirmReverseId) return;
                const targetId = confirmReverseId;
                setConfirmReverseId(null);
                reverseMutation.mutate(targetId);
              }}
              className="px-3.5 py-1.5 rounded-xl bg-rose-600 text-white text-xs font-semibold hover:bg-rose-700 disabled:opacity-50"
            >
              Confirm Reverse
            </button>
          </div>
        </div>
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
