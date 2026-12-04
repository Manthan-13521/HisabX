import { useEffect, useMemo, useState, type FormEvent } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  FileText,
  Loader2,
  Paperclip,
  Plus,
  Search,
  Trash2,
} from "lucide-react";
import toast from "react-hot-toast";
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
  type CustomerRecord,
  type PaymentMethod,
  type ProductCatalogItem,
} from "../lib/ipc";
import { useAuth } from "../lib/auth";
import { resolveDatePreset, type DatePresetKey } from "../lib/ledgerDisplay";
import { Modal } from "../components/Modal";
import { CustomerSearchSelect } from "../components/CustomerSearchSelect";
import { ProductSearchSelect } from "../components/ProductSearchSelect";
import { ExportActionButtons } from "../components/ExportActionButtons";

interface DraftSaleLine {
  key: string;
  productId?: string | null;
  name: string;
  unit: string;
  qty: string;
  unitPrice: string;
  discount: string;
  hsnCode: string;
  directCost: string;
}

function emptyLine(): DraftSaleLine {
  return {
    key: `${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
    productId: null,
    name: "",
    unit: "Pcs",
    qty: "1",
    unitPrice: "",
    discount: "",
    hsnCode: "",
    directCost: "",
  };
}

export function SalesPage() {
  const navigate = useNavigate();
  const [searchParams, setSearchParams] = useSearchParams();
  const qc = useQueryClient();
  const { profile } = useAuth();
  const fyStart = profile?.financialYearStartMonth || 4;

  // Register filters
  const [datePreset, setDatePreset] = useState<DatePresetKey>("all");
  const [customStart, setCustomStart] = useState("");
  const [customEnd, setCustomEnd] = useState("");
  const [customerIdFilter, setCustomerIdFilter] = useState("");
  const [productFilter, setProductFilter] = useState("");
  const [directionFilter, setDirectionFilter] = useState("");
  const [search, setSearch] = useState("");
  const [page, setPage] = useState(1);

  // Modal Form state
  const [open, setOpen] = useState(false);
  const [txDate, setTxDate] = useState(todayIST());
  const [saleType, setSaleType] = useState<"sent" | "received">("sent");
  const [customerId, setCustomerId] = useState("");
  const [lines, setLines] = useState<DraftSaleLine[]>([emptyLine()]);
  const [transport, setTransport] = useState("");
  const [billDiscount, setBillDiscount] = useState("");
  const [cgst, setCgst] = useState("");
  const [sgst, setSgst] = useState("");
  const [igst, setIgst] = useState("");
  const [paidAmount, setPaidAmount] = useState("");
  const [paymentMethod, setPaymentMethod] = useState<PaymentMethod>("cash");
  const [referenceNo, setReferenceNo] = useState("");
  const [notes, setNotes] = useState("");
  const [receiptId, setReceiptId] = useState<string | undefined>(undefined);
  const [receiptName, setReceiptName] = useState("");

  useEffect(() => {
    if (searchParams.get("shortcut") === "new") {
      setOpen(true);
      setSearchParams({}, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  const dateRange = useMemo(() => {
    if (datePreset === "custom") {
      return {
        startDate: customStart || undefined,
        endDate: customEnd || undefined,
      };
    }
    const r = resolveDatePreset(datePreset, fyStart);
    return {
      startDate: r.startDate || undefined,
      endDate: r.endDate || undefined,
    };
  }, [datePreset, customStart, customEnd, fyStart]);

  const filter = useMemo(
    () => ({
      customerId: customerIdFilter || undefined,
      productName: productFilter || undefined,
      transactionType: directionFilter || undefined,
      startDate: dateRange.startDate,
      endDate: dateRange.endDate,
      search: search.trim() || undefined,
      includeReversed: false,
      page,
      limit: 50,
    }),
    [customerIdFilter, productFilter, directionFilter, dateRange, search, page]
  );

  const { data: reg, isLoading } = useQuery({
    queryKey: ["sales-register", filter],
    queryFn: () => ipc.listSalesRegister(filter),
  });

  const { data: catalog = [] } = useQuery({
    queryKey: ["product-catalog"],
    queryFn: () => ipc.listProductCatalog(undefined, false),
  });

  const computedPreview = useMemo(() => {
    let sub = 0;
    for (const l of lines) {
      const qm = parseQtyMilli(l.qty);
      const pp = rupeesToPaise(l.unitPrice);
      const disc = l.discount.trim() ? rupeesToPaise(l.discount) : 0;
      const net = Math.max(0, calcLineAmountPaise(qm, pp) - disc);
      sub += net;
    }
    const tr = transport.trim() ? rupeesToPaise(transport) : 0;
    const bd = billDiscount.trim() ? rupeesToPaise(billDiscount) : 0;
    const tax =
      (cgst.trim() ? rupeesToPaise(cgst) : 0) +
      (sgst.trim() ? rupeesToPaise(sgst) : 0) +
      (igst.trim() ? rupeesToPaise(igst) : 0);
    return {
      subtotalPaise: sub,
      grandTotalPaise: Math.max(0, sub - bd + tr + tax),
    };
  }, [lines, transport, billDiscount, cgst, sgst, igst]);

  const resetForm = () => {
    setTxDate(todayIST());
    setSaleType("sent");
    setCustomerId("");
    setLines([emptyLine()]);
    setTransport("");
    setBillDiscount("");
    setCgst("");
    setSgst("");
    setIgst("");
    setPaidAmount("");
    setPaymentMethod("cash");
    setReferenceNo("");
    setNotes("");
    setReceiptId(undefined);
    setReceiptName("");
  };

  const postMutation = useMutation({
    mutationFn: () => {
      const payloadLines = lines.map((l) => ({
        productId: l.productId || undefined,
        name: l.name.trim(),
        unit: l.unit.trim() || "Pcs",
        qtyMilli: parseQtyMilli(l.qty),
        pricePaise: rupeesToPaise(l.unitPrice),
        discountPaise: l.discount.trim() ? rupeesToPaise(l.discount) : 0,
        hsnCode: l.hsnCode.trim(),
        directCostPaise: l.directCost.trim() ? rupeesToPaise(l.directCost) : undefined,
      }));
      return ipc.postSale({
        customerId,
        saleType,
        items: payloadLines,
        transportationCostPaise: transport.trim() ? rupeesToPaise(transport) : 0,
        billDiscountPaise: billDiscount.trim() ? rupeesToPaise(billDiscount) : 0,
        cgstPaise: cgst.trim() ? rupeesToPaise(cgst) : 0,
        sgstPaise: sgst.trim() ? rupeesToPaise(sgst) : 0,
        igstPaise: igst.trim() ? rupeesToPaise(igst) : 0,
        paidAmountPaise: paidAmount.trim() ? rupeesToPaise(paidAmount) : 0,
        paymentMethod,
        referenceNo: referenceNo.trim(),
        date: txDate,
        receiptAttachmentId: receiptId,
        idempotencyKey: generateIdempotencyKey(),
        notes: notes.trim(),
      });
    },
    onSuccess: () => {
      toast.success(saleType === "sent" ? "Product Sent recorded" : "Product Received recorded");
      setOpen(false);
      resetForm();
      void qc.invalidateQueries({ queryKey: ["sales-register"] });
      void qc.invalidateQueries({ queryKey: ["product-catalog"] });
      void qc.invalidateQueries({ queryKey: ["customers"] });
      void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const handleUploadReceipt = async (file: File) => {
    try {
      const b64 = await fileToBase64(file);
      const att = await ipc.storeAttachmentBase64(file.name, b64);
      setReceiptId(att.id);
      setReceiptName(att.originalFilename);
      toast.success(`Attached ${att.originalFilename}`);
    } catch (err) {
      toast.error(parseIpcError(err));
    }
  };

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (!customerId) {
      toast.error("Please select a customer");
      return;
    }
    if (lines.some((l) => !l.name.trim() || parseQtyMilli(l.qty) <= 0)) {
      toast.error("Each item must have a product name and positive quantity");
      return;
    }
    postMutation.mutate();
  };

  const updateLine = (idx: number, patch: Partial<DraftSaleLine>) => {
    setLines((prev) => prev.map((l, i) => (i === idx ? { ...l, ...patch } : l)));
  };

  const selectCatalogProduct = (idx: number, p: ProductCatalogItem) => {
    updateLine(idx, {
      productId: p.id,
      name: p.name,
      unit: p.unit || "Pcs",
      unitPrice: (p.defaultSellPricePaise / 100).toFixed(2).replace(/\.00$/, ""),
      hsnCode: p.hsnCode || "",
      directCost:
        p.defaultDirectCostPaise != null
          ? (p.defaultDirectCostPaise / 100).toFixed(2).replace(/\.00$/, "")
          : "",
    });
  };

  const paymentMethods = (profile?.paymentMethods?.length
    ? profile.paymentMethods
    : ["cash", "bank", "upi", "cheque", "other"]) as PaymentMethod[];

  const rows = reg?.data ?? [];

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-foreground">Sales & Product Transactions</h1>
          <p className="text-sm text-muted">
            Record products sent and products received with flexible rates, transport, discounts & taxes
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <ExportActionButtons
            onExport={(kind) =>
              kind === "xlsx"
                ? ipc.exportSalesRegisterXlsx(filter)
                : ipc.exportSalesRegisterPdf(filter)
            }
          />
          <button
            type="button"
            onClick={() => {
              resetForm();
              setOpen(true);
            }}
            className="inline-flex items-center gap-2 px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold hover:opacity-90"
          >
            <Plus className="w-4 h-4" />
            New Entry
          </button>
        </div>
      </div>

      {/* Summary Cards — Separate Totals */}
      {reg && (
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div className="p-4 rounded-2xl bg-surface border border-border flex items-center justify-between">
            <div>
              <div className="text-xs text-muted">Product Sent ({reg.sentCount} entries)</div>
              <div className="text-xl font-bold tabular-nums text-foreground mt-0.5">
                {formatRupees(reg.sentTotalPaise)}
              </div>
            </div>
          </div>
          <div className="p-4 rounded-2xl bg-surface border border-border flex items-center justify-between">
            <div>
              <div className="text-xs text-muted">Product Received ({reg.receivedCount} entries)</div>
              <div className="text-xl font-bold tabular-nums text-foreground mt-0.5">
                {formatRupees(reg.receivedTotalPaise)}
              </div>
            </div>
          </div>
        </div>
      )}

      {/* Filters */}
      <div className="p-4 rounded-2xl bg-surface border border-border space-y-3">
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-5 gap-2.5">
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-muted absolute left-3 top-2.5" />
            <input
              type="search"
              value={search}
              onChange={(e) => {
                setSearch(e.target.value);
                setPage(1);
              }}
              placeholder="Search customer or notes..."
              className="w-full pl-8 pr-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
            />
          </div>

          <CustomerSearchSelect
            value={customerIdFilter}
            onSelect={(c: CustomerRecord | null) => {
              setCustomerIdFilter(c?.id || "");
              setPage(1);
            }}
            placeholder="All Customers"
          />

          <select
            aria-label="Filter by product"
            value={productFilter}
            onChange={(e) => {
              setProductFilter(e.target.value);
              setPage(1);
            }}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
          >
            <option value="">All Products</option>
            {catalog.map((p) => (
              <option key={p.id} value={p.name}>
                {p.name}
              </option>
            ))}
          </select>

          <select
            aria-label="Filter by direction"
            value={directionFilter}
            onChange={(e) => {
              setDirectionFilter(e.target.value);
              setPage(1);
            }}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
          >
            <option value="">Sent & Received</option>
            <option value="sent">Product Sent</option>
            <option value="received">Product Received</option>
          </select>

          <select
            aria-label="Filter by date range"
            value={datePreset}
            onChange={(e) => {
              setDatePreset(e.target.value as DatePresetKey);
              setPage(1);
            }}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
          >
            <option value="all">All Time</option>
            <option value="today">Today</option>
            <option value="yesterday">Yesterday</option>
            <option value="this_week">This Week</option>
            <option value="this_month">This Month</option>
            <option value="this_fy">This Financial Year</option>
            <option value="custom">Custom Range</option>
          </select>
        </div>

        {datePreset === "custom" && (
          <div className="flex flex-wrap gap-3 pt-1">
            <input
              type="date"
              value={customStart}
              onChange={(e) => setCustomStart(e.target.value)}
              className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-xs text-foreground"
            />
            <input
              type="date"
              value={customEnd}
              onChange={(e) => setCustomEnd(e.target.value)}
              className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-xs text-foreground"
            />
          </div>
        )}
      </div>

      {/* Sales Register Table: Date | Customer | Transaction Type | Product | Qty | Unit Price | Total */}
      <div className="bg-surface border border-border rounded-2xl overflow-hidden">
        <div tabIndex={0} role="region" aria-label="Sales register" className="table-wrapper">
          <table className="w-full text-sm text-left">
            <thead className="bg-surface-hover/80 text-xs text-muted uppercase">
              <tr>
                <th className="px-4 py-3 font-semibold">Date</th>
                <th className="px-4 py-3 font-semibold">Customer</th>
                <th className="px-4 py-3 font-semibold">Transaction Type</th>
                <th className="px-4 py-3 font-semibold">Product</th>
                <th className="px-4 py-3 font-semibold text-right">Qty</th>
                <th className="px-4 py-3 font-semibold text-right">Unit Price</th>
                <th className="px-4 py-3 font-semibold text-right">Total</th>
                <th className="px-4 py-3 font-semibold text-right">Invoice</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border-subtle">
              {isLoading ? (
                <tr>
                  <td colSpan={8} className="px-4 py-10 text-center text-muted">
                    <Loader2 className="w-4 h-4 animate-spin inline mr-2 text-brand" />
                    Loading sales register...
                  </td>
                </tr>
              ) : rows.length === 0 ? (
                <tr>
                  <td colSpan={8} className="px-4 py-10 text-center text-muted">
                    No product transactions matched.
                  </td>
                </tr>
              ) : (
                rows.flatMap((tx) => {
                  const typeLabel =
                    tx.transactionType === "received" ? "Product Received" : "Product Sent";
                  const items = tx.items?.length ? tx.items : [];
                  if (items.length === 0) {
                    return [
                      <tr key={tx.id} className="hover:bg-surface-hover/50">
                        <td className="px-4 py-2.5 text-muted">{tx.txDate}</td>
                        <td
                          onClick={() => navigate(`/customers/${tx.customerId}`)}
                          className="px-4 py-2.5 font-medium text-foreground cursor-pointer hover:underline"
                        >
                          {tx.customerName}
                        </td>
                        <td className="px-4 py-2.5 text-xs">{typeLabel}</td>
                        <td className="px-4 py-2.5">{tx.notes || "—"}</td>
                        <td className="px-4 py-2.5 text-right">—</td>
                        <td className="px-4 py-2.5 text-right">—</td>
                        <td className="px-4 py-2.5 text-right font-semibold tabular-nums">
                          {formatRupees(tx.amountPaise)}
                        </td>
                        <td className="px-4 py-2.5 text-right">—</td>
                      </tr>,
                    ];
                  }
                  const isSingle = items.length === 1;
                  return items.map((it, idx) => {
                    const gross = calcLineAmountPaise(it.qtyMilli, it.pricePaise);
                    const lineNet = Math.max(0, gross - (it.discountPaise || 0));
                    const rowTot = isSingle ? tx.amountPaise : lineNet;
                    return (
                      <tr key={`${tx.id}-${idx}`} className="hover:bg-surface-hover/50 align-top">
                        <td className="px-4 py-2.5 text-muted whitespace-nowrap">
                          {idx === 0 ? tx.txDate : ""}
                        </td>
                        <td
                          onClick={() => navigate(`/customers/${tx.customerId}`)}
                          className="px-4 py-2.5 font-medium text-foreground cursor-pointer hover:underline"
                        >
                          {idx === 0 ? tx.customerName : ""}
                        </td>
                        <td className="px-4 py-2.5 whitespace-nowrap text-xs">
                          {idx === 0 ? (
                            <span
                              className={`px-2 py-0.5 rounded-full border ${
                                tx.transactionType === "received"
                                  ? "border-sky-500/30 bg-sky-500/10 text-sky-400"
                                  : "border-emerald-500/30 bg-emerald-500/10 text-emerald-500"
                              }`}
                            >
                              {typeLabel}
                            </span>
                          ) : (
                            ""
                          )}
                        </td>
                        <td className="px-4 py-2.5">
                          <div className="font-medium text-foreground">{it.name}</div>
                          {idx === items.length - 1 && (tx.transportationCostPaise > 0 || !isSingle) && (
                            <div className="text-xs text-muted">
                              {!isSingle && `Bill Total: ${formatRupees(tx.amountPaise)}`}
                              {tx.transportationCostPaise > 0 &&
                                ` • Transport: ${formatRupees(tx.transportationCostPaise)}`}
                            </div>
                          )}
                        </td>
                        <td className="px-4 py-2.5 text-right tabular-nums whitespace-nowrap">
                          {formatMilli(it.qtyMilli)} {it.unit}
                        </td>
                        <td className="px-4 py-2.5 text-right tabular-nums whitespace-nowrap">
                          {formatRupees(it.pricePaise)}
                        </td>
                        <td className="px-4 py-2.5 text-right font-semibold tabular-nums whitespace-nowrap">
                          {formatRupees(rowTot)}
                        </td>
                        <td className="px-4 py-2.5 text-right whitespace-nowrap">
                          {idx === 0 && tx.transactionType === "sent" && (
                            tx.linkedInvoiceNumber ? (
                              <span className="text-xs text-brand font-medium">
                                {tx.linkedInvoiceNumber}
                              </span>
                            ) : (
                              <button
                                type="button"
                                onClick={() => navigate(`/invoice?saleTxId=${tx.id}`)}
                                className="inline-flex items-center gap-1 text-xs text-brand hover:underline"
                              >
                                <FileText className="w-3 h-3" /> Make Invoice
                              </button>
                            )
                          )}
                        </td>
                      </tr>
                    );
                  });
                })
              )}
            </tbody>
          </table>
        </div>
      </div>

      {/* New Sale / Product Entry Modal */}
      <Modal
        open={open}
        onClose={() => setOpen(false)}
        title="New Product Transaction"
        maxWidthClass="max-w-3xl"
      >
        <form onSubmit={handleSubmit} className="space-y-4">
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div>
              <label htmlFor="sale-date" className="block text-xs text-muted mb-1">
                Transaction Date *
              </label>
              <input
                id="sale-date"
                type="date"
                required
                value={txDate}
                onChange={(e) => setTxDate(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
              />
            </div>

            <div>
              <label htmlFor="sale-dir" className="block text-xs text-muted mb-1">
                Direction *
              </label>
              <select
                id="sale-dir"
                value={saleType}
                onChange={(e) => setSaleType(e.target.value as "sent" | "received")}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
              >
                <option value="sent">Product Sent (Receivable +)</option>
                <option value="received">Product Received (Payable +)</option>
              </select>
            </div>

            <div>
              <span className="block text-xs text-muted mb-1">Customer *</span>
              <CustomerSearchSelect
                value={customerId}
                required
                onSelect={(c) => setCustomerId(c?.id || "")}
              />
            </div>
          </div>

          {/* Multi-line Product Entry */}
          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <span className="text-xs font-semibold text-muted uppercase tracking-wider">
                Products ({lines.length})
              </span>
              <button
                type="button"
                onClick={() => setLines((p) => [...p, emptyLine()])}
                className="inline-flex items-center gap-1 text-xs text-brand font-medium hover:underline"
              >
                <Plus className="w-3.5 h-3.5" /> Add Product Line
              </button>
            </div>

            <div className="space-y-2">
              {lines.map((line, idx) => {
                const lineAmt = Math.max(
                  0,
                  calcLineAmountPaise(parseQtyMilli(line.qty), rupeesToPaise(line.unitPrice)) -
                    (line.discount ? rupeesToPaise(line.discount) : 0)
                );
                return (
                  <div
                    key={line.key}
                    className="p-3 rounded-xl bg-background border border-border grid grid-cols-1 sm:grid-cols-12 gap-2 items-end"
                  >
                    <div className="sm:col-span-4">
                      <label className="block text-[11px] text-muted mb-1">Product Name *</label>
                      <ProductSearchSelect
                        value={line.name}
                        onChangeName={(name) => updateLine(idx, { name, productId: null })}
                        onSelectProduct={(p) => selectCatalogProduct(idx, p)}
                      />
                    </div>
                    <div className="sm:col-span-2">
                      <label className="block text-[11px] text-muted mb-1">Qty</label>
                      <input
                        type="text"
                        inputMode="decimal"
                        required
                        value={line.qty}
                        onChange={(e) => updateLine(idx, { qty: e.target.value })}
                        className="w-full px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
                      />
                    </div>
                    <div className="sm:col-span-1">
                      <label className="block text-[11px] text-muted mb-1">Unit</label>
                      <input
                        type="text"
                        value={line.unit}
                        onChange={(e) => updateLine(idx, { unit: e.target.value })}
                        className="w-full px-2 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
                      />
                    </div>
                    <div className="sm:col-span-2">
                      <label className="block text-[11px] text-muted mb-1">Unit Price (₹)</label>
                      <input
                        type="text"
                        inputMode="decimal"
                        required
                        value={line.unitPrice}
                        onChange={(e) => updateLine(idx, { unitPrice: e.target.value })}
                        placeholder="0.00"
                        className="w-full px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
                      />
                    </div>
                    <div className="sm:col-span-2 text-right">
                      <div className="text-[11px] text-muted mb-1">Amount</div>
                      <div className="py-2 font-semibold tabular-nums text-sm text-foreground">
                        {formatRupees(lineAmt)}
                      </div>
                    </div>
                    <div className="sm:col-span-1 text-right">
                      {lines.length > 1 && (
                        <button
                          type="button"
                          onClick={() => setLines((p) => p.filter((_, i) => i !== idx))}
                          aria-label="Remove product line"
                          className="p-2 text-muted hover:text-rose-500"
                        >
                          <Trash2 className="w-4 h-4" />
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>

          {/* Charges, Taxes & Optional Linked Payment */}
          <div className="grid grid-cols-2 sm:grid-cols-5 gap-2.5">
            <div>
              <label htmlFor="sale-tr" className="block text-xs text-muted mb-1">
                Transport (₹)
              </label>
              <input
                id="sale-tr"
                type="text"
                inputMode="decimal"
                value={transport}
                onChange={(e) => setTransport(e.target.value)}
                placeholder="0"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="sale-disc" className="block text-xs text-muted mb-1">
                Discount (₹)
              </label>
              <input
                id="sale-disc"
                type="text"
                inputMode="decimal"
                value={billDiscount}
                onChange={(e) => setBillDiscount(e.target.value)}
                placeholder="0"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="sale-cgst" className="block text-xs text-muted mb-1">
                CGST (₹)
              </label>
              <input
                id="sale-cgst"
                type="text"
                inputMode="decimal"
                value={cgst}
                onChange={(e) => setCgst(e.target.value)}
                placeholder="0"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="sale-sgst" className="block text-xs text-muted mb-1">
                SGST (₹)
              </label>
              <input
                id="sale-sgst"
                type="text"
                inputMode="decimal"
                value={sgst}
                onChange={(e) => setSgst(e.target.value)}
                placeholder="0"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="sale-igst" className="block text-xs text-muted mb-1">
                IGST (₹)
              </label>
              <input
                id="sale-igst"
                type="text"
                inputMode="decimal"
                value={igst}
                onChange={(e) => setIgst(e.target.value)}
                placeholder="0"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 p-3 rounded-xl bg-background border border-border">
            <div>
              <label htmlFor="sale-paid" className="block text-xs text-muted mb-1">
                Linked Payment (Optional ₹)
              </label>
              <input
                id="sale-paid"
                type="text"
                inputMode="decimal"
                value={paidAmount}
                onChange={(e) => setPaidAmount(e.target.value)}
                placeholder="0.00"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="sale-pm" className="block text-xs text-muted mb-1">
                Payment Method
              </label>
              <select
                id="sale-pm"
                value={paymentMethod}
                onChange={(e) => setPaymentMethod(e.target.value as PaymentMethod)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                {paymentMethods.map((m) => (
                  <option key={m} value={m}>
                    {m.toUpperCase()}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label htmlFor="sale-ref" className="block text-xs text-muted mb-1">
                Reference No.
              </label>
              <input
                id="sale-ref"
                type="text"
                value={referenceNo}
                onChange={(e) => setReferenceNo(e.target.value)}
                placeholder="UTR / Cheque / Ref"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 items-center">
            <input
              type="text"
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              placeholder="Optional notes..."
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
            <label className="inline-flex items-center gap-2 px-3 py-2 rounded-xl border border-border bg-surface hover:bg-surface-hover text-xs cursor-pointer">
              <Paperclip className="w-3.5 h-3.5 text-brand" />
              <span className="truncate">{receiptName || "Attach supporting document / bill"}</span>
              <input
                type="file"
                accept="image/png,image/jpeg,image/webp,image/gif,application/pdf"
                className="hidden"
                onChange={(e) => {
                  const f = e.target.files?.[0];
                  if (f) void handleUploadReceipt(f);
                  e.target.value = "";
                }}
              />
            </label>
          </div>

          <div className="flex items-center justify-between pt-2 border-t border-border">
            <div className="text-sm font-bold text-foreground">
              Total Amount: <span className="text-brand">{formatRupees(computedPreview.grandTotalPaise)}</span>
            </div>
            <div className="flex gap-2">
              <button
                type="button"
                onClick={() => setOpen(false)}
                className="px-4 py-2 rounded-xl border border-border text-sm"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={postMutation.isPending}
                className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold disabled:opacity-50"
              >
                {postMutation.isPending ? "Saving..." : "Save Transaction"}
              </button>
            </div>
          </div>
        </form>
      </Modal>
    </div>
  );
}
