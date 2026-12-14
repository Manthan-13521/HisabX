import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Paperclip, Plus, Trash2 } from "lucide-react";
import toast from "react-hot-toast";
import {
  calcLineAmountPaise,
  calcTaxPaise,
  fileToBase64,
  formatRupees,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  parseQtyMilli,
  rupeesToPaise,
  todayIST,
  type ProductCatalogItem,
  type TransactionRecord,
} from "../../lib/ipc";
import { Modal } from "../common/Modal";
import { CustomerSearchSelect } from "../common/CustomerSearchSelect";
import { ProductSearchSelect } from "../common/ProductSearchSelect";
import { DateInput } from "../common/DateInput";

export const STANDARD_UNIT_OPTIONS = [
  "Pcs",
  "Kg",
  "Gm",
  "Ltr",
  "Ml",
  "Box",
  "Pack",
  "Set",
  "Dozen",
  "Mtr",
  "Ft",
  "Bag",
  "Bottle",
  "Roll",
  "Pair",
] as const;

const CGST_SGST_PRESETS = ["0", "1.5", "2.5", "6", "9", "14"] as const;
const IGST_PRESETS = ["0", "3", "5", "12", "18", "28"] as const;
const GST_STORAGE_KEY = "hisab:last_sale_gst_rates";

interface SavedGstRates {
  cgstPct: string;
  sgstPct: string;
  igstPct: string;
}

function loadSavedGstRates(): SavedGstRates {
  try {
    const raw = localStorage.getItem(GST_STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<SavedGstRates>;
      const sanitize = (v: unknown) => {
        const str = typeof v === "string" ? v.trim() : "0";
        const num = Number(str);
        return Number.isFinite(num) && num >= 0 && num <= 100 ? str || "0" : "0";
      };
      return {
        cgstPct: sanitize(parsed.cgstPct),
        sgstPct: sanitize(parsed.sgstPct),
        igstPct: sanitize(parsed.igstPct),
      };
    }
  } catch {
    // ignore storage errors
  }
  return { cgstPct: "0", sgstPct: "0", igstPct: "0" };
}

function persistGstRates(rates: SavedGstRates) {
  try {
    localStorage.setItem(GST_STORAGE_KEY, JSON.stringify(rates));
  } catch {
    // ignore storage errors
  }
}

function pctToBps(pctStr: string): number {
  const n = Number(pctStr);
  if (!Number.isFinite(n) || n <= 0) return 0;
  return Math.min(10_000, Math.round(n * 100));
}

interface DraftSaleLine {
  key: string;
  productId?: string | null;
  name: string;
  unit: string;
  isCustomUnit: boolean;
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
    isCustomUnit: false,
    qty: "1",
    unitPrice: "",
    discount: "",
    hsnCode: "",
    directCost: "",
  };
}

interface TaxRateDropdownProps {
  id: string;
  label: string;
  valuePct: string;
  presets: readonly string[];
  amountPaise: number;
  onChangePct: (nextPct: string) => void;
}

function TaxRateDropdown({
  id,
  label,
  valuePct,
  presets,
  amountPaise,
  onChangePct,
}: TaxRateDropdownProps) {
  const isPreset = presets.includes(valuePct);
  const [customMode, setCustomMode] = useState(!isPreset && Number(valuePct) > 0);

  useEffect(() => {
    if (presets.includes(valuePct) && valuePct !== "CUSTOM") {
      setCustomMode(false);
    } else if (!presets.includes(valuePct)) {
      setCustomMode(true);
    }
  }, [valuePct, presets]);

  return (
    <div>
      <label htmlFor={id} className="block text-xs text-muted mb-1">
        {label}
      </label>
      <div className="space-y-1.5">
        <select
          id={id}
          aria-label={label}
          value={customMode ? "CUSTOM" : presets.includes(valuePct) ? valuePct : "CUSTOM"}
          onChange={(e) => {
            const v = e.target.value;
            if (v === "CUSTOM") {
              setCustomMode(true);
              if (presets.includes(valuePct)) onChangePct("0");
            } else {
              setCustomMode(false);
              onChangePct(v);
            }
          }}
          className="w-full px-3 py-2 rounded-xl bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-sm text-foreground"
        >
          {presets.map((rate) => (
            <option key={rate} value={rate}>
              {rate}%
            </option>
          ))}
          <option value="CUSTOM">Custom %...</option>
        </select>
        {customMode && (
          <input
            type="number"
            min="0"
            max="100"
            step="0.01"
            aria-label={`${label} Custom %`}
            value={valuePct}
            onChange={(e) => onChangePct(e.target.value)}
            placeholder="Rate %"
            className="w-full px-3 py-1.5 rounded-xl bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-xs text-foreground"
          />
        )}
        <div className="text-[11px] text-muted tabular-nums text-right">
          {formatRupees(amountPaise)}
        </div>
      </div>
    </div>
  );
}

