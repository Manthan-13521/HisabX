import { useEffect, useRef, useState, type ChangeEvent, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useParams } from "react-router-dom";
import {
  ArrowLeft,
  Edit3,
  FileSpreadsheet,
  FileText,
  Paperclip,
  Plus,
  Trash2,
  Eye,
  ChevronLeft,
  ChevronRight,
  Truck,
} from "lucide-react";
import toast from "react-hot-toast";
import { AttachmentViewer } from "../components/AttachmentViewer";
import { DateRangePickerPopover } from "../components/DateRangePickerPopover";
import { InventorySearchSelect } from "../components/InventorySearchSelect";
import { Modal } from "../components/Modal";
import {
  calcLineAmountPaise,
  downloadExportResult,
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
} from "../lib/ipc";

interface SaleDraftItem {
  itemId: string;
  name: string;
  qty: string;
  price: string;
  hsnCode?: string;
  priceEdited?: boolean;
  priceSyncSeq?: number;
}

export function CustomerDetailPage() {
  const { customerId = "" } = useParams();
  const qc = useQueryClient();

  const [startDate, setStartDate] = useState("");
  const [endDate, setEndDate] = useState("");
  const [onlyPayments, setOnlyPayments] = useState(false);
  const [page, setPage] = useState(1);

  const [viewAttachmentId, setViewAttachmentId] = useState<string | null>(null);
  const [uploadingTxId, setUploadingTxId] = useState<string | null>(null);
  const [exporting, setExporting] = useState<"xlsx" | "pdf" | null>(null);

  // Edit profile modal
  const [showEdit, setShowEdit] = useState(false);
  const [editName, setEditName] = useState("");
  const [editPhone, setEditPhone] = useState("");
  const [editBiz, setEditBiz] = useState("");
  const [editGst, setEditGst] = useState("");
  const [editAddr, setEditAddr] = useState("");

  // Sale modal
  const [showSaleModal, setShowSaleModal] = useState(false);
  const [saleType, setSaleType] = useState<"sent" | "received">("sent");
  const [saleDate, setSaleDate] = useState(todayIST());
  const [saleItems, setSaleItems] = useState<SaleDraftItem[]>([{ itemId: "", name: "", qty: "1", price: "" }]);
  const [transportCost, setTransportCost] = useState("0");
  const [salePaidAmt, setSalePaidAmt] = useState("0");
  const [salePayMethod, setSalePayMethod] = useState<"cash" | "upi" | "bank">("cash");
  const [saleAttId, setSaleAttId] = useState<string | undefined>();
  const [priceContexts, setPriceContexts] = useState<Record<string, ProductPriceContext>>({});
  const priceSyncSeqRef = useRef(0);

  useEffect(() => {
    if (!showSaleModal || !customerId || saleType !== "sent") return;
    saleItems.forEach(async (it) => {
      if (!it.itemId) return;
      try {
        const ctx = await ipc.getProductPriceContext(customerId, it.itemId);
        setPriceContexts((prev) => ({ ...prev, [it.itemId]: ctx }));
      } catch {
        // Ignore transient lookup error
      }
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [showSaleModal, customerId, saleType]);

  // Payment modal
  const [showPayModal, setShowPayModal] = useState(false);
  const [payType, setPayType] = useState<"received" | "paid">("received");
  const [payMethod, setPayMethod] = useState<"cash" | "upi" | "bank">("cash");
  const [payAmount, setPayAmount] = useState("");
  const [payDate, setPayDate] = useState(todayIST());
  const [payNotes, setPayNotes] = useState("");
  const [payAttId, setPayAttId] = useState<string | undefined>();

  const detailQuery = useQuery({
    queryKey: ["customer-detail", customerId],
    queryFn: () => ipc.getCustomerDetail(customerId),
    enabled: Boolean(customerId),
  });

  const stockQuery = useQuery({
    queryKey: ["inventory-selector"],
    queryFn: () => ipc.getInventory(undefined, 1, 200),
  });

  const txFilter = {
    customerId,
    startDate: startDate || undefined,
    endDate: endDate || undefined,
    onlyPayments,
    page,
    limit: 25,
  };

  const txQuery = useQuery({
    queryKey: ["customer-transactions", txFilter],
    queryFn: () => ipc.listTransactions(txFilter),
    enabled: Boolean(customerId),
  });

  const openEditModal = () => {
    const c = detailQuery.data?.customer;
    if (!c) return;
    setEditName(c.name);
    setEditPhone(c.phone);
    setEditBiz(c.businessName);
    setEditGst(c.gstNumber);
    setEditAddr(c.address);
    setShowEdit(true);
  };

  const updateMut = useMutation({
    mutationFn: () =>
      ipc.updateCustomer({
        id: customerId,
        name: editName,
        phone: editPhone,
        businessName: editBiz,
        gstNumber: editGst,
        address: editAddr,
      }),
    onSuccess: () => {
      toast.success("Customer updated");
      setShowEdit(false);
      void qc.invalidateQueries({ queryKey: ["customer-detail", customerId] });
      void qc.invalidateQueries({ queryKey: ["customers"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const [saleIdemKey, setSaleIdemKey] = useState(() => generateIdempotencyKey());
  const saleMut = useMutation({
    mutationFn: () =>
      ipc.postSaleV2({
        customerId,
        saleType,
        items: saleItems.map((it) => ({
          itemId: it.itemId || undefined,
          name: it.name,
          qtyMilli: parseQtyMilli(it.qty),
          pricePaise: rupeesToPaise(it.price),
          hsnCode: it.hsnCode || undefined,
        })),
        outwardFreightPaise: rupeesToPaise(transportCost),
        paidAmountPaise: rupeesToPaise(salePaidAmt),
        paymentMethod: rupeesToPaise(salePaidAmt) > 0 ? salePayMethod : undefined,
        date: saleDate,
        receiptAttachmentId: saleAttId,
        idempotencyKey: saleIdemKey,
      }),
    onSuccess: () => {
      toast.success("Sale recorded — stock & ledger updated");
      setShowSaleModal(false);
      setSaleItems([{ itemId: "", name: "", qty: "1", price: "" }]);
      setTransportCost("0");
      setSalePaidAmt("0");
      setSalePayMethod("cash");
      setSaleAttId(undefined);
      setSaleIdemKey(generateIdempotencyKey());
      void qc.invalidateQueries({ queryKey: ["customer-detail", customerId] });
      void qc.invalidateQueries({ queryKey: ["customer-transactions"] });
      void qc.invalidateQueries({ queryKey: ["inventory"] });
      void qc.invalidateQueries({ queryKey: ["inventory-selector"] });
      void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
      void qc.invalidateQueries({ queryKey: ["advanced-analytics"] });
      void qc.invalidateQueries({ queryKey: ["quick-health-pulse"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const [payIdemKey, setPayIdemKey] = useState(() => generateIdempotencyKey());
  const payMut = useMutation({
    mutationFn: () =>
      ipc.createPayment({
        customerId,
        paymentType: payType,
        paymentMethod: payMethod,
        amountPaise: rupeesToPaise(payAmount),
        date: payDate,
        notes: payNotes,
        receiptAttachmentId: payAttId,
        idempotencyKey: payIdemKey,
      }),
    onSuccess: () => {
      toast.success("Payment recorded");
      setShowPayModal(false);
      setPayAmount("");
      setPayNotes("");
      setPayAttId(undefined);
      setPayIdemKey(generateIdempotencyKey());
      void qc.invalidateQueries({ queryKey: ["customer-detail", customerId] });
      void qc.invalidateQueries({ queryKey: ["customer-transactions"] });
      void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
      void qc.invalidateQueries({ queryKey: ["quick-health-pulse"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const handleUploadReceipt = async (e: ChangeEvent<HTMLInputElement>, target: "sale" | "pay" | string) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    try {
      if (target !== "sale" && target !== "pay") setUploadingTxId(target);
      const b64 = await fileToBase64(file);
      const info = await ipc.storeAttachmentBase64(file.name, b64);
      if (target === "sale") {
        setSaleAttId(info.id);
        toast.success(`Attached ${info.originalFilename}`);
      } else if (target === "pay") {
        setPayAttId(info.id);
        toast.success(`Attached ${info.originalFilename}`);
      } else {
        await ipc.attachReceipt(target, info.id);
        toast.success("Receipt linked to transaction");
        void qc.invalidateQueries({ queryKey: ["customer-transactions"] });
      }
    } catch (err) {
      toast.error(parseIpcError(err));
    } finally {
      setUploadingTxId(null);
    }
  };

  const handleExport = async (kind: "xlsx" | "pdf") => {
    if (exporting || !customerId) return;
    setExporting(kind);
    try {
      const exportFilter = {
        customerId,
        startDate: startDate || undefined,
        endDate: endDate || undefined,
      };
      const res =
        kind === "xlsx"
          ? await ipc.exportCustomerHistoryXlsx(exportFilter)
          : await ipc.exportCustomerHistoryPdf(exportFilter);
      downloadExportResult(res);
      toast.success(
        onlyPayments
          ? `Exported complete customer history (${res.filename})`
          : `Exported ${res.filename}`,
      );
    } catch (err) {
      toast.error(parseIpcError(err));
    } finally {
      setExporting(null);
    }
  };

  const detail = detailQuery.data;
  if (detailQuery.isLoading) return <div className="p-8 text-muted">Loading customer ledger...</div>;
  if (!detail) return <div className="p-8 text-rose-400">Customer not found.</div>;

  const { customer, financials } = detail;
  const invItems: InventoryItemRecord[] = stockQuery.data?.items ?? [];

  const draftSaleTotalPaise =
    saleItems.reduce(
      (sum, it) => sum + calcLineAmountPaise(parseQtyMilli(it.qty), rupeesToPaise(it.price)),
      0,
    ) + rupeesToPaise(transportCost);
  const salePaidPaise = rupeesToPaise(salePaidAmt);

  return (
    <div className="space-y-6 max-w-7xl mx-auto">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div className="flex items-center gap-3">
          <Link to="/customers" className="p-2 rounded-xl bg-surface border border-border hover:bg-surface-hover">
            <ArrowLeft className="w-4 h-4" />
          </Link>
          <div>
            <div className="flex items-center gap-2">
              <h1 className="text-2xl font-bold">{customer.name}</h1>
              {customer.partyRole && (
                <span className="px-2 py-0.5 rounded-lg bg-brand/15 text-brand text-[10px] font-semibold uppercase">
                  {customer.partyRole}
                </span>
              )}
              <button onClick={openEditModal} className="p-1.5 rounded-lg text-muted hover:text-brand hover:bg-surface-hover">
                <Edit3 className="w-4 h-4" />
              </button>
            </div>
            <p className="text-xs text-muted">
              {customer.businessName || "Individual"} • {customer.phone || "No phone"}
              {customer.gstNumber ? ` • GSTIN: ${customer.gstNumber}` : ""}
              {(financials.supplierPayablePaise ?? 0) !== 0
                ? ` • Supplier Payable: ${formatRupees(financials.supplierPayablePaise ?? 0)}`
                : ""}
            </p>
          </div>
        </div>

        <div className="flex flex-wrap gap-2">
          <Link
            to="/orders"
            className="flex items-center gap-1.5 px-3.5 py-2 rounded-xl bg-surface border border-border text-sm font-medium hover:bg-surface-hover"
          >
            <Truck className="w-4 h-4 text-brand" /> Orders
          </Link>
          <button
            onClick={() => setShowSaleModal(true)}
            className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium hover:opacity-90"
          >
            <Plus className="w-4 h-4" /> Add Sale
          </button>
          <button
            onClick={() => setShowPayModal(true)}
            className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-emerald-600 text-white text-sm font-medium hover:bg-emerald-500"
          >
            <Plus className="w-4 h-4" /> Add Payment
          </button>
        </div>
      </div>

      {/* 5 Metric Cards */}
      <div className="grid grid-cols-2 lg:grid-cols-5 gap-4">
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Product Sent</div>
          <div className="text-lg font-bold font-mono mt-1">{formatRupees(financials.productSentPaise)}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Product Received</div>
          <div className="text-lg font-bold font-mono mt-1">{formatRupees(financials.productReceivedPaise)}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Payment Received</div>
          <div className="text-lg font-bold font-mono text-emerald-400 mt-1">{formatRupees(financials.paymentReceivedPaise)}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Payment Given</div>
          <div className="text-lg font-bold font-mono text-rose-400 mt-1">{formatRupees(financials.paymentGivenPaise)}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-brand/40">
          <div className="text-xs text-muted">Current Balance</div>
          <div className={`text-lg font-bold font-mono mt-1 ${
            financials.currentBalancePaise > 0 ? "text-amber-400" : "text-emerald-400"
          }`}>
            {formatRupees(financials.currentBalancePaise)}
          </div>
        </div>
      </div>

      {/* Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-3 bg-surface p-3.5 rounded-2xl border border-border">
        <div className="text-sm font-semibold">Account Ledger ({txQuery.data?.total ?? 0} entries)</div>
        <div className="flex flex-wrap items-center gap-2">
          <DateRangePickerPopover
            startDate={startDate}
            endDate={endDate}
            onChange={(s, e) => { setStartDate(s); setEndDate(e); setPage(1); }}
            onlyPayments={onlyPayments}
            onOnlyPaymentsChange={(v) => { setOnlyPayments(v); setPage(1); }}
          />
          <button
            disabled={exporting !== null}
            onClick={() => void handleExport("xlsx")}
            className="flex items-center gap-1.5 px-3 py-2 rounded-xl border border-border hover:bg-surface-hover text-xs font-medium disabled:opacity-60"
          >
            <FileSpreadsheet className="w-4 h-4 text-emerald-400" /> {exporting === "xlsx" ? "Exporting..." : "Excel"}
          </button>
          <button
            disabled={exporting !== null}
            onClick={() => void handleExport("pdf")}
            className="flex items-center gap-1.5 px-3 py-2 rounded-xl border border-border hover:bg-surface-hover text-xs font-medium disabled:opacity-60"
          >
            <FileText className="w-4 h-4 text-rose-400" /> {exporting === "pdf" ? "Exporting..." : "PDF"}
          </button>
        </div>
      </div>

      {/* Ledger Table */}
      <div className="rounded-2xl bg-surface border border-border overflow-hidden">
        <div className="overflow-x-auto">
          <table className="w-full text-sm">
            <thead className="bg-background/60 text-xs text-muted uppercase border-b border-border">
              <tr>
                <th className="text-left px-4 py-3">Date</th>
                <th className="text-left px-4 py-3">Category / Type</th>
                <th className="text-left px-4 py-3">Particulars / Items</th>
                <th className="text-right px-4 py-3">Amount</th>
                <th className="text-right px-4 py-3">Paid Inline</th>
                <th className="text-center px-4 py-3">Receipt</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {txQuery.isLoading ? (
                <tr><td colSpan={6} className="p-8 text-center text-muted">Loading ledger...</td></tr>
              ) : !txQuery.data || txQuery.data.data.length === 0 ? (
                <tr><td colSpan={6} className="p-8 text-center text-muted">No transactions in this range.</td></tr>
              ) : (
                txQuery.data.data.map((tx) => (
                  <tr key={tx.id} className="hover:bg-surface-hover/50 align-top">
                    <td className="px-4 py-3 font-mono text-xs whitespace-nowrap">{tx.txDate}</td>
                    <td className="px-4 py-3">
                      <span className={`px-2 py-0.5 rounded-md text-[11px] font-semibold ${
                        tx.category === "SALE"
                          ? "bg-brand/15 text-brand"
                          : tx.transactionType === "received"
                            ? "bg-emerald-500/15 text-emerald-400"
                            : "bg-rose-500/15 text-rose-400"
                      }`}>
                        {tx.category} • {tx.transactionType.toUpperCase()}
                      </span>
                      {tx.paymentMethod && (
                        <div className="text-[11px] text-muted mt-1">{tx.paymentMethod.toUpperCase()}</div>
                      )}
                    </td>
                    <td className="px-4 py-3">
                      {tx.category === "SALE" && tx.items.length > 0 ? (
                        <div className="space-y-1">
                          {tx.items.map((it, i) => (
                            <div key={i} className="text-xs flex justify-between gap-4">
                              <span className="font-medium">{it.name}</span>
                              <span className="text-muted font-mono">
                                {formatMilli(it.qtyMilli)} × {formatRupees(it.pricePaise)}
                              </span>
                            </div>
                          ))}
                          {tx.transportationCostPaise > 0 && (
                            <div className="text-[11px] text-muted">
                              Transport: {formatRupees(tx.transportationCostPaise)}
                            </div>
                          )}
                        </div>
                      ) : (
                        <span className="text-xs text-muted">{tx.notes || "Ledger payment"}</span>
                      )}
                    </td>
                    <td className="px-4 py-3 text-right font-mono font-semibold">
                      {formatRupees(tx.amountPaise)}
                    </td>
                    <td className="px-4 py-3 text-right font-mono text-xs">
                      {tx.category === "SALE" && tx.paidAmountPaise > 0 ? (
                        <span className="px-2 py-0.5 rounded bg-emerald-500/15 text-emerald-400">
                          {formatRupees(tx.paidAmountPaise)}
                        </span>
                      ) : "—"}
                    </td>
                    <td className="px-4 py-3 text-center">
                      {tx.receiptAttachmentId ? (
                        <button
                          onClick={() => setViewAttachmentId(tx.receiptAttachmentId!)}
                          className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-brand/15 text-brand text-xs hover:bg-brand/25"
                        >
                          <Eye className="w-3.5 h-3.5" /> View
                        </button>
                      ) : (
                        <label className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-surface-hover text-xs cursor-pointer hover:opacity-80">
                          <Paperclip className="w-3.5 h-3.5" />
                          {uploadingTxId === tx.id ? "Uploading..." : "Attach"}
                          <input
                            type="file"
                            accept="image/*,application/pdf"
                            className="hidden"
                            onChange={(e) => void handleUploadReceipt(e, tx.id)}
                          />
                        </label>
                      )}
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
        {txQuery.data && txQuery.data.totalPages > 1 && (
          <div className="px-4 py-3 border-t border-border flex items-center justify-between text-xs text-muted">
            <span>
              Page {txQuery.data.page} of {txQuery.data.totalPages} ({txQuery.data.total} entries)
            </span>
            <div className="flex gap-1.5">
              <button
                disabled={page <= 1}
                onClick={() => setPage((p) => p - 1)}
                aria-label="Previous ledger page"
                className="p-1.5 rounded-lg border border-border disabled:opacity-40 hover:bg-surface-hover"
              >
                <ChevronLeft className="w-4 h-4" />
              </button>
              <button
                disabled={page >= txQuery.data.totalPages}
                onClick={() => setPage((p) => p + 1)}
                aria-label="Next ledger page"
                className="p-1.5 rounded-lg border border-border disabled:opacity-40 hover:bg-surface-hover"
              >
                <ChevronRight className="w-4 h-4" />
              </button>
            </div>
          </div>
        )}
      </div>

      {/* Edit Customer Modal */}
      <Modal open={showEdit} onClose={() => setShowEdit(false)} title="Edit Customer Details">
        <form onSubmit={(e: FormEvent) => { e.preventDefault(); updateMut.mutate(); }} className="space-y-3">
          <div>
            <label className="block text-xs text-muted mb-1">Full Name *</label>
            <input required value={editName} onChange={(e) => setEditName(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Phone</label>
              <input value={editPhone} onChange={(e) => setEditPhone(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">GSTIN</label>
              <input value={editGst} onChange={(e) => setEditGst(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm uppercase" />
            </div>
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Business Name</label>
            <input value={editBiz} onChange={(e) => setEditBiz(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Address</label>
            <textarea rows={2} value={editAddr} onChange={(e) => setEditAddr(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div className="flex justify-end gap-2 pt-2">
            <button type="button" onClick={() => setShowEdit(false)} className="px-4 py-2 rounded-xl bg-surface-hover text-sm">Cancel</button>
            <button type="submit" disabled={updateMut.isPending} className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium">Save Changes</button>
          </div>
        </form>
      </Modal>

      {/* Add Sale Modal */}
      <Modal open={showSaleModal} onClose={() => setShowSaleModal(false)} title={`New Sale for ${customer.name}`} maxWidthClass="max-w-2xl">
        <form onSubmit={(e: FormEvent) => { e.preventDefault(); saleMut.mutate(); }} className="space-y-4">
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Sale Type</label>
              <select
                value={saleType}
                onChange={(e) => setSaleType(e.target.value as "sent" | "received")}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="sent">Product Sent (Sale)</option>
                <option value="received">Product Received (Purchase/Return)</option>
              </select>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Date (IST)</label>
              <input type="date" value={saleDate} onChange={(e) => setSaleDate(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
          </div>

          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <span className="text-xs font-semibold text-muted">Line Items (Pick stock item or custom)</span>
              <button
                type="button"
                onClick={() => setSaleItems((prev) => [...prev, { itemId: "", name: "", qty: "1", price: "" }])}
                className="text-xs text-brand hover:underline"
              >
                + Add Item Row
              </button>
            </div>
            {saleItems.map((it, idx) => {
              const pickedInv = it.itemId ? invItems.find((x) => x.id === it.itemId) : undefined;
              const pCtx = it.itemId ? priceContexts[it.itemId] : undefined;
              const enteredRatePaise = rupeesToPaise(it.price || "0");
              const enteredQtyMilli = parseQtyMilli(it.qty || "0");
              const availMilli = pickedInv ? (pickedInv.availableStockMilli ?? pickedInv.currentStockMilli) : 0;
              const belowCost =
                saleType === "sent" &&
                pCtx &&
                pCtx.avgCostPaise > 0 &&
                enteredRatePaise > 0 &&
                enteredRatePaise < pCtx.avgCostPaise;
              const exceedsAvail = saleType === "sent" && pickedInv && enteredQtyMilli > availMilli;
              return (
                <div key={idx} className="space-y-1.5 p-2.5 rounded-xl bg-background/40 border border-border">
                  <div className="grid grid-cols-12 gap-2 items-start">
                    <div className="col-span-5 space-y-1.5">
                      <InventorySearchSelect
                        value={it.itemId}
                        placeholder="Search stock item or custom..."
                        onSelect={async (found) => {
                          const reqSeq = ++priceSyncSeqRef.current;
                          if (!found) {
                            setSaleItems((prev) =>
                              prev.map((r, i) =>
                                i === idx
                                  ? { ...r, itemId: "", hsnCode: undefined, priceEdited: false, priceSyncSeq: reqSeq }
                                  : r,
                              ),
                            );
                            return;
                          }
                          const basePaise = found.defaultSellPricePaise ?? 0;
                          const initialAutoPrice =
                            saleType === "sent" && basePaise > 0 ? (basePaise / 100).toFixed(2) : "";
                          setSaleItems((prev) =>
                            prev.map((r, i) =>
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
                            ctx = await ipc.getProductPriceContext(customerId, found.id);
                            setPriceContexts((prev) => ({ ...prev, [found.id]: ctx! }));
                          } catch {
                            ctx = undefined;
                          }
                          if (!ctx) return;
                          const autoPricePaise = ctx.defaultSellPricePaise ?? basePaise;
                          setSaleItems((prev) =>
                            prev.map((r, i) =>
                              i === idx && r.itemId === found.id && r.priceSyncSeq === reqSeq
                                ? {
                                    ...r,
                                    price: resolveAsyncAutofillPrice({
                                      currentPrice: r.price,
                                      initialAutoPrice,
                                      resolvedPricePaise: autoPricePaise,
                                      priceEdited: r.priceEdited,
                                      priceRowTag: `cust-sale-${idx}`,
                                      allowAutofill: saleType === "sent",
                                    }),
                                  }
                                : r,
                            ),
                          );
                        }}
                      />
                      <input
                        required
                        placeholder="Product name"
                        value={it.name}
                        onChange={(e) =>
                          setSaleItems((prev) => prev.map((r, i) => (i === idx ? { ...r, name: e.target.value } : r)))
                        }
                        className="w-full px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm"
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
                        setSaleItems((prev) => prev.map((r, i) => (i === idx ? { ...r, qty: e.target.value } : r)))
                      }
                      className="col-span-3 px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                    <input
                      required
                      type="number"
                      step="0.01"
                      min="0.01"
                      placeholder="Rate (₹)"
                      data-price-row={`cust-sale-${idx}`}
                      value={it.price}
                      onChange={(e) =>
                        setSaleItems((prev) =>
                          prev.map((r, i) => (i === idx ? { ...r, price: e.target.value, priceEdited: true } : r)),
                        )
                      }
                      className="col-span-3 px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                    <button
                      type="button"
                      disabled={saleItems.length <= 1}
                      onClick={() => setSaleItems((prev) => prev.filter((_, i) => i !== idx))}
                      className="col-span-1 p-2 text-rose-400 disabled:opacity-30"
                    >
                      <Trash2 className="w-4 h-4" />
                    </button>
                  </div>
                  {saleType === "sent" && pCtx && (
                    <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px] px-1">
                      <span className="text-muted">
                        Default Price: <strong className="text-foreground font-mono">{formatRupees(pCtx.defaultSellPricePaise)}</strong>
                      </span>
                      <span className="text-muted">
                        {pCtx.lastCustomerPricePaise != null ? (
                          <>
                            Last Sold to {customer.name}:{" "}
                            <strong className="text-emerald-400 font-mono">
                              {formatRupees(pCtx.lastCustomerPricePaise)}
                            </strong>
                            {pCtx.lastCustomerSaleDate ? ` (${pCtx.lastCustomerSaleDate})` : ""}
                          </>
                        ) : (
                          <span>First sale of this product to this customer</span>
                        )}
                      </span>
                      {belowCost && (
                        <span className="text-amber-400 font-medium">
                          Selling below cost ({formatRupees(pCtx.avgCostPaise)} avg cost)
                        </span>
                      )}
                      {exceedsAvail && pickedInv && (
                        <span className="text-rose-400 font-medium">
                          Only {formatMilli(availMilli)} {pickedInv.unit} available (after reservations)
                        </span>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>

          <div className={`grid gap-3 ${salePaidPaise > 0 ? "grid-cols-3" : "grid-cols-2"}`}>
            <div>
              <label className="block text-xs text-muted mb-1">Transport Cost (₹)</label>
              <input type="number" step="0.01" min="0" value={transportCost} onChange={(e) => setTransportCost(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Paid Now (₹)</label>
              <input type="number" step="0.01" min="0" value={salePaidAmt} onChange={(e) => setSalePaidAmt(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
            {salePaidPaise > 0 && (
              <div>
                <label className="block text-xs text-muted mb-1">Payment Method</label>
                <select value={salePayMethod} onChange={(e) => setSalePayMethod(e.target.value as "cash" | "upi" | "bank")} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm">
                  <option value="cash">Cash</option>
                  <option value="upi">UPI</option>
                  <option value="bank">Bank Transfer</option>
                </select>
              </div>
            )}
          </div>

          <div className="flex items-center justify-between bg-background/60 p-3 rounded-xl border border-border">
            <label className="flex items-center gap-2 text-xs cursor-pointer">
              <Paperclip className="w-4 h-4 text-brand" />
              <span>{saleAttId ? "Receipt attached ✓" : "Attach Receipt (PNG/JPG/PDF)"}</span>
              <input type="file" accept="image/*,application/pdf" className="hidden" onChange={(e) => void handleUploadReceipt(e, "sale")} />
            </label>
            <div className="text-sm font-bold font-mono">Total: {formatRupees(draftSaleTotalPaise)}</div>
          </div>

          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => setShowSaleModal(false)} className="px-4 py-2 rounded-xl bg-surface-hover text-sm">Cancel</button>
            <button type="submit" disabled={saleMut.isPending} className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium">
              {saleMut.isPending ? "Saving..." : "Record Sale"}
            </button>
          </div>
        </form>
      </Modal>

      {/* Add Payment Modal */}
      <Modal open={showPayModal} onClose={() => setShowPayModal(false)} title={`Record Payment — ${customer.name}`}>
        <form onSubmit={(e: FormEvent) => { e.preventDefault(); payMut.mutate(); }} className="space-y-3.5">
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Direction</label>
              <select value={payType} onChange={(e) => setPayType(e.target.value as "received" | "paid")} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm">
                <option value="received">Payment Received</option>
                <option value="paid">Payment Given</option>
              </select>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Method</label>
              <select value={payMethod} onChange={(e) => setPayMethod(e.target.value as "cash" | "upi" | "bank")} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm">
                <option value="cash">Cash</option>
                <option value="upi">UPI</option>
                <option value="bank">Bank Transfer</option>
              </select>
            </div>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Amount (₹) *</label>
              <input required type="number" step="0.01" min="0.01" value={payAmount} onChange={(e) => setPayAmount(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Date (IST)</label>
              <input type="date" value={payDate} onChange={(e) => setPayDate(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Notes</label>
            <input value={payNotes} onChange={(e) => setPayNotes(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <label className="flex items-center gap-2 text-xs cursor-pointer bg-background/60 p-3 rounded-xl border border-border">
            <Paperclip className="w-4 h-4 text-brand" />
            <span>{payAttId ? "Receipt attached ✓" : "Attach Payment Receipt (optional)"}</span>
            <input type="file" accept="image/*,application/pdf" className="hidden" onChange={(e) => void handleUploadReceipt(e, "pay")} />
          </label>
          <div className="flex justify-end gap-2 pt-2">
            <button type="button" onClick={() => setShowPayModal(false)} className="px-4 py-2 rounded-xl bg-surface-hover text-sm">Cancel</button>
            <button type="submit" disabled={payMut.isPending} className="px-4 py-2 rounded-xl bg-emerald-600 text-white text-sm font-medium">
              {payMut.isPending ? "Saving..." : "Record Payment"}
            </button>
          </div>
        </form>
      </Modal>

      <AttachmentViewer attachmentId={viewAttachmentId} onClose={() => setViewAttachmentId(null)} />
    </div>
  );
}
