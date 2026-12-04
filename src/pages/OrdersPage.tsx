import { useEffect, useRef, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ClipboardCheck,
  Plus,
  Truck,
  CheckCircle2,
  XCircle,
  Lock,
  Trash2,
} from "lucide-react";
import {
  calcLineAmountPaise,
  formatMilli,
  formatRupees,
  generateIdempotencyKey,
  ipc,
  paiseToRupeesInput,
  parseIpcError,
  parseQtyMilli,
  resolveAsyncAutofillPrice,
  rupeesToPaise,
  todayIST,
  type CustomerRecord,
  type InventoryItemRecord,
  type OrderRecord,
  type ProductPriceContext,
} from "../lib/ipc";
import { Modal } from "../components/Modal";
import { ExportActionButtons } from "../components/ExportActionButtons";
import { CustomerSearchSelect } from "../components/CustomerSearchSelect";
import { InventorySearchSelect } from "../components/InventorySearchSelect";

interface OrderDraftLine {
  key: string;
  itemId: string;
  name: string;
  qtyStr: string;
  priceRupees: string;
  hsnCode: string;
  ctx?: ProductPriceContext;
  priceEdited?: boolean;
  priceSyncSeq?: number;
}

function emptyOrderLine(): OrderDraftLine {
  return {
    key: `${Date.now()}_${Math.random()}`,
    itemId: "",
    name: "",
    qtyStr: "1",
    priceRupees: "",
    hsnCode: "",
  };
}

