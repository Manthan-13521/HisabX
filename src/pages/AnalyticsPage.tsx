import { useMemo, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { AlertTriangle, Loader2 } from "lucide-react";
import { formatDateDDMMYYYY, formatMilli, formatRupees, ipc, parseIpcError, type ProfitAndLossReport } from "../lib/ipc";
import {
  localTodayDate,
  resolveDatePreset,
  resolveSpecificCalendarYear,
  resolveSpecificFinancialYear,
  type DatePresetKey,
} from "../lib/ledgerDisplay";
import { useAuth } from "../lib/auth";
import { ExportActionButtons } from "../components/common/ExportActionButtons";
import { DateInput } from "../components/common/DateInput";
import { SalesTrendsTab } from "../components/analytics/SalesTrendsTab";

type TabId =
  | "trends"
  | "overview"
  | "pnl"
  | "cashflow"
  | "balances"
  | "expenses"
  | "payroll"
  | "sales";

const TABS: { id: TabId; label: string }[] = [
  { id: "trends", label: "Sales Trends" },
  { id: "overview", label: "Business Overview" },
  { id: "pnl", label: "Profit & Loss" },
  { id: "cashflow", label: "Cash Flow" },
  { id: "balances", label: "Customer Balances" },
  { id: "expenses", label: "Expenses" },
  { id: "payroll", label: "Payroll" },
  { id: "sales", label: "Sales Analysis" },
];

export function AnalyticsPage() {
  const navigate = useNavigate();
  const { profile } = useAuth();
  const fyStart = profile?.financialYearStartMonth || 4;

  const [activeTab, setActiveTab] = useState<TabId>("trends");
  const [datePreset, setDatePreset] = useState<DatePresetKey>("this_fy");
  const localToday = localTodayDate();
  const currentCalYear = Number(localToday.slice(0, 4));
  const currentMonth = Number(localToday.slice(5, 7));
  const currentFyStartYear = currentMonth >= fyStart ? currentCalYear : currentCalYear - 1;
  const [selectedFyYear, setSelectedFyYear] = useState<number>(currentFyStartYear);
  const [selectedCalYear, setSelectedCalYear] = useState<number>(currentCalYear);
  const [customStart, setCustomStart] = useState("");
  const [customEnd, setCustomEnd] = useState("");

  const yearOptions = useMemo(
    () => Array.from({ length: 12 }, (_, idx) => currentCalYear - idx),
    [currentCalYear]
  );

  const dateRange = useMemo(() => {
    if (datePreset === "custom") {
      return {
        startDate: customStart || undefined,
        endDate: customEnd || undefined,
      };
    }
    if (datePreset === "pick_fy") {
      return resolveSpecificFinancialYear(selectedFyYear, fyStart);
    }
    if (datePreset === "pick_year") {
      return resolveSpecificCalendarYear(selectedCalYear);
    }
    const r = resolveDatePreset(datePreset, fyStart, localToday);
    return {
      startDate: r.startDate || undefined,
      endDate: r.endDate || undefined,
    };
  }, [datePreset, customStart, customEnd, fyStart, selectedFyYear, selectedCalYear, localToday]);

  const isTrendsTab = activeTab === "trends";
  const isOverview = activeTab === "overview";

  const datesReady = datePreset !== "custom" || (!!customStart && !!customEnd && customStart <= customEnd);
  const analysis = useQuery({
    queryKey: ["hisab-analysis", activeTab, dateRange],
    queryFn: () => ipc.getAnalysisSection(dateRange, activeTab),
    enabled: datesReady && !isTrendsTab && !isOverview,
  });
  const overview = useQuery({
    queryKey: ["hisab-analysis", "overview", dateRange],
    queryFn: () => ipc.getAnalysisOverview(dateRange),
    enabled: datesReady && isOverview,
  });
  const trialBalance = useQuery({
    queryKey: ["hisab-analysis", "trial-balance", dateRange.endDate],
    queryFn: () => ipc.getTrialBalance(dateRange.endDate),
    enabled: datesReady && isOverview && overview.isSuccess,
    retry: false,
  });
  const { data } = analysis;
  const overviewData = overview.data;
  const report = isOverview ? overview : analysis;

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-foreground">Business Analysis</h1>
          <p className="text-sm text-muted">
            Accurate financial health, Accrual P&L vs actual Cash Flow, receivables/payables & expense breakdown
          </p>
        </div>

        {!isTrendsTab && (
          <div className="flex flex-wrap items-center gap-2">
          <select
            aria-label="Analysis period"
            value={datePreset}
            onChange={(e) => setDatePreset(e.target.value as DatePresetKey)}
            className="px-3 py-2 rounded-xl bg-surface border border-border text-xs text-foreground"
          >
            <option value="this_fy">Financial Year (FY)</option>
            <option value="this_year">This Year (Jan–Dec)</option>
            <option value="prev_fy">Previous Financial Year</option>
            <option value="prev_year">Previous Calendar Year</option>
            <option value="pick_fy">Select Financial Year...</option>
            <option value="pick_year">Select Calendar Year...</option>
            <option value="today">Today</option>
            <option value="this_week">This Week</option>
            <option value="this_month">This Month</option>
            <option value="all">All Time</option>
            <option value="custom">Custom Range</option>
          </select>

          {datePreset === "pick_fy" && (
            <select
              aria-label="Select Financial Year"
              value={selectedFyYear}
              onChange={(e) => setSelectedFyYear(Number(e.target.value))}
              className="px-3 py-2 rounded-xl bg-surface border border-border text-xs text-foreground"
            >
              {yearOptions.map((yr) => (
                <option key={yr} value={yr}>
                  FY {yr}–{String((yr + 1) % 100).padStart(2, "0")}
                </option>
              ))}
            </select>
          )}

          {datePreset === "pick_year" && (
            <select
              aria-label="Select Calendar Year"
              value={selectedCalYear}
              onChange={(e) => setSelectedCalYear(Number(e.target.value))}
              className="px-3 py-2 rounded-xl bg-surface border border-border text-xs text-foreground"
            >
              {yearOptions.map((yr) => (
                <option key={yr} value={yr}>
                  {yr} (1 Jan – 31 Dec)
                </option>
              ))}
            </select>
          )}

          {dateRange.startDate && dateRange.endDate && (
            <span className="px-2.5 py-1.5 rounded-xl bg-background border border-border text-[11px] text-muted tabular-nums">
              {formatDateDDMMYYYY(dateRange.startDate)} → {formatDateDDMMYYYY(dateRange.endDate)}
            </span>
          )}

          {datesReady && <ExportActionButtons
            onExport={(kind) =>
              kind === "xlsx"
                ? ipc.exportAnalysisXlsx({ section: activeTab, ...dateRange })
                : ipc.exportAnalysisPdf({ section: activeTab, ...dateRange })
            }
          />}
          </div>
        )}
      </div>

      {!isTrendsTab && datePreset === "custom" && (
        <div className="flex gap-3 p-3 rounded-xl bg-surface border border-border text-xs">
          <DateInput
            value={customStart}
            onChange={setCustomStart}
            ariaLabel="From date"
            className="px-2.5 py-1 rounded-lg bg-input border border-input-border"
          />
          <DateInput
            value={customEnd}
            onChange={setCustomEnd}
            ariaLabel="To date"
            className="px-2.5 py-1 rounded-lg bg-input border border-input-border"
          />
        </div>
      )}

      {/* Accessible 7-Tab Bar */}
      <div
        role="tablist"
        aria-label="Analysis Sections"
        className="flex overflow-x-auto border-b border-border gap-1"
      >
        {TABS.map((t) => {
          const selected = activeTab === t.id;
          return (
            <button
              key={t.id}
              type="button"
              role="tab"
              id={`tab-${t.id}`}
              aria-selected={selected}
              onClick={() => setActiveTab(t.id)}
              className={`relative px-4 py-2.5 text-sm whitespace-nowrap transition-colors ${
                selected
                  ? "text-brand font-semibold border-b-2 border-brand"
                  : "text-muted hover:text-foreground"
              }`}
            >
              {t.label}
            </button>
          );
        })}
      </div>

      {isTrendsTab ? (
        <div role="tabpanel" aria-labelledby="tab-trends">
          <SalesTrendsTab />
        </div>
      ) : !datesReady ? <p>Choose a valid start and end date.</p> : report.isError ? (
        <div role="alert" className="p-4 text-sm text-rose-500">
          {parseIpcError(report.error)}
          {" "}
          <button type="button" className="underline" onClick={() => void report.refetch()}>
            Retry financial analysis
          </button>
        </div>
      ) : isOverview && overviewData ? (
        <div role="tabpanel" aria-labelledby="tab-overview" className="space-y-5">
          <CostDisclosure report={overviewData.profitAndLoss} />
            <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
              <div className="p-4 rounded-2xl bg-surface border border-border">
                <div className="text-xs text-muted">Net Revenue</div>
                <div className="text-xl font-bold tabular-nums mt-1">
                  {formatRupees(overviewData.profitAndLoss.netRevenuePaise)}
                </div>
                <div className="text-[11px] text-muted mt-0.5">
                  Net sales + freight (excl. GST &amp; opening)
                </div>
              </div>
              <div className="p-4 rounded-2xl bg-surface border border-border">
                <div className="text-xs text-muted">
                  {overviewData.profitAndLoss.hasCompleteCostData
                    ? "Net Profit (Accrual)"
                    : "Net Profit (Incomplete — Missing Cost)"}
                </div>
                <div
                  className={`text-xl font-bold tabular-nums mt-1 ${
                    overviewData.profitAndLoss.netProfitPaise >= 0 ? "text-emerald-500" : "text-rose-500"
                  }`}
                >
                  {formatRupees(overviewData.profitAndLoss.netProfitPaise)}
                </div>
                {!overviewData.profitAndLoss.hasCompleteCostData && (
                  <div className="text-[11px] text-amber-400 mt-0.5">
                    Excludes unrecorded unit costs on {overviewData.profitAndLoss.uncostedLinesCount} item(s)
                  </div>
                )}
              </div>
              <div className="p-4 rounded-2xl bg-surface border border-border">
                <div className="text-xs text-muted">Net Cash Flow (Cash / Bank / UPI)</div>
                <div
                  className={`text-xl font-bold tabular-nums mt-1 ${
                    overviewData.netCashFlowPaise >= 0 ? "text-emerald-500" : "text-rose-500"
                  }`}
                >
                  {formatRupees(overviewData.netCashFlowPaise)}
                </div>
              </div>
              <div className="p-4 rounded-2xl bg-surface border border-border">
                <div className="text-xs text-muted">Customer Receivables (Live)</div>
                <div className="text-xl font-bold text-emerald-500 tabular-nums mt-1">
                  {formatRupees(overviewData.totalReceivablesPaise)}
                </div>
              </div>
              <div className="p-4 rounded-2xl bg-surface border border-border">
                <div className="text-xs text-muted">Customer Payables (Live)</div>
                <div className="text-xl font-bold text-rose-500 tabular-nums mt-1">
                  {formatRupees(overviewData.totalPayablesPaise)}
                </div>
              </div>
              <div className="p-4 rounded-2xl bg-surface border border-border">
                <div className="text-xs text-muted">Trial Balance Integrity</div>
                <div className="text-sm font-semibold text-foreground mt-1">
                  {trialBalance.isError ? (
                    <span role="alert">
                      {parseIpcError(trialBalance.error)}
                      {" "}
                      <button type="button" className="underline" onClick={() => void trialBalance.refetch()}>
                        Retry Trial Balance
                      </button>
                    </span>
                  ) : trialBalance.data ? (
                    trialBalance.data.isBalanced
                      ? `Balanced (${formatRupees(trialBalance.data.totalDebitPaise)})`
                      : "Unbalanced"
                  ) : "Checking..."}
                </div>
              </div>
            </div>
        </div>
      ) : !data || isOverview ? (
        <div className="p-12 flex items-center justify-center gap-2 text-sm text-muted">
          <Loader2 className="w-4 h-4 animate-spin text-brand" /> Loading financial analysis...
        </div>
      ) : (
        <div role="tabpanel" aria-labelledby={`tab-${activeTab}`} className="space-y-5">
          <CostDisclosure report={data.profitAndLoss} />

          {activeTab === "pnl" && (
            <div className="bg-surface border border-border rounded-2xl overflow-hidden">
              <table className="w-full text-sm">
                <thead className="bg-surface-hover/80 text-xs text-muted uppercase">
                  <tr>
                    <th className="px-4 py-3 text-left">Accrual P&amp;L Line Item</th>
                    <th className="px-4 py-3 text-right">Amount</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border-subtle">
                  <tr>
                    <td className="px-4 py-2.5">Gross Sales (After Discounts, Excl. GST)</td>
                    <td className="px-4 py-2.5 text-right tabular-nums">
                      {formatRupees(
                        data.profitAndLoss.grossSalesPaise ?? data.profitAndLoss.salesRevenuePaise
                      )}
                    </td>
                  </tr>
                  <tr>
                    <td className="px-4 py-2.5">Less: Sales Returns (Excl. GST)</td>
                    <td className="px-4 py-2.5 text-right tabular-nums text-rose-500">
                      -{formatRupees(data.profitAndLoss.salesReturnsPaise ?? 0)}
                    </td>
                  </tr>
                  <tr className="font-medium">
                    <td className="px-4 py-2.5">Net Sales (Product Revenue)</td>
                    <td className="px-4 py-2.5 text-right tabular-nums">
                      {formatRupees(data.profitAndLoss.salesRevenuePaise)}
                    </td>
                  </tr>
                  <tr>
                    <td className="px-4 py-2.5">Transport / Freight Recovered</td>
                    <td className="px-4 py-2.5 text-right tabular-nums">
                      {formatRupees(data.profitAndLoss.freightRecoveredPaise)}
                    </td>
                  </tr>
                  <tr className="font-semibold bg-background/40">
                    <td className="px-4 py-2.5">Net Operating Revenue</td>
                    <td className="px-4 py-2.5 text-right tabular-nums">
                      {formatRupees(data.profitAndLoss.netRevenuePaise)}
                    </td>
                  </tr>
                  <tr>
                    <td className="px-4 py-2.5">Less: Recorded Direct Product Cost (COGS)</td>
                    <td className="px-4 py-2.5 text-right tabular-nums text-rose-500">
                      -{formatRupees(data.profitAndLoss.recordedDirectCostPaise)}
                    </td>
                  </tr>
                  <tr className="font-semibold">
                    <td className="px-4 py-2.5">
                      {data.profitAndLoss.hasCompleteCostData
                        ? `Gross Profit (${data.profitAndLoss.grossMarginPct.toFixed(1)}%)`
                        : "Gross Profit (Incomplete — Missing Unit Cost)"}
                    </td>
                    <td className="px-4 py-2.5 text-right tabular-nums">
                      {formatRupees(data.profitAndLoss.grossProfitPaise)}
                    </td>
                  </tr>
                  <tr>
                    <td className="px-4 py-2.5">Other Income / Adjustments Net</td>
                    <td className="px-4 py-2.5 text-right tabular-nums">
                      {formatRupees(data.profitAndLoss.adjustmentsIncomePaise)}
                    </td>
                  </tr>
                  <tr>
                    <td className="px-4 py-2.5">Less: Business Expenses (Paid & Unpaid Accrual)</td>
                    <td className="px-4 py-2.5 text-right tabular-nums text-rose-500">
                      -{formatRupees(data.profitAndLoss.operatingExpensesPaise)}
                    </td>
                  </tr>
                  <tr>
                    <td className="px-4 py-2.5">Less: Payroll Expenses (Earned Staff Cost)</td>
                    <td className="px-4 py-2.5 text-right tabular-nums text-rose-500">
                      -{formatRupees(data.profitAndLoss.payrollExpensesPaise)}
                    </td>
                  </tr>
                  <tr className="font-bold text-base bg-surface-hover/70">
                    <td className="px-4 py-3">
                      {data.profitAndLoss.hasCompleteCostData
                        ? `Net Profit (${data.profitAndLoss.profitMarginPct.toFixed(1)}%)`
                        : "Net Profit (Incomplete — Missing Unit Cost)"}
                    </td>
                    <td
                      className={`px-4 py-3 text-right tabular-nums ${
                        data.profitAndLoss.netProfitPaise >= 0 ? "text-emerald-500" : "text-rose-500"
                      }`}
                    >
                      {formatRupees(data.profitAndLoss.netProfitPaise)}
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
          )}

          {activeTab === "cashflow" && (
            <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
              <div className="bg-surface border border-border rounded-2xl overflow-hidden">
                <table className="w-full text-sm">
                  <thead className="bg-surface-hover/80 text-xs text-muted uppercase">
                    <tr>
                      <th className="px-4 py-3 text-left">Cash Movement (Actual Cash/Bank)</th>
                      <th className="px-4 py-3 text-right">Amount</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border-subtle">
                    <tr>
                      <td className="px-4 py-2.5">Customer Payments Received</td>
                      <td className="px-4 py-2.5 text-right tabular-nums text-emerald-500">
                        +{formatRupees(data.cashFlow.customerPaymentsReceivedPaise)}
                      </td>
                    </tr>
                    <tr>
                      <td className="px-4 py-2.5">Inline Payments with Product Sent</td>
                      <td className="px-4 py-2.5 text-right tabular-nums text-emerald-500">
                        +{formatRupees(data.cashFlow.saleInlinePaymentsReceivedPaise)}
                      </td>
                    </tr>
                    <tr className="font-semibold">
                      <td className="px-4 py-2.5">Total Cash In</td>
                      <td className="px-4 py-2.5 text-right tabular-nums text-emerald-500">
                        {formatRupees(data.cashFlow.totalCashInPaise)}
                      </td>
                    </tr>
                    <tr>
                      <td className="px-4 py-2.5">Customer Payments Given</td>
                      <td className="px-4 py-2.5 text-right tabular-nums text-rose-500">
                        -{formatRupees(data.cashFlow.customerPaymentsGivenPaise)}
                      </td>
                    </tr>
                    <tr>
                      <td className="px-4 py-2.5">Inline Paid on Product Received</td>
                      <td className="px-4 py-2.5 text-right tabular-nums text-rose-500">
                        -{formatRupees(data.cashFlow.receivedGoodsInlinePaidPaise)}
                      </td>
                    </tr>
                    <tr>
                      <td className="px-4 py-2.5">Paid Business Expenses</td>
                      <td className="px-4 py-2.5 text-right tabular-nums text-rose-500">
                        -{formatRupees(data.cashFlow.expensePaymentsPaise)}
                      </td>
                    </tr>
                    <tr>
                      <td className="px-4 py-2.5">Payroll Cash Paid + Advances</td>
                      <td className="px-4 py-2.5 text-right tabular-nums text-rose-500">
                        -{formatRupees(data.cashFlow.payrollPaymentsPaise + data.cashFlow.payrollAdvancesPaise)}
                      </td>
                    </tr>
                    <tr className="font-bold text-base bg-surface-hover/70">
                      <td className="px-4 py-3">Net Cash Flow</td>
                      <td className="px-4 py-3 text-right tabular-nums">
                        {formatRupees(data.cashFlow.netCashFlowPaise)}
                      </td>
                    </tr>
                  </tbody>
                </table>
              </div>

              <div className="bg-surface border border-border rounded-2xl p-4 space-y-3">
                <div className="text-xs font-semibold uppercase text-muted">
                  Net Movement by Payment Method
                </div>
                <div className="space-y-2">
                  {data.cashFlow.methodsBreakdown.map((m) => (
                    <div
                      key={m.method}
                      className="flex justify-between items-center p-2.5 rounded-xl bg-background border border-border text-sm"
                    >
                      <span className="font-medium uppercase">{m.method}</span>
                      <span className="font-semibold tabular-nums">{formatRupees(m.totalPaise)}</span>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          )}

          {activeTab === "balances" && (
            <div className="bg-surface border border-border rounded-2xl overflow-hidden">
              <div tabIndex={0} role="region" aria-label="Customer balances" className="table-wrapper">
                <table className="w-full text-sm text-left">
                  <thead className="bg-surface-hover/80 text-xs text-muted uppercase">
                    <tr>
                      <th className="px-4 py-3">Customer</th>
                      <th className="px-4 py-3 text-right">Product Sent</th>
                      <th className="px-4 py-3 text-right">Product Received</th>
                      <th className="px-4 py-3 text-right">Payment Received</th>
                      <th className="px-4 py-3 text-right">Payment Given</th>
                      <th className="px-4 py-3 text-right">Current Balance</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border-subtle">
                    {data.customerBalances.map((c) => (
                      <tr
                        key={c.id}
                        onClick={() => navigate(`/customers/${c.id}`)}
                        className="hover:bg-surface-hover/50 cursor-pointer"
                      >
                        <td className="px-4 py-2.5 font-medium">{c.name}</td>
                        <td className="px-4 py-2.5 text-right tabular-nums">
                          {formatRupees(c.productSentPaise)}
                        </td>
                        <td className="px-4 py-2.5 text-right tabular-nums">
                          {formatRupees(c.productReceivedPaise)}
                        </td>
                        <td className="px-4 py-2.5 text-right tabular-nums text-emerald-500">
                          {formatRupees(c.paymentReceivedPaise)}
                        </td>
                        <td className="px-4 py-2.5 text-right tabular-nums text-amber-500">
                          {formatRupees(c.paymentGivenPaise)}
                        </td>
                        <td
                          className={`px-4 py-2.5 text-right font-bold tabular-nums ${
                            c.currentBalancePaise > 0
                              ? "text-emerald-500"
                              : c.currentBalancePaise < 0
                              ? "text-rose-500"
                              : "text-muted"
                          }`}
                        >
                          {formatRupees(Math.abs(c.currentBalancePaise))}{" "}
                          <span className="text-[11px] font-normal text-muted">
                            ({c.currentBalancePaise > 0 ? "Recv" : c.currentBalancePaise < 0 ? "Pay" : "Settled"})
                          </span>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          )}

          {activeTab === "expenses" && (
            <div className="bg-surface border border-border rounded-2xl p-4 space-y-3">
              <div className="flex flex-wrap gap-6 text-sm">
                <div>
                  Total: <strong>{formatRupees(data.expenseSummary.totalAmountPaise)}</strong>
                </div>
                <div className="text-emerald-500">
                  Paid: <strong>{formatRupees(data.expenseSummary.paidAmountPaise)}</strong>
                </div>
                <div className="text-amber-500">
                  Unpaid: <strong>{formatRupees(data.expenseSummary.unpaidAmountPaise)}</strong>
                </div>
              </div>
              <div className="space-y-2">
                {data.profitAndLoss.expenseBreakdown.map(([cat, amt]) => (
                  <div
                    key={cat}
                    className="flex justify-between p-2.5 rounded-xl bg-background border border-border text-sm"
                  >
                    <span>{cat}</span>
                    <span className="font-semibold tabular-nums">{formatRupees(amt)}</span>
                  </div>
                ))}
              </div>
            </div>
          )}

          {activeTab === "payroll" && (
            <div className="grid grid-cols-2 md:grid-cols-4 gap-3">
              <div className="p-4 rounded-2xl bg-surface border border-border">
                <div className="text-xs text-muted">Payroll Expense (Period)</div>
                <div className="text-xl font-bold mt-1">
                  {formatRupees(data.profitAndLoss.payrollExpensesPaise)}
                </div>
              </div>
              <div className="p-4 rounded-2xl bg-surface border border-border">
                <div className="text-xs text-muted">Salary Paid (Period)</div>
                <div className="text-xl font-bold text-emerald-500 mt-1">
                  {formatRupees(data.cashFlow.payrollPaymentsPaise)}
                </div>
              </div>
              <div className="p-4 rounded-2xl bg-surface border border-border">
                <div className="text-xs text-muted">Advances Paid (Period)</div>
                <div className="text-xl font-bold text-amber-500 mt-1">
                  {formatRupees(data.cashFlow.payrollAdvancesPaise)}
                </div>
              </div>
              <div className="p-4 rounded-2xl bg-surface border border-border">
                <div className="text-xs text-muted">Staff Outstanding Due</div>
                <div className="text-xl font-bold text-rose-500 mt-1">
                  {formatRupees(data.payrollSummary.totalDuePaise)}
                </div>
              </div>
            </div>
          )}

          {activeTab === "sales" && (
            <div className="bg-surface border border-border rounded-2xl overflow-hidden">
              <table className="w-full text-sm text-left">
                <thead className="bg-surface-hover/80 text-xs text-muted uppercase">
                  <tr>
                    <th className="px-4 py-3">Product Name</th>
                    <th className="px-4 py-3 text-right">Quantity Sent</th>
                    <th className="px-4 py-3 text-right">Revenue</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border-subtle">
                  {data.topProducts.length === 0 ? (
                    <tr>
                      <td colSpan={3} className="px-4 py-8 text-center text-muted">
                        No product sales in selected period.
                      </td>
                    </tr>
                  ) : (
                    data.topProducts.map((p) => (
                      <tr key={p.name}>
                        <td className="px-4 py-2.5 font-medium">{p.name}</td>
                        <td className="px-4 py-2.5 text-right tabular-nums">
                          {formatMilli(p.totalSoldMilli)}
                        </td>
                        <td className="px-4 py-2.5 text-right font-semibold tabular-nums">
                          {formatRupees(p.totalRevenuePaise)}
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}
    </div>
  );
}


function CostDisclosure({ report }: { report: ProfitAndLossReport }) {
  if (report.hasCompleteCostData) return null;
  return (
    <div className="p-3.5 rounded-2xl bg-amber-500/10 border border-amber-500/25 text-xs text-amber-300 flex items-start gap-2.5">
      <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5 text-amber-400" />
      <div>
        <strong>Direct Cost Completeness Disclosure:</strong>{" "}
        {report.uncostedLinesCount} product sale line(s) do not have a recorded unit cost
        ({report.costedLinesCount} costed). Hisab does not fabricate COGS or treat &quot;Product Received&quot; as COGS.
      </div>
    </div>
  );
}
