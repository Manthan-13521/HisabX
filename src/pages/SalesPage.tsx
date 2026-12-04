import { useEffect, useRef, useState, type ChangeEvent, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router-dom";
import {
  ShoppingCart,
  Plus,
  Trash2,
  Paperclip,
  Eye,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  RotateCcw,
} from "lucide-react";
import toast from "react-hot-toast";
import { AttachmentViewer } from "../components/AttachmentViewer";
import { CustomerSearchSelect } from "../components/CustomerSearchSelect";
import { DateRangePickerPopover } from "../components/DateRangePickerPopover";
import { ExportActionButtons } from "../components/ExportActionButtons";
import { InventorySearchSelect } from "../components/InventorySearchSelect";
import { Modal } from "../components/Modal";
import {
  calcLineAmountPaise,
  fileToBase64,
  formatMilli,
  formatRupees,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  parseQtyMilli,
  resolveAsyncAutofillPrice,
  rupeesToPaise,
  todayIST,
  type InventoryItemRecord,
  type ProductPriceContext,
  type TransactionRecord,
} from "../lib/ipc";
import { useShortcutListener } from "../lib/shortcuts";

interface SaleDraftItem {
  itemId: string;
  name: string;
  qty: string;
  price: string;
  hsnCode?: string;
  priceEdited?: boolean;
  priceSyncSeq?: number;
}

const emptyDraftItem = (): SaleDraftItem => ({ itemId: "", name: "", qty: "1", price: "" });

export function SalesPage() {
  const qc = useQueryClient();
  const [searchParams, setSearchParams] = useSearchParams();
  const [startDate, setStartDate] = useState("");
  const [endDate, setEndDate] = useState("");
  const [filterCustomerId, setFilterCustomerId] = useState("");
  const [page, setPage] = useState(1);
  const [showModal, setShowModal] = useState(false);
  const [detailSale, setDetailSale] = useState<TransactionRecord | null>(null);
  const [viewAttId, setViewAttId] = useState<string | null>(null);
  const [showReverseConfirm, setShowReverseConfirm] = useState(false);
  const [reverseReason, setReverseReason] = useState("");

  const [customerId, setCustomerId] = useState("");
  const [saleType, setSaleType] = useState<"sent" | "received">("sent");

  const [saleDate, setSaleDate] = useState(todayIST());
  const [items, setItems] = useState<SaleDraftItem[]>([emptyDraftItem()]);
  const [transportCost, setTransportCost] = useState("0");
  const [paidAmt, setPaidAmt] = useState("0");
  const [paymentMethod, setPaymentMethod] = useState<"cash" | "upi" | "bank">("cash");
  const [notes, setNotes] = useState("");
  const [attId, setAttId] = useState<string | undefined>();
  const [draftIdemKey, setDraftIdemKey] = useState(() => generateIdempotencyKey());
  const [priceContexts, setPriceContexts] = useState<Record<string, ProductPriceContext>>({});
  const priceSyncSeqRef = useRef(0);
  const selectedItemIdsKey = items.map((it) => it.itemId).filter(Boolean).join(",");

  const openNewSaleModal = (type: "sent" | "received" = "sent") => {
    setSaleType(type);
    setDraftIdemKey(generateIdempotencyKey());
    setShowModal(true);
  };

  useEffect(() => {
    if (searchParams.get("shortcut") === "new") {
      const t = searchParams.get("type") === "received" ? "received" : "sent";
      openNewSaleModal(t);
      setSearchParams({}, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  useEffect(() => {
    if (!showModal || !selectedItemIdsKey) return;
    const uniqueIds = Array.from(new Set(selectedItemIdsKey.split(",")));
    uniqueIds.forEach(async (itemId) => {
      try {
        const ctx = await ipc.getProductPriceContext(customerId || undefined, itemId);
        setPriceContexts((prev) => ({ ...prev, [itemId]: ctx }));
      } catch {
        // Ignore transient price context lookup error
      }
    });
  }, [customerId, showModal, selectedItemIdsKey]);

  useShortcutListener("new_sale", () => openNewSaleModal("sent"));
  useShortcutListener("new_record", () => openNewSaleModal("sent"));

  const filter = {
    category: "SALE",
    customerId: filterCustomerId || undefined,
    startDate: startDate || undefined,
    endDate: endDate || undefined,
    page,
    limit: 25,
  };

  const salesQuery = useQuery({
    queryKey: ["sales-list", filter],
    queryFn: () => ipc.listTransactions(filter),
  });

  const stockQuery = useQuery({
    queryKey: ["inventory-selector"],
    queryFn: () => ipc.getInventory(undefined, 1, 200),
  });

  const invalidateAll = () => {
    void qc.invalidateQueries({ queryKey: ["sales-list"] });
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    void qc.invalidateQueries({ queryKey: ["customers"] });
    void qc.invalidateQueries({ queryKey: ["inventory"] });
    void qc.invalidateQueries({ queryKey: ["inventory-selector"] });
    void qc.invalidateQueries({ queryKey: ["inventory-search-select"] });
    void qc.invalidateQueries({ queryKey: ["inventory-history"] });
    void qc.invalidateQueries({ queryKey: ["advanced-analytics"] });
    void qc.invalidateQueries({ queryKey: ["payments-list"] });
    void qc.invalidateQueries({ queryKey: ["purchase-plan"] });
    void qc.invalidateQueries({ queryKey: ["manufacturing-requirements"] });
    void qc.invalidateQueries({ queryKey: ["plan-staleness"] });
    void qc.invalidateQueries({ queryKey: ["product-cost-analysis"] });
  };

  const createMut = useMutation({
    mutationFn: () =>
      ipc.postSaleV2({
        customerId,
        saleType,
        items: items.map((it) => ({
          itemId: it.itemId || undefined,
          name: it.name.trim(),
          qtyMilli: parseQtyMilli(it.qty),
          pricePaise: rupeesToPaise(it.price),
          hsnCode: it.hsnCode || undefined,
        })),
        outwardFreightPaise: rupeesToPaise(transportCost),
        paidAmountPaise: rupeesToPaise(paidAmt),
        paymentMethod: rupeesToPaise(paidAmt) > 0 ? paymentMethod : undefined,
        date: saleDate,
        receiptAttachmentId: attId,
        notes: notes.trim() || undefined,
        docKind: "SALE",
        idempotencyKey: draftIdemKey,
      }),
    onSuccess: () => {
      toast.success("Sale recorded — stock, balance & profit updated");
      setShowModal(false);
      setCustomerId("");
      setItems([emptyDraftItem()]);
      setTransportCost("0");
      setPaidAmt("0");
      setPaymentMethod("cash");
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
      if (!detailSale) throw new Error("No sale selected");
      return ipc.reverseTransaction({
        originalTxId: detailSale.id,
        reason: reverseReason.trim() || "Owner reversed sale entry",
        idempotencyKey: revIdemKey,
      });
    },
    onSuccess: () => {
      toast.success("Sale reversed & stock/balance restored");
      setShowReverseConfirm(false);
      setDetailSale(null);
      setReverseReason("");
      setRevIdemKey(generateIdempotencyKey());
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const handleReceiptSelect = async (e: ChangeEvent<HTMLInputElement>) => {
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
  };

  const invItems: InventoryItemRecord[] = stockQuery.data?.items ?? [];
  const itemsSubtotalPaise = items.reduce(
    (s, it) => s + calcLineAmountPaise(parseQtyMilli(it.qty), rupeesToPaise(it.price)),
    0
  );
  const draftTotal = itemsSubtotalPaise + rupeesToPaise(transportCost);
  const paidPaise = rupeesToPaise(paidAmt);
  const paidExceedsTotal = paidPaise > draftTotal;

  let estCogsPaise = 0;
  let costedLines = 0;
  let stockShortfallMsg = "";
  for (const it of items) {
    const inv = it.itemId ? invItems.find((x) => x.id === it.itemId) : undefined;
    if (inv) {
      const qtyMilli = parseQtyMilli(it.qty);
      const availMilli = inv.availableStockMilli ?? inv.currentStockMilli;
      if (saleType === "sent" && qtyMilli > availMilli) {
        stockShortfallMsg = `Only ${formatMilli(availMilli)} ${inv.unit} of ${inv.name} available${inv.reservedStockMilli > 0 ? ` (${formatMilli(inv.reservedStockMilli)} reserved for orders)` : ""}`;
      }
      if ((inv.avgCostPaise ?? 0) > 0) {
        estCogsPaise += calcLineAmountPaise(qtyMilli, inv.avgCostPaise ?? 0);
        costedLines += 1;
      }
    }
  }
  const estGrossProfitPaise = itemsSubtotalPaise - estCogsPaise;

  return (
    <div className="space-y-5 max-w-7xl mx-auto">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2">
            <ShoppingCart className="w-6 h-6 text-brand" /> Sales Ledger
          </h1>
          <p className="text-sm text-muted">Sent & Received goods ledger entries</p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <div className="w-56">
            <CustomerSearchSelect
              value={filterCustomerId}
              onSelect={(c) => {
                setFilterCustomerId(c?.id || "");
                setPage(1);
              }}
              placeholder="Filter by customer..."
            />
          </div>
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
                ? ipc.exportSalesRegisterXlsx(filter)
                : ipc.exportSalesRegisterPdf(filter)
            }
          />
          <button
            onClick={() => openNewSaleModal("sent")}
            className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium hover:opacity-90"
          >
            <Plus className="w-4 h-4" /> New Sale Entry
          </button>
        </div>
      </div>

      <div className="rounded-2xl bg-surface border border-border overflow-hidden">
        <div className="overflow-x-auto">
          <table className="w-full text-sm">
            <thead className="bg-background/60 text-xs text-muted uppercase border-b border-border">
              <tr>
                <th className="text-left px-4 py-3">Date</th>
                <th className="text-left px-4 py-3">Customer</th>
                <th className="text-left px-4 py-3">Items</th>
                <th className="text-left px-4 py-3">Direction</th>
                <th className="text-right px-4 py-3">Total Amount</th>
                <th className="text-right px-4 py-3">Paid Inline</th>
                <th className="text-right px-4 py-3">Balance Delta</th>
                <th className="text-center px-4 py-3">Receipt</th>
                <th className="text-right px-4 py-3">Details</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {salesQuery.isLoading ? (
                <tr>
                  <td colSpan={9} className="p-8 text-center text-muted">Loading sales...</td>
                </tr>
              ) : !salesQuery.data || salesQuery.data.data.length === 0 ? (
                <tr>
                  <td colSpan={9} className="p-8 text-center text-muted">No sales recorded yet.</td>
                </tr>
              ) : (
                salesQuery.data.data.map((tx) => (
                  <tr key={tx.id} className="hover:bg-surface-hover/50">
                    <td className="px-4 py-3 font-mono text-xs">{tx.txDate}</td>
                    <td className="px-4 py-3 font-medium">
                      <Link to={`/customers/${tx.customerId}`} className="hover:text-brand">
                        {tx.customerName}
                      </Link>
                    </td>
                    <td className="px-4 py-3 text-xs text-muted">
                      {tx.items.length} item{tx.items.length === 1 ? "" : "s"}
                      {tx.items[0] ? ` (${tx.items[0].name}${tx.items.length > 1 ? "…" : ""})` : ""}
                    </td>
                    <td className="px-4 py-3">
                      <span
                        className={`px-2 py-0.5 rounded text-xs font-medium ${
                          tx.transactionType === "sent"
                            ? "bg-brand/15 text-brand"
                            : "bg-amber-500/15 text-amber-400"
                        }`}
                      >
                        {tx.transactionType === "sent" ? "Sent" : "Received"}
                      </span>
                      {tx.isReversed && (
                        <span className="ml-1.5 px-1.5 py-0.5 rounded text-[10px] font-semibold bg-rose-500/15 text-rose-400">
                          Reversed
                        </span>
                      )}
                    </td>
                    <td className="px-4 py-3 text-right font-mono font-semibold">
                      {formatRupees(tx.amountPaise)}
                    </td>
                    <td className="px-4 py-3 text-right font-mono text-emerald-400">
                      {formatRupees(tx.paidAmountPaise)}
                    </td>
                    <td className="px-4 py-3 text-right font-mono">
                      {formatRupees(tx.amountPaise - tx.paidAmountPaise)}
                    </td>
                    <td className="px-4 py-3 text-center">
                      {tx.receiptAttachmentId ? (
                        <button
                          onClick={() => setViewAttId(tx.receiptAttachmentId!)}
                          className="text-brand hover:underline inline-flex items-center gap-1 text-xs"
                        >
                          <Eye className="w-3.5 h-3.5" /> View
                        </button>
                      ) : (
                        "—"
                      )}
                    </td>
                    <td className="px-4 py-3 text-right">
                      <button
                        onClick={() => setDetailSale(tx)}
                        aria-label={`View sale ${tx.id} details`}
                        className="p-1.5 rounded-lg bg-surface-hover hover:bg-brand/20 text-muted hover:text-brand"
                      >
                        <ChevronRight className="w-4 h-4" />
                      </button>
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
        {salesQuery.data && salesQuery.data.totalPages > 1 && (
          <div className="px-4 py-3 border-t border-border flex items-center justify-between text-xs text-muted">
            <span>
              Page {salesQuery.data.page} of {salesQuery.data.totalPages} ({salesQuery.data.total} total)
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
                disabled={page >= salesQuery.data.totalPages}
                onClick={() => setPage((p) => p + 1)}
                className="p-1.5 rounded-lg border border-border disabled:opacity-40"
              >
                <ChevronRight className="w-4 h-4" />
              </button>
            </div>
          </div>
        )}
      </div>

      {/* Sale Detail Inspection Modal */}
      <Modal
        open={Boolean(detailSale)}
        onClose={() => setDetailSale(null)}
        title={detailSale ? `Sale Details — ${detailSale.customerName}` : ""}
        maxWidthClass="max-w-xl"
      >
        {detailSale && (
          <div className="space-y-4 text-sm">
            <div className="flex justify-between text-xs text-muted">
              <span>Date: <strong className="text-foreground">{detailSale.txDate}</strong></span>
              <span>Type: <strong className="text-foreground uppercase">{detailSale.transactionType}</strong></span>
            </div>
            <div className="rounded-xl border border-border overflow-hidden">
              <table className="w-full text-xs">
                <thead className="bg-background/60 text-muted">
                  <tr>
                    <th className="text-left px-3 py-2">Item</th>
                    <th className="text-right px-3 py-2">Qty</th>
                    <th className="text-right px-3 py-2">Rate</th>
                    <th className="text-right px-3 py-2">Subtotal</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border">
                  {detailSale.items.map((it, i) => (
                    <tr key={i}>
                      <td className="px-3 py-2 font-medium">{it.name}</td>
                      <td className="px-3 py-2 text-right font-mono">{formatMilli(it.qtyMilli)}</td>
                      <td className="px-3 py-2 text-right font-mono">{formatRupees(it.pricePaise)}</td>
                      <td className="px-3 py-2 text-right font-mono">
                        {formatRupees(calcLineAmountPaise(it.qtyMilli, it.pricePaise))}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <div className="space-y-1 text-xs border-t border-border pt-3">
              <div className="flex justify-between">
                <span className="text-muted">Transportation Cost</span>
                <span className="font-mono">{formatRupees(detailSale.transportationCostPaise)}</span>
              </div>
              <div className="flex justify-between font-bold text-sm">
                <span>Total Sale Amount</span>
                <span className="font-mono">{formatRupees(detailSale.amountPaise)}</span>
              </div>
              <div className="flex justify-between text-emerald-400">
                <span>Paid Inline</span>
                <span className="font-mono">
                  {formatRupees(detailSale.paidAmountPaise)}
                  {detailSale.paymentMethod ? ` (${detailSale.paymentMethod.toUpperCase()})` : ""}
                </span>
              </div>
              <div className="flex justify-between text-amber-400 font-semibold">
                <span>Balance Impact</span>
                <span className="font-mono">
                  {formatRupees(detailSale.amountPaise - detailSale.paidAmountPaise)}
                </span>
              </div>
              {detailSale.totalCogsPaise !== undefined && (
                <>
                  <div className="flex justify-between pt-1 border-t border-border/60">
                    <span className="text-muted">Product Cost (COGS)</span>
                    <span className="font-mono">{formatRupees(detailSale.totalCogsPaise)}</span>
                  </div>
                  <div className="flex justify-between font-semibold">
                    <span className="text-muted">Gross Profit ({detailSale.costStatus || "LEGACY"})</span>
                    <span
                      className={`font-mono ${
                        (detailSale.grossProfitPaise ?? 0) >= 0 ? "text-emerald-400" : "text-rose-400"
                      }`}
                    >
                      {formatRupees(detailSale.grossProfitPaise ?? 0)}
                    </span>
                  </div>
                </>
              )}
              {detailSale.notes && (
                <div className="text-muted pt-1">Note: {detailSale.notes}</div>
              )}
            </div>
            <div className="flex flex-wrap justify-between items-center gap-2 pt-2">
              {detailSale.receiptAttachmentId ? (
                <button
                  onClick={() => setViewAttId(detailSale.receiptAttachmentId!)}
                  className="text-xs text-brand hover:underline flex items-center gap-1"
                >
                  <Eye className="w-3.5 h-3.5" /> Preview Receipt
                </button>
              ) : (
                <span className="text-xs text-muted">No receipt attached</span>
              )}
              <div className="flex items-center gap-2">
                {!detailSale.isReversed && !detailSale.reversalOfTxId && (
                  <button
                    type="button"
                    onClick={() => setShowReverseConfirm(true)}
                    className="flex items-center gap-1 px-3 py-1.5 rounded-xl bg-rose-500/15 text-rose-400 hover:bg-rose-500/25 text-xs font-medium"
                  >
                    <RotateCcw className="w-3.5 h-3.5" /> Reverse Sale
                  </button>
                )}
                <Link
                  to={`/customers/${detailSale.customerId}`}
                  className="flex items-center gap-1 px-3 py-1.5 rounded-xl bg-brand text-white text-xs font-medium"
                >
                  Open Customer Ledger <ExternalLink className="w-3.5 h-3.5" />
                </Link>
              </div>
            </div>
          </div>
        )}
      </Modal>

      <Modal
        open={showReverseConfirm}
        onClose={() => setShowReverseConfirm(false)}
        title="Confirm Sale Reversal"
      >
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            reverseMut.mutate();
          }}
          className="space-y-4 text-sm"
        >
          <p className="text-muted text-xs">
            This restores deducted stock back into inventory and cancels this sale's balance impact without
            deleting audit history.
          </p>
          <div>
            <label className="block text-xs text-muted mb-1">Reason for reversal *</label>
            <input
              required
              placeholder="e.g., Duplicate entry / order cancelled"
              value={reverseReason}
              onChange={(e) => setReverseReason(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setShowReverseConfirm(false)}
              className="px-4 py-2 rounded-xl bg-surface-hover text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={reverseMut.isPending}
              className="px-4 py-2 rounded-xl bg-rose-600 text-white text-sm font-medium"
            >
              {reverseMut.isPending ? "Reversing..." : "Confirm Reverse"}
            </button>
          </div>
        </form>
      </Modal>

      <Modal open={showModal} onClose={() => setShowModal(false)} title="New Sale Entry" maxWidthClass="max-w-2xl">
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            if (paidExceedsTotal) {
              toast.error("Paid amount cannot exceed total sale amount");
              return;
            }
            createMut.mutate();
          }}
          className="space-y-4"
        >
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Customer *</label>
              <CustomerSearchSelect
                value={customerId}
                required
                allowClear={false}
                onSelect={(c) => setCustomerId(c?.id || "")}
                placeholder="Choose customer..."
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Type</label>
              <select
                value={saleType}
                onChange={(e) => setSaleType(e.target.value as "sent" | "received")}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="sent">Product Sent (Sale)</option>
                <option value="received">Product Received (Purchase)</option>
              </select>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Date (IST)</label>
              <input
                type="date"
                value={saleDate}
                onChange={(e) => setSaleDate(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>

          <div className="space-y-2">
            <div className="flex justify-between items-center">
              <span className="text-xs font-semibold text-muted">Items (Pick product from stock or enter custom item)</span>
              <button
                type="button"
                onClick={() => setItems((p) => [...p, emptyDraftItem()])}
                className="text-xs text-brand hover:underline"
              >
                + Add Item
              </button>
            </div>
            {items.map((it, idx) => {
              const linkedInv = it.itemId ? invItems.find((x) => x.id === it.itemId) : undefined;
              return (
                <div key={idx} className="space-y-1.5">
                  <div className="grid grid-cols-12 gap-2 items-center">
                    <div className="col-span-5 space-y-1">
                      <InventorySearchSelect
                        value={it.itemId}
                        onSelect={async (found) => {
                          const reqSeq = ++priceSyncSeqRef.current;
                          if (!found) {
                            setItems((p) =>
                              p.map((r, i) =>
                                i === idx
                                  ? { ...r, itemId: "", hsnCode: undefined, priceEdited: false, priceSyncSeq: reqSeq }
                                  : r,
                              ),
                            );
                            return;
                          }
                          const basePaise = found.defaultSellPricePaise ?? 0;
                          const initialAutoPrice = basePaise > 0 ? (basePaise / 100).toFixed(2) : "";
                          setItems((p) =>
                            p.map((r, i) =>
                              i === idx
                                ? {
                                    ...r,
                                    itemId: found.id,
                                    name: found.name,
                                    hsnCode: found.hsnCode,
                                    price: initialAutoPrice || r.price,
                                    priceEdited: false,
                                    priceSyncSeq: reqSeq,
                                  }
                                : r,
                            ),
                          );
                          let ctx: ProductPriceContext | undefined;
                          try {
                            ctx = await ipc.getProductPriceContext(customerId || undefined, found.id);
                            setPriceContexts((prev) => ({ ...prev, [found.id]: ctx! }));
                          } catch {
                            ctx = undefined;
                          }
                          if (!ctx) return;
                          const defPrice = ctx.defaultSellPricePaise ?? basePaise;
                          setItems((p) =>
                            p.map((r, i) =>
                              i === idx && r.itemId === found.id && r.priceSyncSeq === reqSeq
                                ? {
                                    ...r,
                                    price: resolveAsyncAutofillPrice({
                                      currentPrice: r.price,
                                      initialAutoPrice,
                                      resolvedPricePaise: defPrice,
                                      priceEdited: r.priceEdited,
                                      priceRowTag: `sale-${idx}`,
                                    }),
                                  }
                                : r,
                            ),
                          );
                        }}
                        placeholder="Search stock product (or leave empty for custom)"
                      />
                      <input
                        required
                        placeholder="Product"
                        value={it.name}
                        onChange={(e) =>
                          setItems((p) => p.map((r, i) => (i === idx ? { ...r, name: e.target.value } : r)))
                        }
                        className="w-full px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-sm"
                      />
                    </div>
                    <input
                      required
                      type="number"
                      step="0.001"
                      min="0.001"
                      placeholder="Qty"
                      value={it.qty}
                      onChange={(e) =>
                        setItems((p) => p.map((r, i) => (i === idx ? { ...r, qty: e.target.value } : r)))
                      }
                      className="col-span-3 px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                    <input
                      required
                      type="number"
                      step="0.01"
                      min="0.01"
                      placeholder="Rate ₹"
                      data-price-row={`sale-${idx}`}
                      value={it.price}
                      onChange={(e) =>
                        setItems((p) =>
                          p.map((r, i) => (i === idx ? { ...r, price: e.target.value, priceEdited: true } : r)),
                        )
                      }
                      className="col-span-3 px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                    <button
                      type="button"
                      disabled={items.length <= 1}
                      onClick={() => setItems((p) => p.filter((_, i) => i !== idx))}
                      className="col-span-1 p-2 text-rose-400 disabled:opacity-30"
                    >
                      <Trash2 className="w-4 h-4" />
                    </button>
                  </div>
                  {(linkedInv || (it.itemId && priceContexts[it.itemId])) && (() => {
                    const ctx = it.itemId ? priceContexts[it.itemId] : undefined;
                    const avgCost = ctx?.avgCostPaise ?? linkedInv?.avgCostPaise ?? 0;
                    const defSell = ctx?.defaultSellPricePaise ?? linkedInv?.defaultSellPricePaise ?? 0;
                    const avail = ctx?.availableStockMilli ?? linkedInv?.availableStockMilli ?? linkedInv?.currentStockMilli ?? 0;
                    const unit = ctx?.unit ?? linkedInv?.unit ?? "";
                    const sellPaise = rupeesToPaise(it.price);
                    const belowCost = saleType === "sent" && avgCost > 0 && sellPaise > 0 && sellPaise < avgCost;
                    return (
                      <div className="p-2.5 rounded-xl bg-background/70 border border-border/70 text-[11px] space-y-1">
                        <div className="flex flex-wrap items-center gap-3 text-muted">
                          <span>Available: <strong className="font-mono text-foreground">{formatMilli(avail)} {unit}</strong></span>
                          {defSell > 0 && <span>Default price: <strong className="font-mono text-foreground">{formatRupees(defSell)}</strong></span>}
                          {avgCost > 0 && <span>Cost: <strong className="font-mono text-foreground">{formatRupees(avgCost)}</strong></span>}
                          {ctx && (
                            <span className="text-brand font-medium">
                              {ctx.lastCustomerPricePaise !== undefined && ctx.lastCustomerPricePaise !== null
                                ? `Last sold to this customer at ${formatRupees(ctx.lastCustomerPricePaise)} (${ctx.lastCustomerSaleDate})`
                                : "First sale of this product to this customer"}
                            </span>
                          )}
                        </div>
                        {belowCost && (
                          <div className="text-amber-400 font-semibold">
                            Selling price ({formatRupees(sellPaise)}) is below product cost ({formatRupees(avgCost)}) — this line will make a loss.
                          </div>
                        )}
                      </div>
                    );
                  })()}
                </div>
              );
            })}
          </div>

          <div className={`grid gap-3 ${paidPaise > 0 ? "grid-cols-3" : "grid-cols-2"}`}>
            <div>
              <label className="block text-xs text-muted mb-1">Transport Charged (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                value={transportCost}
                onChange={(e) => setTransportCost(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Paid Now (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                value={paidAmt}
                onChange={(e) => setPaidAmt(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            {paidPaise > 0 && (
              <div>
                <label className="block text-xs text-muted mb-1">Payment Method</label>
                <select
                  aria-label="Payment method"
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
            <label className="block text-xs text-muted mb-1">Notes (optional)</label>
            <input
              placeholder="Order ref, transport details..."
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>

          {stockShortfallMsg && (
            <div className="p-2.5 rounded-xl bg-rose-500/15 border border-rose-500/30 text-rose-400 text-xs">
              {stockShortfallMsg}. AquaSync blocks negative stock.
            </div>
          )}
          {paidExceedsTotal && (
            <div className="p-2.5 rounded-xl bg-rose-500/15 border border-rose-500/30 text-rose-400 text-xs">
              Paid inline ({formatRupees(paidPaise)}) exceeds total sale ({formatRupees(draftTotal)}).
            </div>
          )}

          <div className="bg-background/60 p-3 rounded-xl border border-border space-y-2">
            <div className="flex items-center justify-between">
              <label className="flex items-center gap-2 text-xs cursor-pointer">
                <Paperclip className="w-4 h-4 text-brand" />
                <span>{attId ? "Receipt attached ✓" : "Attach Receipt (optional)"}</span>
                <input
                  type="file"
                  accept="image/*,application/pdf"
                  className="hidden"
                  onChange={(e) => void handleReceiptSelect(e)}
                />
              </label>
              <div className="font-mono font-bold text-sm">Total: {formatRupees(draftTotal)}</div>
            </div>
            {costedLines > 0 && (
              <div className="flex flex-wrap justify-between gap-2 pt-2 border-t border-border/60 text-xs">
                <span className="text-muted">
                  Est. Product Cost (COGS): <strong className="font-mono text-foreground">{formatRupees(estCogsPaise)}</strong>
                </span>
                <span className="text-muted">
                  Est. Gross Profit:{" "}
                  <strong className={`font-mono ${estGrossProfitPaise >= 0 ? "text-emerald-400" : "text-rose-400"}`}>
                    {formatRupees(estGrossProfitPaise)}
                  </strong>
                </span>
              </div>
            )}
          </div>

          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setShowModal(false)}
              className="px-4 py-2 rounded-xl bg-surface-hover text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={createMut.isPending || paidExceedsTotal}
              className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium disabled:opacity-50"
            >
              {createMut.isPending ? "Recording..." : "Save Sale"}
            </button>
          </div>
        </form>
      </Modal>

      <AttachmentViewer attachmentId={viewAttId} onClose={() => setViewAttId(null)} />
    </div>
  );
}