function paiseToInputStr(paise: number): string {
  if (!paise) return "";
  return (paise / 100).toFixed(2).replace(/\.?0+$/, "");
}

function milliToQtyStr(milli: number): string {
  if (!milli) return "1";
  return (milli / 1000).toFixed(3).replace(/\.?0+$/, "");
}

function inferTaxPctString(taxPaise: number, taxableBasePaise: number, presets: readonly string[]): string {
  if (taxPaise <= 0 || taxableBasePaise <= 0) return "0";
  for (const preset of presets) {
    if (calcTaxPaise(taxableBasePaise, pctToBps(preset)) === taxPaise) {
      return preset;
    }
  }
  const approxBps = Math.round((taxPaise * 10_000) / taxableBasePaise);
  for (const delta of [0, -1, 1]) {
    const candidate = Math.max(0, Math.min(10_000, approxBps + delta));
    if (calcTaxPaise(taxableBasePaise, candidate) === taxPaise) {
      return (candidate / 100).toFixed(2).replace(/\.?0+$/, "");
    }
  }
  return ((taxPaise * 100) / taxableBasePaise).toFixed(2).replace(/\.?0+$/, "");
}

interface SaleTransactionModalProps {
  open: boolean;
  onClose: () => void;
  fixedCustomer?: { id: string; name: string };
  initialDirection?: "sent" | "received";
  editingTransaction?: TransactionRecord | null;
  onSaved?: () => void;
}

