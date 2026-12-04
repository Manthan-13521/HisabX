import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Factory,
  Plus,
  Layers,
  CheckCircle2,
  AlertTriangle,
  RotateCcw,
  Trash2,
  Play,
  ClipboardList,
  Target,
} from "lucide-react";
import toast from "react-hot-toast";
import {
  formatMilli,
  formatRupees,
  generateIdempotencyKey,
  ipc,
  paiseToRupeesInput,
  parseIpcError,
  parseQtyMilli,
  rupeesToPaise,
  todayIST,
  type BomRecord,
  type InventoryItemRecord,
  type ProductionBatchRecord,
} from "../lib/ipc";
import { Modal } from "../components/Modal";
import { InventorySearchSelect } from "../components/InventorySearchSelect";

interface BomDraftLine {
  key: string;
  materialItemId: string;
  qtyStr: string;
  scrapPctStr: string;
}

function emptyBomLine(): BomDraftLine {
  return {
    key: `${Date.now()}_${Math.random()}`,
    materialItemId: "",
    qtyStr: "1",
    scrapPctStr: "0",
  };
}

export function ManufacturingPage() {
  const qc = useQueryClient();
  const [tab, setTab] = useState<"make" | "requirements" | "batches" | "boms">("make");
  const [banner, setBanner] = useState<{ kind: "ok" | "err"; msg: string } | null>(null);

  // Make Products quick workflow
  const [selectedBomId, setSelectedBomId] = useState("");
  const [plannedQtyStr, setPlannedQtyStr] = useState("10");
  const [batchDate, setBatchDate] = useState(todayIST());
  const [makeMode, setMakeMode] = useState<"PRODUCE_NOW" | "START_WIP">("PRODUCE_NOW");
  const [labourRupees, setLabourRupees] = useState("0");
  const [overheadRupees, setOverheadRupees] = useState("0");
  const [labourSource, setLabourSource] = useState<"ABSORBED_INTERNAL" | "CASH_PAID_DIRECT" | "ACCRUED_LABOUR">("ABSORBED_INTERNAL");
  const [makeNotes, setMakeNotes] = useState("");
  const [makeIdemKey, setMakeIdemKey] = useState(() => generateIdempotencyKey());

  // BOM Modal
  const [bomModalOpen, setBomModalOpen] = useState(false);
  const [editBom, setEditBom] = useState<BomRecord | null>(null);
  const [bomName, setBomName] = useState("");
  const [bomFinishedId, setBomFinishedId] = useState("");
  const [bomOutQtyStr, setBomOutQtyStr] = useState("1");
  const [bomStdLabour, setBomStdLabour] = useState("0");
  const [bomStdOverhead, setBomStdOverhead] = useState("0");
  const [bomNotes, setBomNotes] = useState("");
  const [bomLines, setBomLines] = useState<BomDraftLine[]>([emptyBomLine()]);

  // Complete WIP Modal
  const [completeTarget, setCompleteTarget] = useState<ProductionBatchRecord | null>(null);
  const [compGoodStr, setCompGoodStr] = useState("");
  const [compWasteStr, setCompWasteStr] = useState("0");
  const [compDamagedStr, setCompDamagedStr] = useState("0");
  const [compScrapRecovery, setCompScrapRecovery] = useState("0");
  const [compLabour, setCompLabour] = useState("0");
  const [compOverhead, setCompOverhead] = useState("0");
  const [compNotes, setCompNotes] = useState("");

  // Reverse Batch Modal
  const [reverseTarget, setReverseTarget] = useState<ProductionBatchRecord | null>(null);
  const [reverseReason, setReverseReason] = useState("");

  const bomsQuery = useQuery({
    queryKey: ["manufacturing-boms"],
    queryFn: () => ipc.listBoms(false),
  });
  const batchesQuery = useQuery({
    queryKey: ["manufacturing-batches"],
    queryFn: () => ipc.listProductionBatches(undefined, 100),
  });
  const reqPlanQuery = useQuery({
    queryKey: ["manufacturing-requirements"],
    queryFn: () => ipc.generatePurchaseAndProductionPlan({ includeMinStock: true }),
  });

  const saveDraftPlanMut = useMutation({
    mutationFn: (req: { bomId?: string | null; netProductionRequiredMilli: number }) => {
      if (!req.bomId) {
        throw new Error("A product recipe (BOM) is required to save a production plan draft.");
      }
      return ipc.createProductionPlanDraft({
        bomId: req.bomId,
        plannedQtyMilli: req.netProductionRequiredMilli,
        notes: "Created from Manufacturing Production Requirements",
        idempotencyKey: generateIdempotencyKey(),
      });
    },
    onSuccess: () => {
      toast.success("Production plan draft saved");
      invalidateAll();
      void qc.invalidateQueries({ queryKey: ["manufacturing-requirements"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const plannedMilli = parseQtyMilli(plannedQtyStr);
  const availQuery = useQuery({
    queryKey: ["bom-availability", selectedBomId, plannedMilli],
    queryFn: () => ipc.checkBomAvailability(selectedBomId, plannedMilli),
    enabled: Boolean(selectedBomId) && plannedMilli > 0,
  });

  const selectedBom = bomsQuery.data?.find((b) => b.id === selectedBomId) ?? null;

  const invalidateAll = () => {
    void qc.invalidateQueries({ queryKey: ["manufacturing-boms"] });
    void qc.invalidateQueries({ queryKey: ["manufacturing-batches"] });
    void qc.invalidateQueries({ queryKey: ["manufacturing-requirements"] });
    void qc.invalidateQueries({ queryKey: ["purchase-plan"] });
    void qc.invalidateQueries({ queryKey: ["plan-staleness"] });
    void qc.invalidateQueries({ queryKey: ["product-cost-analysis"] });
    void qc.invalidateQueries({ queryKey: ["bom-availability"] });
    void qc.invalidateQueries({ queryKey: ["inventory"] });
    void qc.invalidateQueries({ queryKey: ["inventory-selector"] });
    void qc.invalidateQueries({ queryKey: ["inventory-search-select"] });
    void qc.invalidateQueries({ queryKey: ["accounts-coa"] });
    void qc.invalidateQueries({ queryKey: ["accounts-pnl"] });
    void qc.invalidateQueries({ queryKey: ["accounts-bs"] });
    void qc.invalidateQueries({ queryKey: ["accounts-tb"] });
    void qc.invalidateQueries({ queryKey: ["accounts-daybook"] });
    void qc.invalidateQueries({ queryKey: ["accounts-gl"] });
    void qc.invalidateQueries({ queryKey: ["accounts-cf"] });
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    void qc.invalidateQueries({ queryKey: ["advanced-analytics"] });
    void qc.invalidateQueries({ queryKey: ["quick-health-pulse"] });
  };

  const selectBomForProduction = (bom: BomRecord | null, targetQtyMilli?: number) => {
    if (!bom) {
      setSelectedBomId("");
      return;
    }
    const qty = targetQtyMilli && targetQtyMilli > 0 ? targetQtyMilli : bom.outputQtyMilli;
    const baseOut = Math.max(1, bom.outputQtyMilli);
    const scaledLab = Math.round((bom.standardLabourPaise * qty) / baseOut);
    const scaledOh = Math.round((bom.standardOverheadPaise * qty) / baseOut);
    setSelectedBomId(bom.id);
    setPlannedQtyStr(formatMilli(qty));
    setLabourRupees(paiseToRupeesInput(scaledLab));
    setOverheadRupees(paiseToRupeesInput(scaledOh));
  };

  const produceMut = useMutation({
    mutationFn: async () => {
      if (!selectedBom || !availQuery.data) {
        throw new Error("Please select a product recipe first.");
      }
      const consumptions = availQuery.data.materials.map((m) => ({
        materialItemId: m.materialItemId,
        plannedQtyMilli: m.requiredQtyMilli,
        actualQtyMilli: m.requiredQtyMilli,
        wastageQtyMilli: 0,
      }));
      return ipc.createProductionBatch({
        bomId: selectedBom.id,
        finishedItemId: selectedBom.finishedItemId,
        batchDate,
        mode: makeMode,
        plannedQtyMilli: plannedMilli,
        goodQtyMilli: makeMode === "PRODUCE_NOW" ? plannedMilli : undefined,
        labourCostPaise: rupeesToPaise(labourRupees),
        overheadCostPaise: rupeesToPaise(overheadRupees),
        labourSource,
        consumptions,
        notes: makeNotes.trim() || undefined,
        idempotencyKey: makeIdemKey,
      });
    },
    onSuccess: (res) => {
      setBanner({
        kind: "ok",
        msg:
          res.status === "COMPLETED"
            ? `Batch ${res.batchNo} completed: +${formatMilli(res.goodQtyMilli)} ${res.finishedItemUnit} added to stock (unit cost ${formatRupees(res.unitFinishedCostPaise)}).`
            : `Batch ${res.batchNo} started in Work-in-Progress (${formatRupees(res.actualMaterialCostPaise)} materials issued).`,
      });
      setMakeNotes("");
      setMakeIdemKey(generateIdempotencyKey());
      invalidateAll();
      setTab("batches");
    },
    onError: (err) => setBanner({ kind: "err", msg: parseIpcError(err) }),
  });

  const saveBomMut = useMutation({
    mutationFn: async () => {
      const cleaned = bomLines
        .filter((l) => l.materialItemId && parseQtyMilli(l.qtyStr) > 0)
        .map((l) => ({
          materialItemId: l.materialItemId,
          qtyPerBatchMilli: parseQtyMilli(l.qtyStr),
          defaultScrapPctBps: Math.round((parseFloat(l.scrapPctStr) || 0) * 100),
        }));
      if (editBom) {
        return ipc.updateBom({
          id: editBom.id,
          name: bomName.trim(),
          outputQtyMilli: parseQtyMilli(bomOutQtyStr),
          standardLabourPaise: rupeesToPaise(bomStdLabour),
          standardOverheadPaise: rupeesToPaise(bomStdOverhead),
          notes: bomNotes.trim(),
          items: cleaned,
        });
      }
      return ipc.createBom({
        finishedItemId: bomFinishedId,
        name: bomName.trim(),
        outputQtyMilli: parseQtyMilli(bomOutQtyStr),
        standardLabourPaise: rupeesToPaise(bomStdLabour),
        standardOverheadPaise: rupeesToPaise(bomStdOverhead),
        notes: bomNotes.trim(),
        items: cleaned,
      });
    },
    onSuccess: (bom) => {
      setBomModalOpen(false);
      setBanner({ kind: "ok", msg: `Saved product recipe "${bom.name}".` });
      invalidateAll();
    },
    onError: (err) => setBanner({ kind: "err", msg: parseIpcError(err) }),
  });

  const completeMut = useMutation({
    mutationFn: async () => {
      if (!completeTarget) throw new Error("No batch selected.");
      return ipc.completeProductionBatch({
        batchId: completeTarget.id,
        goodQtyMilli: parseQtyMilli(compGoodStr),
        wastageQtyMilli: parseQtyMilli(compWasteStr),
        damagedQtyMilli: parseQtyMilli(compDamagedStr),
        scrapRecoveryPaise: rupeesToPaise(compScrapRecovery),
        labourCostPaise: rupeesToPaise(compLabour),
        overheadCostPaise: rupeesToPaise(compOverhead),
        notes: compNotes.trim() || undefined,
      });
    },
    onSuccess: (res) => {
      setCompleteTarget(null);
      setBanner({
        kind: "ok",
        msg: `Batch ${res.batchNo} finished: +${formatMilli(res.goodQtyMilli)} units added to sellable stock.`,
      });
      invalidateAll();
    },
    onError: (err) => setBanner({ kind: "err", msg: parseIpcError(err) }),
  });

  const reverseMut = useMutation({
    mutationFn: async () => {
      if (!reverseTarget) throw new Error("No batch selected.");
      return ipc.reverseProductionBatch(reverseTarget.id, reverseReason.trim() || "Correction");
    },
    onSuccess: (res) => {
      setReverseTarget(null);
      setReverseReason("");
      setBanner({
        kind: "ok",
        msg: `Batch ${res.batchNo} reversed — materials restored and finished output removed.`,
      });
      invalidateAll();
    },
    onError: (err) => setBanner({ kind: "err", msg: parseIpcError(err) }),
  });

  const batches = batchesQuery.data ?? [];
  const wipCount = batches.filter((b) => b.status === "IN_PROGRESS").length;
  const completedCount = batches.filter((b) => b.status === "COMPLETED").length;

  const openBomModal = (existing: BomRecord | null) => {
    setEditBom(existing);
    if (existing) {
      setBomName(existing.name);
      setBomFinishedId(existing.finishedItemId);
      setBomOutQtyStr(formatMilli(existing.outputQtyMilli));
      setBomStdLabour(paiseToRupeesInput(existing.standardLabourPaise));
      setBomStdOverhead(paiseToRupeesInput(existing.standardOverheadPaise));
      setBomNotes(existing.notes);
      setBomLines(
        existing.items.map((it) => ({
          key: it.id,
          materialItemId: it.materialItemId,
          qtyStr: formatMilli(it.qtyPerBatchMilli),
          scrapPctStr: String(it.defaultScrapPctBps / 100),
        })),
      );
    } else {
      setBomName("");
      setBomFinishedId("");
      setBomOutQtyStr("1");
      setBomStdLabour("0");
      setBomStdOverhead("0");
      setBomNotes("");
      setBomLines([emptyBomLine()]);
    }
    setBomModalOpen(true);
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight flex items-center gap-2">
            <Factory className="w-6 h-6 text-brand" />
            Manufacturing (Make Products)
          </h1>
          <p className="text-sm text-muted">
            Select a product recipe, check raw materials, and turn components into finished stock with exact cost.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => openBomModal(null)}
            className="flex items-center gap-2 px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold hover:bg-brand-hover"
          >
            <Plus className="w-4 h-4" />
            New Product Recipe
          </button>
        </div>
      </div>

      {banner && (
        <div
          className={`p-3.5 rounded-xl border text-sm flex items-center justify-between ${
            banner.kind === "ok"
              ? "bg-emerald-500/10 border-emerald-500/30 text-emerald-300"
              : "bg-rose-500/10 border-rose-500/30 text-rose-300"
          }`}
        >
          <span>{banner.msg}</span>
          <button type="button" onClick={() => setBanner(null)} className="text-xs underline ml-4">
            Dismiss
          </button>
        </div>
      )}

      {/* Summary Strip */}
      <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Active Product Recipes (BOM)</div>
          <div className="text-2xl font-bold mt-1">{bomsQuery.data?.length ?? 0}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">In-Progress Batches (WIP)</div>
          <div className="text-2xl font-bold mt-1 text-amber-400">{wipCount}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Completed Batches</div>
          <div className="text-2xl font-bold mt-1 text-emerald-400">{completedCount}</div>
        </div>
      </div>

      {/* Tabs */}
      <div className="flex items-center gap-2 border-b border-border pb-2">
        {[
          { id: "make", label: "Make Products", icon: Play },
          { id: "requirements", label: `Production Requirements (${reqPlanQuery.data?.productionRequirements.length ?? 0})`, icon: Target },
          { id: "batches", label: `Production History (${batches.length})`, icon: ClipboardList },
          { id: "boms", label: `Product Recipes (${bomsQuery.data?.length ?? 0})`, icon: Layers },
        ].map(({ id, label, icon: Icon }) => (
          <button
            key={id}
            type="button"
            onClick={() => setTab(id as "make" | "requirements" | "batches" | "boms")}
            className={`flex items-center gap-2 px-4 py-2 rounded-xl text-sm font-medium transition-colors ${
              tab === id ? "bg-brand text-white" : "text-muted hover:text-foreground hover:bg-surface-hover"
            }`}
          >
            <Icon className="w-4 h-4" />
            {label}
          </button>
        ))}
      </div>

      {tab === "requirements" && (
        <div className="p-5 rounded-2xl bg-surface border border-border space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h2 className="text-base font-semibold">Production Requirements (Orders & Minimum Stock)</h2>
              <p className="text-xs text-muted">
                Net units to manufacture after deducting available stock and existing planned/WIP production batches.
              </p>
            </div>
            <button
              type="button"
              onClick={() => void reqPlanQuery.refetch()}
              className="px-3 py-1.5 rounded-xl bg-surface-hover text-xs font-medium hover:text-foreground"
            >
              Refresh Plan
            </button>
          </div>
          {reqPlanQuery.isLoading ? (
            <p className="text-sm text-muted py-6 text-center">Loading production requirements...</p>
          ) : reqPlanQuery.isError ? (
            <div className="p-4 rounded-xl bg-rose-500/10 border border-rose-500/30 text-xs text-rose-300 flex items-center justify-between">
              <span>Failed to calculate production requirements: {parseIpcError(reqPlanQuery.error)}</span>
              <button type="button" onClick={() => void reqPlanQuery.refetch()} className="px-2.5 py-1 rounded-lg bg-rose-500/20 font-semibold">
                Retry
              </button>
            </div>
          ) : (reqPlanQuery.data?.productionRequirements.length ?? 0) === 0 ? (
            <p className="text-sm text-muted py-6 text-center">
              All pending orders and minimum stock targets are covered by current inventory and WIP batches.
            </p>
          ) : (
            <div className="overflow-x-auto">
              <table className="w-full text-xs text-left">
                <thead className="text-muted border-b border-border uppercase">
                  <tr>
                    <th className="py-2 pr-3">Product</th>
                    <th className="py-2 px-3 text-right">Pending Orders</th>
                    <th className="py-2 px-3 text-right">Available</th>
                    <th className="py-2 px-3 text-right">Min Stock</th>
                    <th className="py-2 px-3 text-right">In WIP / Draft</th>
                    <th className="py-2 px-3 text-right">Need to Make</th>
                    <th className="py-2 px-3">Feasibility</th>
                    <th className="py-2 pl-3 text-right">Actions</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border/60">
                  {reqPlanQuery.data!.productionRequirements.map((req) => (
                    <tr key={req.itemId} className="hover:bg-surface-hover/40">
                      <td className="py-2.5 pr-3 font-medium">
                        <div>{req.itemName}</div>
                        {req.notes && <div className="text-[11px] text-amber-400">{req.notes}</div>}
                      </td>
                      <td className="py-2.5 px-3 text-right font-mono">{formatMilli(req.pendingOrderQtyMilli)} {req.unit}</td>
                      <td className="py-2.5 px-3 text-right font-mono">{formatMilli(req.availableStockMilli)} {req.unit}</td>
                      <td className="py-2.5 px-3 text-right font-mono">{formatMilli(req.minStockMilli)} {req.unit}</td>
                      <td className="py-2.5 px-3 text-right font-mono">{formatMilli(req.plannedOrWipQtyMilli)} {req.unit}</td>
                      <td className="py-2.5 px-3 text-right font-mono font-semibold text-brand">
                        {formatMilli(req.netProductionRequiredMilli)} {req.unit}
                      </td>
                      <td className="py-2.5 px-3">
                        <span
                          className={`px-2 py-0.5 rounded-full text-[11px] font-medium ${
                            req.feasibilityStatus === "READY"
                              ? "bg-emerald-500/15 text-emerald-400"
                              : "bg-amber-500/15 text-amber-400"
                          }`}
                        >
                          {req.feasibilityStatus === "READY" ? "Ready to Make" : req.feasibilityStatus.replace(/_/g, " ")}
                        </span>
                      </td>
                      <td className="py-2.5 pl-3 text-right space-x-2 whitespace-nowrap">
                        {req.bomId && req.netProductionRequiredMilli > 0 && (
                          <button
                            type="button"
                            disabled={saveDraftPlanMut.isPending}
                            onClick={() => saveDraftPlanMut.mutate(req)}
                            className="px-2.5 py-1 rounded-lg bg-surface-hover hover:bg-brand/20 hover:text-brand font-medium disabled:opacity-50"
                          >
                            Save Draft Plan
                          </button>
                        )}
                        {req.bomId && (
                          <button
                            type="button"
                            onClick={() => {
                              const found = bomsQuery.data?.find((b) => b.id === req.bomId) ?? null;
                              const targetQty = req.netProductionRequiredMilli > 0 ? req.netProductionRequiredMilli : undefined;
                              if (found) selectBomForProduction(found, targetQty);
                              else {
                                setSelectedBomId(req.bomId!);
                                if (targetQty) setPlannedQtyStr(formatMilli(targetQty));
                              }
                              setTab("make");
                            }}
                            className="px-2.5 py-1 rounded-lg bg-brand text-white font-medium hover:opacity-90"
                          >
                            Start Make
                          </button>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}

      {tab === "make" && (
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-6">
          <div className="lg:col-span-5 p-5 rounded-2xl bg-surface border border-border space-y-4">
            <h2 className="text-base font-semibold">Step 1: Choose Product & Quantity</h2>
            {(bomsQuery.data?.length ?? 0) === 0 ? (
              <div className="p-4 rounded-xl bg-amber-500/10 border border-amber-500/20 text-xs text-amber-300 space-y-2">
                <p>No product recipes yet. Create a recipe first showing which raw materials make 1 unit of your finished product.</p>
                <button
                  type="button"
                  onClick={() => openBomModal(null)}
                  className="px-3 py-1.5 rounded-lg bg-brand text-white font-semibold"
                >
                  Create First Recipe
                </button>
              </div>
            ) : (
              <>
                <div>
                  <label className="text-xs text-muted block mb-1">Select Product Recipe</label>
                  <select
                    value={selectedBomId}
                    onChange={(e) => {
                      const found = bomsQuery.data?.find((b) => b.id === e.target.value) ?? null;
                      selectBomForProduction(found);
                    }}
                    className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                  >
                    <option value="">-- Choose product recipe --</option>
                    {bomsQuery.data?.map((b) => (
                      <option key={b.id} value={b.id}>
                        {b.finishedItemName} — {b.name} (makes {formatMilli(b.outputQtyMilli)} {b.finishedItemUnit})
                      </option>
                    ))}
                  </select>
                </div>

                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label className="text-xs text-muted block mb-1">Quantity to Make</label>
                    <input
                      type="number"
                      step="0.001"
                      min="0.001"
                      value={plannedQtyStr}
                      onChange={(e) => setPlannedQtyStr(e.target.value)}
                      className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                  </div>
                  <div>
                    <label className="text-xs text-muted block mb-1">Production Date</label>
                    <input
                      type="date"
                      value={batchDate}
                      onChange={(e) => setBatchDate(e.target.value)}
                      className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                  </div>
                </div>

                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label className="text-xs text-muted block mb-1">Labour Cost (₹)</label>
                    <input
                      type="number"
                      step="0.01"
                      min="0"
                      value={labourRupees}
                      onChange={(e) => setLabourRupees(e.target.value)}
                      className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                  </div>
                  <div>
                    <label className="text-xs text-muted block mb-1">Overhead / Power (₹)</label>
                    <input
                      type="number"
                      step="0.01"
                      min="0"
                      value={overheadRupees}
                      onChange={(e) => setOverheadRupees(e.target.value)}
                      className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                  </div>
                </div>

                <div>
                  <label className="text-xs text-muted block mb-1">How are wages paid?</label>
                  <select
                    value={labourSource}
                    onChange={(e) => setLabourSource(e.target.value as typeof labourSource)}
                    className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                  >
                    <option value="ABSORBED_INTERNAL">Regular staff paid in Workers page (no double counting)</option>
                    <option value="CASH_PAID_DIRECT">Paid extra cash specifically for this batch</option>
                    <option value="ACCRUED_LABOUR">Pay workers later (wages payable)</option>
                  </select>
                </div>

                <div>
                  <label className="text-xs text-muted block mb-1">Workflow Mode</label>
                  <div className="grid grid-cols-2 gap-2">
                    <button
                      type="button"
                      onClick={() => setMakeMode("PRODUCE_NOW")}
                      className={`px-3 py-2 rounded-xl border text-xs font-semibold ${
                        makeMode === "PRODUCE_NOW"
                          ? "border-brand bg-brand/15 text-brand"
                          : "border-border text-muted"
                      }`}
                    >
                      Finish Now (1-Step)
                    </button>
                    <button
                      type="button"
                      onClick={() => setMakeMode("START_WIP")}
                      className={`px-3 py-2 rounded-xl border text-xs font-semibold ${
                        makeMode === "START_WIP"
                          ? "border-amber-500 bg-amber-500/15 text-amber-300"
                          : "border-border text-muted"
                      }`}
                    >
                      Start Work-in-Progress
                    </button>
                  </div>
                </div>

                <div>
                  <label className="text-xs text-muted block mb-1">Notes</label>
                  <input
                    value={makeNotes}
                    onChange={(e) => setMakeNotes(e.target.value)}
                    placeholder="Optional batch remarks..."
                    className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                  />
                </div>
              </>
            )}
          </div>

          <div className="lg:col-span-7 p-5 rounded-2xl bg-surface border border-border space-y-4">
            <h2 className="text-base font-semibold">Step 2: Check Required Materials & Estimated Cost</h2>
            {!selectedBom || !availQuery.data ? (
              <div className="py-12 text-center text-sm text-muted">
                Choose a product recipe on the left to check available materials and cost per unit.
              </div>
            ) : (
              <>
                <div className="overflow-x-auto">
                  <table className="w-full text-sm">
                    <thead className="text-xs text-muted border-b border-border">
                      <tr>
                        <th className="py-2 text-left">Material</th>
                        <th className="py-2 text-right">Needed</th>
                        <th className="py-2 text-right">Available</th>
                        <th className="py-2 text-right">Est. Cost</th>
                        <th className="py-2 text-right">Status</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-border/50">
                      {availQuery.data.materials.map((m) => (
                        <tr key={m.materialItemId}>
                          <td className="py-2.5">
                            <div className="font-medium">{m.materialName}</div>
                            <div className="text-[11px] text-muted">{m.materialSku}</div>
                          </td>
                          <td className="py-2.5 text-right font-mono">
                            {formatMilli(m.requiredQtyMilli)} {m.materialUnit}
                          </td>
                          <td className="py-2.5 text-right font-mono">
                            {formatMilli(m.availableStockMilli)} {m.materialUnit}
                          </td>
                          <td className="py-2.5 text-right font-mono">
                            {formatRupees(m.estimatedCostPaise)}
                          </td>
                          <td className="py-2.5 text-right">
                            {m.shortageMilli > 0 ? (
                              <span className="inline-flex items-center gap-1 text-xs text-rose-400 font-semibold">
                                <AlertTriangle className="w-3.5 h-3.5" />
                                Short {formatMilli(m.shortageMilli)}
                              </span>
                            ) : (
                              <span className="inline-flex items-center gap-1 text-xs text-emerald-400 font-semibold">
                                <CheckCircle2 className="w-3.5 h-3.5" />
                                Ready
                              </span>
                            )}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>

                {(() => {
                  const matTotal = availQuery.data.estimatedMaterialCostPaise;
                  const totalEst = matTotal + rupeesToPaise(labourRupees) + rupeesToPaise(overheadRupees);
                  const unitEst =
                    plannedMilli > 0
                      ? Math.floor((totalEst * 1000 + Math.floor(plannedMilli / 2)) / plannedMilli)
                      : 0;
                  return (
                    <div className="p-4 rounded-xl bg-background border border-border flex flex-wrap items-center justify-between gap-4">
                      <div className="space-y-1 text-xs">
                        <div className="text-muted">
                          Materials: <span className="text-foreground font-mono">{formatRupees(matTotal)}</span> •
                          Labour + Overhead:{" "}
                          <span className="text-foreground font-mono">
                            {formatRupees(rupeesToPaise(labourRupees) + rupeesToPaise(overheadRupees))}
                          </span>
                        </div>
                        <div className="text-sm font-semibold">
                          Estimated Cost per {selectedBom.finishedItemUnit}:{" "}
                          <span className="text-brand font-mono">{formatRupees(unitEst)}</span>
                          {" • "}Total Batch Cost: <span className="font-mono">{formatRupees(totalEst)}</span>
                        </div>
                      </div>
                      <button
                        type="button"
                        disabled={produceMut.isPending || !availQuery.data.allMaterialsAvailable}
                        onClick={() => produceMut.mutate()}
                        className="px-5 py-2.5 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-white text-sm font-semibold"
                      >
                        {produceMut.isPending
                          ? "Processing..."
                          : makeMode === "PRODUCE_NOW"
                          ? "Confirm & Add Finished Stock"
                          : "Issue Materials & Start WIP"}
                      </button>
                    </div>
                  );
                })()}
              </>
            )}
          </div>
        </div>
      )}

      {tab === "batches" && (
        <div className="rounded-2xl bg-surface border border-border overflow-hidden">
          <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead className="text-xs text-muted bg-background/50 border-b border-border">
                <tr>
                  <th className="p-3 text-left">Batch #</th>
                  <th className="p-3 text-left">Date</th>
                  <th className="p-3 text-left">Finished Product</th>
                  <th className="p-3 text-right">Planned / Good</th>
                  <th className="p-3 text-right">Material Cost</th>
                  <th className="p-3 text-right">Unit Cost</th>
                  <th className="p-3 text-center">Status</th>
                  <th className="p-3 text-right">Actions</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border/50">
                {batches.length === 0 ? (
                  <tr>
                    <td colSpan={8} className="p-8 text-center text-muted">
                      No production batches recorded yet.
                    </td>
                  </tr>
                ) : (
                  batches.map((b) => (
                    <tr key={b.id} className={b.isReversed ? "opacity-55" : ""}>
                      <td className="p-3 font-mono text-xs">{b.batchNo}</td>
                      <td className="p-3">{b.batchDate}</td>
                      <td className="p-3 font-medium">{b.finishedItemName}</td>
                      <td className="p-3 text-right font-mono">
                        {formatMilli(b.plannedQtyMilli)} / {formatMilli(b.goodQtyMilli)} {b.finishedItemUnit}
                      </td>
                      <td className="p-3 text-right font-mono">{formatRupees(b.actualMaterialCostPaise)}</td>
                      <td className="p-3 text-right font-mono">
                        {b.unitFinishedCostPaise > 0 ? formatRupees(b.unitFinishedCostPaise) : "—"}
                      </td>
                      <td className="p-3 text-center">
                        <span
                          className={`text-[11px] px-2 py-0.5 rounded-full font-semibold ${
                            b.status === "COMPLETED"
                              ? "bg-emerald-500/15 text-emerald-300"
                              : b.status === "IN_PROGRESS"
                              ? "bg-amber-500/15 text-amber-300"
                              : b.status === "CANCELLED"
                              ? "bg-rose-500/15 text-rose-300"
                              : "bg-surface-hover text-muted"
                          }`}
                        >
                          {b.isReversed ? "REVERSED" : b.status}
                        </span>
                      </td>
                      <td className="p-3 text-right space-x-2">
                        {(b.status === "IN_PROGRESS" || b.status === "DRAFT") && !b.isReversed && (
                          <button
                            type="button"
                            onClick={() => {
                              setCompleteTarget(b);
                              setCompGoodStr(formatMilli(b.plannedQtyMilli));
                              setCompWasteStr("0");
                              setCompDamagedStr("0");
                              setCompScrapRecovery("0");
                              setCompLabour(paiseToRupeesInput(b.labourCostPaise));
                              setCompOverhead(paiseToRupeesInput(b.overheadCostPaise));
                              setCompNotes("");
                            }}
                            className="text-xs px-2.5 py-1 rounded-lg bg-emerald-600/20 text-emerald-300 hover:bg-emerald-600/30 font-semibold"
                          >
                            Complete
                          </button>
                        )}
                        {!b.isReversed && b.status !== "CANCELLED" && (
                          <button
                            type="button"
                            onClick={() => {
                              setReverseTarget(b);
                              setReverseReason("");
                            }}
                            className="inline-flex items-center gap-1 text-xs px-2.5 py-1 rounded-lg bg-rose-500/15 text-rose-300 hover:bg-rose-500/25"
                          >
                            <RotateCcw className="w-3 h-3" />
                            Reverse
                          </button>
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

      {tab === "boms" && (
        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          {(bomsQuery.data ?? []).map((bom) => (
            <div key={bom.id} className="p-4 rounded-2xl bg-surface border border-border space-y-3">
              <div className="flex items-start justify-between gap-3">
                <div>
                  <div className="font-semibold text-base">{bom.name}</div>
                  <div className="text-xs text-muted">
                    Makes {formatMilli(bom.outputQtyMilli)} {bom.finishedItemUnit} of{" "}
                    <span className="text-foreground font-medium">{bom.finishedItemName}</span>
                  </div>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => openBomModal(bom)}
                    className="text-xs px-2.5 py-1 rounded-lg border border-border hover:bg-surface-hover"
                  >
                    Edit
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      selectBomForProduction(bom);
                      setTab("make");
                    }}
                    className="text-xs px-2.5 py-1 rounded-lg bg-brand/15 text-brand font-semibold"
                  >
                    Make
                  </button>
                </div>
              </div>
              <div className="text-xs space-y-1 border-t border-border pt-2">
                {bom.items.map((it) => (
                  <div key={it.id} className="flex justify-between">
                    <span>
                      {it.materialName} ({formatMilli(it.qtyPerBatchMilli)} {it.materialUnit})
                    </span>
                    <span className="font-mono text-muted">Avail: {formatMilli(it.availableStockMilli)}</span>
                  </div>
                ))}
              </div>
              <div className="text-xs text-muted flex justify-between border-t border-border pt-2">
                <span>Est. Unit Cost: {formatRupees(bom.estimatedUnitCostPaise)}</span>
                <span>
                  Std Labour + OH: {formatRupees(bom.standardLabourPaise + bom.standardOverheadPaise)}
                </span>
              </div>
            </div>
          ))}
        </div>
      )}

      {/* BOM Create / Edit Modal */}
      <Modal
        open={bomModalOpen}
        onClose={() => setBomModalOpen(false)}
        title={editBom ? "Edit Product Recipe (BOM)" : "New Product Recipe (BOM)"}
        maxWidthClass="max-w-2xl"
      >
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            saveBomMut.mutate();
          }}
          className="space-y-4"
        >
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label className="text-xs text-muted block mb-1">Recipe Name</label>
              <input
                required
                value={bomName}
                onChange={(e) => setBomName(e.target.value)}
                placeholder="e.g. Standard Ceiling Fan Assembly"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Finished Product</label>
              {editBom ? (
                <div className="px-3 py-2 rounded-xl bg-background border border-border text-sm">
                  {editBom.finishedItemName}
                </div>
              ) : (
                <InventorySearchSelect
                  value={bomFinishedId}
                  onSelect={(it: InventoryItemRecord | null) => setBomFinishedId(it?.id ?? "")}
                  placeholder="Select finished product..."
                  required
                />
              )}
            </div>
          </div>

          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="text-xs text-muted block mb-1">Output Quantity per Recipe</label>
              <input
                type="number"
                step="0.001"
                min="0.001"
                required
                value={bomOutQtyStr}
                onChange={(e) => setBomOutQtyStr(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Std Labour (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                value={bomStdLabour}
                onChange={(e) => setBomStdLabour(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Std Overhead (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                value={bomStdOverhead}
                onChange={(e) => setBomStdOverhead(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>

          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <label className="text-xs font-semibold text-muted uppercase">Raw Materials & Components</label>
              <button
                type="button"
                onClick={() => setBomLines((prev) => [...prev, emptyBomLine()])}
                className="text-xs text-brand font-semibold hover:underline"
              >
                + Add Material
              </button>
            </div>
            {bomLines.map((line, idx) => (
              <div key={line.key} className="grid grid-cols-12 gap-2 items-center">
                <div className="col-span-6">
                  <InventorySearchSelect
                    value={line.materialItemId}
                    excludeItemId={bomFinishedId || undefined}
                    onSelect={(it) =>
                      setBomLines((prev) =>
                        prev.map((row, rIdx) =>
                          rIdx === idx ? { ...row, materialItemId: it?.id ?? "" } : row,
                        ),
                      )
                    }
                    placeholder="Select raw material..."
                  />
                </div>
                <div className="col-span-3">
                  <input
                    type="number"
                    step="0.001"
                    min="0.001"
                    value={line.qtyStr}
                    onChange={(e) =>
                      setBomLines((prev) =>
                        prev.map((row, rIdx) => (rIdx === idx ? { ...row, qtyStr: e.target.value } : row)),
                      )
                    }
                    placeholder="Qty"
                    className="w-full px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm"
                  />
                </div>
                <div className="col-span-2">
                  <input
                    type="number"
                    step="0.1"
                    min="0"
                    max="50"
                    value={line.scrapPctStr}
                    onChange={(e) =>
                      setBomLines((prev) =>
                        prev.map((row, rIdx) =>
                          rIdx === idx ? { ...row, scrapPctStr: e.target.value } : row,
                        ),
                      )
                    }
                    placeholder="Scrap %"
                    title="Expected Scrap %"
                    className="w-full px-2 py-2 rounded-xl bg-input border border-input-border text-sm"
                  />
                </div>
                <div className="col-span-1 text-right">
                  {bomLines.length > 1 && (
                    <button
                      type="button"
                      onClick={() => setBomLines((prev) => prev.filter((_, rIdx) => rIdx !== idx))}
                      className="p-2 text-rose-400 hover:bg-rose-500/10 rounded-lg"
                    >
                      <Trash2 className="w-4 h-4" />
                    </button>
                  )}
                </div>
              </div>
            ))}
          </div>

          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={() => setBomModalOpen(false)}
              className="px-4 py-2 rounded-xl border border-border text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={saveBomMut.isPending}
              className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold"
            >
              {saveBomMut.isPending ? "Saving..." : "Save Recipe"}
            </button>
          </div>
        </form>
      </Modal>

      {/* Complete WIP Modal */}
      <Modal
        open={Boolean(completeTarget)}
        onClose={() => setCompleteTarget(null)}
        title={`Complete Batch ${completeTarget?.batchNo ?? ""}`}
        maxWidthClass="max-w-lg"
      >
        <form
          onSubmit={(e) => {
            e.preventDefault();
            completeMut.mutate();
          }}
          className="space-y-4"
        >
          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="text-xs text-muted block mb-1">Good Units Produced</label>
              <input
                type="number"
                step="0.001"
                min="0"
                required
                value={compGoodStr}
                onChange={(e) => setCompGoodStr(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Wastage Qty</label>
              <input
                type="number"
                step="0.001"
                min="0"
                value={compWasteStr}
                onChange={(e) => setCompWasteStr(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Damaged Qty</label>
              <input
                type="number"
                step="0.001"
                min="0"
                value={compDamagedStr}
                onChange={(e) => setCompDamagedStr(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="text-xs text-muted block mb-1">Scrap Value (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                value={compScrapRecovery}
                onChange={(e) => setCompScrapRecovery(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Labour (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                value={compLabour}
                onChange={(e) => setCompLabour(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Overhead (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                value={compOverhead}
                onChange={(e) => setCompOverhead(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          <div>
            <label className="text-xs text-muted block mb-1">Completion Notes (optional)</label>
            <input
              type="text"
              value={compNotes}
              onChange={(e) => setCompNotes(e.target.value)}
              placeholder="Shift, quality check, or batch remarks..."
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => setCompleteTarget(null)} className="px-4 py-2 rounded-xl border border-border text-sm">
              Cancel
            </button>
            <button type="submit" disabled={completeMut.isPending} className="px-4 py-2 rounded-xl bg-emerald-600 text-white text-sm font-semibold">
              {completeMut.isPending ? "Saving..." : "Complete & Stock Finished Goods"}
            </button>
          </div>
        </form>
      </Modal>

      {/* Reverse Production Batch Modal */}
      <Modal
        open={Boolean(reverseTarget)}
        onClose={() => setReverseTarget(null)}
        title={`Reverse Production Batch ${reverseTarget?.batchNo ?? ""}`}
        maxWidthClass="max-w-md"
      >
        <form
          onSubmit={(e) => {
            e.preventDefault();
            reverseMut.mutate();
          }}
          className="space-y-4"
        >
          <p className="text-xs text-muted">
            This restores consumed raw materials back to stock, removes finished units from stock, and reverses accounting entries.
          </p>
          <input
            required
            value={reverseReason}
            onChange={(e) => setReverseReason(e.target.value)}
            placeholder="Reason for reversal..."
            className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
          />
          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => setReverseTarget(null)} className="px-4 py-2 rounded-xl border border-border text-sm">
              Cancel
            </button>
            <button type="submit" disabled={reverseMut.isPending} className="px-4 py-2 rounded-xl bg-rose-600 text-white text-sm font-semibold">
              {reverseMut.isPending ? "Reversing..." : "Confirm Reverse"}
            </button>
          </div>
        </form>
      </Modal>
    </div>
  );
}
