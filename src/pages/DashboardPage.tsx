import { useMemo, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import {
  ArrowDownLeft,
  ArrowUpRight,
  FileText,
  IndianRupee,
  Loader2,
  Plus,
  Receipt,
  TrendingUp,
  UserPlus,
  Wallet,
} from "lucide-react";
import { formatDateDDMMYYYY, formatRupees, ipc } from "../lib/ipc";
import {
  resolveDatePreset,
  txTypeVisuals,
  type DatePresetKey,
} from "../lib/ledgerDisplay";
import { useAuth } from "../lib/auth";
import { TxTypeBadge } from "../components/common/TxTypeBadge";
import { DateInput } from "../components/common/DateInput";

export function DashboardPage() {
  const navigate = useNavigate();
  const { profile } = useAuth();
  const fyStart = profile?.financialYearStartMonth || 4;

  const [preset, setPreset] = useState<DatePresetKey>("this_month");
  const [customStart, setCustomStart] = useState("");
  const [customEnd, setCustomEnd] = useState("");

  const effectiveRange = useMemo(() => {
    if (preset === "custom") {
      return {
        startDate: customStart || undefined,
        endDate: customEnd || undefined,
      };
    }
    const r = resolveDatePreset(preset, fyStart);
    return {
      startDate: r.startDate || undefined,
      endDate: r.endDate || undefined,
    };
  }, [preset, customStart, customEnd, fyStart]);

  const datesReady = preset !== "custom" || (!!customStart && !!customEnd && customStart <= customEnd);
  const { data: stats, isLoading } = useQuery({
    enabled: datesReady,
    queryKey: ["dashboard-stats", effectiveRange],
    queryFn: () => ipc.getDashboardStats(effectiveRange),
  });

  const presets: { key: DatePresetKey; label: string }[] = [
    { key: "today", label: "Today" },
    { key: "yesterday", label: "Yesterday" },
    { key: "this_week", label: "This Week" },
    { key: "this_month", label: "This Month" },
    { key: "this_fy", label: "This FY" },
    { key: "all", label: "All Time" },
    { key: "custom", label: "Custom" },
  ];

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-foreground">Dashboard</h1>
          <p className="text-sm text-muted">
            Daily business snapshot across sales, payments, customer balances, expenses and payroll
          </p>
        </div>

        {/* Date Filter Bar */}
        <div className="flex flex-wrap items-center gap-1.5">
          {presets.map((p) => (
            <button
              key={p.key}
              type="button"
              onClick={() => setPreset(p.key)}
              className={`px-3 py-1.5 rounded-xl text-xs font-medium border transition-colors ${
                preset === p.key
                  ? "bg-brand text-white border-brand"
                  : "bg-surface border-border text-muted hover:text-foreground hover:bg-surface-hover"
              }`}
            >
              {p.label}
            </button>
          ))}
        </div>
      </div>

      {preset === "custom" && (
        <div className="flex flex-wrap items-center gap-3 p-3.5 rounded-2xl bg-surface border border-border">
          <div className="flex items-center gap-2 text-xs">
            <label htmlFor="dash-from" className="text-muted">
              From
            </label>
            <DateInput
              id="dash-from"
              value={customStart}
              onChange={setCustomStart}
              className="px-2.5 py-1.5 rounded-lg bg-input border border-input-border text-foreground"
            />
          </div>
          <div className="flex items-center gap-2 text-xs">
            <label htmlFor="dash-to" className="text-muted">
              To
            </label>
            <DateInput
              id="dash-to"
              value={customEnd}
              onChange={setCustomEnd}
              className="px-2.5 py-1.5 rounded-lg bg-input border border-input-border text-foreground"
            />
          </div>
        </div>
      )}

      {/* Quick Actions */}
      <div className="flex flex-wrap gap-2.5">
        <button
          type="button"
          onClick={() => navigate("/customers?shortcut=new")}
          className="inline-flex items-center gap-2 px-3.5 py-2 rounded-xl bg-surface border border-border hover:border-brand text-sm font-medium text-foreground"
        >
          <UserPlus className="w-4 h-4 text-brand" />
          Add Customer
        </button>
        <button
          type="button"
          onClick={() => navigate("/sales?shortcut=new")}
          className="inline-flex items-center gap-2 px-3.5 py-2 rounded-xl bg-brand text-white text-sm font-semibold hover:opacity-90"
        >
          <Plus className="w-4 h-4" />
          Add Sale
        </button>
        <button
          type="button"
          onClick={() => navigate("/payments?shortcut=new")}
          className="inline-flex items-center gap-2 px-3.5 py-2 rounded-xl bg-surface border border-border hover:border-brand text-sm font-medium text-foreground"
        >
          <IndianRupee className="w-4 h-4 text-emerald-500" />
          Add Payment
        </button>
        <button
          type="button"
          onClick={() => navigate("/expenses?shortcut=new")}
          className="inline-flex items-center gap-2 px-3.5 py-2 rounded-xl bg-surface border border-border hover:border-brand text-sm font-medium text-foreground"
        >
          <Receipt className="w-4 h-4 text-amber-500" />
          Add Expense
        </button>
        <button
          type="button"
          onClick={() => navigate("/invoice")}
          className="inline-flex items-center gap-2 px-3.5 py-2 rounded-xl bg-surface border border-border hover:border-brand text-sm font-medium text-foreground"
        >
          <FileText className="w-4 h-4 text-sky-500" />
          Generate Invoice
        </button>
      </div>

      {/* 9 Required Metrics */}
      {!datesReady ? <p>Choose a valid start and end date.</p> : isLoading || !stats ? (
        <div className="p-12 flex items-center justify-center gap-2 text-muted text-sm">
          <Loader2 className="w-4 h-4 animate-spin text-brand" />
          Calculating figures...
        </div>
      ) : (
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
          <div className="p-4 rounded-2xl bg-surface border border-border space-y-1">
            <div className="flex items-center justify-between text-xs text-muted">
              <span>Total Sales Sent</span>
              <TrendingUp className="w-4 h-4 text-brand" />
            </div>
            <div className="text-xl font-bold text-foreground tabular-nums">
              {formatRupees(stats.totalSalesSentPaise)}
            </div>
          </div>

          <div className="p-4 rounded-2xl bg-surface border border-border space-y-1">
            <div className="flex items-center justify-between text-xs text-muted">
              <span>Total Products Received</span>
              <ArrowDownLeft className="w-4 h-4 text-sky-600 dark:text-sky-400" />
            </div>
            <div className="text-xl font-bold text-foreground tabular-nums">
              {formatRupees(stats.totalProductsReceivedPaise)}
            </div>
          </div>

          <div className="p-4 rounded-2xl bg-surface border border-border space-y-1">
            <div className="flex items-center justify-between text-xs text-muted">
              <span>Payments Received</span>
              <ArrowDownLeft className="w-4 h-4 text-emerald-600 dark:text-emerald-400" />
            </div>
            <div className="text-xl font-bold text-emerald-700 dark:text-emerald-400 tabular-nums">
              {formatRupees(stats.paymentsReceivedPaise)}
            </div>
          </div>

          <div className="p-4 rounded-2xl bg-surface border border-border space-y-1">
            <div className="flex items-center justify-between text-xs text-muted">
              <span>Payments Given</span>
              <ArrowUpRight className="w-4 h-4 text-amber-600 dark:text-amber-400" />
            </div>
            <div className="text-xl font-bold text-amber-700 dark:text-amber-400 tabular-nums">
              {formatRupees(stats.paymentsGivenPaise)}
            </div>
          </div>

          <div className="p-4 rounded-2xl bg-surface border border-border space-y-1">
            <div className="flex items-center justify-between text-xs text-muted">
              <span>Total Customer Receivables (Live)</span>
              <Wallet className="w-4 h-4 text-emerald-600 dark:text-emerald-400" />
            </div>
            <div className="text-xl font-bold text-emerald-700 dark:text-emerald-400 tabular-nums">
              {formatRupees(stats.totalReceivablesPaise)}
            </div>
          </div>

          <div className="p-4 rounded-2xl bg-surface border border-border space-y-1">
            <div className="flex items-center justify-between text-xs text-muted">
              <span>Total Customer Payables (Live)</span>
              <Wallet className="w-4 h-4 text-rose-600 dark:text-rose-400" />
            </div>
            <div className="text-xl font-bold text-rose-600 dark:text-rose-400 tabular-nums">
              {formatRupees(stats.totalPayablesPaise)}
            </div>
          </div>

          <div className="p-4 rounded-2xl bg-surface border border-border space-y-1">
            <div className="text-xs text-muted">Business Expenses (Period)</div>
            <div className="text-xl font-bold text-foreground tabular-nums">
              {formatRupees(stats.businessExpensesPaise)}
            </div>
          </div>

          <div className="p-4 rounded-2xl bg-surface border border-border space-y-1">
            <div className="text-xs text-muted">Payroll Expenses (Period)</div>
            <div className="text-xl font-bold text-foreground tabular-nums">
              {formatRupees(stats.payrollExpensesPaise)}
            </div>
          </div>

          <div className="p-4 rounded-2xl bg-surface border border-border space-y-1">
            <div className="text-xs text-muted">Net Cash Movement (Period)</div>
            <div
              className={`text-xl font-bold tabular-nums ${
                stats.netCashMovementPaise >= 0 ? "text-emerald-500" : "text-rose-500"
              }`}
            >
              {formatRupees(stats.netCashMovementPaise)}
            </div>
          </div>
        </div>
      )}

      {/* Recent Transactions */}
      <div className="bg-surface border border-border rounded-2xl overflow-hidden">
        <div className="px-5 py-3.5 border-b border-border flex items-center justify-between">
          <h2 className="font-semibold text-sm text-foreground">Recent Transactions</h2>
          <button
            type="button"
            onClick={() => navigate("/sales")}
            className="text-xs text-brand hover:underline"
          >
            View All Sales →
          </button>
        </div>

        <div tabIndex={0} role="region" aria-label="Recent transactions" className="table-wrapper">
          <table className="w-full text-sm text-left">
            <thead className="bg-surface-hover/80 text-xs text-muted uppercase">
              <tr>
                <th className="px-4 py-3 font-semibold">Date</th>
                <th className="px-4 py-3 font-semibold">Customer</th>
                <th className="px-4 py-3 font-semibold">Type</th>
                <th className="px-4 py-3 font-semibold">Particulars / Product</th>
                <th className="px-4 py-3 font-semibold text-right">Amount</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border-subtle">
              {(stats?.recentTransactions ?? []).length === 0 ? (
                <tr>
                  <td colSpan={5} className="px-4 py-8 text-center text-sm text-muted">
                    No transactions recorded yet for the selected period.
                  </td>
                </tr>
              ) : (
                stats?.recentTransactions.map((tx) => {
                  const vis = txTypeVisuals(tx);
                  return (
                  <tr
                    key={tx.id}
                    onClick={() => navigate(`/customers/${tx.customerId}`)}
                    className="hover:bg-surface-hover/60 cursor-pointer"
                  >
                    <td className="px-4 py-2.5 text-muted whitespace-nowrap">{formatDateDDMMYYYY(tx.txDate)}</td>
                    <td className="px-4 py-2.5 font-medium text-foreground">{tx.customerName}</td>
                    <td className="px-4 py-2.5 text-xs">
                      <TxTypeBadge tx={tx} />
                    </td>
                    <td className="px-4 py-2.5 text-muted truncate max-w-xs">
                      {tx.items.length > 0
                        ? tx.items.map((i) => i.name).join(", ")
                        : tx.paymentMethod
                        ? tx.paymentMethod.toUpperCase()
                        : tx.notes || "—"}
                    </td>
                    <td className={`px-4 py-2.5 text-right font-semibold tabular-nums ${vis.amountClass}`}>
                      {formatRupees(tx.amountPaise)}
                    </td>
                  </tr>
                  );
                })
              )}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
}
