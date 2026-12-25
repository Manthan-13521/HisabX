import { useEffect, useMemo, useState } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { FileCheck, Loader2, Plus, Search } from "lucide-react";
import {
  formatDateDDMMYYYY,
  formatRupees,
  ipc,
  type PaymentMethod,
} from "../lib/ipc";
import { resolveDatePreset, type DatePresetKey } from "../lib/ledgerDisplay";
import { useAuth } from "../lib/auth";
import { CustomerSearchSelect } from "../components/common/CustomerSearchSelect";
import { ExportActionButtons } from "../components/common/ExportActionButtons";
import { AttachmentViewer } from "../components/common/AttachmentViewer";
import { PaymentTransactionModal } from "../components/transactions/PaymentTransactionModal";
import { TxTypeBadge } from "../components/common/TxTypeBadge";
import { DateInput } from "../components/common/DateInput";
import { PaginationBar } from "../components/common/PaginationBar";
import { useDebouncedValue } from "../hooks/useDebouncedValue";
import type { LedgerPageCursor } from "../lib/ipc";

export function PaymentsPage() {
  const navigate = useNavigate();
  const [searchParams, setSearchParams] = useSearchParams();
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
  const [limit, setLimit] = useState(50);
  const [cursorState, setCursorState] = useState<{
    cursor: LedgerPageCursor;
    dir: "next" | "prev";
  } | null>(null);
  const debouncedSearch = useDebouncedValue(search, 280);

  const [viewerAttachmentId, setViewerAttachmentId] = useState<string | null>(null);
  const [open, setOpen] = useState(false);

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

  useEffect(() => {
    setPage(1);
    setCursorState(null);
  }, [customerIdFilter, typeFilter, methodFilter, dateRange.startDate, dateRange.endDate, debouncedSearch, limit]);

  const filter = useMemo(
    () => ({
      customerId: customerIdFilter || undefined,
      transactionType: typeFilter || undefined,
      paymentMethod: methodFilter || undefined,
      startDate: dateRange.startDate,
      endDate: dateRange.endDate,
      search: debouncedSearch.trim() || undefined,
      includeReversed: false,
      page,
      limit,
      cursorEpochMs: cursorState?.cursor.epochMs,
      cursorCreatedAt: cursorState?.cursor.createdAt,
      cursorId: cursorState?.cursor.id,
      cursorDir: cursorState?.dir,
    }),
    [customerIdFilter, typeFilter, methodFilter, dateRange, debouncedSearch, page, limit, cursorState]
  );

  const { data: resp, isLoading, isFetching } = useQuery({
    queryKey: ["payments-register", filter],
    queryFn: () => ipc.listPayments(filter, true),
    retry: false,
  });

  const paymentMethods = (profile?.paymentMethods?.length
    ? profile.paymentMethods
    : ["cash", "bank", "upi", "cheque", "other"]) as PaymentMethod[];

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
            {(summary.historicalReceiptsPaise ?? 0) > 0 && (
              <div className="text-[11px] text-muted mt-0.5">
                + {formatRupees(summary.historicalReceiptsPaise ?? 0)} summarized ={" "}
                <span className="font-semibold text-foreground">
                  {formatRupees(summary.totalReceiptsPaise + (summary.historicalReceiptsPaise ?? 0))}
                </span>
              </div>
            )}
          </div>
          <div className="p-4 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Payments Given</div>
            <div className="text-xl font-bold text-amber-700 dark:text-amber-400 tabular-nums mt-0.5">
              {formatRupees(summary.totalDisbursementsPaise)}
            </div>
            {(summary.historicalDisbursementsPaise ?? 0) > 0 && (
              <div className="text-[11px] text-muted mt-0.5">
                + {formatRupees(summary.historicalDisbursementsPaise ?? 0)} summarized ={" "}
                <span className="font-semibold text-foreground">
                  {formatRupees(summary.totalDisbursementsPaise + (summary.historicalDisbursementsPaise ?? 0))}
                </span>
              </div>
            )}
          </div>
          <div className="p-4 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Net Cashflow</div>
            <div
              className={`text-xl font-bold tabular-nums mt-0.5 ${
                summary.netCashflowPaise >= 0 ? "text-emerald-700 dark:text-emerald-400" : "text-rose-600 dark:text-rose-400"
              }`}
            >
              {formatRupees(summary.netCashflowPaise)}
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
            <DateInput
              value={customStart}
              onChange={setCustomStart}
              ariaLabel="From date"
              className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-xs"
            />
            <DateInput
              value={customEnd}
              onChange={setCustomEnd}
              ariaLabel="To date"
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
                      <td className="px-4 py-2.5 text-muted whitespace-nowrap">{formatDateDDMMYYYY(tx.txDate)}</td>
                      <td
                        onClick={() => navigate(`/customers/${tx.customerId}`)}
                        className="px-4 py-2.5 font-medium text-foreground cursor-pointer hover:underline"
                      >
                        {tx.customerName}
                      </td>
                      <td className="px-4 py-2.5 text-xs">
                        <TxTypeBadge
                          tx={{
                            docKind: isIn ? "PAYMENT" : "PAYMENT",
                            category: "PAYMENT",
                            transactionType: isIn ? "received" : "paid",
                            isReversed: tx.isReversed,
                          }}
                          labelOverride={typeLabel}
                        />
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
        {resp && (
          <PaginationBar
            page={resp.page}
            limit={limit}
            total={resp.total}
            totalPages={resp.totalPages}
            itemLabel="payments"
            isFetching={isFetching}
            onPageChange={(nextPage, dir) => {
              if (dir === "next" && resp.nextCursor) {
                setCursorState({ cursor: resp.nextCursor, dir: "next" });
              } else if (dir === "prev" && resp.prevCursor) {
                setCursorState({ cursor: resp.prevCursor, dir: "prev" });
              } else {
                setCursorState(null);
              }
              setPage(nextPage);
            }}
            onLimitChange={(nextLimit) => {
              setLimit(nextLimit);
              setPage(1);
              setCursorState(null);
            }}
          />
        )}
      </div>

      <PaymentTransactionModal open={open} onClose={() => setOpen(false)} />

      {viewerAttachmentId && (
        <AttachmentViewer
          attachmentId={viewerAttachmentId}
          onClose={() => setViewerAttachmentId(null)}
        />
      )}
    </div>
  );
}
