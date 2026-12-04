import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { RotateCcw, PackageCheck, AlertOctagon, Plus } from "lucide-react";
import toast from "react-hot-toast";
import { Modal } from "../components/Modal";
import { DateRangePickerPopover } from "../components/DateRangePickerPopover";
import { ExportActionButtons } from "../components/ExportActionButtons";
import {
  formatMilli,
  formatRupees,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  parseQtyMilli,
  rupeesToPaise,
  todayIST,
  type TransactionRecord,
} from "../lib/ipc";

export function ReturnsPage() {
  const qc = useQueryClient();
  const [tab, setTab] = useState<"sales_returns" | "purchase_returns">("sales_returns");
  const [startDate, setStartDate] = useState("");
  const [endDate, setEndDate] = useState("");
  const [showSalesReturnModal, setShowSalesReturnModal] = useState(false);

  const [selectedSaleId, setSelectedSaleId] = useState("");
  const [returnQtys, setReturnQtys] = useState<Record<number, string>>({});
  const [isDamaged, setIsDamaged] = useState(false);
  const [retDate, setRetDate] = useState(todayIST());
  const [retNotes, setRetNotes] = useState("");

  const [showPurRetModal, setShowPurRetModal] = useState(false);
  const [supId, setSupId] = useState("");
  const [prItemId, setPrItemId] = useState("");
  const [prQty, setPrQty] = useState("1");
  const [prCost, setPrCost] = useState("");
  const [prNotes, setPrNotes] = useState("");

  const returnsQuery = useQuery({
    queryKey: ["returns-list", tab, startDate, endDate],
    queryFn: () =>
      ipc.listTransactions({
        category: tab === "sales_returns" ? "SALES_RETURN" : "PURCHASE_RETURN",
        startDate: startDate || undefined,
        endDate: endDate || undefined,
        page: 1,
        limit: 50,
      }),
  });

  const recentSalesQuery = useQuery({
    queryKey: ["recent-sales-for-return"],
    queryFn: () => ipc.listTransactions({ category: "SALE", page: 1, limit: 50 }),
    enabled: showSalesReturnModal,
  });

  const suppliersQuery = useQuery({
    queryKey: ["suppliers-selector"],
    queryFn: () => ipc.listParties({ selector: true, limit: 200 }, "SUPPLIER"),
    enabled: showPurRetModal,
  });

  const invQuery = useQuery({
    queryKey: ["inventory-selector"],
    queryFn: () => ipc.getInventory(undefined, 1, 200),
    enabled: showPurRetModal,
  });

  const salesCandidates: TransactionRecord[] = (recentSalesQuery.data?.data ?? []).filter(
    (s) => s.transactionType === "sent" && !s.isReversed,
  );
  const selectedSale = salesCandidates.find((s) => s.id === selectedSaleId);

  const invalidateAll = () => {
    void qc.invalidateQueries({ queryKey: ["returns-list"] });
    void qc.invalidateQueries({ queryKey: ["sales-list"] });
    void qc.invalidateQueries({ queryKey: ["purchases-list"] });
    void qc.invalidateQueries({ queryKey: ["inventory"] });
    void qc.invalidateQueries({ queryKey: ["inventory-selector"] });
    void qc.invalidateQueries({ queryKey: ["inventory-search-select"] });
    void qc.invalidateQueries({ queryKey: ["customers"] });
    void qc.invalidateQueries({ queryKey: ["suppliers-list"] });
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    void qc.invalidateQueries({ queryKey: ["advanced-analytics"] });
    void qc.invalidateQueries({ queryKey: ["purchase-plan"] });
    void qc.invalidateQueries({ queryKey: ["manufacturing-requirements"] });
    void qc.invalidateQueries({ queryKey: ["plan-staleness"] });
    void qc.invalidateQueries({ queryKey: ["product-cost-analysis"] });
  };

  const [salesRetIdemKey, setSalesRetIdemKey] = useState(() => generateIdempotencyKey());
  const salesReturnMut = useMutation({
    mutationFn: () => {
      if (!selectedSale) throw new Error("Select a sale first");
      const itemsToReturn = (selectedSale.itemLinks ?? [])
        .map((it, idx) => ({
          sourceLineId: it.lineId,
          itemId: it.itemId,
          name: it.name,
          qtyMilli: parseQtyMilli(returnQtys[idx] || "0"),
          pricePaise: it.pricePaise,
          discountPaise: 0,
          hsnCode: it.hsnCode,
        }))
        .filter((it) => it.qtyMilli > 0);
      if (itemsToReturn.length === 0) {
        throw new Error("Enter return quantity > 0 for at least one item");
      }
      return ipc.postSalesReturn({
        originalTxId: selectedSale.id,
        returnItems: itemsToReturn,
        isDamaged,
        date: retDate,
        notes: retNotes,
        idempotencyKey: salesRetIdemKey,
      });
    },
    onSuccess: () => {
      toast.success(
        isDamaged
          ? "Damaged return recorded (customer credited, stock not restocked)"
          : "Sales return recorded (customer credited & usable stock restored)",
      );
      setShowSalesReturnModal(false);
      setSelectedSaleId("");
      setReturnQtys({});
      setRetNotes("");
      setSalesRetIdemKey(generateIdempotencyKey());
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const [purRetIdemKey, setPurRetIdemKey] = useState(() => generateIdempotencyKey());
  const purReturnMut = useMutation({
    mutationFn: () => {
      const inv = (invQuery.data?.items ?? []).find((i) => i.id === prItemId);
      if (!inv) throw new Error("Select stock item");
      return ipc.postPurchaseReturn({
        supplierId: supId,
        items: [
          {
            itemId: inv.id,
            name: inv.name,
            qtyMilli: parseQtyMilli(prQty),
            unitCostPaise: rupeesToPaise(prCost || "0"),
          },
        ],
        date: todayIST(),
        notes: prNotes,
        idempotencyKey: purRetIdemKey,
      });
    },
    onSuccess: () => {
      toast.success("Purchase return recorded — stock & supplier balance updated");
      setShowPurRetModal(false);
      setPrNotes("");
      setPurRetIdemKey(generateIdempotencyKey());
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  return (
    <div className="space-y-5 max-w-7xl mx-auto">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2">
            <RotateCcw className="w-6 h-6 text-brand" /> Sales & Purchase Returns
          </h1>
          <p className="text-sm text-muted">
            Record returned items against a sale (restores usable stock or logs damage) or return faulty items to a supplier
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <DateRangePickerPopover
            startDate={startDate}
            endDate={endDate}
            onChange={(s, e) => {
              setStartDate(s);
              setEndDate(e);
            }}
          />
          <ExportActionButtons
            onExport={(kind) => {
              const f = {
                returnKind: tab === "sales_returns" ? ("SALES_RETURN" as const) : ("PURCHASE_RETURN" as const),
                startDate: startDate || undefined,
                endDate: endDate || undefined,
              };
              return kind === "xlsx" ? ipc.exportReturnsXlsx(f) : ipc.exportReturnsPdf(f);
            }}
          />
          <button
            onClick={() => setShowSalesReturnModal(true)}
            className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium hover:opacity-90"
          >
            <Plus className="w-4 h-4" /> New Customer Return
          </button>
          <button
            onClick={() => setShowPurRetModal(true)}
            className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-surface border border-border text-sm font-medium hover:bg-surface-hover"
          >
            Return to Supplier
          </button>
        </div>
      </div>

      <div className="flex gap-2">
        <button
          onClick={() => setTab("sales_returns")}
          className={`px-4 py-2 rounded-xl text-sm font-medium border ${
            tab === "sales_returns"
              ? "bg-brand text-white border-brand"
              : "bg-surface border-border text-muted hover:text-foreground"
          }`}
        >
          Customer Sales Returns
        </button>
        <button
          onClick={() => setTab("purchase_returns")}
          className={`px-4 py-2 rounded-xl text-sm font-medium border ${
            tab === "purchase_returns"
              ? "bg-brand text-white border-brand"
              : "bg-surface border-border text-muted hover:text-foreground"
          }`}
        >
          Supplier Purchase Returns
        </button>
      </div>

      <div className="rounded-2xl bg-surface border border-border overflow-hidden">
        <table className="w-full text-sm text-left">
          <thead className="bg-surface-hover/60 text-xs text-muted uppercase">
            <tr>
              <th className="px-4 py-3">Date</th>
              <th className="px-4 py-3">{tab === "sales_returns" ? "Customer" : "Supplier"}</th>
              <th className="px-4 py-3">Condition</th>
              <th className="px-4 py-3">Items Returned</th>
              <th className="px-4 py-3 text-right">Credit Amount</th>
              <th className="px-4 py-3 text-right">Stock Cost</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border">
            {(returnsQuery.data?.data ?? []).length === 0 ? (
              <tr>
                <td colSpan={6} className="px-4 py-10 text-center text-muted">
                  No returns recorded under this tab.
                </td>
              </tr>
            ) : (
              (returnsQuery.data?.data ?? []).map((tx) => (
                <tr key={tx.id} className="hover:bg-surface-hover/40">
                  <td className="px-4 py-3 font-mono text-xs">{tx.txDate}</td>
                  <td className="px-4 py-3 font-medium">{tx.customerName}</td>
                  <td className="px-4 py-3">
                    {tx.docKind === "SALES_RETURN_DAMAGED" ? (
                      <span className="inline-flex items-center gap-1 text-[11px] px-2 py-0.5 rounded-full bg-rose-500/15 text-rose-400">
                        <AlertOctagon className="w-3 h-3" /> Damaged (Written Off)
                      </span>
                    ) : (
                      <span className="inline-flex items-center gap-1 text-[11px] px-2 py-0.5 rounded-full bg-emerald-500/15 text-emerald-400">
                        <PackageCheck className="w-3 h-3" /> Usable (Stock Restored)
                      </span>
                    )}
                  </td>
                  <td className="px-4 py-3 text-xs text-muted">
                    {tx.items.map((it) => `${it.name} (${formatMilli(it.qtyMilli)})`).join(", ")}
                  </td>
                  <td className="px-4 py-3 text-right font-mono font-semibold text-amber-400">
                    {formatRupees(tx.amountPaise)}
                  </td>
                  <td className="px-4 py-3 text-right font-mono text-xs text-muted">
                    {formatRupees(tx.totalCogsPaise ?? 0)}
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>

      <Modal
          open={showSalesReturnModal}
          title="Record Customer Sales Return"
          onClose={() => setShowSalesReturnModal(false)}
          maxWidthClass="max-w-2xl"
        >
          <form
            onSubmit={(e: FormEvent) => {
              e.preventDefault();
              salesReturnMut.mutate();
            }}
            className="space-y-4"
          >
            <div>
              <label className="block text-xs text-muted mb-1">1. Pick Original Sale *</label>
              <select
                required
                value={selectedSaleId}
                onChange={(e) => {
                  setSelectedSaleId(e.target.value);
                  setReturnQtys({});
                }}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="">Select a customer sale...</option>
                {salesCandidates.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.txDate} — {s.customerName} — {formatRupees(s.amountPaise)}
                  </option>
                ))}
              </select>
            </div>

            {selectedSale && (
              <div className="space-y-2 border border-border rounded-xl p-3 bg-surface-hover/30">
                <div className="text-xs font-medium text-muted">2. Enter Returned Quantity per Item</div>
                {(selectedSale.itemLinks ?? []).map((it, idx) => {
                  const returnable = it.qtyMilli - (it.returnedQtyMilli || 0);
                  return (
                    <div key={idx} className="grid grid-cols-12 gap-2 items-center text-xs">
                      <div className="col-span-6">
                        <div className="font-medium text-foreground">{it.name}</div>
                        <div className="text-[11px] text-muted">
                          Sold: {formatMilli(it.qtyMilli)} • Returnable: {formatMilli(returnable)} • Rate:{" "}
                          {formatRupees(it.pricePaise)}
                        </div>
                      </div>
                      <input
                        type="number"
                        step="0.001"
                        min="0"
                        max={returnable / 1000}
                        placeholder="Return qty"
                        value={returnQtys[idx] || ""}
                        onChange={(e) =>
                          setReturnQtys((prev) => ({ ...prev, [idx]: e.target.value }))
                        }
                        className="col-span-4 px-2.5 py-1.5 rounded-lg bg-input border border-input-border text-xs"
                      />
                      <button
                        type="button"
                        onClick={() =>
                          setReturnQtys((prev) => ({
                            ...prev,
                            [idx]: (returnable / 1000).toString(),
                          }))
                        }
                        className="col-span-2 text-brand hover:underline"
                      >
                        Full
                      </button>
                    </div>
                  );
                })}
              </div>
            )}

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-muted mb-1">3. Condition of Returned Items</label>
                <div className="flex gap-2">
                  <button
                    type="button"
                    onClick={() => setIsDamaged(false)}
                    className={`flex-1 px-3 py-2 rounded-xl border text-xs font-medium ${
                      !isDamaged
                        ? "bg-emerald-500/20 border-emerald-500 text-emerald-400"
                        : "border-border text-muted"
                    }`}
                  >
                    Usable (Add Back to Stock)
                  </button>
                  <button
                    type="button"
                    onClick={() => setIsDamaged(true)}
                    className={`flex-1 px-3 py-2 rounded-xl border text-xs font-medium ${
                      isDamaged
                        ? "bg-rose-500/20 border-rose-500 text-rose-400"
                        : "border-border text-muted"
                    }`}
                  >
                    Damaged (Scrap / Write-off)
                  </button>
                </div>
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">Return Date</label>
                <input
                  type="date"
                  value={retDate}
                  onChange={(e) => setRetDate(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
            </div>

            <input
              placeholder="Notes / reason for return..."
              value={retNotes}
              onChange={(e) => setRetNotes(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />

            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setShowSalesReturnModal(false)}
                className="px-4 py-2 rounded-xl border border-border text-sm"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={salesReturnMut.isPending || !selectedSaleId}
                className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium disabled:opacity-50"
              >
                {salesReturnMut.isPending ? "Saving..." : "Confirm Return & Credit Customer"}
              </button>
            </div>
          </form>
        </Modal>

      <Modal open={showPurRetModal} title="Return Stock to Supplier" onClose={() => setShowPurRetModal(false)}>
          <form
            onSubmit={(e: FormEvent) => {
              e.preventDefault();
              purReturnMut.mutate();
            }}
            className="space-y-3"
          >
            <div>
              <label className="block text-xs text-muted mb-1">Supplier *</label>
              <select
                required
                value={supId}
                onChange={(e) => setSupId(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="">Select supplier...</option>
                {(suppliersQuery.data?.data ?? []).map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Item Returned *</label>
              <select
                required
                value={prItemId}
                onChange={(e) => {
                  const inv = (invQuery.data?.items ?? []).find((x) => x.id === e.target.value);
                  setPrItemId(e.target.value);
                  if (inv?.avgCostPaise) setPrCost((inv.avgCostPaise / 100).toString());
                }}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="">Select item...</option>
                {(invQuery.data?.items ?? []).map((inv) => (
                  <option key={inv.id} value={inv.id}>
                    {inv.name} (Avail: {formatMilli(inv.currentStockMilli)} {inv.unit})
                  </option>
                ))}
              </select>
            </div>
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-muted mb-1">Qty *</label>
                <input
                  required
                  type="number"
                  step="0.001"
                  value={prQty}
                  onChange={(e) => setPrQty(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">Debit Rate (₹/unit) *</label>
                <input
                  required
                  type="number"
                  step="0.01"
                  value={prCost}
                  onChange={(e) => setPrCost(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
            </div>
            <input
              placeholder="Notes / defect remarks"
              value={prNotes}
              onChange={(e) => setPrNotes(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setShowPurRetModal(false)}
                className="px-4 py-2 rounded-xl border border-border text-sm"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={purReturnMut.isPending}
                className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium"
              >
                {purReturnMut.isPending ? "Saving..." : "Save Supplier Return"}
              </button>
            </div>
          </form>
        </Modal>
    </div>
  );
}
