import { useEffect, useState, type ChangeEvent, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router-dom";
import {
  Truck,
  Plus,
  Trash2,
  Eye,
  RotateCcw,
  ChevronLeft,
  ChevronRight,
  Paperclip,
} from "lucide-react";
import toast from "react-hot-toast";
import { DateRangePickerPopover } from "../components/DateRangePickerPopover";
import { ExportActionButtons } from "../components/ExportActionButtons";
import { InventorySearchSelect } from "../components/InventorySearchSelect";
import { Modal } from "../components/Modal";
import { SupplierSearchSelect } from "../components/SupplierSearchSelect";
import { PurchasePlannerPanel } from "../components/PurchasePlannerPanel";
import {
  calcLineAmountPaise,
  fileToBase64,
  formatMilli,
  formatRupees,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  parseQtyMilli,
  rupeesToPaise,
  todayIST,
  type InventoryItemRecord,
  type TransactionRecord,
} from "../lib/ipc";
import { useShortcutListener } from "../lib/shortcuts";

interface PurchaseDraftItem {
  itemId: string;
  name: string;
  qty: string;
  unitCost: string;
  discount: string;
}

export function PurchasesPage() {
  const qc = useQueryClient();
  const [searchParams, setSearchParams] = useSearchParams();
  const [startDate, setStartDate] = useState("");
  const [endDate, setEndDate] = useState("");
  const [page, setPage] = useState(1);
  const [viewTab, setViewTab] = useState<"ledger" | "planner">("ledger");
  const [showModal, setShowModal] = useState(false);
  const [detailTx, setDetailTx] = useState<TransactionRecord | null>(null);
  const [reverseReason, setReverseReason] = useState("");
  const [showReverseConfirm, setShowReverseConfirm] = useState(false);

  const [supplierId, setSupplierId] = useState("");
  const [purchaseDate, setPurchaseDate] = useState(todayIST());
  const [items, setItems] = useState<PurchaseDraftItem[]>([
    { itemId: "", name: "", qty: "1", unitCost: "", discount: "0" },
  ]);
  const [inwardFreight, setInwardFreight] = useState("0");
  const [paidAmt, setPaidAmt] = useState("0");
  const [paymentMethod, setPaymentMethod] = useState<"cash" | "upi" | "bank">("cash");
  const [notes, setNotes] = useState("");
  const [attId, setAttId] = useState<string | undefined>();
  const [showMore, setShowMore] = useState(false);
  const [draftIdemKey, setDraftIdemKey] = useState(() => generateIdempotencyKey());

  useEffect(() => {
    if (searchParams.get("shortcut") === "new") {
      setShowModal(true);
      setDraftIdemKey(generateIdempotencyKey());
      setSearchParams({}, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  useShortcutListener("new_purchase", () => {
    setDraftIdemKey(generateIdempotencyKey());
    setShowModal(true);
  });

  const suppliersQuery = useQuery({
    queryKey: ["suppliers-selector"],
    queryFn: () => ipc.listParties({ selector: true, limit: 500 }, "SUPPLIER"),
  });

  const stockQuery = useQuery({
    queryKey: ["inventory-selector"],
    queryFn: () => ipc.getInventory(undefined, 1, 200),
  });

  const filter = {
    category: "PURCHASE",
    startDate: startDate || undefined,
    endDate: endDate || undefined,
    page,
    limit: 25,
  };

  const purchasesQuery = useQuery({
    queryKey: ["purchases-list", filter],
    queryFn: () => ipc.listTransactions(filter),
  });

  const invalidateAll = () => {
    void qc.invalidateQueries({ queryKey: ["purchases-list"] });
    void qc.invalidateQueries({ queryKey: ["inventory"] });
    void qc.invalidateQueries({ queryKey: ["inventory-selector"] });
    void qc.invalidateQueries({ queryKey: ["inventory-search-select"] });
    void qc.invalidateQueries({ queryKey: ["inventory-history"] });
    void qc.invalidateQueries({ queryKey: ["suppliers-list"] });
    void qc.invalidateQueries({ queryKey: ["suppliers-selector"] });
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    void qc.invalidateQueries({ queryKey: ["advanced-analytics"] });
    void qc.invalidateQueries({ queryKey: ["payments-list"] });
    void qc.invalidateQueries({ queryKey: ["purchase-plan"] });
    void qc.invalidateQueries({ queryKey: ["manufacturing-requirements"] });
    void qc.invalidateQueries({ queryKey: ["plan-staleness"] });
    void qc.invalidateQueries({ queryKey: ["product-cost-analysis"] });
  };

  const createMut = useMutation({
    mutationFn: () =>
      ipc.postPurchase({
        supplierId,
        items: items.map((it) => ({
          itemId: it.itemId,
          name: it.name,
          qtyMilli: parseQtyMilli(it.qty),
          unitCostPaise: rupeesToPaise(it.unitCost),
          discountPaise: rupeesToPaise(it.discount || "0"),
        })),
        inwardFreightPaise: rupeesToPaise(inwardFreight),
        paidAmountPaise: rupeesToPaise(paidAmt),
        paymentMethod: rupeesToPaise(paidAmt) > 0 ? paymentMethod : undefined,
        date: purchaseDate,
        receiptAttachmentId: attId,
        notes,
        idempotencyKey: draftIdemKey,
      }),
    onSuccess: () => {
      toast.success("Purchase recorded — stock & supplier balance updated");
      setShowModal(false);
      setSupplierId("");
      setItems([{ itemId: "", name: "", qty: "1", unitCost: "", discount: "0" }]);
      setInwardFreight("0");
      setPaidAmt("0");
      setNotes("");
      setAttId(undefined);
      setDraftIdemKey(generateIdempotencyKey());
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const [revIdemKey, setRevIdemKey] = useState(() => generateIdempotencyKey());
  const reverseMut = useMutation({
    mutationFn: () => {
      if (!detailTx) throw new Error("No transaction");
      return ipc.reverseTransaction({
        originalTxId: detailTx.id,
        reason: reverseReason,
        idempotencyKey: revIdemKey,
      });
    },
    onSuccess: () => {
      toast.success("Purchase reversed & stock restored cleanly");
      setShowReverseConfirm(false);
      setDetailTx(null);
      setReverseReason("");
      setRevIdemKey(generateIdempotencyKey());
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const invItems: InventoryItemRecord[] = stockQuery.data?.items ?? [];
  const suppliers = suppliersQuery.data?.data ?? [];

  const subtotalPaise = items.reduce((sum, it) => {
    const gross = calcLineAmountPaise(parseQtyMilli(it.qty), rupeesToPaise(it.unitCost));
    return sum + Math.max(0, gross - rupeesToPaise(it.discount || "0"));
  }, 0);
  const freightPaise = rupeesToPaise(inwardFreight);
  const grandTotalPaise = subtotalPaise + freightPaise;
  const paidPaise = rupeesToPaise(paidAmt);

  return (
    <div className="space-y-5 max-w-7xl mx-auto">
      <div className="no-print flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2">
            <Truck className="w-6 h-6 text-brand" /> Purchases & Stock Receipts
          </h1>
          <p className="text-sm text-muted">
            Buy inventory from suppliers — automatically adds stock, calculates landed cost, and tracks supplier payables
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <div className="inline-flex rounded-xl border border-border bg-surface p-0.5 text-xs">
            <button
              type="button"
              onClick={() => setViewTab("ledger")}
              className={`px-3 py-1.5 rounded-lg font-medium ${viewTab === "ledger" ? "bg-brand text-white" : "text-muted hover:text-foreground"}`}
            >
              Purchase Ledger
            </button>
            <button
              type="button"
              onClick={() => setViewTab("planner")}
              className={`px-3 py-1.5 rounded-lg font-medium ${viewTab === "planner" ? "bg-brand text-white" : "text-muted hover:text-foreground"}`}
            >
              Purchase Planner
            </button>
          </div>
          {viewTab === "ledger" && (
            <>
              <DateRangePickerPopover
                startDate={startDate}
                endDate={endDate}
                onChange={(s, e) => {
                  setStartDate(s);
                  setEndDate(e);
                  setPage(1);
                }}
              />
              <ExportActionButtons
                onExport={(kind) =>
                  kind === "xlsx"
                    ? ipc.exportPurchasesRegisterXlsx(filter)
                    : ipc.exportPurchasesRegisterPdf(filter)
                }
              />
            </>
          )}
          <button
            onClick={() => {
              setDraftIdemKey(generateIdempotencyKey());
              setShowModal(true);
            }}
            className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium hover:opacity-90"
          >
            <Plus className="w-4 h-4" /> New Purchase
          </button>
        </div>
      </div>

      {viewTab === "planner" ? (
        <PurchasePlannerPanel />
      ) : (
      <div className="rounded-2xl bg-surface border border-border overflow-hidden">
        <div className="overflow-x-auto">
          <table className="w-full text-sm text-left">
            <thead className="bg-surface-hover/60 text-xs text-muted uppercase">
              <tr>
                <th className="px-4 py-3">Date</th>
                <th className="px-4 py-3">Supplier</th>
                <th className="px-4 py-3">Type</th>
                <th className="px-4 py-3">Items</th>
                <th className="px-4 py-3 text-right">Bill Total</th>
                <th className="px-4 py-3 text-right">Paid</th>
                <th className="px-4 py-3 text-right">Freight</th>
                <th className="px-4 py-3 text-right">Details</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {purchasesQuery.isLoading ? (
                <tr>
                  <td colSpan={8} className="px-4 py-10 text-center text-muted">
                    Loading purchases...
                  </td>
                </tr>
              ) : (purchasesQuery.data?.data ?? []).length === 0 ? (
                <tr>
                  <td colSpan={8} className="px-4 py-10 text-center text-muted">
                    No purchases recorded yet. Click "+ New Purchase" when you buy stock or parts from a supplier.
                  </td>
                </tr>
              ) : (
                (purchasesQuery.data?.data ?? []).map((tx) => (
                  <tr key={tx.id} className={`hover:bg-surface-hover/40 ${tx.isReversed ? "opacity-50 line-through" : ""}`}>
                    <td className="px-4 py-3 font-mono text-xs">{tx.txDate}</td>
                    <td className="px-4 py-3 font-medium">
                      {tx.customerName}
                      {tx.isReversed && (
                        <span className="ml-2 text-[10px] px-1.5 py-0.5 rounded bg-rose-500/15 text-rose-400">
                          REVERSED
                        </span>
                      )}
                    </td>
                    <td className="px-4 py-3">
                      <span
                        className={`text-[11px] px-2 py-0.5 rounded-full font-medium ${
                          tx.docKind === "PAYMENT_MADE"
                            ? "bg-sky-500/15 text-sky-400"
                            : "bg-emerald-500/15 text-emerald-400"
                        }`}
                      >
                        {tx.docKind === "PAYMENT_MADE" ? "Supplier Payment" : "Stock Purchase"}
                      </span>
                    </td>
                    <td className="px-4 py-3 text-xs text-muted">
                      {tx.items.length > 0 ? `${tx.items[0].name} (${tx.items.length})` : "Payment entry"}
                    </td>
                    <td className="px-4 py-3 text-right font-mono font-semibold">{formatRupees(tx.amountPaise)}</td>
                    <td className="px-4 py-3 text-right font-mono text-emerald-400">{formatRupees(tx.paidAmountPaise)}</td>
                    <td className="px-4 py-3 text-right font-mono text-muted">
                      {formatRupees(tx.inwardFreightPaise ?? tx.transportationCostPaise)}
                    </td>
                    <td className="px-4 py-3 text-right">
                      <button
                        onClick={() => setDetailTx(tx)}
                        className="p-1.5 rounded-lg bg-surface-hover text-brand hover:opacity-80"
                        title="View Purchase Details"
                      >
                        <Eye className="w-3.5 h-3.5" />
                      </button>
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
        {(purchasesQuery.data?.totalPages ?? 1) > 1 && (
          <div className="px-4 py-3 border-t border-border flex items-center justify-between text-xs text-muted">
            <span>
              Page {page} of {purchasesQuery.data?.totalPages}
            </span>
            <div className="flex gap-2">
              <button
                disabled={page <= 1}
                onClick={() => setPage((p) => p - 1)}
                className="p-1.5 rounded-lg border border-border disabled:opacity-40"
              >
                <ChevronLeft className="w-4 h-4" />
              </button>
              <button
                disabled={page >= (purchasesQuery.data?.totalPages ?? 1)}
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

      {/* Purchase Modal */}
      <Modal open={showModal} title="Record Stock Purchase" onClose={() => setShowModal(false)} maxWidthClass="max-w-2xl">
          <form
            onSubmit={(e: FormEvent) => {
              e.preventDefault();
              if (paidPaise > grandTotalPaise) {
                toast.error("Paid amount cannot exceed purchase bill total");
                return;
              }
              createMut.mutate();
            }}
            className="space-y-4"
          >
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-muted mb-1">Supplier *</label>
                <SupplierSearchSelect
                  value={supplierId}
                  required
                  allowClear={false}
                  onSelect={(s) => setSupplierId(s?.id || "")}
                />
                {suppliers.length === 0 && (
                  <p className="text-[11px] text-amber-400 mt-1">
                    No suppliers added yet. Add one in Suppliers page first.
                  </p>
                )}
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">Purchase Date</label>
                <input
                  type="date"
                  value={purchaseDate}
                  onChange={(e) => setPurchaseDate(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
            </div>

            <div className="space-y-2">
              <div className="flex items-center justify-between">
                <label className="text-xs font-medium text-muted">Items Purchased</label>
                <button
                  type="button"
                  onClick={() =>
                    setItems((p) => [...p, { itemId: "", name: "", qty: "1", unitCost: "", discount: "0" }])
                  }
                  className="text-xs text-brand hover:underline"
                >
                  + Add Product
                </button>
              </div>
              {items.map((it, idx) => {
                const selectedItem = invItems.find((i) => i.id === it.itemId);
                return (
                  <div key={idx} className="grid grid-cols-12 gap-2 items-center">
                    <div className="col-span-5">
                      <InventorySearchSelect
                        value={it.itemId}
                        required
                        allowClear={false}
                        onSelect={(found) => {
                          setItems((p) =>
                            p.map((r, i) =>
                              i === idx
                                ? {
                                    ...r,
                                    itemId: found?.id ?? "",
                                    name: found?.name ?? "",
                                    unitCost:
                                      r.unitCost ||
                                      (found?.avgCostPaise ? (found.avgCostPaise / 100).toString() : ""),
                                  }
                                : r,
                            ),
                          );
                        }}
                        placeholder="Search stock item..."
                      />
                    </div>
                    <input
                      required
                      type="number"
                      step="0.001"
                      placeholder={selectedItem ? `Qty (${selectedItem.unit})` : "Qty"}
                      value={it.qty}
                      onChange={(e) =>
                        setItems((p) => p.map((r, i) => (i === idx ? { ...r, qty: e.target.value } : r)))
                      }
                      className="col-span-2 px-2.5 py-2 rounded-xl bg-input border border-input-border text-xs"
                    />
                    <input
                      required
                      type="number"
                      step="0.01"
                      placeholder="Cost ₹"
                      value={it.unitCost}
                      onChange={(e) =>
                        setItems((p) => p.map((r, i) => (i === idx ? { ...r, unitCost: e.target.value } : r)))
                      }
                      className="col-span-2 px-2.5 py-2 rounded-xl bg-input border border-input-border text-xs"
                    />
                    <input
                      type="number"
                      step="0.01"
                      min="0"
                      placeholder="Disc ₹"
                      value={it.discount}
                      onChange={(e) =>
                        setItems((p) => p.map((r, i) => (i === idx ? { ...r, discount: e.target.value } : r)))
                      }
                      className="col-span-2 px-2.5 py-2 rounded-xl bg-input border border-input-border text-xs"
                    />
                    {items.length > 1 && (
                      <button
                        type="button"
                        onClick={() => setItems((p) => p.filter((_, i) => i !== idx))}
                        className="col-span-1 p-1.5 text-rose-400 hover:bg-rose-500/10 rounded-lg"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    )}
                  </div>
                );
              })}
            </div>

            <label className="flex items-center gap-2 text-xs cursor-pointer bg-background/60 p-2.5 rounded-xl border border-border">
              <Paperclip className="w-4 h-4 text-brand" />
              <span>{attId ? "Supplier bill attached ✓" : "Attach Supplier Bill Photo / PDF (optional)"}</span>
              <input
                type="file"
                accept="image/*,application/pdf"
                className="hidden"
                onChange={async (e: ChangeEvent<HTMLInputElement>) => {
                  const file = e.target.files?.[0];
                  e.target.value = "";
                  if (!file) return;
                  try {
                    const b64 = await fileToBase64(file);
                    const info = await ipc.storeAttachmentBase64(file.name, b64);
                    setAttId(info.id);
                    toast.success(`Attached ${info.originalFilename}`);
                  } catch (err) {
                    toast.error(parseIpcError(err));
                  }
                }}
              />
            </label>

            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
              <div>
                <label className="block text-xs text-muted mb-1">
                  Inward Transport Freight (₹)
                </label>
                <input
                  type="number"
                  step="0.01"
                  value={inwardFreight}
                  onChange={(e) => setInwardFreight(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
                <p className="text-[10px] text-muted mt-0.5">Added into product stock cost automatically</p>
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">Paid Now (₹)</label>
                <input
                  type="number"
                  step="0.01"
                  value={paidAmt}
                  onChange={(e) => setPaidAmt(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
              {paidPaise > 0 && (
                <div>
                  <label className="block text-xs text-muted mb-1">Payment Method *</label>
                  <select
                    value={paymentMethod}
                    onChange={(e) => setPaymentMethod(e.target.value as "cash" | "upi" | "bank")}
                    className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                  >
                    <option value="cash">Cash</option>
                    <option value="upi">UPI</option>
                    <option value="bank">Bank Transfer</option>
                  </select>
                </div>
              )}
            </div>

            <div>
              <button
                type="button"
                onClick={() => setShowMore((s) => !s)}
                className="text-xs text-brand hover:underline"
              >
                {showMore ? "Hide extra notes" : "+ Add bill number / notes"}
              </button>
              {showMore && (
                <input
                  placeholder="Supplier bill number or notes..."
                  value={notes}
                  onChange={(e) => setNotes(e.target.value)}
                  className="mt-2 w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              )}
            </div>

            <div className="p-3 rounded-xl bg-surface-hover flex flex-wrap justify-between items-center text-xs gap-2">
              <div>
                <span className="text-muted">Purchase Total: </span>
                <span className="font-mono font-bold text-foreground">{formatRupees(grandTotalPaise)}</span>
              </div>
              <div>
                <span className="text-muted">Added to Money to Pay: </span>
                <span className="font-mono font-bold text-amber-400">
                  {formatRupees(Math.max(0, grandTotalPaise - paidPaise))}
                </span>
              </div>
            </div>

            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setShowModal(false)}
                className="px-4 py-2 rounded-xl border border-border text-sm"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={createMut.isPending || paidPaise > grandTotalPaise}
                className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium disabled:opacity-50"
              >
                {createMut.isPending ? "Saving..." : "Save Purchase & Add Stock"}
              </button>
            </div>
          </form>
        </Modal>

      {/* Detail Modal */}
      <Modal open={Boolean(detailTx)} title="Purchase Details" onClose={() => setDetailTx(null)}>
        {detailTx && (
          <div className="space-y-3 text-sm">
            <div className="grid grid-cols-2 gap-2 text-xs">
              <div>
                <span className="text-muted">Supplier:</span> <strong>{detailTx.customerName}</strong>
              </div>
              <div>
                <span className="text-muted">Date:</span> <strong className="font-mono">{detailTx.txDate}</strong>
              </div>
              <div>
                <span className="text-muted">Total Bill:</span>{" "}
                <strong className="font-mono">{formatRupees(detailTx.amountPaise)}</strong>
              </div>
              <div>
                <span className="text-muted">Paid Now:</span>{" "}
                <strong className="font-mono text-emerald-400">{formatRupees(detailTx.paidAmountPaise)}</strong>
              </div>
            </div>
            {detailTx.items.length > 0 && (
              <div className="border-t border-border pt-2 space-y-1">
                {detailTx.items.map((it, i) => (
                  <div key={i} className="flex justify-between text-xs">
                    <span>
                      {it.name} ({formatMilli(it.qtyMilli)})
                    </span>
                    <span className="font-mono">{formatRupees(it.pricePaise)}/unit</span>
                  </div>
                ))}
              </div>
            )}
            {!detailTx.isReversed && detailTx.docKind !== "REVERSAL" && (
              <div className="pt-2 border-t border-border flex justify-end">
                <button
                  onClick={() => setShowReverseConfirm(true)}
                  className="flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-rose-500/15 text-rose-400 border border-rose-500/30 text-xs font-medium"
                >
                  <RotateCcw className="w-3.5 h-3.5" /> Reverse Mistaken Entry
                </button>
              </div>
            )}
          </div>
        )}
      </Modal>

      <Modal open={Boolean(showReverseConfirm && detailTx)} title="Reverse This Purchase?" onClose={() => setShowReverseConfirm(false)}>
          <div className="space-y-3 text-sm" data-sensitive-confirm="true">
            <p className="text-xs text-muted">
              This will create an audit-safe reversal entry, reduce supplier payable, and deduct the added stock.
            </p>
            <input
              required
              placeholder="Reason for reversal (e.g. Wrong supplier or wrong quantity)"
              value={reverseReason}
              onChange={(e) => setReverseReason(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
            <div className="flex justify-end gap-2">
              <button
                onClick={() => setShowReverseConfirm(false)}
                className="px-3 py-1.5 rounded-xl border border-border text-xs"
              >
                Cancel
              </button>
              <button
                disabled={reverseReason.trim().length < 3 || reverseMut.isPending}
                onClick={() => reverseMut.mutate()}
                className="px-3 py-1.5 rounded-xl bg-rose-600 text-white text-xs font-medium disabled:opacity-50"
              >
                Confirm Reversal
              </button>
            </div>
          </div>
        </Modal>
    </div>
  );
}