export function OrdersPage() {
  const qc = useQueryClient();
  const [statusFilter, setStatusFilter] = useState("");
  const [banner, setBanner] = useState<{ kind: "ok" | "err"; msg: string } | null>(null);

  // Create Order Modal
  const [createOpen, setCreateOpen] = useState(false);
  const [customerId, setCustomerId] = useState("");
  const priceSyncSeqRef = useRef(0);
  const [orderDate, setOrderDate] = useState(todayIST());
  const [expectedDate, setExpectedDate] = useState("");
  const [reserveStock, setReserveStock] = useState(true);
  const [advanceRupees, setAdvanceRupees] = useState("0");
  const [advMethod, setAdvMethod] = useState("cash");
  const [orderNotes, setOrderNotes] = useState("");
  const [lines, setLines] = useState<OrderDraftLine[]>([emptyOrderLine()]);
  const [idemKey, setIdemKey] = useState(() => generateIdempotencyKey());

  // Dispatch Modal
  const [dispatchTarget, setDispatchTarget] = useState<OrderRecord | null>(null);
  const [dispatchQtys, setDispatchQtys] = useState<Record<string, string>>({});
  const [dispFreight, setDispFreight] = useState("0");
  const [dispPaid, setDispPaid] = useState("0");
  const [dispMethod, setDispMethod] = useState("cash");
  const [dispDate, setDispDate] = useState(todayIST());
  const [dispNotes, setDispNotes] = useState("");
  const [dispIdemKey, setDispIdemKey] = useState(() => generateIdempotencyKey());

  // Cancel Modal
  const [cancelTarget, setCancelTarget] = useState<OrderRecord | null>(null);
  const [cancelReason, setCancelReason] = useState("");
  const [refundMethod, setRefundMethod] = useState("");

  const ordersQuery = useQuery({
    queryKey: ["orders-list", statusFilter],
    queryFn: () => ipc.listOrders(statusFilter || undefined, undefined, 200),
  });

  const invalidateAll = () => {
    void qc.invalidateQueries({ queryKey: ["orders-list"] });
    void qc.invalidateQueries({ queryKey: ["inventory"] });
    void qc.invalidateQueries({ queryKey: ["inventory-selector"] });
    void qc.invalidateQueries({ queryKey: ["inventory-search-select"] });
    void qc.invalidateQueries({ queryKey: ["sales-list"] });
    void qc.invalidateQueries({ queryKey: ["customers"] });
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    void qc.invalidateQueries({ queryKey: ["advanced-analytics"] });
    void qc.invalidateQueries({ queryKey: ["purchase-plan"] });
    void qc.invalidateQueries({ queryKey: ["manufacturing-requirements"] });
    void qc.invalidateQueries({ queryKey: ["plan-staleness"] });
    void qc.invalidateQueries({ queryKey: ["product-cost-analysis"] });
    void qc.invalidateQueries({ queryKey: ["accounts-coa"] });
    void qc.invalidateQueries({ queryKey: ["accounts-pnl"] });
    void qc.invalidateQueries({ queryKey: ["accounts-bs"] });
    void qc.invalidateQueries({ queryKey: ["accounts-tb"] });
    void qc.invalidateQueries({ queryKey: ["accounts-daybook"] });
    void qc.invalidateQueries({ queryKey: ["accounts-gl"] });
    void qc.invalidateQueries({ queryKey: ["accounts-cf"] });
  };

  // Refresh per-customer price history when customer changes
  useEffect(() => {
    if (!createOpen) return;
    lines.forEach(async (l) => {
      if (!l.itemId) return;
      try {
        const ctx = await ipc.getProductPriceContext(customerId || undefined, l.itemId);
        setLines((prev) => prev.map((row) => (row.key === l.key ? { ...row, ctx } : row)));
      } catch {
        // Ignore transient lookup error
      }
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [customerId, createOpen]);

  const handleSelectItem = async (rowKey: string, item: InventoryItemRecord | null) => {
    const reqSeq = ++priceSyncSeqRef.current;
    if (!item) {
      setLines((prev) =>
        prev.map((l) =>
          l.key === rowKey
            ? { ...l, itemId: "", name: "", priceRupees: "", hsnCode: "", ctx: undefined, priceEdited: false, priceSyncSeq: reqSeq }
            : l,
        ),
      );
      return;
    }
    const basePaise = item.defaultSellPricePaise ?? 0;
    const initialAutoPrice = basePaise > 0 ? paiseToRupeesInput(basePaise) : "";
    setLines((prev) =>
      prev.map((l) =>
        l.key === rowKey
          ? {
              ...l,
              itemId: item.id,
              name: item.name,
              hsnCode: item.hsnCode || "",
              priceRupees: initialAutoPrice || l.priceRupees,
              ctx: undefined,
              priceEdited: false,
              priceSyncSeq: reqSeq,
            }
          : l,
      ),
    );
    let ctx: ProductPriceContext | undefined;
    try {
      ctx = await ipc.getProductPriceContext(customerId || undefined, item.id);
    } catch {
      ctx = undefined;
    }
    if (!ctx) return;
    const defaultPrice = ctx.defaultSellPricePaise ?? basePaise;
    setLines((prev) =>
      prev.map((l) =>
        l.key === rowKey && l.itemId === item.id && l.priceSyncSeq === reqSeq
          ? {
              ...l,
              ctx,
              priceRupees: resolveAsyncAutofillPrice({
                currentPrice: l.priceRupees,
                initialAutoPrice,
                resolvedPricePaise: defaultPrice,
                priceEdited: l.priceEdited,
                priceRowTag: `order-${rowKey}`,
                formatPaise: paiseToRupeesInput,
              }),
            }
          : l,
      ),
    );
  };

  const createMut = useMutation({
    mutationFn: () =>
      ipc.createOrder({
        customerId,
        orderDate,
        expectedDeliveryDate: expectedDate || undefined,
        reserveStock,
        advancePaidPaise: rupeesToPaise(advanceRupees),
        advancePaymentMethod: rupeesToPaise(advanceRupees) > 0 ? advMethod : undefined,
        items: lines
          .filter((l) => l.name.trim() && parseQtyMilli(l.qtyStr) > 0)
          .map((l) => ({
            itemId: l.itemId || undefined,
            name: l.name.trim(),
            orderedQtyMilli: parseQtyMilli(l.qtyStr),
            agreedPricePaise: rupeesToPaise(l.priceRupees),
            hsnCode: l.hsnCode.trim() || undefined,
          })),
        notes: orderNotes.trim() || undefined,
        idempotencyKey: idemKey,
      }),
    onSuccess: (ord) => {
      setCreateOpen(false);
      setBanner({
        kind: "ok",
        msg: `Order ${ord.orderNo} created (${formatRupees(ord.totalAmountPaise)}). ${
          ord.reserveStock ? "Stock reserved." : "No stock reserved."
        }`,
      });
      setIdemKey(generateIdempotencyKey());
      invalidateAll();
    },
    onError: (err) => setBanner({ kind: "err", msg: parseIpcError(err) }),
  });

  const dispatchMut = useMutation({
    mutationFn: () => {
      if (!dispatchTarget) throw new Error("No order selected.");
      const items = dispatchTarget.items
        .map((it) => ({
          orderItemId: it.id,
          dispatchQtyMilli: parseQtyMilli(dispatchQtys[it.id] || "0"),
        }))
        .filter((it) => it.dispatchQtyMilli > 0);
      return ipc.dispatchOrder({
        orderId: dispatchTarget.id,
        dispatchDate: dispDate,
        outwardFreightPaise: rupeesToPaise(dispFreight),
        paidOnDispatchPaise: rupeesToPaise(dispPaid),
        paymentMethod: rupeesToPaise(dispPaid) > 0 ? dispMethod : undefined,
        items,
        notes: dispNotes.trim() || undefined,
        idempotencyKey: dispIdemKey,
      });
    },
    onSuccess: (ord) => {
      setDispatchTarget(null);
      setBanner({
        kind: "ok",
        msg: `Order ${ord.orderNo} updated (${ord.status}). Sale recorded and reserved stock released automatically.`,
      });
      setDispIdemKey(generateIdempotencyKey());
      invalidateAll();
    },
    onError: (err) => setBanner({ kind: "err", msg: parseIpcError(err) }),
  });

  const deliverMut = useMutation({
    mutationFn: (id: string) => ipc.confirmOrderDelivery(id),
    onSuccess: (ord) => {
      setBanner({ kind: "ok", msg: `Order ${ord.orderNo} marked as Delivered.` });
      invalidateAll();
    },
    onError: (err) => setBanner({ kind: "err", msg: parseIpcError(err) }),
  });

  const cancelMut = useMutation({
    mutationFn: () => {
      if (!cancelTarget) throw new Error("No order selected.");
      return ipc.cancelOrder({
        orderId: cancelTarget.id,
        reason: cancelReason.trim() || undefined,
        refundAdvanceMethod: refundMethod || undefined,
      });
    },
    onSuccess: (ord) => {
      setCancelTarget(null);
      setBanner({
        kind: "ok",
        msg: `Order ${ord.orderNo} cancelled and all reserved stock released.`,
      });
      invalidateAll();
    },
    onError: (err) => setBanner({ kind: "err", msg: parseIpcError(err) }),
  });

  const allOrders = ordersQuery.data ?? [];
  const openOrders = allOrders.filter((o) =>
    ["PENDING", "CONFIRMED", "PARTIALLY_DISPATCHED"].includes(o.status),
  );
  const totalOpenVal = openOrders.reduce(
    (s, o) => s + Math.max(0, o.totalAmountPaise - o.dispatchedAmountPaise),
    0,
  );
  const totalAdvVal = openOrders.reduce((s, o) => s + o.advancePaidPaise, 0);

  const draftTotal = lines.reduce(
    (s, l) => s + calcLineAmountPaise(parseQtyMilli(l.qtyStr), rupeesToPaise(l.priceRupees)),
    0,
  );

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight flex items-center gap-2">
            <ClipboardCheck className="w-6 h-6 text-brand" />
            Orders & Delivery
          </h1>
          <p className="text-sm text-muted">
            Reserve stock for confirmed customer orders, track advance payments, and ship full or partial dispatches.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <ExportActionButtons
            onExport={(kind) => {
              const f = { status: statusFilter || undefined };
              return kind === "xlsx" ? ipc.exportOrdersXlsx(f) : ipc.exportOrdersPdf(f);
            }}
            onError={(msg) => setBanner({ kind: "err", msg })}
          />
          <button
            type="button"
            onClick={() => {
              setCustomerId("");
              setOrderDate(todayIST());
              setExpectedDate("");
              setReserveStock(true);
              setAdvanceRupees("0");
              setAdvMethod("upi");
              setOrderNotes("");
              setLines([emptyOrderLine()]);
              setIdemKey(generateIdempotencyKey());
              setCreateOpen(true);
            }}
            className="flex items-center gap-2 px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold hover:bg-brand-hover"
          >
            <Plus className="w-4 h-4" />
            New Customer Order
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
          <div className="text-xs text-muted">Open Orders to Ship</div>
          <div className="text-2xl font-bold mt-1">{openOrders.length}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Pending Order Value</div>
          <div className="text-2xl font-bold mt-1 font-mono text-brand">{formatRupees(totalOpenVal)}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Customer Advances on Open Orders</div>
          <div className="text-2xl font-bold mt-1 font-mono text-emerald-400">{formatRupees(totalAdvVal)}</div>
        </div>
      </div>

      {/* Filter Bar */}
      <div className="flex flex-wrap gap-2">
        {["", "PENDING", "CONFIRMED", "PARTIALLY_DISPATCHED", "DISPATCHED", "DELIVERED", "CANCELLED"].map((st) => (
          <button
            key={st || "ALL"}
            type="button"
            onClick={() => setStatusFilter(st)}
            className={`px-3 py-1.5 rounded-xl text-xs font-medium border ${
              statusFilter === st
                ? "bg-brand text-white border-brand"
                : "border-border text-muted hover:text-foreground"
            }`}
          >
            {st ? st.replace(/_/g, " ") : "All Orders"}
          </button>
        ))}
      </div>

      {/* Orders Table */}
      <div className="rounded-2xl bg-surface border border-border overflow-hidden">
        <div className="overflow-x-auto">
          <table className="w-full text-sm">
            <thead className="text-xs text-muted bg-background/50 border-b border-border">
              <tr>
                <th className="p-3 text-left">Order #</th>
                <th className="p-3 text-left">Customer</th>
                <th className="p-3 text-left">Order / Due Date</th>
                <th className="p-3 text-right">Order Total</th>
                <th className="p-3 text-right">Advance</th>
                <th className="p-3 text-right">Dispatched</th>
                <th className="p-3 text-center">Status</th>
                <th className="p-3 text-right">Actions</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border/50">
              {allOrders.length === 0 ? (
                <tr>
                  <td colSpan={8} className="p-8 text-center text-muted">
                    No customer orders found.
                  </td>
                </tr>
              ) : (
                allOrders.map((ord) => (
                  <tr key={ord.id}>
                    <td className="p-3 font-mono text-xs">{ord.orderNo}</td>
                    <td className="p-3 font-medium">
                      <div>{ord.customerName}</div>
                      <div className="text-[11px] text-muted">
                        {ord.items.map((it) => `${it.name} (${formatMilli(it.dispatchedQtyMilli)}/${formatMilli(it.orderedQtyMilli)})`).join(", ")}
                      </div>
                    </td>
                    <td className="p-3 text-xs">
                      <div>{ord.orderDate}</div>
                      {ord.expectedDeliveryDate && <div className="text-muted">Due {ord.expectedDeliveryDate}</div>}
                    </td>
                    <td className="p-3 text-right font-mono">{formatRupees(ord.totalAmountPaise)}</td>
                    <td className="p-3 text-right font-mono text-emerald-400">
                      {ord.advancePaidPaise > 0 ? formatRupees(ord.advancePaidPaise) : "—"}
                    </td>
                    <td className="p-3 text-right font-mono">{formatRupees(ord.dispatchedAmountPaise)}</td>
                    <td className="p-3 text-center">
                      <span
                        className={`text-[11px] px-2 py-0.5 rounded-full font-semibold ${
                          ord.status === "DELIVERED"
                            ? "bg-emerald-500/15 text-emerald-300"
                            : ord.status === "CANCELLED"
                            ? "bg-rose-500/15 text-rose-300"
                            : ord.status === "DISPATCHED"
                            ? "bg-blue-500/15 text-blue-300"
                            : "bg-amber-500/15 text-amber-300"
                        }`}
                      >
                        {ord.status.replace(/_/g, " ")}
                      </span>
                    </td>
                    <td className="p-3 text-right space-x-2 whitespace-nowrap">
                      {["PENDING", "CONFIRMED", "PARTIALLY_DISPATCHED"].includes(ord.status) && (
                        <button
                          type="button"
                          onClick={() => {
                            setDispatchTarget(ord);
                            const init: Record<string, string> = {};
                            ord.items.forEach((it) => {
                              init[it.id] = formatMilli(it.remainingQtyMilli);
                            });
                            setDispatchQtys(init);
                            setDispFreight("0");
                            setDispPaid("0");
                            setDispNotes("");
                            setDispIdemKey(generateIdempotencyKey());
                          }}
                          className="inline-flex items-center gap-1 text-xs px-2.5 py-1 rounded-lg bg-brand/15 text-brand font-semibold"
                        >
                          <Truck className="w-3.5 h-3.5" />
                          Send Products
                        </button>
                      )}
                      {ord.status === "DISPATCHED" && (
                        <button
                          type="button"
                          disabled={deliverMut.isPending}
                          onClick={() => deliverMut.mutate(ord.id)}
                          className="inline-flex items-center gap-1 text-xs px-2.5 py-1 rounded-lg bg-emerald-500/15 text-emerald-300 font-semibold disabled:opacity-50"
                        >
                          <CheckCircle2 className="w-3.5 h-3.5" />
                          Mark Delivered
                        </button>
                      )}
                      {["PENDING", "CONFIRMED", "PARTIALLY_DISPATCHED"].includes(ord.status) && (
                        <button
                          type="button"
                          onClick={() => {
                            setCancelTarget(ord);
                            setCancelReason("");
                            setRefundMethod("");
                          }}
                          className="inline-flex items-center gap-1 text-xs px-2 py-1 rounded-lg bg-rose-500/15 text-rose-300"
                        >
                          <XCircle className="w-3.5 h-3.5" />
                          Cancel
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

      {/* Create Order Modal */}
      <Modal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        title="New Customer Order"
        maxWidthClass="max-w-3xl"
      >
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            createMut.mutate();
          }}
          className="space-y-4"
        >
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div className="sm:col-span-1">
              <label className="text-xs text-muted block mb-1">Customer</label>
              <CustomerSearchSelect
                value={customerId}
                onSelect={(c: CustomerRecord | null) => setCustomerId(c?.id ?? "")}
                required
              />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Order Date</label>
              <input
                type="date"
                value={orderDate}
                onChange={(e) => setOrderDate(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Expected Delivery Date</label>
              <input
                type="date"
                value={expectedDate}
                onChange={(e) => setExpectedDate(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>

          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <span className="text-xs font-semibold uppercase text-muted">Order Products</span>
              <button
                type="button"
                onClick={() => setLines((prev) => [...prev, emptyOrderLine()])}
                className="text-xs text-brand font-semibold hover:underline"
              >
                + Add Product
              </button>
            </div>
            {lines.map((line, idx) => (
              <div key={line.key} className="p-3 rounded-xl bg-background border border-border space-y-2">
                <div className="grid grid-cols-12 gap-2 items-center">
                  <div className="col-span-6">
                    <InventorySearchSelect
                      value={line.itemId}
                      onSelect={(it) => void handleSelectItem(line.key, it)}
                    />
                  </div>
                  <div className="col-span-2">
                    <input
                      type="number"
                      step="0.001"
                      min="0.001"
                      value={line.qtyStr}
                      onChange={(e) =>
                        setLines((prev) =>
                          prev.map((row, rIdx) => (rIdx === idx ? { ...row, qtyStr: e.target.value } : row)),
                        )
                      }
                      placeholder="Qty"
                      className="w-full px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                  </div>
                  <div className="col-span-3">
                    <input
                      type="number"
                      step="0.01"
                      min="0"
                      data-price-row={`order-${line.key}`}
                      value={line.priceRupees}
                      onChange={(e) =>
                        setLines((prev) =>
                          prev.map((row, rIdx) =>
                            rIdx === idx ? { ...row, priceRupees: e.target.value, priceEdited: true } : row,
                          ),
                        )
                      }
                      placeholder="Rate (₹)"
                      className="w-full px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                  </div>
                  <div className="col-span-1 text-right">
                    {lines.length > 1 && (
                      <button
                        type="button"
                        onClick={() => setLines((prev) => prev.filter((_, rIdx) => rIdx !== idx))}
                        className="p-1.5 text-rose-400 hover:bg-rose-500/10 rounded-lg"
                      >
                        <Trash2 className="w-4 h-4" />
                      </button>
                    )}
                  </div>
                </div>
                {line.ctx && (
                  <div className="text-[11px] flex flex-wrap gap-3 text-muted">
                    <span>Available stock: {formatMilli(line.ctx.availableStockMilli)} {line.ctx.unit}</span>
                    <span>Default price: {formatRupees(line.ctx.defaultSellPricePaise)}</span>
                    <span>
                      {line.ctx.lastCustomerPricePaise !== undefined && line.ctx.lastCustomerPricePaise !== null
                        ? `Last sold to this customer at ${formatRupees(line.ctx.lastCustomerPricePaise)} (${line.ctx.lastCustomerSaleDate})`
                        : "First sale of this product to this customer"}
                    </span>
                  </div>
                )}
              </div>
            ))}
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 items-end">
            <label className="flex items-center gap-2 p-2.5 rounded-xl bg-background border border-border text-xs cursor-pointer">
              <input
                type="checkbox"
                checked={reserveStock}
                onChange={(e) => setReserveStock(e.target.checked)}
              />
              <Lock className="w-3.5 h-3.5 text-amber-400" />
              <span>Reserve stock for this order</span>
            </label>
            <div>
              <label className="text-xs text-muted block mb-1">Advance Received (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                value={advanceRupees}
                onChange={(e) => setAdvanceRupees(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Advance Method</label>
              <select
                value={advMethod}
                onChange={(e) => setAdvMethod(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="cash">Cash</option>
                <option value="upi">UPI</option>
                <option value="bank">Bank Transfer</option>
              </select>
            </div>
          </div>

          <div className="flex items-center justify-between pt-2 border-t border-border">
            <div className="text-sm font-semibold">
              Total Order Value: <span className="font-mono text-brand">{formatRupees(draftTotal)}</span>
            </div>
            <div className="flex gap-2">
              <button
                type="button"
                onClick={() => setCreateOpen(false)}
                className="px-4 py-2 rounded-xl border border-border text-sm"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={createMut.isPending}
                className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold"
              >
                {createMut.isPending ? "Saving..." : "Confirm Order"}
              </button>
            </div>
          </div>
        </form>
      </Modal>

      {/* Dispatch Modal */}
      <Modal
        open={Boolean(dispatchTarget)}
        onClose={() => setDispatchTarget(null)}
        title={`Dispatch Products — ${dispatchTarget?.orderNo ?? ""}`}
        maxWidthClass="max-w-xl"
      >
        <form
          onSubmit={(e) => {
            e.preventDefault();
            dispatchMut.mutate();
          }}
          className="space-y-4"
        >
          <p className="text-xs text-muted">
            Enter quantities to ship now (leave full amount to complete order, or reduce for partial dispatch). Any customer advance will apply automatically to the bill.
          </p>
          <div className="space-y-2">
            {dispatchTarget?.items.map((it) => (
              <div key={it.id} className="flex items-center justify-between gap-3 p-2.5 rounded-xl bg-background border border-border">
                <div>
                  <div className="text-sm font-medium">{it.name}</div>
                  <div className="text-[11px] text-muted">
                    Remaining: {formatMilli(it.remainingQtyMilli)} @ {formatRupees(it.agreedPricePaise)}
                  </div>
                </div>
                <input
                  type="number"
                  step="0.001"
                  min="0"
                  max={formatMilli(it.remainingQtyMilli)}
                  value={dispatchQtys[it.id] ?? "0"}
                  onChange={(e) => setDispatchQtys((prev) => ({ ...prev, [it.id]: e.target.value }))}
                  className="w-28 px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-sm text-right font-mono"
                />
              </div>
            ))}
          </div>
          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="text-xs text-muted block mb-1">Dispatch Date</label>
              <input
                type="date"
                value={dispDate}
                onChange={(e) => setDispDate(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Freight (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                value={dispFreight}
                onChange={(e) => setDispFreight(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Extra Cash Received (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                value={dispPaid}
                onChange={(e) => setDispPaid(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          {rupeesToPaise(dispPaid) > 0 && (
            <div>
              <label className="text-xs text-muted block mb-1">Payment Method</label>
              <select
                value={dispMethod}
                onChange={(e) => setDispMethod(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="cash">Cash</option>
                <option value="upi">UPI</option>
                <option value="bank">Bank Transfer</option>
              </select>
            </div>
          )}
          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => setDispatchTarget(null)} className="px-4 py-2 rounded-xl border border-border text-sm">
              Close
            </button>
            <button type="submit" disabled={dispatchMut.isPending} className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold">
              {dispatchMut.isPending ? "Shipping..." : "Confirm Dispatch & Record Sale"}
            </button>
          </div>
        </form>
      </Modal>

      {/* Cancel Order Modal */}
      <Modal
        open={Boolean(cancelTarget)}
        onClose={() => setCancelTarget(null)}
        title={`Cancel Order ${cancelTarget?.orderNo ?? ""}`}
        maxWidthClass="max-w-md"
      >
        <form
          onSubmit={(e) => {
            e.preventDefault();
            cancelMut.mutate();
          }}
          className="space-y-4"
        >
          <p className="text-xs text-muted">
            Cancelling releases all reserved stock back to available inventory.
          </p>
          <input
            value={cancelReason}
            onChange={(e) => setCancelReason(e.target.value)}
            placeholder="Reason for cancelling..."
            className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
          />
          {(cancelTarget?.advancePaidPaise ?? 0) > 0 && (
            <div>
              <label className="text-xs text-muted block mb-1">Refund Customer Advance ({formatRupees(cancelTarget?.advancePaidPaise ?? 0)})?</label>
              <select
                value={refundMethod}
                onChange={(e) => setRefundMethod(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="">Keep advance credit with business</option>
                <option value="cash">Refund by Cash</option>
                <option value="upi">Refund by UPI</option>
                <option value="bank">Refund by Bank Transfer</option>
              </select>
            </div>
          )}
          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => setCancelTarget(null)} className="px-4 py-2 rounded-xl border border-border text-sm">
              Keep Order
            </button>
            <button type="submit" disabled={cancelMut.isPending} className="px-4 py-2 rounded-xl bg-rose-600 text-white text-sm font-semibold">
              {cancelMut.isPending ? "Cancelling..." : "Cancel Order"}
            </button>
          </div>
        </form>
      </Modal>
    </div>
  );
}
