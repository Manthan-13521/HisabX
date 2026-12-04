import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  CheckSquare,
  ClipboardList,
  Copy,
  Download,
  FileText,
  Loader2,
  Plus,
  Printer,
  RefreshCw,
  Trash2,
} from "lucide-react";
import toast from "react-hot-toast";
import { InventorySearchSelect } from "./InventorySearchSelect";
import { SupplierSearchSelect } from "./SupplierSearchSelect";
import {
  downloadExportResult,
  formatMilli,
  formatRupees,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  parseQtyMilli,
  rupeesToPaise,
  todayIST,
  type InventoryItemRecord,
} from "../lib/ipc";

export function PurchasePlannerPanel() {
  const qc = useQueryClient();
  const [subTab, setSubTab] = useState<"suggestions" | "incoming" | "drafts">("suggestions");
  const [search, setSearch] = useState("");
  const [urgencyFilter, setUrgencyFilter] = useState("ALL");
  const [shortageOnly, setShortageOnly] = useState(false);
  const [includeMinStock, setIncludeMinStock] = useState(true);
  const [simProdId, setSimProdId] = useState("");
  const [simQtyStr, setSimQtyStr] = useState("");
  const [selectedIds, setSelectedIds] = useState<Record<string, boolean>>({});
  const [draftIdemKey, setDraftIdemKey] = useState(() => generateIdempotencyKey());

  // Incoming supply form
  const [incItem, setIncItem] = useState<InventoryItemRecord | null>(null);
  const [incSupplierId, setIncSupplierId] = useState("");
  const [incQty, setIncQty] = useState("");
  const [incPrice, setIncPrice] = useState("");
  const [incDate, setIncDate] = useState(todayIST());
  const [incRef, setIncRef] = useState("");
  const [incLeadDays, setIncLeadDays] = useState("");
  const [incIdemKey, setIncIdemKey] = useState(() => generateIdempotencyKey());
  const [exportingType, setExportingType] = useState<"xlsx" | "pdf" | null>(null);

  const planInput = {
    includeMinStock,
    additionalProduction:
      simProdId && parseQtyMilli(simQtyStr) > 0
        ? [{ finishedItemId: simProdId, qtyMilli: parseQtyMilli(simQtyStr) }]
        : [],
  };

  const planQuery = useQuery({
    queryKey: ["purchase-plan", includeMinStock, simProdId, simQtyStr],
    queryFn: () => ipc.generatePurchaseAndProductionPlan(planInput),
  });

  const stalenessQuery = useQuery({
    queryKey: ["plan-staleness", planQuery.data?.stateFingerprint],
    queryFn: () => ipc.checkPlanStaleness(planQuery.data!.stateFingerprint),
    enabled: Boolean(planQuery.data?.stateFingerprint),
    refetchInterval: 30_000,
  });

  const incomingQuery = useQuery({
    queryKey: ["incoming-supplies"],
    queryFn: () => ipc.listIncomingSupplies(false),
  });

  const draftsQuery = useQuery({
    queryKey: ["purchase-drafts"],
    queryFn: () => ipc.listPurchaseDrafts(),
  });

  const saveDraftMut = useMutation({
    mutationFn: () => {
      const plan = planQuery.data;
      if (!plan) throw new Error("Generate plan first.");
      const chosen = filteredSuggestions.filter(
        (s) => s.suggestedPurchaseQtyMilli > 0 && (selectedIds[s.itemId] ?? true),
      );
      if (chosen.length === 0) throw new Error("Select at least one filtered material needing purchase.");
      return ipc.createPurchaseDraftFromPlan({
        planFingerprint: plan.stateFingerprint,
        notes: "Created from Purchase Planner for owner review",
        idempotencyKey: draftIdemKey,
        items: chosen.map((c) => ({
          itemId: c.itemId,
          suggestedQtyMilli: c.suggestedPurchaseQtyMilli,
          estimatedUnitCostPaise: c.latestPurchasePricePaise,
          reason: c.reason,
          requiredDate: c.requiredDate || undefined,
        })),
      });
    },
    onSuccess: (d) => {
      toast.success(`Purchase Draft ${d.draftNo} saved for review (no stock or accounting changes made).`);
      setDraftIdemKey(generateIdempotencyKey());
      void qc.invalidateQueries({ queryKey: ["purchase-drafts"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const addIncomingMut = useMutation({
    mutationFn: () => {
      if (!incItem) throw new Error("Select a material.");
      const orderedQtyMilli = parseQtyMilli(incQty);
      if (orderedQtyMilli <= 0) throw new Error("Ordered quantity must be positive.");
      return ipc.createIncomingSupply({
        itemId: incItem.id,
        supplierId: incSupplierId || undefined,
        orderedQtyMilli,
        expectedUnitCostPaise: incPrice.trim() ? rupeesToPaise(incPrice) : 0,
        expectedDate: incDate || undefined,
        leadTimeDays: incLeadDays.trim() ? Math.max(0, parseInt(incLeadDays, 10) || 0) : undefined,
        referenceNo: incRef.trim() || undefined,
        idempotencyKey: incIdemKey,
      });
    },
    onSuccess: () => {
      toast.success("Confirmed incoming supply recorded.");
      setIncItem(null);
      setIncQty("");
      setIncPrice("");
      setIncRef("");
      setIncLeadDays("");
      setIncIdemKey(generateIdempotencyKey());
      void qc.invalidateQueries({ queryKey: ["incoming-supplies"] });
      void qc.invalidateQueries({ queryKey: ["purchase-plan"] });
      void qc.invalidateQueries({ queryKey: ["manufacturing-requirements"] });
      void qc.invalidateQueries({ queryKey: ["plan-staleness"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const cancelIncomingMut = useMutation({
    mutationFn: (id: string) => ipc.updateIncomingSupplyStatus(id, "CANCELLED"),
    onSuccess: () => {
      toast.success("Incoming supply cancelled.");
      void qc.invalidateQueries({ queryKey: ["incoming-supplies"] });
      void qc.invalidateQueries({ queryKey: ["purchase-plan"] });
      void qc.invalidateQueries({ queryKey: ["manufacturing-requirements"] });
      void qc.invalidateQueries({ queryKey: ["plan-staleness"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const receiveIncomingMut = useMutation({
    mutationFn: (id: string) => ipc.updateIncomingSupplyStatus(id, "RECEIVED"),
    onSuccess: () => {
      toast.success("Incoming supply marked as received.");
      void qc.invalidateQueries({ queryKey: ["incoming-supplies"] });
      void qc.invalidateQueries({ queryKey: ["purchase-plan"] });
      void qc.invalidateQueries({ queryKey: ["manufacturing-requirements"] });
      void qc.invalidateQueries({ queryKey: ["plan-staleness"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const cancelDraftMut = useMutation({
    mutationFn: (id: string) => ipc.cancelPurchaseDraft(id),
    onSuccess: () => {
      toast.success("Purchase draft cancelled.");
      void qc.invalidateQueries({ queryKey: ["purchase-drafts"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const plan = planQuery.data;
  const filteredSuggestions = (plan?.purchaseSuggestions ?? []).filter((s) => {
    if (shortageOnly && s.suggestedPurchaseQtyMilli <= 0 && s.shortageQtyMilli <= 0) return false;
    if (urgencyFilter !== "ALL" && s.urgency !== urgencyFilter) return false;
    if (
      search.trim() &&
      !s.itemName.toLowerCase().includes(search.toLowerCase()) &&
      !s.sku.toLowerCase().includes(search.toLowerCase())
    ) {
      return false;
    }
    return true;
  });

  const copyList = async () => {
    const lines = filteredSuggestions
      .filter((s) => s.suggestedPurchaseQtyMilli > 0)
      .map(
        (s) =>
          `${s.itemName}: Buy ${formatMilli(s.suggestedPurchaseQtyMilli)} ${s.unit} (Est. ${formatRupees(s.estimatedPurchaseCostPaise)}) — ${s.reason}`,
      );
    if (lines.length === 0) {
      toast.error("No suggested purchases to copy.");
      return;
    }
    try {
      await navigator.clipboard.writeText(lines.join("\n"));
      toast.success("Purchase list copied to clipboard.");
    } catch {
      toast.error("Clipboard access failed. Use Excel or PDF export instead.");
    }
  };

  const handleExportPlan = async (fmt: "xlsx" | "pdf") => {
    setExportingType(fmt);
    try {
      const res =
        fmt === "xlsx"
          ? await ipc.exportPurchasePlanXlsx(planInput)
          : await ipc.exportPurchasePlanPdf(planInput);
      downloadExportResult(res);
      toast.success(`Exported ${res.filename}`);
    } catch (e) {
      toast.error(parseIpcError(e));
    } finally {
      setExportingType(null);
    }
  };

  return (
    <div className="space-y-4">
      <div className="no-print flex flex-wrap items-center justify-between gap-3">
        <div className="flex gap-2">
          {(
            [
              ["suggestions", "Purchase Suggestions"],
              ["incoming", `Incoming Supplies (${incomingQuery.data?.length ?? 0})`],
              ["drafts", `Saved Drafts (${draftsQuery.data?.filter((d) => d.status === "DRAFT").length ?? 0})`],
            ] as const
          ).map(([k, lbl]) => (
            <button
              key={k}
              type="button"
              onClick={() => setSubTab(k)}
              className={`px-3 py-1.5 rounded-xl text-xs font-semibold border ${
                subTab === k
                  ? "bg-brand text-white border-brand"
                  : "bg-surface border-border text-muted hover:text-foreground"
              }`}
            >
              {lbl}
            </button>
          ))}
        </div>
        {subTab === "suggestions" && (
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => void planQuery.refetch()}
              disabled={planQuery.isFetching}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl border border-border text-xs hover:bg-surface-hover disabled:opacity-50"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${planQuery.isFetching ? "animate-spin" : ""}`} /> Refresh Plan
            </button>
            <button
              type="button"
              onClick={() => void copyList()}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl border border-border text-xs hover:bg-surface-hover"
            >
              <Copy className="w-3.5 h-3.5" /> Copy
            </button>
            <button
              type="button"
              onClick={() => window.print()}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl border border-border text-xs hover:bg-surface-hover"
            >
              <Printer className="w-3.5 h-3.5" /> Print
            </button>
            <button
              type="button"
              disabled={exportingType !== null}
              onClick={() => void handleExportPlan("xlsx")}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl border border-border text-xs hover:bg-surface-hover disabled:opacity-50"
            >
              <Download className="w-3.5 h-3.5" /> {exportingType === "xlsx" ? "Exporting..." : "Excel"}
            </button>
            <button
              type="button"
              disabled={exportingType !== null}
              onClick={() => void handleExportPlan("pdf")}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl border border-border text-xs hover:bg-surface-hover disabled:opacity-50"
            >
              <FileText className="w-3.5 h-3.5" /> {exportingType === "pdf" ? "Exporting..." : "PDF"}
            </button>
          </div>
        )}
      </div>

      {stalenessQuery.data?.isStale && (
        <div className="p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-xs text-amber-300 flex items-center justify-between gap-2">
          <span className="flex items-center gap-2">
            <AlertTriangle className="w-4 h-4 shrink-0" />
            Stock, orders, recipes, or incoming supplies changed since this plan was generated.
          </span>
          <button
            type="button"
            onClick={() => void planQuery.refetch()}
            className="px-2.5 py-1 rounded-lg bg-amber-500/20 font-semibold"
          >
            Revalidate Plan
          </button>
        </div>
      )}

      {subTab === "suggestions" && (
        <>
          {planQuery.isError && (
            <div className="p-4 rounded-2xl bg-rose-500/10 border border-rose-500/30 text-xs text-rose-300 flex items-center justify-between gap-2">
              <span>Failed to calculate purchase plan: {parseIpcError(planQuery.error)}</span>
              <button type="button" onClick={() => void planQuery.refetch()} className="px-2.5 py-1 rounded-lg bg-rose-500/20 font-semibold">
                Retry
              </button>
            </div>
          )}
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div className="p-3.5 rounded-2xl bg-surface border border-border">
              <div className="text-xs text-muted">Pending Customer Orders</div>
              <div className="text-xl font-bold mt-0.5">{plan?.totalPendingOrdersCount ?? 0}</div>
            </div>
            <div className="p-3.5 rounded-2xl bg-surface border border-border">
              <div className="text-xs text-muted">Estimated Purchase Budget</div>
              <div className="text-xl font-bold font-mono text-brand mt-0.5">
                {formatRupees(plan?.totalEstimatedPurchaseBudgetPaise ?? 0)}
              </div>
            </div>
            <div className="p-3.5 rounded-2xl bg-surface border border-border">
              <div className="text-xs text-muted">Materials Needing Purchase</div>
              <div className="text-xl font-bold mt-0.5">
                {filteredSuggestions.filter((s) => s.suggestedPurchaseQtyMilli > 0).length}
                {(plan?.missingCostItemsCount ?? 0) > 0 && (
                  <span className="text-xs text-amber-400 font-normal ml-2">
                    ({plan?.missingCostItemsCount} missing price)
                  </span>
                )}
              </div>
            </div>
          </div>

          {/* Filters & What-If Additional Production */}
          <div className="p-3.5 rounded-2xl bg-surface border border-border flex flex-wrap items-center gap-3 text-xs">
            <input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Filter material or SKU..."
              className="px-3 py-1.5 rounded-xl bg-input border border-input-border w-48"
            />
            <select
              value={urgencyFilter}
              onChange={(e) => setUrgencyFilter(e.target.value)}
              className="px-3 py-1.5 rounded-xl bg-input border border-input-border"
            >
              <option value="ALL">All Urgencies</option>
              <option value="CRITICAL">Critical</option>
              <option value="HIGH">High</option>
              <option value="NORMAL">Normal</option>
            </select>
            <label className="inline-flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={shortageOnly}
                onChange={(e) => setShortageOnly(e.target.checked)}
              />
              Shortages only
            </label>
            <label className="inline-flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={includeMinStock}
                onChange={(e) => setIncludeMinStock(e.target.checked)}
              />
              Include min stock buffer
            </label>
            <div className="flex items-center gap-2 ml-auto">
              <span className="text-muted">Simulate Extra Production:</span>
              <div className="w-48">
                <InventorySearchSelect
                  value={simProdId}
                  onSelect={(it) => setSimProdId(it?.id ?? "")}
                  placeholder="Optional product..."
                />
              </div>
              <input
                type="number"
                min="0"
                step="1"
                placeholder="Qty"
                value={simQtyStr}
                onChange={(e) => setSimQtyStr(e.target.value)}
                className="w-20 px-2.5 py-1.5 rounded-xl bg-input border border-input-border font-mono"
              />
            </div>
          </div>

          <div className="rounded-2xl bg-surface border border-border overflow-x-auto">
            <table className="w-full text-xs text-left">
              <thead className="bg-surface-hover/60 text-muted uppercase">
                <tr>
                  <th className="p-3 w-8">Sel</th>
                  <th className="p-3">Material</th>
                  <th className="p-3 text-right">Required</th>
                  <th className="p-3 text-right">Available</th>
                  <th className="p-3 text-right">Incoming</th>
                  <th className="p-3 text-right">Suggested Buy</th>
                  <th className="p-3 text-right">Est. Cost</th>
                  <th className="p-3">Urgency</th>
                  <th className="p-3">Reason & Date</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {planQuery.isLoading ? (
                  <tr>
                    <td colSpan={9} className="p-8 text-center text-muted">
                      <span className="inline-flex items-center gap-2"><Loader2 className="w-4 h-4 animate-spin" /> Calculating purchase plan...</span>
                    </td>
                  </tr>
                ) : filteredSuggestions.length === 0 ? (
                  <tr>
                    <td colSpan={9} className="p-8 text-center text-muted">
                      {planQuery.isError
                        ? "Unable to display suggestions until the plan reloads."
                        : "All material requirements are covered by available stock and incoming supplies."}
                    </td>
                  </tr>
                ) : (
                  filteredSuggestions.map((s) => (
                    <tr key={s.itemId} className="hover:bg-surface-hover/30">
                      <td className="p-3">
                        <input
                          type="checkbox"
                          checked={selectedIds[s.itemId] ?? s.suggestedPurchaseQtyMilli > 0}
                          disabled={s.suggestedPurchaseQtyMilli <= 0}
                          onChange={(e) =>
                            setSelectedIds((prev) => ({ ...prev, [s.itemId]: e.target.checked }))
                          }
                        />
                      </td>
                      <td className="p-3">
                        <div className="font-semibold">{s.itemName}</div>
                        <div className="text-[11px] text-muted">{s.sku}</div>
                      </td>
                      <td className="p-3 text-right font-mono">
                        {formatMilli(s.requiredQtyMilli)} {s.unit}
                      </td>
                      <td className="p-3 text-right font-mono">
                        {formatMilli(s.availableStockMilli)} {s.unit}
                      </td>
                      <td className="p-3 text-right font-mono">
                        {formatMilli(s.incomingQtyMilli)} {s.unit}
                      </td>
                      <td className="p-3 text-right font-mono font-bold text-brand">
                        {formatMilli(s.suggestedPurchaseQtyMilli)} {s.unit}
                      </td>
                      <td className="p-3 text-right font-mono">
                        {s.missingCost ? (
                          <span className="text-amber-400">No Price</span>
                        ) : (
                          formatRupees(s.estimatedPurchaseCostPaise)
                        )}
                      </td>
                      <td className="p-3">
                        <span
                          className={`px-2 py-0.5 rounded-full font-semibold ${
                            s.urgency === "CRITICAL"
                              ? "bg-rose-500/15 text-rose-400"
                              : s.urgency === "HIGH"
                                ? "bg-amber-500/15 text-amber-400"
                                : "bg-emerald-500/15 text-emerald-400"
                          }`}
                        >
                          {s.urgency}
                        </span>
                      </td>
                      <td className="p-3 max-w-xs">
                        <div className="text-muted truncate" title={s.reason}>
                          {s.reason}
                        </div>
                        {s.requiredDate && (
                          <div className="text-[10px] text-amber-300">Need by {s.requiredDate}</div>
                        )}
                      </td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3">
            <span className="text-xs text-muted">
              Suggestions and saved drafts never modify stock or supplier balances until a confirmed Purchase is recorded.
            </span>
            <button
              type="button"
              disabled={saveDraftMut.isPending}
              onClick={() => saveDraftMut.mutate()}
              className="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl bg-brand text-white text-xs font-semibold disabled:opacity-50"
            >
              <CheckSquare className="w-3.5 h-3.5" />
              {saveDraftMut.isPending ? "Saving Draft..." : "Save Selected as Purchase Draft"}
            </button>
          </div>
        </>
      )}

      {subTab === "incoming" && (
        <div className="space-y-4">
          <form
            onSubmit={(e: FormEvent) => {
              e.preventDefault();
              addIncomingMut.mutate();
            }}
            className="p-4 rounded-2xl bg-surface border border-border grid grid-cols-1 sm:grid-cols-4 gap-2.5 items-end text-xs"
          >
            <div className="sm:col-span-2">
              <label className="text-muted block mb-1">Material *</label>
              <InventorySearchSelect
                value={incItem?.id ?? ""}
                onSelect={setIncItem}
                placeholder="Select material..."
                required
              />
            </div>
            <div>
              <label className="text-muted block mb-1">Supplier (Optional)</label>
              <SupplierSearchSelect value={incSupplierId} onSelect={(s) => setIncSupplierId(s?.id || "")} />
            </div>
            <div>
              <label className="text-muted block mb-1">PO / Reference #</label>
              <input
                type="text"
                placeholder="PO-101"
                value={incRef}
                onChange={(e) => setIncRef(e.target.value)}
                className="w-full px-2.5 py-1.5 rounded-xl bg-input border border-input-border"
              />
            </div>
            <div>
              <label className="text-muted block mb-1">Confirmed Qty *</label>
              <input
                type="number"
                step="0.001"
                min="0.001"
                required
                value={incQty}
                onChange={(e) => setIncQty(e.target.value)}
                className="w-full px-2.5 py-1.5 rounded-xl bg-input border border-input-border font-mono"
              />
            </div>
            <div>
              <label className="text-muted block mb-1">Expected Price (₹/unit)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                placeholder="0.00"
                value={incPrice}
                onChange={(e) => setIncPrice(e.target.value)}
                className="w-full px-2.5 py-1.5 rounded-xl bg-input border border-input-border font-mono"
              />
            </div>
            <div>
              <label className="text-muted block mb-1">Expected Date</label>
              <input
                type="date"
                value={incDate}
                onChange={(e) => setIncDate(e.target.value)}
                className="w-full px-2.5 py-1.5 rounded-xl bg-input border border-input-border"
              />
            </div>
            <div className="flex items-end gap-2">
              <div className="w-20">
                <label className="text-muted block mb-1">Lead Days</label>
                <input
                  type="number"
                  min="0"
                  step="1"
                  placeholder="0"
                  value={incLeadDays}
                  onChange={(e) => setIncLeadDays(e.target.value)}
                  className="w-full px-2 py-1.5 rounded-xl bg-input border border-input-border font-mono"
                />
              </div>
              <button
                type="submit"
                disabled={addIncomingMut.isPending}
                className="flex-1 inline-flex items-center justify-center gap-1 px-3 py-2 rounded-xl bg-brand text-white font-semibold disabled:opacity-50"
              >
                <Plus className="w-3.5 h-3.5" /> Add Incoming
              </button>
            </div>
          </form>

          {incomingQuery.isError && (
            <div className="p-3 rounded-xl bg-rose-500/10 border border-rose-500/30 text-xs text-rose-300">
              Failed to load incoming supplies: {parseIpcError(incomingQuery.error)}
            </div>
          )}

          <div className="rounded-2xl bg-surface border border-border overflow-hidden">
            <table className="w-full text-xs text-left">
              <thead className="bg-surface-hover/60 text-muted uppercase">
                <tr>
                  <th className="p-3">Material</th>
                  <th className="p-3">Ref #</th>
                  <th className="p-3">Supplier</th>
                  <th className="p-3 text-right">Remaining Qty</th>
                  <th className="p-3 text-right">Est. Rate</th>
                  <th className="p-3">Expected Date</th>
                  <th className="p-3">Status</th>
                  <th className="p-3 text-right">Actions</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {incomingQuery.isLoading ? (
                  <tr>
                    <td colSpan={8} className="p-6 text-center text-muted">Loading incoming supplies...</td>
                  </tr>
                ) : (incomingQuery.data ?? []).length === 0 ? (
                  <tr>
                    <td colSpan={8} className="p-6 text-center text-muted">No incoming supplies recorded yet.</td>
                  </tr>
                ) : (
                  (incomingQuery.data ?? []).map((inc) => (
                    <tr key={inc.id}>
                      <td className="p-3 font-medium">{inc.itemName}</td>
                      <td className="p-3 font-mono text-muted">{inc.referenceNo || "—"}</td>
                      <td className="p-3 text-muted">{inc.supplierName || "—"}</td>
                      <td className="p-3 text-right font-mono">
                        {formatMilli(inc.remainingQtyMilli)} {inc.unit}
                      </td>
                      <td className="p-3 text-right font-mono">
                        {inc.expectedUnitCostPaise > 0 ? formatRupees(inc.expectedUnitCostPaise) : "—"}
                      </td>
                      <td className="p-3">{inc.expectedDate || "—"}</td>
                      <td className="p-3">
                        <span className="px-2 py-0.5 rounded-full bg-surface-hover text-[11px]">{inc.status}</span>
                      </td>
                      <td className="p-3 text-right space-x-3">
                        {(inc.status === "CONFIRMED" || inc.status === "PARTIALLY_RECEIVED") && (
                          <>
                            <button
                              type="button"
                              disabled={receiveIncomingMut.isPending || cancelIncomingMut.isPending}
                              onClick={() => receiveIncomingMut.mutate(inc.id)}
                              className="text-emerald-400 hover:underline disabled:opacity-50"
                            >
                              Mark Received
                            </button>
                            <button
                              type="button"
                              disabled={cancelIncomingMut.isPending || receiveIncomingMut.isPending}
                              onClick={() => cancelIncomingMut.mutate(inc.id)}
                              className="text-rose-400 hover:underline disabled:opacity-50"
                            >
                              Cancel
                            </button>
                          </>
                        )}
                      </td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {subTab === "drafts" && (
        <div className="space-y-3">
          {draftsQuery.isLoading ? (
            <div className="p-8 rounded-2xl bg-surface border border-border text-center text-xs text-muted">
              Loading saved Purchase Drafts...
            </div>
          ) : draftsQuery.isError ? (
            <div className="p-4 rounded-2xl bg-rose-500/10 border border-rose-500/30 text-xs text-rose-300">
              Failed to load Purchase Drafts: {parseIpcError(draftsQuery.error)}
            </div>
          ) : (draftsQuery.data ?? []).length === 0 ? (
            <div className="p-8 rounded-2xl bg-surface border border-border text-center text-xs text-muted">
              No saved Purchase Drafts yet.
            </div>
          ) : (
            (draftsQuery.data ?? []).map((dr) => (
              <div key={dr.id} className="p-4 rounded-2xl bg-surface border border-border space-y-2 text-xs">
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-2">
                    <ClipboardList className="w-4 h-4 text-brand" />
                    <span className="font-mono font-bold">{dr.draftNo}</span>
                    <span className="px-2 py-0.5 rounded-full bg-surface-hover">{dr.status}</span>
                  </div>
                  <div className="flex items-center gap-3">
                    <span className="font-mono font-semibold">{formatRupees(dr.totalEstimatedPaise)}</span>
                    {dr.status === "DRAFT" && (
                      <button
                        type="button"
                        disabled={cancelDraftMut.isPending}
                        onClick={() => cancelDraftMut.mutate(dr.id)}
                        className="text-rose-400 hover:underline inline-flex items-center gap-1 disabled:opacity-50"
                      >
                        <Trash2 className="w-3.5 h-3.5" /> Cancel
                      </button>
                    )}
                  </div>
                </div>
                <div className="text-muted">
                  {dr.items.map((it) => `${it.itemName} (${formatMilli(it.suggestedQtyMilli)})`).join(" • ")}
                </div>
              </div>
            ))
          )}
        </div>
      )}
    </div>
  );
}
