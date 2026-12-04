import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  AlertTriangle,
  Calculator,
  Loader2,
  Minus,
  TrendingDown,
  TrendingUp,
} from "lucide-react";
import {
  Bar,
  BarChart,
  CartesianGrid,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import { Modal } from "./Modal";
import {
  formatMilli,
  formatRupees,
  ipc,
  paiseToRupeesInput,
  parseQtyMilli,
  rupeesToPaise,
} from "../lib/ipc";

interface Props {
  open: boolean;
  onClose: () => void;
  itemId: string;
  itemName: string;
}

export function ProductCostAnalysisModal({ open, onClose, itemId, itemName }: Props) {
  const [startDate, setStartDate] = useState("");
  const [endDate, setEndDate] = useState("");
  const [detailTab, setDetailTab] = useState<
    "breakdown" | "drivers" | "batches" | "purchases" | "sales"
  >("breakdown");

  // Non-destructive Profit Simulator state
  const [simCost, setSimCost] = useState("");
  const [simPrice, setSimPrice] = useState("");
  const [simQty, setSimQty] = useState("100");
  const [simMarginPct, setSimMarginPct] = useState("25");
  const [simTargetProfit, setSimTargetProfit] = useState("");

  const query = useQuery({
    queryKey: ["product-cost-analysis", itemId, startDate, endDate],
    queryFn: () =>
      ipc.getProductCostAnalysis(
        itemId,
        startDate || undefined,
        endDate || undefined,
      ),
    enabled: open && Boolean(itemId),
  });

  useEffect(() => {
    if (open) {
      setStartDate("");
      setEndDate("");
      setDetailTab("breakdown");
      setSimQty("100");
      setSimMarginPct("25");
      setSimTargetProfit("");
    }
  }, [open, itemId]);

  useEffect(() => {
    if (open && query.data) {
      setSimCost(paiseToRupeesInput(query.data.latestEstimatedCostPaise));
      setSimPrice(paiseToRupeesInput(query.data.defaultSellPricePaise));
    }
  }, [open, itemId, query.data]);

  const simCostNum = Number(simCost);
  const simPriceNum = Number(simPrice);
  const simCostPaise = rupeesToPaise(simCost);
  const simPricePaise = rupeesToPaise(simPrice);
  const rawSimQtyMilli = parseQtyMilli(simQty);
  const simMarginNum = parseFloat(simMarginPct);
  const simMarginBps = Number.isFinite(simMarginNum) ? Math.round(simMarginNum * 100) : 0;
  const simProfitNum = simTargetProfit.trim() ? Number(simTargetProfit) : 0;
  const simProfitPaise = simTargetProfit.trim() ? rupeesToPaise(simTargetProfit) : undefined;

  const simValidationError =
    (simCost.trim() && simCostNum < 0) || (simPrice.trim() && simPriceNum < 0)
      ? "Cost and selling price cannot be negative."
      : rawSimQtyMilli <= 0
        ? "Expected quantity must be greater than zero."
        : simMarginPct.trim() && (!Number.isFinite(simMarginNum) || simMarginBps < 0 || simMarginBps >= 10000)
          ? "Target margin must be between 0% and 99.9%."
          : simTargetProfit.trim() && (!Number.isFinite(simProfitNum) || simProfitNum < 0)
            ? "Target total profit cannot be negative."
            : null;

  const simQuery = useQuery({
    queryKey: [
      "simulate-profit",
      simCostPaise,
      simPricePaise,
      rawSimQtyMilli,
      simMarginBps,
      simProfitPaise ?? "",
    ],
    queryFn: () =>
      ipc.simulateProductProfit({
        estimatedUnitCostPaise: simCostPaise,
        proposedSellPricePaise: simPricePaise,
        expectedQtyMilli: rawSimQtyMilli,
        desiredMarginBps: simMarginBps > 0 && simMarginBps < 10000 ? simMarginBps : undefined,
        desiredProfitPaise: simProfitPaise,
      }),
    enabled: open && Boolean(query.data) && !simValidationError && rawSimQtyMilli > 0,
  });

  const d = query.data;
  const chartData = (d?.components ?? []).map((c) => ({
    name: c.materialName.length > 14 ? `${c.materialName.slice(0, 14)}…` : c.materialName,
    Cost: c.estimatedCostPerUnitPaise / 100,
  }));

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={`Cost Analysis & Profit Simulator — ${itemName}`}
      maxWidthClass="max-w-5xl"
    >
      {query.isLoading ? (
        <div className="py-12 flex items-center justify-center gap-2 text-muted text-sm">
          <Loader2 className="w-4 h-4 animate-spin" /> Loading cost analysis...
        </div>
      ) : query.isError || !d ? (
        <div className="p-6 rounded-xl bg-rose-500/10 border border-rose-500/30 text-sm text-rose-300 flex items-center justify-between gap-3">
          <span>Failed to load product cost analysis. Please verify filters and retry.</span>
          <button
            type="button"
            onClick={() => void query.refetch()}
            className="px-3 py-1.5 rounded-lg bg-rose-500/20 hover:bg-rose-500/30 text-xs font-semibold"
          >
            Retry
          </button>
        </div>
      ) : (
        <div className="space-y-4">
          {/* Date Filter & Valuation Badge */}
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-2 text-xs">
              <span className="px-2.5 py-1 rounded-full bg-brand/15 text-brand font-semibold">
                {d.valuationMethod} Costing
              </span>
              {d.hasBom && d.bomName && (
                <span className="px-2.5 py-1 rounded-full bg-surface-hover text-foreground font-medium">
                  Recipe: {d.bomName}
                </span>
              )}
              <span className="text-muted">
                Stock: {formatMilli(d.currentStockMilli)} {d.unit}
              </span>
            </div>
            <div className="flex items-center gap-2 text-xs">
              <input
                type="date"
                aria-label="Analysis start date"
                value={startDate}
                onChange={(e) => setStartDate(e.target.value)}
                className="px-2.5 py-1 rounded-lg bg-input border border-input-border"
              />
              <span className="text-muted">to</span>
              <input
                type="date"
                aria-label="Analysis end date"
                value={endDate}
                onChange={(e) => setEndDate(e.target.value)}
                className="px-2.5 py-1 rounded-lg bg-input border border-input-border"
              />
              {(startDate || endDate) && (
                <button
                  type="button"
                  onClick={() => {
                    setStartDate("");
                    setEndDate("");
                  }}
                  className="text-brand hover:underline"
                >
                  Clear
                </button>
              )}
            </div>
          </div>

          {/* Plain-English Cost Explanation */}
          <div className="p-3.5 rounded-xl bg-brand/10 border border-brand/30 flex items-start gap-2.5">
            {d.costChangePaise > 0 ? (
              <TrendingUp className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />
            ) : d.costChangePaise < 0 ? (
              <TrendingDown className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
            ) : (
              <Minus className="w-4 h-4 text-muted shrink-0 mt-0.5" />
            )}
            <div className="text-xs space-y-0.5">
              <div className="font-semibold text-foreground">{d.costChangeSummary}</div>
              <div className="text-muted">Comparison: {d.comparisonLabel}</div>
            </div>
          </div>

          {(d.hasMissingCosts || d.uncostedSalesLines > 0) && (
            <div className="p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-xs text-amber-300 flex items-start gap-2">
              <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5" />
              <div>
                {d.hasMissingCosts && (
                  <div>
                    Missing purchase/opening cost for: {d.missingCostComponents.join(", ")}. Estimates exclude uncosted items.
                  </div>
                )}
                {d.uncostedSalesLines > 0 && (
                  <div>
                    {d.uncostedSalesLines} historical sale line(s) lack recorded COGS; actual profit reflects costed lines only.
                  </div>
                )}
              </div>
            </div>
          )}

          {/* 4 KPI Summary Cards */}
          <div className="grid grid-cols-2 md:grid-cols-4 gap-3">
            <div className="p-3 rounded-xl bg-background border border-border">
              <div className="text-[11px] text-muted">Latest Estimated Cost</div>
              <div className="text-lg font-bold font-mono mt-0.5">
                {formatRupees(d.latestEstimatedCostPaise)}
              </div>
              <div className="text-[11px] text-muted">
                Mat {formatRupees(d.estimatedMaterialCostPaise)} + Lab/OH{" "}
                {formatRupees(d.estimatedLabourCostPaise + d.estimatedOverheadCostPaise)}
              </div>
            </div>
            <div className="p-3 rounded-xl bg-background border border-border">
              <div className="text-[11px] text-muted">Historical Avg Mfg Cost</div>
              <div className="text-lg font-bold font-mono mt-0.5">
                {d.weightedAvgHistoricalCostPaise != null
                  ? formatRupees(d.weightedAvgHistoricalCostPaise)
                  : "—"}
              </div>
              <div className="text-[11px] text-muted">
                Change:{" "}
                <span className={d.costChangePaise > 0 ? "text-rose-400" : "text-emerald-400"}>
                  {d.costChangePaise >= 0 ? "+" : ""}
                  {formatRupees(d.costChangePaise)} ({(d.costChangeBps / 100).toFixed(1)}%)
                </span>
              </div>
            </div>
            <div className="p-3 rounded-xl bg-background border border-border">
              <div className="text-[11px] text-muted">Actual Recorded Gross Profit</div>
              <div className="text-lg font-bold font-mono text-emerald-400 mt-0.5">
                {formatRupees(d.actualGrossProfitPaise)}
              </div>
              <div className="text-[11px] text-muted">
                Margin: {(d.actualGrossMarginBps / 100).toFixed(1)}% ({formatMilli(d.totalSoldQtyMilli)} sold)
              </div>
            </div>
            <div className="p-3 rounded-xl bg-background border border-border">
              <div className="text-[11px] text-muted">Est. Profit @ Default Price</div>
              <div className="text-lg font-bold font-mono mt-0.5">
                {d.defaultSellPricePaise > 0
                  ? `${formatRupees(d.estimatedUnitProfitPaise)} / ${d.unit}`
                  : "—"}
              </div>
              <div className="text-[11px] text-muted">
                {d.defaultSellPricePaise > 0
                  ? `Default Price: ${formatRupees(d.defaultSellPricePaise)} (${(d.estimatedMarginBps / 100).toFixed(1)}%)`
                  : "No default sell price set"}
              </div>
            </div>
          </div>

          {/* Sub-navigation tabs */}
          <div className="flex flex-wrap gap-1.5 border-b border-border pb-2">
            {(
              [
                ["breakdown", `Components (${d.components.length})`],
                ["drivers", `Cost Changes (${d.costDrivers.length})`],
                ["batches", `Batches (${d.batchHistory.length})`],
                ["purchases", `Material Prices (${d.materialPriceHistory.length})`],
                ["sales", `Selling History (${d.sellingHistory.length})`],
              ] as const
            ).map(([k, lbl]) => (
              <button
                key={k}
                type="button"
                onClick={() => setDetailTab(k)}
                className={`px-3 py-1 rounded-lg text-xs font-semibold ${
                  detailTab === k
                    ? "bg-brand text-white"
                    : "bg-surface-hover text-muted hover:text-foreground"
                }`}
              >
                {lbl}
              </button>
            ))}
          </div>

          {detailTab === "breakdown" && (
            <div className="grid grid-cols-1 lg:grid-cols-3 gap-4">
              <div className="lg:col-span-2 overflow-x-auto rounded-xl border border-border">
                <table className="w-full text-xs">
                  <thead className="bg-surface-hover text-muted">
                    <tr>
                      <th className="p-2.5 text-left">Material</th>
                      <th className="p-2.5 text-right">Qty/Unit (incl. scrap)</th>
                      <th className="p-2.5 text-right">Unit Cost</th>
                      <th className="p-2.5 text-right">Cost/Unit</th>
                      <th className="p-2.5 text-right">Share</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border">
                    {d.components.length === 0 ? (
                      <tr>
                        <td colSpan={5} className="p-4 text-center text-muted">
                          No BOM components linked. Using direct replacement cost.
                        </td>
                      </tr>
                    ) : (
                      d.components.map((c) => (
                        <tr key={c.materialItemId}>
                          <td className="p-2.5">
                            <div className="font-medium">{c.materialName}</div>
                            <div className="text-[10px] text-muted">
                              {c.costSource} {c.scrapPctBps > 0 ? `• Scrap ${(c.scrapPctBps / 100).toFixed(1)}%` : ""}
                            </div>
                          </td>
                          <td className="p-2.5 text-right font-mono">
                            {formatMilli(c.effectiveQtyPerUnitMilli)} {c.unit}
                          </td>
                          <td className="p-2.5 text-right font-mono">
                            {c.missingCost ? (
                              <span className="text-amber-400">Missing</span>
                            ) : (
                              formatRupees(c.currentUnitCostPaise)
                            )}
                          </td>
                          <td className="p-2.5 text-right font-mono font-semibold">
                            {formatRupees(c.estimatedCostPerUnitPaise)}
                          </td>
                          <td className="p-2.5 text-right font-mono">
                            {(c.shareBps / 100).toFixed(1)}%
                          </td>
                        </tr>
                      ))
                    )}
                  </tbody>
                </table>
              </div>
              <div className="p-3 rounded-xl bg-background border border-border h-56">
                <div className="text-xs font-semibold mb-2">Component Cost Share (₹)</div>
                {chartData.length > 0 ? (
                  <ResponsiveContainer width="100%" height="85%">
                    <BarChart data={chartData}>
                      <CartesianGrid strokeDasharray="3 3" stroke="currentColor" strokeOpacity={0.12} />
                      <XAxis dataKey="name" tick={{ fontSize: 10, fill: "#a1a1aa" }} />
                      <YAxis tick={{ fontSize: 10, fill: "#a1a1aa" }} />
                      <Tooltip
                        contentStyle={{ backgroundColor: "#111827", borderColor: "#374151", borderRadius: "0.75rem", color: "#f9fafb", fontSize: "12px" }}
                        formatter={(val) => [`₹${Number(val ?? 0).toFixed(2)}`, "Cost / unit"]}
                      />
                      <Bar dataKey="Cost" fill="#8b5cf6" radius={[4, 4, 0, 0]} />
                    </BarChart>
                  </ResponsiveContainer>
                ) : (
                  <div className="h-full flex items-center justify-center text-xs text-muted">
                    No BOM components to chart
                  </div>
                )}
              </div>
            </div>
          )}

          {detailTab === "drivers" && (
            <div className="overflow-x-auto rounded-xl border border-border">
              <table className="w-full text-xs">
                <thead className="bg-surface-hover text-muted">
                  <tr>
                    <th className="p-2.5 text-left">Driver</th>
                    <th className="p-2.5 text-right">Previous</th>
                    <th className="p-2.5 text-right">Current</th>
                    <th className="p-2.5 text-right">Total Impact</th>
                    <th className="p-2.5 text-left">Explanation</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border">
                  {d.costDrivers.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="p-4 text-center text-muted">
                        Need at least one completed production batch to compare cost drivers.
                      </td>
                    </tr>
                  ) : (
                    d.costDrivers.map((drv, i) => (
                      <tr key={i}>
                        <td className="p-2.5 font-medium">{drv.label}</td>
                        <td className="p-2.5 text-right font-mono">{formatRupees(drv.previousCostPaise)}</td>
                        <td className="p-2.5 text-right font-mono">{formatRupees(drv.currentCostPaise)}</td>
                        <td
                          className={`p-2.5 text-right font-mono font-semibold ${
                            drv.deltaPaise > 0 ? "text-rose-400" : "text-emerald-400"
                          }`}
                        >
                          {drv.deltaPaise >= 0 ? "+" : ""}
                          {formatRupees(drv.deltaPaise)}
                        </td>
                        <td className="p-2.5 text-muted">{drv.explanation}</td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          )}

          {detailTab === "batches" && (
            <div className="overflow-x-auto rounded-xl border border-border">
              <table className="w-full text-xs">
                <thead className="bg-surface-hover text-muted">
                  <tr>
                    <th className="p-2.5 text-left">Batch</th>
                    <th className="p-2.5 text-left">Date</th>
                    <th className="p-2.5 text-right">Good Qty</th>
                    <th className="p-2.5 text-right">Est. Unit Cost</th>
                    <th className="p-2.5 text-right">Actual Unit Cost</th>
                    <th className="p-2.5 text-right">Total Variance</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border">
                  {d.batchHistory.length === 0 ? (
                    <tr>
                      <td colSpan={6} className="p-4 text-center text-muted">
                        No completed production batches recorded yet.
                      </td>
                    </tr>
                  ) : (
                    d.batchHistory.map((b) => (
                      <tr key={b.batchId}>
                        <td className="p-2.5 font-mono font-semibold">{b.batchNo}</td>
                        <td className="p-2.5">{b.batchDate}</td>
                        <td className="p-2.5 text-right font-mono">{formatMilli(b.goodQtyMilli)}</td>
                        <td className="p-2.5 text-right font-mono">{formatRupees(b.unitEstimatedCostPaise)}</td>
                        <td className="p-2.5 text-right font-mono font-semibold">{formatRupees(b.unitActualCostPaise)}</td>
                        <td
                          className={`p-2.5 text-right font-mono ${
                            b.variancePaise > 0 ? "text-rose-400" : "text-emerald-400"
                          }`}
                        >
                          {b.variancePaise >= 0 ? "+" : ""}
                          {formatRupees(b.variancePaise)}
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          )}

          {detailTab === "purchases" && (
            <div className="overflow-x-auto rounded-xl border border-border max-h-56">
              <table className="w-full text-xs">
                <thead className="bg-surface-hover text-muted">
                  <tr>
                    <th className="p-2.5 text-left">Material</th>
                    <th className="p-2.5 text-left">Date</th>
                    <th className="p-2.5 text-right">Qty</th>
                    <th className="p-2.5 text-right">Unit Cost</th>
                    <th className="p-2.5 text-left">Source</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border">
                  {d.materialPriceHistory.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="p-4 text-center text-muted">No raw material purchases recorded in this period.</td>
                    </tr>
                  ) : (
                    d.materialPriceHistory.map((p, i) => (
                      <tr key={i}>
                        <td className="p-2.5 font-medium">{p.materialName}</td>
                        <td className="p-2.5">{p.txDate}</td>
                        <td className="p-2.5 text-right font-mono">{formatMilli(p.qtyMilli)} {p.unit}</td>
                        <td className="p-2.5 text-right font-mono font-semibold">{formatRupees(p.unitCostPaise)}</td>
                        <td className="p-2.5 text-muted">{p.reason}</td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          )}

          {detailTab === "sales" && (
            <div className="overflow-x-auto rounded-xl border border-border max-h-56">
              <table className="w-full text-xs">
                <thead className="bg-surface-hover text-muted">
                  <tr>
                    <th className="p-2.5 text-left">Date</th>
                    <th className="p-2.5 text-left">Customer</th>
                    <th className="p-2.5 text-right">Qty</th>
                    <th className="p-2.5 text-right">Sell Price</th>
                    <th className="p-2.5 text-right">Recorded Profit</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border">
                  {d.sellingHistory.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="p-4 text-center text-muted">No historical sales recorded for this product in this period.</td>
                    </tr>
                  ) : (
                    d.sellingHistory.map((s, i) => (
                      <tr key={`${s.txId}_${i}`}>
                        <td className="p-2.5">{s.txDate}</td>
                        <td className="p-2.5">{s.customerName}</td>
                        <td className="p-2.5 text-right font-mono">{formatMilli(s.qtyMilli)}</td>
                        <td className="p-2.5 text-right font-mono">{formatRupees(s.sellPricePaise)}</td>
                        <td className="p-2.5 text-right font-mono">
                          {s.grossProfitPaise != null ? formatRupees(s.grossProfitPaise) : "Uncosted"}
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          )}

          {/* Non-Destructive Profit Simulator */}
          <div className="p-4 rounded-xl bg-background border border-border space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-sm font-semibold">
                <Calculator className="w-4 h-4 text-brand" />
                Profit Simulator
              </div>
              <span className="text-[11px] px-2 py-0.5 rounded-full bg-surface-hover text-muted">
                Simulation Only — Never Modifies Prices or Accounts
              </span>
            </div>
            <div className="grid grid-cols-2 sm:grid-cols-5 gap-2.5 text-xs">
              <div>
                <label className="text-muted block mb-1">Est. Mfg Cost (₹)</label>
                <input
                  type="number"
                  min="0"
                  step="0.01"
                  value={simCost}
                  onChange={(e) => setSimCost(e.target.value)}
                  className="w-full px-2.5 py-1.5 rounded-lg bg-input border border-input-border font-mono"
                />
              </div>
              <div>
                <label className="text-muted block mb-1">Proposed Price (₹)</label>
                <input
                  type="number"
                  min="0"
                  step="0.01"
                  value={simPrice}
                  onChange={(e) => setSimPrice(e.target.value)}
                  className="w-full px-2.5 py-1.5 rounded-lg bg-input border border-input-border font-mono"
                />
              </div>
              <div>
                <label className="text-muted block mb-1">Expected Qty</label>
                <input
                  type="number"
                  min="0.001"
                  step="0.001"
                  value={simQty}
                  onChange={(e) => setSimQty(e.target.value)}
                  className="w-full px-2.5 py-1.5 rounded-lg bg-input border border-input-border font-mono"
                />
              </div>
              <div>
                <label className="text-muted block mb-1">Target Margin (%)</label>
                <input
                  type="number"
                  min="0"
                  max="99.9"
                  step="0.1"
                  value={simMarginPct}
                  onChange={(e) => setSimMarginPct(e.target.value)}
                  className="w-full px-2.5 py-1.5 rounded-lg bg-input border border-input-border font-mono"
                />
              </div>
              <div>
                <label className="text-muted block mb-1">Target Total Profit (₹)</label>
                <input
                  type="number"
                  min="0"
                  step="0.01"
                  placeholder="Optional"
                  value={simTargetProfit}
                  onChange={(e) => setSimTargetProfit(e.target.value)}
                  className="w-full px-2.5 py-1.5 rounded-lg bg-input border border-input-border font-mono"
                />
              </div>
            </div>
            {simValidationError ? (
              <div className="text-xs text-amber-400">{simValidationError}</div>
            ) : simQuery.isError ? (
              <div className="text-xs text-rose-400">Unable to run profit simulation with the provided values.</div>
            ) : simQuery.data && (
              <div className="grid grid-cols-2 sm:grid-cols-4 gap-3 pt-1 text-xs">
                <div>
                  <span className="text-muted">Unit Profit: </span>
                  <strong className="font-mono">{formatRupees(simQuery.data.unitProfitPaise)}</strong>
                </div>
                <div>
                  <span className="text-muted">Total Gross Profit: </span>
                  <strong className="font-mono text-emerald-400">
                    {formatRupees(simQuery.data.totalGrossProfitPaise)} ({(simQuery.data.grossMarginBps / 100).toFixed(1)}%)
                  </strong>
                </div>
                <div>
                  <span className="text-muted">Price for {simMarginPct}% Margin: </span>
                  <strong className="font-mono">
                    {simQuery.data.requiredSellPriceForMarginPaise != null
                      ? formatRupees(simQuery.data.requiredSellPriceForMarginPaise)
                      : "—"}
                  </strong>
                </div>
                <div>
                  <span className="text-muted">Price for Target Profit: </span>
                  <strong className="font-mono">
                    {simQuery.data.requiredSellPriceForProfitPaise != null
                      ? formatRupees(simQuery.data.requiredSellPriceForProfitPaise)
                      : "—"}
                  </strong>
                </div>
              </div>
            )}
          </div>
        </div>
      )}
    </Modal>
  );
}
