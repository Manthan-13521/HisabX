import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router-dom";
import { BarChart3, Loader2, TrendingUp } from "lucide-react";
import { ProductCostAnalysisModal } from "../components/ProductCostAnalysisModal";
import { ExportActionButtons } from "../components/ExportActionButtons";
import {
  Area,
  AreaChart,
  Bar,
  BarChart,
  CartesianGrid,
  Cell,
  Pie,
  PieChart,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import { formatMilli, formatRupees, ipc } from "../lib/ipc";

const PIE_COLORS = ["#8b5cf6", "#22c55e", "#0ea5e9", "#f59e0b", "#ef4444", "#ec4899"];

export function AnalyticsPage() {
  const [timeframe, setTimeframe] = useState<"7d" | "30d" | "yearly" | "fy">("30d");
  const [costItem, setCostItem] = useState<{ id: string; name: string } | null>(null);

  const { data, isLoading, isError, refetch } = useQuery({
    queryKey: ["advanced-analytics", timeframe],
    queryFn: () => ipc.getAdvancedAnalytics(timeframe),
  });

  if (isLoading) {
    return (
      <div className="py-16 flex items-center justify-center gap-2 text-muted">
        <Loader2 className="w-5 h-5 animate-spin" /> Crunching Business Intelligence...
      </div>
    );
  }

  if (isError || !data) {
    return (
      <div className="p-6 rounded-2xl bg-rose-500/10 border border-rose-500/30 text-sm text-rose-300 flex items-center justify-between gap-3">
        <span>Failed to load analytics data.</span>
        <button
          type="button"
          onClick={() => void refetch()}
          className="px-3 py-1.5 rounded-lg bg-rose-500/20 hover:bg-rose-500/30 text-xs font-semibold"
        >
          Retry
        </button>
      </div>
    );
  }

  const trendChart = data.trendData.map((p) => ({
    date: p.date,
    Revenue: p.revenuePaise / 100,
    Expenses: p.expensesPaise / 100,
    Profit: p.profitPaise / 100,
  }));

  const yearlyChart = data.yearlyReport.map((p) => ({
    month: p.month,
    Revenue: p.revenuePaise / 100,
    Profit: p.profitPaise / 100,
  }));

  const pieData = data.topProducts.map((p) => ({
    name: p.name,
    value: p.totalRevenuePaise / 100,
  }));

  return (
    <div className="space-y-6 max-w-7xl mx-auto">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2">
            <BarChart3 className="w-6 h-6 text-brand" /> Business Intelligence
          </h1>
          <p className="text-sm text-muted">IST revenue trends, profitability, top products & cashflow health</p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <ExportActionButtons
            onExport={(kind) =>
              kind === "xlsx"
                ? ipc.exportAnalyticsXlsx(timeframe)
                : ipc.exportAnalyticsPdf(timeframe)
            }
          />
          <div className="flex gap-1.5 bg-surface p-1 rounded-xl border border-border">
            {(["7d", "30d", "yearly", "fy"] as const).map((tf) => (
              <button
                key={tf}
                onClick={() => setTimeframe(tf)}
                className={`px-3.5 py-1.5 rounded-lg text-xs font-medium uppercase ${
                  timeframe === tf ? "bg-brand text-white" : "text-muted hover:text-foreground"
                }`}
              >
                {tf === "yearly" ? "This Year" : tf === "fy" ? "This FY" : tf}
              </button>
            ))}
          </div>
        </div>
      </div>

      {/* V1.2 Profit & Cost Breakdown Strip */}
      <div className="grid grid-cols-2 lg:grid-cols-5 gap-4">
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Sales Revenue</div>
          <div className="text-xl font-bold font-mono mt-1">{formatRupees(data.totalRevenuePaise)}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Product Cost (COGS)</div>
          <div className="text-xl font-bold font-mono text-amber-400 mt-1">
            {formatRupees(data.totalCogsPaise ?? 0)}
          </div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Gross Profit ({(data.grossMarginPct ?? 0).toFixed(1)}%)</div>
          <div className="text-xl font-bold font-mono text-emerald-400 mt-1">
            {formatRupees(data.grossProfitPaise ?? 0)}
          </div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Operating Expenses</div>
          <div className="text-xl font-bold font-mono text-rose-400 mt-1">
            {formatRupees(data.operatingExpensesPaise ?? 0)}
          </div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Net Profit ({data.profitMarginPct.toFixed(1)}%)</div>
          <div
            className={`text-xl font-bold font-mono mt-1 ${
              data.netProfitPaise >= 0 ? "text-emerald-400" : "text-rose-400"
            }`}
          >
            {formatRupees(data.netProfitPaise)}
          </div>
        </div>
      </div>

      {(data.uncostedRevenuePaise ?? 0) > 0 && (
        <div className="p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-xs text-amber-300">
          Uncosted Revenue: <strong className="font-mono">{formatRupees(data.uncostedRevenuePaise ?? 0)}</strong> — assign
          opening unit costs in Inventory for 100% COGS coverage.
        </div>
      )}

      {/* Complementary Liquidity & Balances Strip (No duplicates from Profit strip) */}
      <div className="grid grid-cols-1 sm:grid-cols-3 gap-4">
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Money to Receive (Receivables)</div>
          <div className="text-lg font-bold font-mono text-amber-400 mt-1">{formatRupees(data.totalReceivablesPaise)}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Money to Pay (Payables)</div>
          <div className="text-lg font-bold font-mono mt-1">{formatRupees(data.totalPayablesPaise)}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Net Cash Flow</div>
          <div className={`text-lg font-bold font-mono mt-1 ${data.currentCashFlowPaise >= 0 ? "text-emerald-400" : "text-rose-400"}`}>
            {formatRupees(data.currentCashFlowPaise)}
          </div>
          <div className="text-[10px] text-muted mt-0.5">
            In: {formatRupees(data.cashInPaise, false)} • Out: {formatRupees(data.cashOutPaise, false)}
          </div>
        </div>
      </div>

      {/* Charts */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-6">
        <div className="p-5 rounded-2xl bg-surface border border-border space-y-3">
          <h2 className="font-semibold text-sm">Revenue & Profit Trend</h2>
          <div className="h-64">
            <ResponsiveContainer width="100%" height="100%">
              <AreaChart data={trendChart}>
                <CartesianGrid strokeDasharray="3 3" stroke="var(--border)" />
                <XAxis dataKey="date" tick={{ fontSize: 11, fill: "var(--muted)" }} />
                <YAxis tick={{ fontSize: 11, fill: "var(--muted)" }} />
                <Tooltip
                  contentStyle={{ backgroundColor: "var(--surface)", borderColor: "var(--border)" }}
                  formatter={(v: unknown) => formatRupees(Math.round(Number(v ?? 0) * 100))}
                />
                <Area type="monotone" dataKey="Revenue" stroke="#8b5cf6" fill="#8b5cf6" fillOpacity={0.2} />
                <Area type="monotone" dataKey="Expenses" stroke="#f59e0b" fill="#f59e0b" fillOpacity={0.12} />
                <Area type="monotone" dataKey="Profit" stroke="#22c55e" fill="#22c55e" fillOpacity={0.15} />
              </AreaChart>
            </ResponsiveContainer>
          </div>
        </div>

        <div className="p-5 rounded-2xl bg-surface border border-border space-y-3">
          <h2 className="font-semibold text-sm">Yearly Performance (IST Calendar Months)</h2>
          <div className="h-64">
            <ResponsiveContainer width="100%" height="100%">
              <BarChart data={yearlyChart}>
                <CartesianGrid strokeDasharray="3 3" stroke="var(--border)" />
                <XAxis dataKey="month" tick={{ fontSize: 11, fill: "var(--muted)" }} />
                <YAxis tick={{ fontSize: 11, fill: "var(--muted)" }} />
                <Tooltip
                  contentStyle={{ backgroundColor: "var(--surface)", borderColor: "var(--border)" }}
                  formatter={(v: unknown) => formatRupees(Math.round(Number(v ?? 0) * 100))}
                />
                <Bar dataKey="Revenue" fill="#8b5cf6" radius={[6, 6, 0, 0]} />
                <Bar dataKey="Profit" fill="#22c55e" radius={[6, 6, 0, 0]} />
              </BarChart>
            </ResponsiveContainer>
          </div>
        </div>
      </div>

      {/* Insights & Breakdown */}
      <div className="grid grid-cols-1 lg:grid-cols-3 gap-6">
        {/* Top Customers & Pending */}
        <div className="p-5 rounded-2xl bg-surface border border-border space-y-4">
          <h2 className="font-semibold text-sm">Top Customers by Sales</h2>
          <div className="space-y-2">
            {data.topCustomers.length === 0 ? (
              <p className="text-xs text-muted">No sales in selected timeframe.</p>
            ) : (
              data.topCustomers.map((c) => (
                <div key={c.id} className="flex justify-between text-xs py-1.5 border-b border-border last:border-0">
                  <Link to={`/customers/${c.id}`} className="font-medium truncate hover:text-brand">
                    {c.name}
                  </Link>
                  <span className="font-mono">{formatRupees(c.totalPurchasePaise)}</span>
                </div>
              ))
            )}
          </div>
          <h3 className="font-semibold text-xs text-muted uppercase pt-2">Highest Pending Dues</h3>
          <div className="space-y-2">
            {data.highestPending.map((c) => (
              <div key={c.id} className="flex justify-between text-xs py-1 border-b border-border last:border-0">
                <Link to={`/customers/${c.id}`} className="truncate hover:text-brand">
                  {c.name}
                </Link>
                <span className="font-mono text-amber-400">{formatRupees(c.currentDuePaise)}</span>
              </div>
            ))}
          </div>
        </div>

        {/* Product Pie */}
        <div className="p-5 rounded-2xl bg-surface border border-border space-y-3">
          <h2 className="font-semibold text-sm">Top Products by Revenue</h2>
          {pieData.length === 0 ? (
            <div className="py-12 text-center text-xs text-muted">No product data in timeframe.</div>
          ) : (
            <>
              <div className="h-44">
                <ResponsiveContainer width="100%" height="100%">
                  <PieChart>
                    <Pie data={pieData} dataKey="value" nameKey="name" outerRadius={68} innerRadius={35}>
                      {pieData.map((_, idx) => (
                        <Cell key={idx} fill={PIE_COLORS[idx % PIE_COLORS.length]} />
                      ))}
                    </Pie>
                    <Tooltip
                      contentStyle={{ backgroundColor: "var(--surface)", borderColor: "var(--border)", borderRadius: "0.75rem" }}
                      formatter={(val) => [`₹${Number(val ?? 0).toFixed(2)}`, "Revenue"]}
                    />
                  </PieChart>
                </ResponsiveContainer>
              </div>
              <div className="space-y-1">
                {data.topProducts.map((p, idx) => (
                  <div key={p.name} className="flex justify-between text-xs">
                    <span className="flex items-center gap-1.5 truncate">
                      <span className="w-2.5 h-2.5 rounded-full shrink-0" style={{ background: PIE_COLORS[idx % PIE_COLORS.length] }} />
                      {p.name} ({formatMilli(p.totalSoldMilli)})
                    </span>
                    <span className="font-mono">{formatRupees(p.totalRevenuePaise)}</span>
                  </div>
                ))}
              </div>
              {data.leastPerformingProducts.length > 0 && (
                <div className="pt-3 border-t border-border space-y-1">
                  <div className="text-[11px] font-semibold text-muted uppercase">Least Performing Products</div>
                  {data.leastPerformingProducts.map((p) => (
                    <div key={p.name} className="flex justify-between text-xs text-muted">
                      <span className="truncate">{p.name} ({formatMilli(p.totalSoldMilli)})</span>
                      <span className="font-mono">{formatRupees(p.totalRevenuePaise)}</span>
                    </div>
                  ))}
                </div>
              )}
            </>
          )}
        </div>

        {/* Payment Methods & Health */}
        <div className="p-5 rounded-2xl bg-surface border border-border space-y-4">
          <h2 className="font-semibold text-sm">Payment Methods & Health</h2>
          <div className="space-y-2">
            {data.methodsBreakdown.length === 0 ? (
              <p className="text-xs text-muted">No receipts in timeframe.</p>
            ) : (
              data.methodsBreakdown.map((m) => (
                <div key={m.method} className="flex justify-between text-xs py-1 border-b border-border last:border-0">
                  <span className="uppercase font-medium">{m.method}</span>
                  <span className="font-mono text-emerald-400">{formatRupees(m.totalPaise)}</span>
                </div>
              ))
            )}
          </div>

          <div className="space-y-3 pt-2 border-t border-border">
            <div>
              <div className="flex justify-between text-xs mb-1">
                <span>Profit Margin</span>
                <span className="font-mono">{data.profitMarginPct.toFixed(1)}%</span>
              </div>
              <div className="h-2 rounded-full bg-surface-hover overflow-hidden">
                <div className="h-full bg-emerald-500" style={{ width: `${Math.max(0, Math.min(100, data.profitMarginPct))}%` }} />
              </div>
            </div>
            <div>
              <div className="flex justify-between text-xs mb-1">
                <span>Receivable Ratio</span>
                <span className="font-mono">{data.receivableRatioPct.toFixed(1)}%</span>
              </div>
              <div className="h-2 rounded-full bg-surface-hover overflow-hidden">
                <div className="h-full bg-amber-500" style={{ width: `${Math.max(0, Math.min(100, data.receivableRatioPct))}%` }} />
              </div>
            </div>
            <div className="flex justify-between text-xs pt-1">
              <span className="text-muted">Cash Flow Status</span>
              <span className={`font-semibold ${
                data.cashFlowStatus === "Positive" ? "text-emerald-400" : data.cashFlowStatus === "Negative" ? "text-rose-400" : "text-muted"
              }`}>
                {data.cashFlowStatus}
              </span>
            </div>
          </div>
        </div>
      </div>

      {/* Product Profitability */}
      <div className="p-5 rounded-2xl bg-surface border border-border space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="font-semibold text-sm flex items-center gap-2">
              <TrendingUp className="w-4 h-4 text-emerald-400" /> Product Profitability & Cost Analysis
            </h2>
            <p className="text-xs text-muted">
              Actual gross profit and margin from recorded sales & COGS; open Cost Analysis for BOM breakdown and what-if profit simulation.
            </p>
          </div>
        </div>
        {(data.productProfitability ?? []).length === 0 ? (
          <p className="text-xs text-muted">No product sales recorded in this timeframe.</p>
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full text-xs text-left">
              <thead className="text-muted border-b border-border">
                <tr>
                  <th className="py-2 pr-3">Product</th>
                  <th className="py-2 px-3 text-right">Sold Qty</th>
                  <th className="py-2 px-3 text-right">Revenue</th>
                  <th className="py-2 px-3 text-right">COGS</th>
                  <th className="py-2 px-3 text-right">Actual Profit</th>
                  <th className="py-2 px-3 text-right">Margin</th>
                  <th className="py-2 px-3 text-right">Default Price</th>
                  <th className="py-2 pl-3 text-right">Action</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border/60">
                {(data.productProfitability ?? []).map((row, idx) => (
                  <tr key={`${row.itemId ?? row.name}-${idx}`} className="hover:bg-surface-hover/40">
                    <td className="py-2 pr-3 font-medium">
                      <div>{row.name}</div>
                      {row.uncostedLines > 0 && (
                        <span className="text-[10px] text-amber-400">
                          Includes {row.uncostedLines} uncosted line(s)
                        </span>
                      )}
                    </td>
                    <td className="py-2 px-3 text-right font-mono">{formatMilli(row.soldQtyMilli)}</td>
                    <td className="py-2 px-3 text-right font-mono">{formatRupees(row.revenuePaise)}</td>
                    <td className="py-2 px-3 text-right font-mono">{formatRupees(row.cogsPaise)}</td>
                    <td className={`py-2 px-3 text-right font-mono font-semibold ${row.grossProfitPaise >= 0 ? "text-emerald-400" : "text-rose-400"}`}>
                      {formatRupees(row.grossProfitPaise)}
                    </td>
                    <td className="py-2 px-3 text-right font-mono">{(row.grossMarginBps / 100).toFixed(1)}%</td>
                    <td className="py-2 px-3 text-right font-mono text-muted">
                      {row.defaultSellPricePaise > 0 ? formatRupees(row.defaultSellPricePaise) : "—"}
                    </td>
                    <td className="py-2 pl-3 text-right">
                      {row.itemId ? (
                        <button
                          type="button"
                          onClick={() => setCostItem({ id: row.itemId!, name: row.name })}
                          className="px-2.5 py-1 rounded-lg bg-brand/15 text-brand hover:bg-brand/25 font-medium"
                        >
                          Cost Analysis
                        </button>
                      ) : (
                        <span className="text-muted">—</span>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>

      <ProductCostAnalysisModal
        open={Boolean(costItem)}
        onClose={() => setCostItem(null)}
        itemId={costItem?.id ?? ""}
        itemName={costItem?.name ?? ""}
      />
    </div>
  );
}