export function SaleTransactionModal({
  open,
  onClose,
  fixedCustomer,
  initialDirection = "sent",
  editingTransaction = null,
  onSaved,
}: SaleTransactionModalProps) {
  const qc = useQueryClient();
  const isEditing = Boolean(editingTransaction);

  const [txDate, setTxDate] = useState(todayIST());
  const [saleType, setSaleType] = useState<"sent" | "received">(initialDirection);
  const [receivedKind, setReceivedKind] = useState<"purchase" | "sales_return" | "other">("purchase");
  const [customerId, setCustomerId] = useState(fixedCustomer?.id || "");
  const [lines, setLines] = useState<DraftSaleLine[]>([emptyLine()]);
  const [transport, setTransport] = useState("");
  const [billDiscount, setBillDiscount] = useState("");
  const [cgstPct, setCgstPct] = useState(() => loadSavedGstRates().cgstPct);
  const [sgstPct, setSgstPct] = useState(() => loadSavedGstRates().sgstPct);
  const [igstPct, setIgstPct] = useState(() => loadSavedGstRates().igstPct);
  const [notes, setNotes] = useState("");
  const [receiptId, setReceiptId] = useState<string | undefined>(undefined);
  const [receiptName, setReceiptName] = useState("");
  const [keepOriginalReceipt, setKeepOriginalReceipt] = useState(false);
  const [showUnitCost, setShowUnitCost] = useState(false);
  const submittingRef = useRef(false);
  const lastSaleAttemptRef = useRef<{ signature: string; idempotencyKey: string } | null>(null);

  useEffect(() => {
    if (!open) return;
    if (editingTransaction) {
      setTxDate(editingTransaction.txDate);
      const isSent = editingTransaction.transactionType === "sent";
      setSaleType(isSent ? "sent" : "received");
      setReceivedKind(
        editingTransaction.receivedKind === "SALES_RETURN"
          ? "sales_return"
          : editingTransaction.receivedKind === "OTHER"
          ? "other"
          : "purchase"
      );
      setCustomerId(editingTransaction.customerId);
      const mappedLines: DraftSaleLine[] =
        editingTransaction.items.length > 0
          ? editingTransaction.items.map((it, i) => {
              const u = it.unit?.trim() || "Pcs";
              const isPreset = (STANDARD_UNIT_OPTIONS as readonly string[]).includes(u);
              return {
                key: `${editingTransaction.id}_${i}_${Date.now()}`,
                productId: it.productId ?? null,
                name: it.name,
                unit: u,
                isCustomUnit: !isPreset,
                qty: milliToQtyStr(it.qtyMilli),
                unitPrice: paiseToInputStr(it.pricePaise),
                discount: paiseToInputStr(it.discountPaise || 0),
                hsnCode: it.hsnCode || "",
                directCost: it.directCostPaise != null ? paiseToInputStr(it.directCostPaise) : "",
              };
            })
          : [emptyLine()];
      const lineDiscSum = editingTransaction.items.reduce(
        (acc, it) => acc + (it.discountPaise || 0),
        0
      );
      const inferredBillDisc = Math.max(0, (editingTransaction.discountPaise || 0) - lineDiscSum);
      const taxableBase = Math.max(
        0,
        (editingTransaction.subtotalPaise || 0) + (editingTransaction.transportationCostPaise || 0)
      );
      setLines(mappedLines);
      setTransport(paiseToInputStr(editingTransaction.transportationCostPaise || 0));
      setBillDiscount(paiseToInputStr(inferredBillDisc));
      setCgstPct(inferTaxPctString(editingTransaction.cgstPaise || 0, taxableBase, CGST_SGST_PRESETS));
      setSgstPct(inferTaxPctString(editingTransaction.sgstPaise || 0, taxableBase, CGST_SGST_PRESETS));
      setIgstPct(inferTaxPctString(editingTransaction.igstPaise || 0, taxableBase, IGST_PRESETS));
      setNotes(editingTransaction.notes || "");
      setReceiptId(editingTransaction.receiptAttachmentId || undefined);
      setReceiptName(editingTransaction.receiptAttachmentId ? "Existing receipt attached" : "");
      setKeepOriginalReceipt(false);
      setShowUnitCost(editingTransaction.items.some((it) => it.directCostPaise != null));
      return;
    }

    const saved = loadSavedGstRates();
    setTxDate(todayIST());
    setSaleType(initialDirection);
    setReceivedKind("purchase");
    setCustomerId(fixedCustomer?.id || "");
    setLines([emptyLine()]);
    setTransport("");
    setBillDiscount("");
    setCgstPct(saved.cgstPct);
    setSgstPct(saved.sgstPct);
    setIgstPct(saved.igstPct);
    setNotes("");
    setReceiptId(undefined);
    setReceiptName("");
    setKeepOriginalReceipt(false);
    setShowUnitCost(false);
  }, [open, fixedCustomer?.id, initialDirection, editingTransaction]);

  const updateTaxRates = (next: SavedGstRates) => {
    setCgstPct(next.cgstPct);
    setSgstPct(next.sgstPct);
    setIgstPct(next.igstPct);
    if (!isEditing) {
      persistGstRates(next);
    }
  };

  const handleCgstChange = (val: string) => {
    const nonZero = pctToBps(val) > 0;
    updateTaxRates({
      cgstPct: val,
      sgstPct,
      igstPct: nonZero ? "0" : igstPct,
    });
  };

  const handleSgstChange = (val: string) => {
    const nonZero = pctToBps(val) > 0;
    updateTaxRates({
      cgstPct,
      sgstPct: val,
      igstPct: nonZero ? "0" : igstPct,
    });
  };

  const handleIgstChange = (val: string) => {
    const nonZero = pctToBps(val) > 0;
    updateTaxRates({
      cgstPct: nonZero ? "0" : cgstPct,
      sgstPct: nonZero ? "0" : sgstPct,
      igstPct: val,
    });
  };

  const computedPreview = useMemo(() => {
    let sub = 0;
    for (const l of lines) {
      const qm = parseQtyMilli(l.qty);
      const pp = rupeesToPaise(l.unitPrice);
      const disc = l.discount.trim() ? rupeesToPaise(l.discount) : 0;
      sub += Math.max(0, calcLineAmountPaise(qm, pp) - disc);
    }
    const tr = transport.trim() ? rupeesToPaise(transport) : 0;
    const bd = billDiscount.trim() ? rupeesToPaise(billDiscount) : 0;
    const taxableBase = Math.max(0, sub - bd + tr);
    const cgstPaise = calcTaxPaise(taxableBase, pctToBps(cgstPct));
    const sgstPaise = calcTaxPaise(taxableBase, pctToBps(sgstPct));
    const igstPaise = calcTaxPaise(taxableBase, pctToBps(igstPct));
    return {
      subtotalPaise: sub,
      cgstPaise,
      sgstPaise,
      igstPaise,
      grandTotalPaise: taxableBase + cgstPaise + sgstPaise + igstPaise,
    };
  }, [lines, transport, billDiscount, cgstPct, sgstPct, igstPct]);

  const postMutation = useMutation({
    mutationFn: () => {
      const targetCustomerId = fixedCustomer?.id || customerId;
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
      if (!isEditing) {
        persistGstRates({ cgstPct, sgstPct, igstPct });
      }
      const effectiveSaleType =
        saleType === "sent"
          ? "sent"
          : receivedKind === "sales_return"
          ? "sales_return"
          : receivedKind === "other"
          ? "received_other"
          : "received";
      if (editingTransaction) {
        return ipc.updateSale({
          txId: editingTransaction.id,
          expectedRevision: editingTransaction.revision,
          customerId: targetCustomerId,
          saleType: effectiveSaleType,
          items: payloadLines,
          transportationCostPaise: transport.trim() ? rupeesToPaise(transport) : 0,
          billDiscountPaise: billDiscount.trim() ? rupeesToPaise(billDiscount) : 0,
          cgstPaise: computedPreview.cgstPaise,
          sgstPaise: computedPreview.sgstPaise,
          igstPaise: computedPreview.igstPaise,
          date: txDate,
          receiptAttachmentId: receiptId,
          notes: notes.trim(),
        });
      }
      const draftSignature = JSON.stringify({
        customerId: targetCustomerId,
        saleType: effectiveSaleType,
        items: payloadLines,
        transport: transport.trim(),
        billDiscount: billDiscount.trim(),
        cgstPct,
        sgstPct,
        igstPct,
        txDate,
        receiptId,
        notes: notes.trim(),
      });
      if (lastSaleAttemptRef.current?.signature !== draftSignature) {
        lastSaleAttemptRef.current = {
          signature: draftSignature,
          idempotencyKey: generateIdempotencyKey(),
        };
      }
      return ipc.postSale({
        customerId: targetCustomerId,
        saleType: effectiveSaleType,
        items: payloadLines,
        transportationCostPaise: transport.trim() ? rupeesToPaise(transport) : 0,
        billDiscountPaise: billDiscount.trim() ? rupeesToPaise(billDiscount) : 0,
        cgstPaise: computedPreview.cgstPaise,
        sgstPaise: computedPreview.sgstPaise,
        igstPaise: computedPreview.igstPaise,
        paidAmountPaise: 0,
        date: txDate,
        receiptAttachmentId: receiptId,
        idempotencyKey: lastSaleAttemptRef.current.idempotencyKey,
        notes: notes.trim(),
      });
    },
    onSuccess: (posting) => {
      lastSaleAttemptRef.current = null;
      toast.success(
        isEditing
          ? "Transaction updated"
          : saleType === "sent"
          ? "Product Sent recorded"
          : receivedKind === "sales_return"
          ? "Sales Return recorded"
          : "Product Received recorded"
      );
      void qc.invalidateQueries({ queryKey: ["entry-activity"] });
      void qc.invalidateQueries({ queryKey: ["sales-register"] });
      void qc.invalidateQueries({ queryKey: ["product-catalog"] });
      void qc.invalidateQueries({ queryKey: ["customers"] });
      for (const id of new Set([posting.customerId, editingTransaction?.customerId])) {
        if (!id) continue;
        void qc.invalidateQueries({ queryKey: ["customer-detail", id] });
        void qc.invalidateQueries({ queryKey: ["customer-ledger", id] });
      }
      void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
      void qc.invalidateQueries({ queryKey: ["hisab-analysis"] });
      void qc.invalidateQueries({ queryKey: ["sales-trends"] });
      void qc.invalidateQueries({ queryKey: ["cloud-storage-usage"] });
      void qc.invalidateQueries({ queryKey: ["cloud-overview"] });
      onSaved?.();
      onClose();
    },
    onError: (err) => toast.error(parseIpcError(err)),
    onSettled: () => {
      submittingRef.current = false;
    },
  });

  const handleUploadReceipt = async (file: File) => {
    try {
      const b64 = await fileToBase64(file);
      const att = await ipc.storeAttachmentBase64(file.name, b64, keepOriginalReceipt);
      setReceiptId(att.id);
      setReceiptName(att.originalFilename);
      toast.success(`Attached ${att.originalFilename}`);
    } catch (err) {
      toast.error(parseIpcError(err));
    }
  };

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (submittingRef.current || postMutation.isPending) return;
    if (!(fixedCustomer?.id || customerId)) {
      toast.error("Please select a customer");
      return;
    }
    if (lines.some((l) => !l.name.trim() || parseQtyMilli(l.qty) <= 0)) {
      toast.error("Each item must have a product name and positive quantity");
      return;
    }
    if (lines.some((l) => l.isCustomUnit && !l.unit.trim())) {
      toast.error("Please enter a custom unit or pick one from the dropdown");
      return;
    }
    submittingRef.current = true;
    postMutation.mutate();
  };

  const updateLine = (idx: number, patch: Partial<DraftSaleLine>) => {
    setLines((prev) => prev.map((l, i) => (i === idx ? { ...l, ...patch } : l)));
  };

  const selectCatalogProduct = (idx: number, p: ProductCatalogItem) => {
    const unitVal = p.unit?.trim() || "Pcs";
    const isPreset = (STANDARD_UNIT_OPTIONS as readonly string[]).includes(unitVal);
    updateLine(idx, {
      productId: p.id,
      name: p.name,
      unit: unitVal,
      isCustomUnit: !isPreset,
      unitPrice: (p.defaultSellPricePaise / 100).toFixed(2).replace(/\.00$/, ""),
      hsnCode: p.hsnCode || "",
      directCost:
        p.defaultDirectCostPaise != null
          ? (p.defaultDirectCostPaise / 100).toFixed(2).replace(/\.00$/, "")
          : "",
    });
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={isEditing ? "Edit Product Transaction" : "New Product Transaction"}
      maxWidthClass="max-w-3xl"
    >
      <form onSubmit={handleSubmit} className="space-y-3">
        <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div>
            <label htmlFor="sale-date" className="block text-xs text-muted mb-1">
              Transaction Date *
            </label>
            <DateInput
              id="sale-date"
              required
              value={txDate}
              onChange={setTxDate}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-sm text-foreground"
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
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-sm text-foreground"
            >
              <option value="sent">Product Sent (Receivable +)</option>
              <option value="received">Product Received (Payable +)</option>
            </select>
            {saleType === "received" && (
              <select
                id="sale-received-kind"
                aria-label="Receipt Classification"
                value={receivedKind}
                onChange={(e) =>
                  setReceivedKind(e.target.value as "purchase" | "sales_return" | "other")
                }
                className="mt-1.5 w-full px-3 py-1.5 rounded-xl bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-xs text-foreground"
              >
                <option value="purchase">Purchase / Supplier Goods (Not COGS)</option>
                <option value="sales_return">Sales Return from Customer (Reduces Net Sales)</option>
                <option value="other">Other Product Receipt (Not COGS)</option>
              </select>
            )}
          </div>

          <div>
            <span className="block text-xs text-muted mb-1">Customer *</span>
            {fixedCustomer ? (
              <div
                className="w-full px-3 py-2 rounded-xl bg-background border border-border text-sm font-medium text-foreground truncate"
                title={fixedCustomer.name}
              >
                {fixedCustomer.name}
              </div>
            ) : (
              <CustomerSearchSelect
                value={customerId}
                initialLabel={editingTransaction?.customerName}
                required
                onSelect={(c) => setCustomerId(c?.id || "")}
              />
            )}
          </div>
        </div>

        {/* Multi-line Product Entry */}
        <div className="space-y-1.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-xs font-semibold text-muted uppercase tracking-wider">
              Products ({lines.length})
            </span>
            <div className="flex items-center gap-3">
              {(saleType === "sent" || receivedKind === "sales_return") && (
                <button
                  type="button"
                  onClick={() => setShowUnitCost((s) => !s)}
                  className="text-[11px] text-muted hover:text-foreground underline-offset-2 hover:underline"
                >
                  {showUnitCost ? "Hide Unit Cost" : "Optional: Unit Cost (COGS)"}
                </button>
              )}
              <button
                type="button"
                onClick={() => setLines((p) => [...p, emptyLine()])}
                className="inline-flex items-center gap-1 text-xs text-brand font-medium hover:underline"
              >
                <Plus className="w-3.5 h-3.5" /> Add Product Line
              </button>
            </div>
          </div>

          <div className="rounded-xl border border-border bg-surface/60">
            <div className="hidden sm:grid sm:grid-cols-[minmax(0,2.5fr)_5rem_6rem_7rem_7.25rem_2rem] gap-2 px-2.5 py-2 border-b border-border bg-surface-hover/70 rounded-t-xl text-[11px] font-semibold text-muted uppercase tracking-wide items-center">
              <div>Product Name</div>
              <div>Qty</div>
              <div>Unit</div>
              <div>Unit Price</div>
              <div className="text-right">Amount</div>
              <div aria-hidden="true" />
            </div>

            <div className="divide-y divide-border">
              {lines.map((line, idx) => {
                const lineAmt = Math.max(
                  0,
                  calcLineAmountPaise(parseQtyMilli(line.qty), rupeesToPaise(line.unitPrice)) -
                    (line.discount ? rupeesToPaise(line.discount) : 0)
                );
                const unitSelectVal = line.isCustomUnit
                  ? "__CUSTOM__"
                  : (STANDARD_UNIT_OPTIONS as readonly string[]).includes(line.unit)
                  ? line.unit
                  : "__CUSTOM__";

                return (
                  <div
                    key={line.key}
                    className="px-2.5 py-2 transition-colors hover:bg-surface-hover/40"
                  >
                    <div className="grid grid-cols-1 sm:grid-cols-[minmax(0,2.5fr)_5rem_6rem_7rem_7.25rem_2rem] gap-2 items-center">
                      <div>
                        <ProductSearchSelect
                          value={line.name}
                          onChangeName={(name) => updateLine(idx, { name, productId: null })}
                          onSelectProduct={(p) => selectCatalogProduct(idx, p)}
                          inputClassName="w-full pr-7 pl-2.5 py-1.5 rounded-lg bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-sm text-foreground"
                        />
                      </div>
                      <div>
                        <input
                          type="text"
                          inputMode="decimal"
                          required
                          aria-label={`Qty row ${idx + 1}`}
                          value={line.qty}
                          onChange={(e) => updateLine(idx, { qty: e.target.value })}
                          className="w-full px-2 py-1.5 rounded-lg bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-sm text-foreground tabular-nums"
                        />
                      </div>
                      <div>
                        <select
                          aria-label={`Unit row ${idx + 1}`}
                          value={unitSelectVal}
                          onChange={(e) => {
                            const v = e.target.value;
                            if (v === "__CUSTOM__") {
                              updateLine(idx, {
                                isCustomUnit: true,
                                unit: (STANDARD_UNIT_OPTIONS as readonly string[]).includes(line.unit)
                                  ? ""
                                  : line.unit,
                              });
                            } else {
                              updateLine(idx, { isCustomUnit: false, unit: v });
                            }
                          }}
                          className="w-full px-2 py-1.5 rounded-lg bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-sm text-foreground"
                        >
                          {STANDARD_UNIT_OPTIONS.map((u) => (
                            <option key={u} value={u}>
                              {u}
                            </option>
                          ))}
                          <option value="__CUSTOM__">Custom...</option>
                        </select>
                      </div>
                      <div className="relative flex items-center">
                        <span className="absolute left-2 text-xs text-muted pointer-events-none">₹</span>
                        <input
                          type="text"
                          inputMode="decimal"
                          required
                          aria-label={`Unit Price row ${idx + 1}`}
                          value={line.unitPrice}
                          onChange={(e) => updateLine(idx, { unitPrice: e.target.value })}
                          placeholder="0.00"
                          className="w-full pl-5 pr-2 py-1.5 rounded-lg bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-sm text-foreground tabular-nums"
                        />
                      </div>
                      <div className="font-semibold tabular-nums text-sm text-foreground text-right whitespace-nowrap">
                        {formatRupees(lineAmt)}
                      </div>
                      <div className="flex justify-end">
                        {lines.length > 1 && (
                          <button
                            type="button"
                            onClick={() => setLines((p) => p.filter((_, i) => i !== idx))}
                            aria-label="Remove product line"
                            className="p-1 rounded-md text-muted hover:text-rose-500 hover:bg-rose-500/10 transition-colors"
                          >
                            <Trash2 className="w-4 h-4" />
                          </button>
                        )}
                      </div>
                    </div>
                    {(unitSelectVal === "__CUSTOM__" ||
                      (showUnitCost && (saleType === "sent" || receivedKind === "sales_return"))) && (
                      <div className="mt-1.5 flex flex-wrap items-center justify-end gap-2">
                        {unitSelectVal === "__CUSTOM__" && (
                          <input
                            type="text"
                            required
                            aria-label={`Custom unit row ${idx + 1}`}
                            value={line.unit}
                            onChange={(e) => updateLine(idx, { unit: e.target.value, isCustomUnit: true })}
                            placeholder="Enter unit (e.g. Tin)"
                            className="w-40 px-2 py-1 rounded-lg bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-xs text-foreground"
                          />
                        )}
                        {showUnitCost && (saleType === "sent" || receivedKind === "sales_return") && (
                          <div className="flex items-center gap-1.5">
                            <label className="text-[11px] text-muted">Unit Cost (₹, opt):</label>
                            <input
                              type="text"
                              inputMode="decimal"
                              aria-label={`Unit Cost row ${idx + 1}`}
                              value={line.directCost}
                              onChange={(e) => updateLine(idx, { directCost: e.target.value })}
                              placeholder="Optional COGS"
                              className="w-28 px-2 py-1 rounded-lg bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-xs text-foreground"
                            />
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        </div>

        {/* Charges & GST Dropdowns (remembering previous rates) */}
        <div className="grid grid-cols-2 sm:grid-cols-5 gap-2.5 items-start">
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
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-sm"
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
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-sm"
            />
          </div>
          <TaxRateDropdown
            id="sale-cgst"
            label="CGST (%)"
            valuePct={cgstPct}
            presets={CGST_SGST_PRESETS}
            amountPaise={computedPreview.cgstPaise}
            onChangePct={handleCgstChange}
          />
          <TaxRateDropdown
            id="sale-sgst"
            label="SGST (%)"
            valuePct={sgstPct}
            presets={CGST_SGST_PRESETS}
            amountPaise={computedPreview.sgstPaise}
            onChangePct={handleSgstChange}
          />
          <TaxRateDropdown
            id="sale-igst"
            label="IGST (%)"
            valuePct={igstPct}
            presets={IGST_PRESETS}
            amountPaise={computedPreview.igstPaise}
            onChangePct={handleIgstChange}
          />
        </div>

        {/* Prominent Compact Total Amount Box */}
        <div className="flex items-center justify-between px-4 py-2.5 rounded-xl border border-brand/40 bg-brand/10 shadow-sm">
          <span className="text-xs font-semibold uppercase tracking-wider text-muted">
            Total Amount
          </span>
          <span className="text-xl font-bold tabular-nums text-brand">
            {formatRupees(computedPreview.grandTotalPaise)}
          </span>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 items-center">
          <input
            type="text"
            value={notes}
            onChange={(e) => setNotes(e.target.value)}
            placeholder="Optional notes..."
            className="w-full px-3 py-2 rounded-xl bg-input border border-input-border hover:border-brand/50 focus:outline-none focus:border-brand focus:ring-2 focus:ring-brand/25 transition-colors text-sm"
          />
          <label className="inline-flex items-center gap-2 px-3 py-2 rounded-xl border border-border bg-surface hover:bg-surface-hover hover:border-brand/50 transition-colors text-xs cursor-pointer">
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
          <label className="inline-flex items-center gap-1.5 text-xs text-muted">
            <input type="checkbox" checked={keepOriginalReceipt} onChange={(e) => setKeepOriginalReceipt(e.target.checked)} />
            Keep original
          </label>
        </div>

        <div className="flex items-center justify-end gap-2 pt-2 border-t border-border">
          <button
            type="button"
            onClick={onClose}
            className="px-4 py-2 rounded-xl border border-border hover:bg-surface-hover transition-colors text-sm"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={postMutation.isPending}
            className="px-4 py-2 rounded-xl bg-brand hover:opacity-90 transition-opacity text-white text-sm font-semibold disabled:opacity-50"
          >
            {postMutation.isPending
              ? "Saving..."
              : isEditing
              ? "Save Changes"
              : "Save Transaction"}
          </button>
        </div>
      </form>
    </Modal>
  );
}
