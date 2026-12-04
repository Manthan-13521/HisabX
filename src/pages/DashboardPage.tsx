import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router-dom";
import {
  TrendingUp,
  Calendar,
  Wallet,
  Award,
  AlertTriangle,
  ArrowRight,
  ShoppingCart,
  CreditCard,
  Loader2,
  ShieldCheck,
  Package,
  Truck,
  Receipt,
  PieChart,
} from "lucide-react";
import { formatRupees, ipc } from "../lib/ipc";

export function DashboardPage() {
  const { data, isLoading, error } = useQuery({
    queryKey: ["dashboard-stats"],
    queryFn: () => ipc.getDashboardStats(),
  });
  const pendingQuery = useQuery({
    queryKey: ["pending-proposals-count"],
    queryFn: async () => {
      try {
        return (await ipc.listProposalBatches({ status: "PENDING_APPROVAL", page: 1, limit: 1 })).total;
      } catch {
        return 0;
      }
    },
  });
  const pendingCount = pendingQuery.data ?? 0;

  if (isLoading) {
    return (
      <div className="py-16 flex items-center justify-center gap-2 text-muted">
        <Loader2 className="w-5 h-5 animate-spin" /> Loading Command Center...
      </div>
    );
  }

  if (error || !data) {
    return (
      <div className="p-6 rounded-2xl bg-rose-500/10 border border-rose-500/20 text-rose-400">
        Failed to load dashboard metrics.
      </div>
    );
  }

  const kpis = [
    {
      label: "Today's Gross Sales",
      value: formatRupees(data.dailySalesPaise),
      icon: TrendingUp,
      accent: "text-emerald-400 bg-emerald-500/10",
    },
    {
      label: "Monthly Revenue",
      value: formatRupees(data.monthlySalesPaise),
      icon: Calendar,
      accent: "text-brand bg-brand/10",
    },
    {
      label: "Money to Receive (Receivables)",
      value: formatRupees(data.totalReceivablesPaise),
      icon: Wallet,
      accent: "text-amber-400 bg-amber-500/10",
    },
    {
      label: "Yearly Performance",
      value: formatRupees(data.yearlySalesPaise),
      icon: Award,
      accent: "text-sky-400 bg-sky-500/10",
    },
  ];

  return (
    <div className="space-y-6 max-w-7xl mx-auto">
      <div className="flex items-center justify-between">
        <div>
          <h1 className="text-2xl font-bold text-foreground">Business Command Center</h1>
          <p className="text-sm text-muted">Real-time IST financial overview & ledger activity</p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Link
            to="/sales?shortcut=new&type=sent"
            title="New Sale (F4)"
            className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium hover:opacity-90"
          >
            + New Sale
          </Link>
          <Link
            to="/orders"
            className="px-4 py-2 rounded-xl bg-surface border border-border text-sm font-medium hover:bg-surface-hover"
          >
            + Order
          </Link>
          <Link
            to="/manufacturing"
            className="px-4 py-2 rounded-xl bg-surface border border-border text-sm font-medium hover:bg-surface-hover"
          >
            Make Products
          </Link>
          <Link
            to="/purchases?shortcut=new"
            className="px-4 py-2 rounded-xl bg-surface border border-border text-sm font-medium hover:bg-surface-hover"
          >
            + Purchase
          </Link>
          <Link
            to="/expenses?shortcut=new"
            className="px-4 py-2 rounded-xl bg-surface border border-border text-sm font-medium hover:bg-surface-hover"
          >
            + Expense
          </Link>
          <Link
            to="/payments?shortcut=new"
            title="Record Payment (F5)"
            className="px-4 py-2 rounded-xl bg-surface border border-border text-sm font-medium hover:bg-surface-hover"
          >
            Record Payment
          </Link>
        </div>
      </div>

      {pendingCount > 0 && (
        <Link
          to="/approvals"
          className="p-4 rounded-2xl bg-brand/10 border border-brand/30 flex items-center justify-between hover:bg-brand/15 transition-colors"
        >
          <div className="flex items-center gap-3">
            <ShieldCheck className="w-5 h-5 text-brand shrink-0" />
            <div>
              <div className="font-semibold text-sm text-foreground">
                {pendingCount} AI Proposal Batch{pendingCount === 1 ? "" : "es"} Waiting for Owner Approval
              </div>
              <div className="text-xs text-muted">
                Review interpreted handwritten/document entries and before/after balances before saving
              </div>
            </div>
          </div>
          <span className="text-xs font-medium text-brand flex items-center gap-1">
            Review Now <ArrowRight className="w-3.5 h-3.5" />
          </span>
        </Link>
      )}

      {/* 4 KPI Cards */}
      <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
        {kpis.map(({ label, value, icon: Icon, accent }) => (
          <div key={label} className="p-5 rounded-2xl bg-surface border border-border space-y-3">
            <div className="flex items-center justify-between">
              <span className="text-xs font-medium text-muted">{label}</span>
              <div className={`p-2 rounded-xl ${accent}`}>
                <Icon className="w-4 h-4" />
              </div>
            </div>
            <div className="text-2xl font-bold text-foreground font-mono">{value}</div>
          </div>
        ))}
      </div>

      {/* V1.2 Profit, Stock Value, Payables & Expenses */}
      <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
        <div className="p-4 rounded-2xl bg-surface border border-border space-y-1.5">
          <div className="flex items-center justify-between text-xs text-muted">
            <span>Monthly Gross Profit</span>
            <PieChart className="w-4 h-4 text-emerald-400" />
          </div>
          <div className="text-xl font-bold font-mono text-emerald-400">
            {formatRupees(data.grossProfitPaise ?? 0)}
          </div>
          <div className="text-[11px] text-muted">
            Product Cost (COGS): {formatRupees(data.totalCogsPaise ?? 0)}
          </div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border space-y-1.5">
          <div className="flex items-center justify-between text-xs text-muted">
            <span>Stock Value (At Cost)</span>
            <Package className="w-4 h-4 text-brand" />
          </div>
          <div className="text-xl font-bold font-mono text-foreground">
            {formatRupees(data.totalStockValuePaise ?? 0)}
          </div>
          <div className="text-[11px] text-muted">Active valuation basis</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border space-y-1.5">
          <div className="flex items-center justify-between text-xs text-muted">
            <span>Money to Pay Suppliers</span>
            <Truck className="w-4 h-4 text-rose-400" />
          </div>
          <div className="text-xl font-bold font-mono text-rose-400">
            {formatRupees(data.totalSupplierPayablesPaise ?? 0)}
          </div>
          <Link to="/suppliers" className="text-[11px] text-brand hover:underline inline-block">
            View Suppliers →
          </Link>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border space-y-1.5">
          <div className="flex items-center justify-between text-xs text-muted">
            <span>Monthly Expenses</span>
            <Receipt className="w-4 h-4 text-amber-400" />
          </div>
          <div className="text-xl font-bold font-mono text-amber-400">
            {formatRupees(data.monthlyExpensesPaise ?? 0)}
          </div>
          <Link to="/expenses" className="text-[11px] text-brand hover:underline inline-block">
            Open Expenses →
          </Link>
        </div>
      </div>

      {(data.uncostedSalesCount ?? 0) > 0 && (
        <Link
          to="/stock"
          className="p-3.5 rounded-2xl bg-amber-500/10 border border-amber-500/30 flex items-center justify-between text-xs text-amber-300 hover:bg-amber-500/15"
        >
          <span>
            {data.uncostedSalesCount} sale(s) lack full item cost data — set product opening costs in Stock for
            complete profit reporting.
          </span>
          <span className="font-medium shrink-0 ml-2">Set Costs →</span>
        </Link>
      )}

      {/* Live Low-Stock Alert */}
      <div
        className={`p-4 rounded-2xl border flex items-center justify-between ${
          data.lowStockAlertCount > 0
            ? "bg-amber-500/10 border-amber-500/30 text-amber-300"
            : "bg-emerald-500/10 border-emerald-500/20 text-emerald-400"
        }`}
      >
        <div className="flex items-center gap-3">
          <AlertTriangle className="w-5 h-5 shrink-0" />
          <div>
            <div className="font-semibold text-sm">
              {data.lowStockAlertCount > 0
                ? `${data.lowStockAlertCount} inventory item${data.lowStockAlertCount === 1 ? "" : "s"} at or below minimum stock threshold`
                : "All inventory stock levels are healthy"}
            </div>
            <div className="text-xs opacity-80">Live count from SQLite inventory ledger</div>
          </div>
        </div>
        <Link
          to="/stock"
          className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-xl bg-surface text-foreground border border-border text-xs font-medium hover:bg-surface-hover"
        >
          Review Stock <ArrowRight className="w-3.5 h-3.5" />
        </Link>
      </div>

      {/* Recent Sales & Payments */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-6">
        <div className="rounded-2xl bg-surface border border-border overflow-hidden">
          <div className="px-5 py-4 border-b border-border flex items-center justify-between">
            <div className="flex items-center gap-2 font-semibold text-sm">
              <ShoppingCart className="w-4 h-4 text-brand" /> Recent Sales
            </div>
            <Link to="/sales" className="text-xs text-brand hover:underline">
              View All Sales →
            </Link>
          </div>
          <div className="divide-y divide-border">
            {data.recentSales.length === 0 ? (
              <div className="p-8 text-center text-sm text-muted">No sales recorded yet.</div>
            ) : (
              data.recentSales.map((tx) => (
                <div key={tx.id} className="px-5 py-3 flex items-center justify-between gap-4 hover:bg-surface-hover/50">
                  <div className="min-w-0">
                    <Link
                      to={`/customers/${tx.customerId}`}
                      className="font-medium text-sm text-foreground hover:text-brand truncate block"
                    >
                      {tx.customerName}
                    </Link>
                    <div className="text-xs text-muted">
                      {tx.txDate} • {tx.items.length} item{tx.items.length === 1 ? "" : "s"} ({tx.transactionType})
                    </div>
                  </div>
                  <div className="text-right shrink-0">
                    <div className="font-semibold text-sm font-mono">{formatRupees(tx.amountPaise)}</div>
                    <Link to={`/customers/${tx.customerId}`} className="text-[11px] text-brand hover:underline">
                      View Ledger
                    </Link>
                  </div>
                </div>
              ))
            )}
          </div>
        </div>

        <div className="rounded-2xl bg-surface border border-border overflow-hidden">
          <div className="px-5 py-4 border-b border-border flex items-center justify-between">
            <div className="flex items-center gap-2 font-semibold text-sm">
              <CreditCard className="w-4 h-4 text-emerald-400" /> Recent Payments
            </div>
            <Link to="/payments" className="text-xs text-brand hover:underline">
              View Cashflow →
            </Link>
          </div>
          <div className="divide-y divide-border">
            {data.recentPayments.length === 0 ? (
              <div className="p-8 text-center text-sm text-muted">No payments recorded yet.</div>
            ) : (
              data.recentPayments.map((tx) => {
                const amt = tx.category === "SALE" ? tx.paidAmountPaise : tx.amountPaise;
                const isReceipt =
                  (tx.category === "PAYMENT" && tx.transactionType === "received") ||
                  (tx.category === "SALE" && tx.transactionType === "sent");
                return (
                  <div key={tx.id} className="px-5 py-3 flex items-center justify-between gap-4 hover:bg-surface-hover/50">
                    <div className="min-w-0">
                      <Link
                        to={`/customers/${tx.customerId}`}
                        className="font-medium text-sm text-foreground hover:text-brand truncate block"
                      >
                        {tx.customerName}
                      </Link>
                      <div className="text-xs text-muted">
                        {tx.txDate} • {tx.paymentMethod?.toUpperCase() || "SALE SPLIT"}
                      </div>
                    </div>
                    <div className={`font-semibold text-sm font-mono ${isReceipt ? "text-emerald-400" : "text-rose-400"}`}>
                      {isReceipt ? "+" : "-"}
                      {formatRupees(amt)}
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
