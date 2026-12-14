import { useEffect, useMemo, useState } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { FileText, Loader2, Plus, Search } from "lucide-react";
import {
  calcLineAmountPaise,
  formatDateDDMMYYYY,
  formatMilli,
  formatRupees,
  ipc,
  type CustomerRecord,
} from "../lib/ipc";
import { useAuth } from "../lib/auth";
import { friendlyTxTypeLabel, resolveDatePreset, txTypeVisuals, type DatePresetKey } from "../lib/ledgerDisplay";
import { CustomerSearchSelect } from "../components/common/CustomerSearchSelect";
import { ExportActionButtons } from "../components/common/ExportActionButtons";
import { SaleTransactionModal } from "../components/transactions/SaleTransactionModal";
import { TxTypeBadge } from "../components/common/TxTypeBadge";
import { DateInput } from "../components/common/DateInput";
import { PaginationBar } from "../components/common/PaginationBar";
import { useDebouncedValue } from "../hooks/useDebouncedValue";
import type { LedgerPageCursor } from "../lib/ipc";

export function SalesPage() {
  const navigate = useNavigate();
  const [searchParams, setSearchParams] = useSearchParams();
  const { profile } = useAuth();
  const fyStart = profile?.financialYearStartMonth || 4;

  // Register filters
  const [datePreset, setDatePreset] = useState<DatePresetKey>("all");
  const [customStart, setCustomStart] = useState("");
  const [customEnd, setCustomEnd] = useState("");
  const [customerIdFilter, setCustomerIdFilter] = useState("");
  const [directionFilter, setDirectionFilter] = useState("");
  const [search, setSearch] = useState("");
  const [page, setPage] = useState(1);
  const [limit, setLimit] = useState(50);
  const [cursorState, setCursorState] = useState<{
    cursor: LedgerPageCursor;
    dir: "next" | "prev";
  } | null>(null);
  const debouncedSearch = useDebouncedValue(search, 280);

  // Modal state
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
  }, [customerIdFilter, directionFilter, dateRange.startDate, dateRange.endDate, debouncedSearch, limit]);

  const filter = useMemo(
    () => ({
      customerId: customerIdFilter || undefined,
      transactionType: directionFilter || undefined,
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
    [customerIdFilter, directionFilter, dateRange, debouncedSearch, page, limit, cursorState]
  );

  const { data: reg, isLoading, isFetching } = useQuery({
    queryKey: ["sales-register", filter],
    queryFn: () => ipc.listSalesRegister(filter, true),
    retry: false,
  });

  const rows = reg?.data ?? [];

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-foreground">Sales & Product Transactions</h1>
          <p className="text-sm text-muted">
            Record products sent and products received with flexible rates, transport, discounts & taxes
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <ExportActionButtons
            onExport={(kind) =>
              kind === "xlsx"
                ? ipc.exportSalesRegisterXlsx(filter)
                : ipc.exportSalesRegisterPdf(filter)
            }
          />
          <button
            type="button"
            onClick={() => setOpen(true)}
            className="inline-flex items-center gap-2 px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold hover:opacity-90"
          >
            <Plus className="w-4 h-4" />
            New Entry
          </button>
        </div>
      </div>

      {/* Summary Cards — Separate Totals */}
      {reg && (
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div className="p-4 rounded-2xl bg-surface border border-border flex items-center justify-between">
            <div>
              <div className="text-xs text-muted">Product Sent ({reg.sentCount} entries)</div>
              <div className="text-xl font-bold tabular-nums text-foreground mt-0.5">
                {formatRupees(reg.sentTotalPaise)}
              </div>
              {(reg.historicalSentTotalPaise ?? 0) > 0 && (
                <div className="text-[11px] text-muted mt-0.5">
                  + {formatRupees(reg.historicalSentTotalPaise ?? 0)} summarized ({reg.historicalSentCount ?? 0}) ={" "}
                  <span className="font-semibold text-foreground">
                    {formatRupees(reg.sentTotalPaise + (reg.historicalSentTotalPaise ?? 0))}
                  </span>{" "}
                  total
                </div>
              )}
            </div>
          </div>
          <div className="p-4 rounded-2xl bg-surface border border-border flex items-center justify-between">
            <div>
              <div className="text-xs text-muted">Product Received ({reg.receivedCount} entries)</div>
              <div className="text-xl font-bold tabular-nums text-foreground mt-0.5">
                {formatRupees(reg.receivedTotalPaise)}
              </div>
              {(reg.historicalReceivedTotalPaise ?? 0) > 0 && (
                <div className="text-[11px] text-muted mt-0.5">
                  + {formatRupees(reg.historicalReceivedTotalPaise ?? 0)} summarized ({reg.historicalReceivedCount ?? 0}) ={" "}
                  <span className="font-semibold text-foreground">
                    {formatRupees(reg.receivedTotalPaise + (reg.historicalReceivedTotalPaise ?? 0))}
                  </span>{" "}
                  total
                </div>
              )}
            </div>
          </div>
        </div>
      )}

      {/* Filters */}
      <div className="p-4 rounded-2xl bg-surface border border-border space-y-3">
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5">
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-muted absolute left-3 top-2.5" />
            <input
              type="search"
              value={search}
              onChange={(e) => {
                setSearch(e.target.value);
                setPage(1);
              }}
              placeholder="Search customer or notes..."
              className="w-full pl-8 pr-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
            />
          </div>

          <CustomerSearchSelect
            value={customerIdFilter}
            onSelect={(c: CustomerRecord | null) => {
              setCustomerIdFilter(c?.id || "");
              setPage(1);
            }}
            placeholder="All Customers"
          />

          <select
            aria-label="Filter by direction"
            value={directionFilter}
            onChange={(e) => {
              setDirectionFilter(e.target.value);
              setPage(1);
            }}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
          >
            <option value="">Sent & Received</option>
            <option value="sent">Product Sent</option>
            <option value="received">Product Received</option>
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
              className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-xs text-foreground"
            />
            <DateInput
              value={customEnd}
              onChange={setCustomEnd}
              ariaLabel="To date"
              className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-xs text-foreground"
            />
          </div>
        )}
      </div>

      {/* Sales Register Table: Date | Customer | Transaction Type | Product | Qty | Unit Price | Total */}
      <div className="bg-surface border border-border rounded-2xl overflow-hidden">
        <div tabIndex={0} role="region" aria-label="Sales register" className="table-wrapper">
          <table className="w-full text-sm text-left">
            <thead className="bg-surface-hover/80 text-xs text-muted uppercase">
              <tr>
                <th className="px-4 py-3 font-semibold">Date</th>
                <th className="px-4 py-3 font-semibold">Customer</th>
                <th className="px-4 py-3 font-semibold">Transaction Type</th>
                <th className="px-4 py-3 font-semibold">Product</th>
                <th className="px-4 py-3 font-semibold text-right">Qty</th>
                <th className="px-4 py-3 font-semibold text-right">Unit Price</th>
                <th className="px-4 py-3 font-semibold text-right">Total</th>
                <th className="px-4 py-3 font-semibold text-right">Invoice</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border-subtle">
              {isLoading ? (
                <tr>
                  <td colSpan={8} className="px-4 py-10 text-center text-muted">
                    <Loader2 className="w-4 h-4 animate-spin inline mr-2 text-brand" />
                    Loading sales register...
                  </td>
                </tr>
              ) : rows.length === 0 ? (
                <tr>
                  <td colSpan={8} className="px-4 py-10 text-center text-muted">
                    No product transactions matched.
                  </td>
                </tr>
              ) : (
                rows.flatMap((tx) => {
                  const typeLabel = friendlyTxTypeLabel(tx);
                  const items = tx.items?.length ? tx.items : [];
                  if (items.length === 0) {
                    return [
                      <tr key={tx.id} className="hover:bg-surface-hover/50">
                        <td className="px-4 py-2.5 text-muted">{formatDateDDMMYYYY(tx.txDate)}</td>
                        <td
                          onClick={() => navigate(`/customers/${tx.customerId}`)}
                          className="px-4 py-2.5 font-medium text-foreground cursor-pointer hover:underline"
                        >
                          {tx.customerName}
                        </td>
                        <td className="px-4 py-2.5 text-xs">{typeLabel}</td>
                        <td className="px-4 py-2.5">{tx.notes || "—"}</td>
                        <td className="px-4 py-2.5 text-right">—</td>
                        <td className="px-4 py-2.5 text-right">—</td>
                        <td className="px-4 py-2.5 text-right font-semibold tabular-nums">
                          {formatRupees(tx.amountPaise)}
                        </td>
                        <td className="px-4 py-2.5 text-right">—</td>
                      </tr>,
                    ];
                  }
                  const isSingle = items.length === 1;
                  const vis = txTypeVisuals(tx);
                  return items.map((it, idx) => {
                    const gross = calcLineAmountPaise(it.qtyMilli, it.pricePaise);
                    const lineNet = Math.max(0, gross - (it.discountPaise || 0));
                    const rowTot = isSingle ? tx.amountPaise : lineNet;
                    return (
                      <tr key={`${tx.id}-${idx}`} className="hover:bg-surface-hover/50 align-top">
                        <td className="px-4 py-2.5 text-muted whitespace-nowrap">
                          {idx === 0 ? formatDateDDMMYYYY(tx.txDate) : ""}
                        </td>
                        <td
                          onClick={() => navigate(`/customers/${tx.customerId}`)}
                          className="px-4 py-2.5 font-medium text-foreground cursor-pointer hover:underline"
                        >
                          {idx === 0 ? tx.customerName : ""}
                        </td>
                        <td className="px-4 py-2.5 whitespace-nowrap text-xs">
                          {idx === 0 ? <TxTypeBadge tx={tx} labelOverride={typeLabel} /> : ""}
                        </td>
                        <td className="px-4 py-2.5">
                          <div className="font-medium text-foreground">{it.name}</div>
                          {idx === items.length - 1 && (tx.transportationCostPaise > 0 || !isSingle) && (
                            <div className="text-xs text-muted">
                              {!isSingle && `Bill Total: ${formatRupees(tx.amountPaise)}`}
                              {tx.transportationCostPaise > 0 &&
                                ` • Transport: ${formatRupees(tx.transportationCostPaise)}`}
                            </div>
                          )}
                        </td>
                        <td className="px-4 py-2.5 text-right tabular-nums whitespace-nowrap">
                          {formatMilli(it.qtyMilli)} {it.unit}
                        </td>
                        <td className="px-4 py-2.5 text-right tabular-nums whitespace-nowrap">
                          {formatRupees(it.pricePaise)}
                        </td>
                        <td className={`px-4 py-2.5 text-right font-semibold tabular-nums whitespace-nowrap ${vis.amountClass}`}>
                          {formatRupees(rowTot)}
                        </td>
                        <td className="px-4 py-2.5 text-right whitespace-nowrap">
                          {idx === 0 && tx.transactionType === "sent" && (
                            tx.linkedInvoiceNumber ? (
                              <span className="text-xs text-brand font-medium">
                                {tx.linkedInvoiceNumber}
                              </span>
                            ) : (
                              <button
                                type="button"
                                onClick={() => navigate(`/invoice?saleTxId=${tx.id}`)}
                                className="inline-flex items-center gap-1 text-xs text-brand hover:underline"
                              >
                                <FileText className="w-3 h-3" /> Make Invoice
                              </button>
                            )
                          )}
                        </td>
                      </tr>
                    );
                  });
                })
              )}
            </tbody>
          </table>
        </div>
        {reg && (
          <PaginationBar
            page={reg.page}
            limit={limit}
            total={reg.total}
            totalPages={reg.totalPages}
            itemLabel="sales"
            isFetching={isFetching}
            onPageChange={(nextPage, dir) => {
              if (dir === "next" && reg.nextCursor) {
                setCursorState({ cursor: reg.nextCursor, dir: "next" });
              } else if (dir === "prev" && reg.prevCursor) {
                setCursorState({ cursor: reg.prevCursor, dir: "prev" });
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

      <SaleTransactionModal open={open} onClose={() => setOpen(false)} />
    </div>
  );
}
