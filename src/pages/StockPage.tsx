import { useEffect, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router-dom";
import {
  Package,
  Plus,
  ArrowDownToLine,
  ArrowUpFromLine,
  History,
  Search,
  Archive,
  Edit3,
  ChevronLeft,
  ChevronRight,
  ClipboardCheck,
  Trash2,
  TrendingUp,
} from "lucide-react";
import toast from "react-hot-toast";
import { Modal } from "../components/Modal";
import { DateRangePickerPopover } from "../components/DateRangePickerPopover";
import { ExportActionButtons } from "../components/ExportActionButtons";
import { InventorySearchSelect } from "../components/InventorySearchSelect";
import { ProductCostAnalysisModal } from "../components/ProductCostAnalysisModal";
import {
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
import { useShortcutListener } from "../lib/shortcuts";

const STOCK_IN_REASONS = ["OPENING_STOCK", "PURCHASE", "RETURN", "ADJUSTMENT"] as const;
const STOCK_OUT_REASONS = ["SALE", "CONSUMPTION", "DAMAGE", "WASTAGE", "ADJUSTMENT"] as const;
const UNIT_PRESETS = ["Pcs", "Kg", "Grams", "Liter", "Box", "Pack", "Dozen", "Meters"];

function computeStockStatus(currentMilli: number, minMilli: number) {
  if (currentMilli <= 0) {
    return { label: "Out Of Stock", cls: "bg-rose-500/15 text-rose-400" };
  }
  if (currentMilli < minMilli) {
    return { label: "Low Stock", cls: "bg-amber-500/15 text-amber-400" };
  }
  if (currentMilli < Math.floor((minMilli * 125) / 100)) {
    return { label: "Near Minimum", cls: "bg-yellow-500/15 text-yellow-400" };
  }
  return { label: "Healthy", cls: "bg-emerald-500/15 text-emerald-400" };
}

export function StockPage() {
  const qc = useQueryClient();
  const [searchParams, setSearchParams] = useSearchParams();
  const [tab, setTab] = useState<"items" | "history" | "verify">("items");
  const [search, setSearch] = useState("");
  const [page, setPage] = useState(1);
  const [histPage, setHistPage] = useState(1);
  const [histItemId, setHistItemId] = useState("");
  const [histStartDate, setHistStartDate] = useState("");
  const [histEndDate, setHistEndDate] = useState("");
  const [showAdd, setShowAdd] = useState(false);

  useEffect(() => {
    if (searchParams.get("shortcut") === "new") {
      setShowAdd(true);
      setSearchParams({}, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  useShortcutListener("stock_entry", () => setShowAdd(true));
  useShortcutListener("new_record", () => setShowAdd(true));

  const [newName, setNewName] = useState("");
  const [newSku, setNewSku] = useState("");
  const [newCat, setNewCat] = useState("General");
  const [newUnit, setNewUnit] = useState("Pcs");
  const [newMin, setNewMin] = useState("10");
  const [newItemType, setNewItemType] = useState("FINISHED_GOOD");
  const [newHsn, setNewHsn] = useState("");
  const [newSellPrice, setNewSellPrice] = useState("");
  const [newOpenStock, setNewOpenStock] = useState("");
  const [newOpenCost, setNewOpenCost] = useState("");

  const [editItem, setEditItem] = useState<InventoryItemRecord | null>(null);
  const [editName, setEditName] = useState("");
  const [editCat, setEditCat] = useState("");
  const [editUnit, setEditUnit] = useState("");
  const [editMin, setEditMin] = useState("");
  const [editItemType, setEditItemType] = useState("FINISHED_GOOD");
  const [editHsn, setEditHsn] = useState("");
  const [editSellPrice, setEditSellPrice] = useState("");

  const [moveModal, setMoveModal] = useState<{ item: InventoryItemRecord; mode: "in" | "out" } | null>(
    null,
  );
  const [moveQty, setMoveQty] = useState("");
  const [moveUnitCost, setMoveUnitCost] = useState("");
  const [moveDate, setMoveDate] = useState(todayIST());
  const [moveReason, setMoveReason] = useState("PURCHASE");
  const [moveNotes, setMoveNotes] = useState("");

  const [costModal, setCostModal] = useState<InventoryItemRecord | null>(null);
  const [assignCostRupees, setAssignCostRupees] = useState("");
  const [assignCostDate, setAssignCostDate] = useState(todayIST());
  const [archiveConfirm, setArchiveConfirm] = useState<InventoryItemRecord | null>(null);
  const [costTarget, setCostTarget] = useState<InventoryItemRecord | null>(null);

  // Physical Stock Verification state
  const [verifyDate, setVerifyDate] = useState(todayIST());
  const [verifyNotes, setVerifyNotes] = useState("");
  const [verifyRows, setVerifyRows] = useState<
    {
      item: InventoryItemRecord;
      countedStr: string;
      reason: string;
      notes: string;
    }[]
  >([]);
  const [verifyAuthOpen, setVerifyAuthOpen] = useState(false);
  const [verifyIdemKey, setVerifyIdemKey] = useState(() => generateIdempotencyKey());

  const invQuery = useQuery({
    queryKey: ["inventory", search, page],
    queryFn: () => ipc.getInventory(search || undefined, page, 48),
  });

  const histQuery = useQuery({
    queryKey: ["inventory-history", histItemId, histPage],
    queryFn: () => ipc.getMovementHistory(histItemId || undefined, histPage, 50),
    enabled: tab === "history",
  });

  const verifyHistoryQuery = useQuery({
    queryKey: ["stock-verifications"],
    queryFn: () => ipc.listStockVerifications(30),
    enabled: tab === "verify",
  });

  const applyVerifyMut = useMutation({
    mutationFn: () =>
      ipc.createStockVerification({
        verificationDate: verifyDate,
        applyNow: true,
        authorizedByOwner: true,
        notes: verifyNotes.trim() || undefined,
        items: verifyRows.map((r) => ({
          itemId: r.item.id,
          systemQtyAtCountMilli: r.item.currentStockMilli,
          systemVersionAtCount: r.item.version,
          countedQtyMilli: parseQtyMilli(r.countedStr),
          reason: r.reason,
          notes: r.notes.trim() || undefined,
        })),
        idempotencyKey: verifyIdemKey,
      }),
    onSuccess: (res) => {
      toast.success(`Physical stock verification ${res.verificationNo} applied`);
      setVerifyAuthOpen(false);
      setVerifyRows([]);
      setVerifyNotes("");
      setVerifyIdemKey(generateIdempotencyKey());
      void qc.invalidateQueries({ queryKey: ["stock-verifications"] });
      invalidateInventoryAll();
    },
    onError: (e) => {
      setVerifyAuthOpen(false);
      toast.error(parseIpcError(e));
    },
  });

  const invalidateInventoryAll = () => {
    void qc.invalidateQueries({ queryKey: ["inventory"] });
    void qc.invalidateQueries({ queryKey: ["inventory-selector"] });
    void qc.invalidateQueries({ queryKey: ["inventory-search-select"] });
    void qc.invalidateQueries({ queryKey: ["inventory-history"] });
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    void qc.invalidateQueries({ queryKey: ["advanced-analytics"] });
    void qc.invalidateQueries({ queryKey: ["purchase-plan"] });
    void qc.invalidateQueries({ queryKey: ["manufacturing-requirements"] });
    void qc.invalidateQueries({ queryKey: ["plan-staleness"] });
    void qc.invalidateQueries({ queryKey: ["product-cost-analysis"] });
  };

  const createMut = useMutation({
    mutationFn: () =>
      ipc.createInventoryItemV2({
        name: newName,
        sku: newSku,
        category: newCat,
        unit: newUnit,
        minimumStockMilli: parseQtyMilli(newMin),
        itemType: newItemType,
        hsnCode: newHsn.trim() || undefined,
        defaultSellPricePaise: newSellPrice ? rupeesToPaise(newSellPrice) : undefined,
        openingStockMilli: newOpenStock ? parseQtyMilli(newOpenStock) : undefined,
        openingUnitCostPaise: newOpenCost ? rupeesToPaise(newOpenCost) : undefined,
      }),
    onSuccess: () => {
      toast.success("Product created");
      setShowAdd(false);
      setNewName("");
      setNewSku("");
      setNewHsn("");
      setNewSellPrice("");
      setNewOpenStock("");
      setNewOpenCost("");
      invalidateInventoryAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const updateMut = useMutation({
    mutationFn: () => {
      if (!editItem) throw new Error("No item");
      return ipc.updateInventoryItemV2({
        id: editItem.id,
        name: editName,
        category: editCat,
        unit: editUnit,
        minimumStockMilli: parseQtyMilli(editMin),
        itemType: editItemType,
        hsnCode: editHsn.trim(),
        defaultSellPricePaise: editSellPrice ? rupeesToPaise(editSellPrice) : 0,
      });
    },
    onSuccess: () => {
      toast.success("Product updated");
      setEditItem(null);
      invalidateInventoryAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const moveMut = useMutation({
    mutationFn: () => {
      if (!moveModal) throw new Error("No item selected");
      const qtyMilli = parseQtyMilli(moveQty);
      return moveModal.mode === "in"
        ? ipc.stockInV2({
            itemId: moveModal.item.id,
            quantityMilli: qtyMilli,
            unitCostPaise: moveUnitCost ? rupeesToPaise(moveUnitCost) : undefined,
            reason: moveReason,
            notes: moveNotes,
            date: moveDate,
            expectedVersion: moveModal.item.version,
          })
        : ipc.stockOutV2({
            itemId: moveModal.item.id,
            quantityMilli: qtyMilli,
            reason: moveReason,
            notes: moveNotes,
            date: moveDate,
            expectedVersion: moveModal.item.version,
          });
    },
    onSuccess: () => {
      toast.success("Stock updated");
      setMoveModal(null);
      setMoveQty("");
      setMoveUnitCost("");
      setMoveNotes("");
      invalidateInventoryAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const assignCostMut = useMutation({
    mutationFn: () => {
      if (!costModal) throw new Error("No product selected");
      return ipc.assignLegacyOpeningCost({
        itemId: costModal.id,
        unitCostPaise: rupeesToPaise(assignCostRupees),
        date: assignCostDate,
      });
    },
    onSuccess: () => {
      toast.success("Opening cost saved & inventory value updated");
      setCostModal(null);
      setAssignCostRupees("");
      invalidateInventoryAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const archiveMut = useMutation({
    mutationFn: (id: string) => ipc.archiveInventoryItem(id),
    onSuccess: () => {
      toast.success("Item archived");
      setArchiveConfirm(null);
      invalidateInventoryAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const kpis = invQuery.data?.kpis;

  return (
    <div className="space-y-6 max-w-7xl mx-auto">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2">
            <Package className="w-6 h-6 text-brand" /> Enterprise Inventory
          </h1>
          <p className="text-sm text-muted">Stock IN/OUT with optimistic concurrency lock & movement trail</p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <ExportActionButtons
            xlsxLabel="Stock Excel"
            pdfLabel="Stock PDF"
            onExport={(kind) => {
              const f = { search: search || undefined };
              return kind === "xlsx"
                ? ipc.exportInventorySummaryXlsx(f)
                : ipc.exportInventorySummaryPdf(f);
            }}
          />
          <button
            onClick={() => setShowAdd(true)}
            className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium hover:opacity-90"
          >
            <Plus className="w-4 h-4" /> Add Product
          </button>
        </div>
      </div>

      {/* 4 KPI Cards + Near Minimum + Today's Consumption */}
      <div className="grid grid-cols-2 lg:grid-cols-6 gap-4">
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Total Products</div>
          <div className="text-2xl font-bold mt-1">{kpis?.totalProducts ?? 0}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Healthy</div>
          <div className="text-2xl font-bold text-emerald-400 mt-1">{kpis?.healthy ?? 0}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Near Minimum</div>
          <div className="text-2xl font-bold text-yellow-400 mt-1">{kpis?.nearMinimum ?? 0}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Low Stock</div>
          <div className="text-2xl font-bold text-amber-400 mt-1">{kpis?.lowStock ?? 0}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Out Of Stock</div>
          <div className="text-2xl font-bold text-rose-400 mt-1">{kpis?.outOfStock ?? 0}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Stock Value (Cost)</div>
          <div className="text-xl font-bold font-mono text-brand mt-1">
            {formatRupees(kpis?.totalStockValuePaise ?? 0)}
          </div>
          <div className="text-[11px] text-muted mt-0.5">
            Today Out: {formatMilli(kpis?.todaysConsumptionMilli ?? 0)}
          </div>
        </div>
      </div>

      {(kpis?.uncostedItemsCount ?? 0) > 0 && (
        <div className="p-3.5 rounded-2xl bg-amber-500/10 border border-amber-500/30 flex flex-wrap items-center justify-between gap-2 text-xs text-amber-300">
          <span>
            {kpis?.uncostedItemsCount} product(s) have stock on hand without a unit cost. Click{" "}
            <strong>Set Cost</strong> on any flagged card so sales calculate accurate profit.
          </span>
        </div>
      )}

      {/* Tabs & Search */}
      <div className="flex flex-wrap items-center justify-between gap-3 bg-surface p-3.5 rounded-2xl border border-border">
        <div className="flex gap-2">
          <button
            onClick={() => setTab("items")}
            className={`px-3.5 py-1.5 rounded-xl text-xs font-medium ${
              tab === "items" ? "bg-brand text-white" : "bg-surface-hover text-muted"
            }`}
          >
            Products
          </button>
          <button
            onClick={() => setTab("history")}
            className={`flex items-center gap-1.5 px-3.5 py-1.5 rounded-xl text-xs font-medium ${
              tab === "history" ? "bg-brand text-white" : "bg-surface-hover text-muted"
            }`}
          >
            <History className="w-3.5 h-3.5" /> Movement History
          </button>
          <button
            onClick={() => setTab("verify")}
            className={`flex items-center gap-1.5 px-3.5 py-1.5 rounded-xl text-xs font-medium ${
              tab === "verify" ? "bg-brand text-white" : "bg-surface-hover text-muted"
            }`}
          >
            <ClipboardCheck className="w-3.5 h-3.5" /> Physical Verification
          </button>
        </div>
        {tab === "items" && (
          <div className="relative w-64">
            <Search className="w-4 h-4 text-muted absolute left-3 top-2.5" />
            <input
              value={search}
              onChange={(e) => {
                setSearch(e.target.value);
                setPage(1);
              }}
              placeholder="Search name, SKU, category..."
              className="w-full pl-9 pr-3 py-1.5 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
        )}
        {tab === "history" && (
          <div className="flex flex-wrap items-center gap-2">
            <div className="w-56">
              <InventorySearchSelect
                value={histItemId}
                onSelect={(it) => {
                  setHistItemId(it?.id || "");
                  setHistPage(1);
                }}
                placeholder="Filter product (optional)..."
              />
            </div>
            <DateRangePickerPopover
              startDate={histStartDate}
              endDate={histEndDate}
              onChange={(s, e) => {
                setHistStartDate(s);
                setHistEndDate(e);
              }}
            />
            <ExportActionButtons
              xlsxLabel="Movements Excel"
              pdfLabel="Movements PDF"
              onExport={(kind) => {
                const f = {
                  itemId: histItemId || undefined,
                  startDate: histStartDate || undefined,
                  endDate: histEndDate || undefined,
                };
                return kind === "xlsx"
                  ? ipc.exportInventoryMovementsXlsx(f)
                  : ipc.exportInventoryMovementsPdf(f);
              }}
            />
          </div>
        )}
      </div>

      {tab === "items" && (
        <div className="space-y-4">
          <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
            {(invQuery.data?.items ?? []).map((item) => {
              const st = computeStockStatus(item.currentStockMilli, item.minimumStockMilli);
              return (
                <div
                  key={item.id}
                  className="p-5 rounded-2xl bg-surface border border-border flex flex-col justify-between space-y-4"
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="font-bold text-base truncate">{item.name}</div>
                      <div className="text-xs text-muted font-mono truncate">
                        SKU: {item.sku} • {item.category}
                      </div>
                    </div>
                    <span className={`px-2 py-0.5 rounded-lg text-[11px] font-semibold shrink-0 ${st.cls}`}>
                      {st.label}
                    </span>
                  </div>

                  <div className="bg-background/60 p-3 rounded-xl border border-border space-y-2">
                    <div className="flex items-baseline justify-between">
                      <div>
                        <div className="text-[11px] text-muted">Physical Stock</div>
                        <div className="text-2xl font-bold font-mono">
                          {formatMilli(item.currentStockMilli)}{" "}
                          <span className="text-xs font-normal text-muted">{item.unit}</span>
                        </div>
                        {(item.reservedStockMilli ?? 0) > 0 && (
                          <div className="text-[11px] text-amber-400 mt-0.5 font-mono">
                            Reserved: {formatMilli(item.reservedStockMilli)} · Available: {formatMilli(item.availableStockMilli)}
                          </div>
                        )}
                      </div>
                      <div className="text-right text-xs text-muted">
                        Min: {formatMilli(item.minimumStockMilli)} {item.unit}
                      </div>
                    </div>
                    <div className="flex items-center justify-between text-[11px] pt-1.5 border-t border-border/60">
                      {item.currentStockMilli > 0 && (item.avgCostPaise ?? 0) === 0 ? (
                        <button
                          type="button"
                          onClick={() => {
                            setCostModal(item);
                            setAssignCostRupees("");
                            setAssignCostDate(todayIST());
                          }}
                          className="text-amber-400 hover:underline font-medium"
                        >
                          Needs Opening Cost · Set Cost
                        </button>
                      ) : (
                        <span className="text-muted">
                          Avg Cost:{" "}
                          <strong className="font-mono text-foreground">
                            {formatRupees(item.avgCostPaise ?? 0)}
                          </strong>
                        </span>
                      )}
                      <span className="text-muted">
                        Value:{" "}
                        <strong className="font-mono text-foreground">
                          {formatRupees(item.totalStockValuePaise ?? 0)}
                        </strong>
                      </span>
                    </div>
                  </div>

                  <div className="flex items-center gap-2">
                    <button
                      onClick={() => {
                        setMoveReason("PURCHASE");
                        setMoveUnitCost(
                          (item.avgCostPaise ?? 0) > 0 ? ((item.avgCostPaise ?? 0) / 100).toFixed(2) : "",
                        );
                        setMoveDate(todayIST());
                        setMoveModal({ item, mode: "in" });
                      }}
                      className="flex-1 flex items-center justify-center gap-1.5 py-2 rounded-xl bg-emerald-600/15 text-emerald-400 hover:bg-emerald-600/25 text-xs font-semibold"
                    >
                      <ArrowDownToLine className="w-3.5 h-3.5" /> Stock IN
                    </button>
                    <button
                      onClick={() => {
                        setMoveReason("SALE");
                        setMoveUnitCost("");
                        setMoveDate(todayIST());
                        setMoveModal({ item, mode: "out" });
                      }}
                      className="flex-1 flex items-center justify-center gap-1.5 py-2 rounded-xl bg-rose-600/15 text-rose-400 hover:bg-rose-600/25 text-xs font-semibold"
                    >
                      <ArrowUpFromLine className="w-3.5 h-3.5" /> Stock OUT
                    </button>
                    <button
                      onClick={() => {
                        setEditItem(item);
                        setEditName(item.name);
                        setEditCat(item.category);
                        setEditUnit(item.unit);
                        setEditMin(formatMilli(item.minimumStockMilli));
                        setEditItemType(item.itemType || "FINISHED_GOOD");
                        setEditHsn(item.hsnCode || "");
                        setEditSellPrice(
                          (item.defaultSellPricePaise ?? 0) > 0
                            ? ((item.defaultSellPricePaise ?? 0) / 100).toFixed(2)
                            : "",
                        );
                      }}
                      title="Edit product"
                      className="p-2 rounded-xl bg-surface-hover text-muted hover:text-brand"
                    >
                      <Edit3 className="w-4 h-4" />
                    </button>
                    <button
                      onClick={() => setCostTarget(item)}
                      title="Cost Analysis & Profit Simulator"
                      className="p-2 rounded-xl bg-surface-hover text-muted hover:text-emerald-400"
                    >
                      <TrendingUp className="w-4 h-4" />
                    </button>
                    <button
                      onClick={() => setArchiveConfirm(item)}
                      title="Archive item"
                      className="p-2 rounded-xl bg-surface-hover text-muted hover:text-rose-400"
                    >
                      <Archive className="w-4 h-4" />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>

          {invQuery.data && invQuery.data.totalPages > 1 && (
            <div className="px-4 py-3 rounded-2xl bg-surface border border-border flex items-center justify-between text-xs text-muted">
              <span>
                Page {invQuery.data.page} of {invQuery.data.totalPages} ({invQuery.data.total} items)
              </span>
              <div className="flex gap-1.5">
                <button
                  disabled={page <= 1}
                  onClick={() => setPage((p) => p - 1)}
                  className="p-1.5 rounded-lg border border-border disabled:opacity-40"
                >
                  <ChevronLeft className="w-4 h-4" />
                </button>
                <button
                  disabled={page >= invQuery.data.totalPages}
                  onClick={() => setPage((p) => p + 1)}
                  className="p-1.5 rounded-lg border border-border disabled:opacity-40"
                >
                  <ChevronRight className="w-4 h-4" />
                </button>
              </div>
            </div>
          )}
        </div>
      )}

      {tab === "history" && (
        <div className="rounded-2xl bg-surface border border-border overflow-hidden">
          <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead className="bg-background/60 text-xs text-muted uppercase border-b border-border">
                <tr>
                  <th className="text-left px-4 py-3">Date / Code</th>
                  <th className="text-left px-4 py-3">Item</th>
                  <th className="text-left px-4 py-3">Action / Reason</th>
                  <th className="text-right px-4 py-3">Quantity</th>
                  <th className="text-right px-4 py-3">Unit Cost</th>
                  <th className="text-right px-4 py-3">Before → After</th>
                  <th className="text-right px-4 py-3">Stock Value</th>
                  <th className="text-left px-4 py-3">Notes</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {(histQuery.data?.data ?? []).map((m) => (
                  <tr key={m.id} className="hover:bg-surface-hover/50">
                    <td className="px-4 py-3 font-mono text-xs">
                      <div>{m.txDate || m.createdAt.slice(0, 10)}</div>
                      <div className="text-[11px] text-muted">{m.txnCode}</div>
                    </td>
                    <td className="px-4 py-3 font-medium">{m.itemName}</td>
                    <td className="px-4 py-3 text-xs">
                      <span
                        className={`px-2 py-0.5 rounded font-semibold ${
                          m.action === "STOCK_IN"
                            ? "bg-emerald-500/15 text-emerald-400"
                            : "bg-rose-500/15 text-rose-400"
                        }`}
                      >
                        {m.action}
                      </span>{" "}
                      <span className="text-muted">{m.reason}</span>
                    </td>
                    <td className="px-4 py-3 text-right font-mono font-semibold">
                      {formatMilli(m.quantityMilli)}
                    </td>
                    <td className="px-4 py-3 text-right font-mono text-xs">
                      {m.unitCostPaise ? formatRupees(m.unitCostPaise) : "—"}
                    </td>
                    <td className="px-4 py-3 text-right font-mono text-xs text-muted">
                      {formatMilli(m.previousStockMilli)} → {formatMilli(m.newStockMilli)}
                    </td>
                    <td className="px-4 py-3 text-right font-mono text-xs">
                      {m.stockValueAfterPaise !== undefined ? formatRupees(m.stockValueAfterPaise) : "—"}
                    </td>
                    <td className="px-4 py-3 text-xs text-muted">{m.notes || "—"}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {histQuery.data && histQuery.data.totalPages > 1 && (
            <div className="px-4 py-3 border-t border-border flex items-center justify-between text-xs text-muted">
              <span>
                Page {histQuery.data.page} of {histQuery.data.totalPages} ({histQuery.data.total} movements)
              </span>
              <div className="flex gap-1.5">
                <button
                  disabled={histPage <= 1}
                  onClick={() => setHistPage((p) => p - 1)}
                  className="p-1.5 rounded-lg border border-border disabled:opacity-40"
                >
                  <ChevronLeft className="w-4 h-4" />
                </button>
                <button
                  disabled={histPage >= histQuery.data.totalPages}
                  onClick={() => setHistPage((p) => p + 1)}
                  className="p-1.5 rounded-lg border border-border disabled:opacity-40"
                >
                  <ChevronRight className="w-4 h-4" />
                </button>
              </div>
            </div>
          )}
        </div>
      )}

      {tab === "verify" && (
        <div className="space-y-6">
          <div className="p-5 rounded-2xl bg-surface border border-border space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="text-base font-semibold">Physical Stock Count & Adjustment</h2>
                <p className="text-xs text-muted">
                  Count actual stock in your warehouse. AquaSync compares against system stock safely (locks out stale edits and requires owner confirmation).
                </p>
              </div>
              <div className="flex items-center gap-2">
                <input
                  type="date"
                  value={verifyDate}
                  onChange={(e) => setVerifyDate(e.target.value)}
                  className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                />
                <InventorySearchSelect
                  value=""
                  onSelect={(item) => {
                    if (!item) return;
                    if (verifyRows.some((r) => r.item.id === item.id)) {
                      toast.error("Product already added to this verification sheet");
                      return;
                    }
                    setVerifyRows((prev) => [
                      ...prev,
                      {
                        item,
                        countedStr: formatMilli(item.currentStockMilli),
                        reason: "COUNTING_ERROR",
                        notes: "",
                      },
                    ]);
                  }}
                  placeholder="+ Add product to count..."
                />
              </div>
            </div>

            {verifyRows.length === 0 ? (
              <div className="py-8 text-center text-xs text-muted border border-dashed border-border rounded-xl">
                Pick a product above to enter its actual physical quantity.
              </div>
            ) : (
              <>
                <div className="overflow-x-auto">
                  <table className="w-full text-sm">
                    <thead className="text-xs text-muted border-b border-border">
                      <tr>
                        <th className="py-2 text-left">Product</th>
                        <th className="py-2 text-right">System Qty</th>
                        <th className="py-2 text-right">Physical Count</th>
                        <th className="py-2 text-right">Difference</th>
                        <th className="py-2 text-left pl-3">Reason</th>
                        <th className="py-2 text-right">Remove</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-border/50">
                      {verifyRows.map((row, idx) => {
                        const diff = parseQtyMilli(row.countedStr) - row.item.currentStockMilli;
                        return (
                          <tr key={row.item.id}>
                            <td className="py-2.5">
                              <div className="font-medium">{row.item.name}</div>
                              <div className="text-[11px] text-muted">v{row.item.version} · Avg {formatRupees(row.item.avgCostPaise ?? 0)}</div>
                            </td>
                            <td className="py-2.5 text-right font-mono">
                              {formatMilli(row.item.currentStockMilli)} {row.item.unit}
                            </td>
                            <td className="py-2.5 text-right">
                              <input
                                type="number"
                                step="0.001"
                                min="0"
                                value={row.countedStr}
                                onChange={(e) =>
                                  setVerifyRows((prev) =>
                                    prev.map((r, i) => (i === idx ? { ...r, countedStr: e.target.value } : r)),
                                  )
                                }
                                className="w-28 px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-sm text-right font-mono"
                              />
                            </td>
                            <td className={`py-2.5 text-right font-mono font-semibold ${diff === 0 ? "text-muted" : diff > 0 ? "text-emerald-400" : "text-rose-400"}`}>
                              {diff > 0 ? "+" : ""}
                              {formatMilli(diff)} {row.item.unit}
                            </td>
                            <td className="py-2.5 pl-3">
                              <select
                                value={row.reason}
                                onChange={(e) =>
                                  setVerifyRows((prev) =>
                                    prev.map((r, i) => (i === idx ? { ...r, reason: e.target.value } : r)),
                                  )
                                }
                                className="px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                              >
                                <option value="COUNTING_ERROR">Counting Difference</option>
                                <option value="DAMAGE">Damaged Stock</option>
                                <option value="SHRINKAGE">Shrinkage / Loss</option>
                                <option value="THEFT">Missing / Theft</option>
                                <option value="FOUND_STOCK">Found Extra Stock</option>
                                <option value="EXPIRED">Expired</option>
                                <option value="OTHER">Other</option>
                              </select>
                            </td>
                            <td className="py-2.5 text-right">
                              <button
                                type="button"
                                onClick={() => setVerifyRows((prev) => prev.filter((_, i) => i !== idx))}
                                className="p-1.5 text-rose-400 hover:bg-rose-500/10 rounded-lg"
                              >
                                <Trash2 className="w-4 h-4" />
                              </button>
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>

                <div className="flex flex-wrap items-center justify-between gap-3 pt-2 border-t border-border">
                  <input
                    value={verifyNotes}
                    onChange={(e) => setVerifyNotes(e.target.value)}
                    placeholder="Verification notes (e.g. Monthly Godown Audit)..."
                    className="flex-1 min-w-[240px] px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                  />
                  <button
                    type="button"
                    onClick={() => setVerifyAuthOpen(true)}
                    className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold hover:bg-brand-hover"
                  >
                    Authorize & Adjust Stock
                  </button>
                </div>
              </>
            )}
          </div>

          {/* Past Verifications */}
          <div className="rounded-2xl bg-surface border border-border overflow-hidden">
            <div className="px-4 py-3 border-b border-border text-xs font-semibold uppercase text-muted">
              Verification Audit History
            </div>
            <table className="w-full text-sm">
              <thead className="text-xs text-muted bg-background/50 border-b border-border">
                <tr>
                  <th className="p-3 text-left">Ref #</th>
                  <th className="p-3 text-left">Date</th>
                  <th className="p-3 text-left">Items Counted</th>
                  <th className="p-3 text-right">Value Variance</th>
                  <th className="p-3 text-center">Status</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border/50">
                {(verifyHistoryQuery.data ?? []).length === 0 ? (
                  <tr>
                    <td colSpan={5} className="p-6 text-center text-xs text-muted">
                      No physical stock verifications recorded yet.
                    </td>
                  </tr>
                ) : (
                  (verifyHistoryQuery.data ?? []).map((sv) => (
                    <tr key={sv.id}>
                      <td className="p-3 font-mono text-xs">{sv.verificationNo}</td>
                      <td className="p-3 text-xs">{sv.verificationDate}</td>
                      <td className="p-3 text-xs">
                        {sv.items.map((it) => `${it.itemName} (${it.diffQtyMilli >= 0 ? "+" : ""}${formatMilli(it.diffQtyMilli)})`).join(", ")}
                      </td>
                      <td className={`p-3 text-right font-mono font-semibold ${sv.totalVariancePaise >= 0 ? "text-emerald-400" : "text-rose-400"}`}>
                        {formatRupees(sv.totalVariancePaise)}
                      </td>
                      <td className="p-3 text-center text-xs font-semibold">{sv.status}</td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {/* Owner Authorization Modal for Physical Stock Adjustment */}
      <Modal
        open={verifyAuthOpen}
        onClose={() => setVerifyAuthOpen(false)}
        title="Confirm Stock Adjustment"
        maxWidthClass="max-w-md"
      >
        <div className="space-y-4">
          <p className="text-xs text-muted">
            You are authorizing AquaSync to update physical inventory quantities and post stock variance entries to your accounts for {verifyRows.length} item(s).
          </p>
          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => setVerifyAuthOpen(false)} className="px-4 py-2 rounded-xl border border-border text-sm">
              Cancel
            </button>
            <button
              type="button"
              disabled={applyVerifyMut.isPending}
              onClick={() => applyVerifyMut.mutate()}
              className="px-4 py-2 rounded-xl bg-emerald-600 text-white text-sm font-semibold"
            >
              {applyVerifyMut.isPending ? "Applying..." : "Confirm & Apply Adjustment"}
            </button>
          </div>
        </div>
      </Modal>

      {/* Add Item Modal */}
      <Modal open={showAdd} onClose={() => setShowAdd(false)} title="Add Inventory Product">
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            createMut.mutate();
          }}
          className="space-y-3"
        >
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Product Name *</label>
              <input
                required
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">SKU *</label>
              <input
                required
                value={newSku}
                onChange={(e) => setNewSku(e.target.value)}
                placeholder="AQUA-20L"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm uppercase"
              />
            </div>
          </div>
          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Category</label>
              <input
                value={newCat}
                onChange={(e) => setNewCat(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Unit *</label>
              <input
                list="unit-presets"
                required
                value={newUnit}
                onChange={(e) => setNewUnit(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
              <datalist id="unit-presets">
                {UNIT_PRESETS.map((u) => (
                  <option key={u} value={u} />
                ))}
              </datalist>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Min Stock</label>
              <input
                required
                type="number"
                step="0.001"
                min="0"
                value={newMin}
                onChange={(e) => setNewMin(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Type</label>
              <select
                value={newItemType}
                onChange={(e) => setNewItemType(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="FINISHED_GOOD">Finished Product</option>
                <option value="TRADED_GOOD">Traded Good</option>
                <option value="RAW_MATERIAL">Raw Material / Part</option>
                <option value="COMPONENT">Component</option>
                <option value="CONSUMABLE">Consumable</option>
                <option value="PACKAGING">Packaging</option>
                <option value="SERVICE">Service</option>
                <option value="OTHER">Other</option>
              </select>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">HSN Code</label>
              <input
                placeholder="8414"
                value={newHsn}
                onChange={(e) => setNewHsn(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Default Sell Price (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                placeholder="0.00"
                value={newSellPrice}
                onChange={(e) => setNewSellPrice(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          <div className="grid grid-cols-2 gap-3 p-3 rounded-xl bg-background/50 border border-border">
            <div>
              <label className="block text-xs text-muted mb-1">Opening Stock (optional)</label>
              <input
                type="number"
                step="0.001"
                min="0"
                placeholder="0"
                value={newOpenStock}
                onChange={(e) => setNewOpenStock(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Opening Cost / Unit (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                placeholder="0.00"
                value={newOpenCost}
                onChange={(e) => setNewOpenCost(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={() => setShowAdd(false)}
              className="px-4 py-2 rounded-xl bg-surface-hover text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={createMut.isPending}
              className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium"
            >
              Save Product
            </button>
          </div>
        </form>
      </Modal>

      {/* Edit Item Modal */}
      <Modal
        open={Boolean(editItem)}
        onClose={() => setEditItem(null)}
        title={`Edit Product — ${editItem?.sku || ""}`}
      >
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            updateMut.mutate();
          }}
          className="space-y-3"
        >
          <div>
            <label className="block text-xs text-muted mb-1">Product Name *</label>
            <input
              required
              value={editName}
              onChange={(e) => setEditName(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Category</label>
              <input
                value={editCat}
                onChange={(e) => setEditCat(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Unit *</label>
              <input
                list="unit-presets"
                required
                value={editUnit}
                onChange={(e) => setEditUnit(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Min Stock</label>
              <input
                required
                type="number"
                step="0.001"
                min="0"
                value={editMin}
                onChange={(e) => setEditMin(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Type</label>
              <select
                value={editItemType}
                onChange={(e) => setEditItemType(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="FINISHED_GOOD">Finished Product</option>
                <option value="TRADED_GOOD">Traded Good</option>
                <option value="RAW_MATERIAL">Raw Material / Part</option>
                <option value="COMPONENT">Component</option>
                <option value="CONSUMABLE">Consumable</option>
                <option value="PACKAGING">Packaging</option>
                <option value="SERVICE">Service</option>
                <option value="OTHER">Other</option>
              </select>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">HSN Code</label>
              <input
                value={editHsn}
                onChange={(e) => setEditHsn(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Default Sell Price (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                value={editSellPrice}
                onChange={(e) => setEditSellPrice(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={() => setEditItem(null)}
              className="px-4 py-2 rounded-xl bg-surface-hover text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={updateMut.isPending}
              className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium"
            >
              Save Changes
            </button>
          </div>
        </form>
      </Modal>

      {/* Stock IN/OUT Modal */}
      <Modal
        open={Boolean(moveModal)}
        onClose={() => setMoveModal(null)}
        title={moveModal ? `${moveModal.mode === "in" ? "Stock IN" : "Stock OUT"} — ${moveModal.item.name}` : ""}
      >
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            moveMut.mutate();
          }}
          className="space-y-3"
        >
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Quantity ({moveModal?.item.unit}) *</label>
              <input
                required
                type="number"
                step="0.001"
                min="0.001"
                value={moveQty}
                onChange={(e) => setMoveQty(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Reason *</label>
              <select
                value={moveReason}
                onChange={(e) => setMoveReason(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                {(moveModal?.mode === "in" ? STOCK_IN_REASONS : STOCK_OUT_REASONS).map((r) => (
                  <option key={r} value={r}>
                    {r}
                  </option>
                ))}
              </select>
            </div>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Date (IST)</label>
              <input
                type="date"
                value={moveDate}
                onChange={(e) => setMoveDate(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            {moveModal?.mode === "in" && (
              <div>
                <label className="block text-xs text-muted mb-1">Unit Cost / Production Cost (₹)</label>
                <input
                  type="number"
                  step="0.01"
                  min="0"
                  placeholder="Optional for cost tracking"
                  value={moveUnitCost}
                  onChange={(e) => setMoveUnitCost(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
            )}
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Notes</label>
            <input
              value={moveNotes}
              onChange={(e) => setMoveNotes(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={() => setMoveModal(null)}
              className="px-4 py-2 rounded-xl bg-surface-hover text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={moveMut.isPending}
              className={`px-4 py-2 rounded-xl text-white text-sm font-medium ${
                moveModal?.mode === "in" ? "bg-emerald-600" : "bg-rose-600"
              }`}
            >
              Confirm {moveModal?.mode === "in" ? "Stock IN" : "Stock OUT"}
            </button>
          </div>
        </form>
      </Modal>

      {/* Assign Legacy Opening Cost Modal */}
      <Modal
        open={Boolean(costModal)}
        onClose={() => setCostModal(null)}
        title={`Set Opening Unit Cost — ${costModal?.name || ""}`}
      >
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            assignCostMut.mutate();
          }}
          className="space-y-3 text-sm"
        >
          <p className="text-xs text-muted">
            Current stock:{" "}
            <strong className="text-foreground">
              {formatMilli(costModal?.currentStockMilli ?? 0)} {costModal?.unit}
            </strong>
            . Assigning this unit cost values your existing stock for accurate profit calculations on new sales.
          </p>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Cost per {costModal?.unit} (₹) *</label>
              <input
                required
                type="number"
                step="0.01"
                min="0.01"
                value={assignCostRupees}
                onChange={(e) => setAssignCostRupees(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Effective Date</label>
              <input
                type="date"
                value={assignCostDate}
                onChange={(e) => setAssignCostDate(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={() => setCostModal(null)}
              className="px-4 py-2 rounded-xl bg-surface-hover text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={assignCostMut.isPending}
              className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium"
            >
              {assignCostMut.isPending ? "Saving..." : "Save Opening Cost"}
            </button>
          </div>
        </form>
      </Modal>

      {/* Non-blocking Archive Confirmation Modal */}
      <Modal
        open={Boolean(archiveConfirm)}
        onClose={() => setArchiveConfirm(null)}
        title="Archive Product"
      >
        <div className="space-y-4 text-sm">
          <p className="text-muted">
            Archive product <strong className="text-foreground">{archiveConfirm?.name}</strong>? Historical sales
            and stock movements will be preserved.
          </p>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setArchiveConfirm(null)}
              className="px-4 py-2 rounded-xl bg-surface-hover text-sm"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={archiveMut.isPending}
              onClick={() => archiveConfirm && archiveMut.mutate(archiveConfirm.id)}
              className="px-4 py-2 rounded-xl bg-rose-600 text-white text-sm font-medium"
            >
              {archiveMut.isPending ? "Archiving..." : "Archive Product"}
            </button>
          </div>
        </div>
      </Modal>

      <ProductCostAnalysisModal
        open={Boolean(costTarget)}
        onClose={() => setCostTarget(null)}
        itemId={costTarget?.id ?? ""}
        itemName={costTarget?.name ?? ""}
      />
    </div>
  );
}
