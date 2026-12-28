import { CGST_SGST_PRESETS, IGST_PRESETS, inferTaxPctString } from "../lib/saleTax";
import { useDebouncedValue } from "../hooks/useDebouncedValue";
import { useRef, useEffect, useMemo, useState, type FormEvent } from "react";
import { useSearchParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Download, FileText, Link2, Plus, Printer, Trash2 } from "lucide-react";
import toast from "react-hot-toast";
import {
  calcLineAmountPaise,
  calcTaxPaise,
  formatDateDDMMYYYY,
  formatRupees,
  ipc,
  numberToWordsIndian,
  parseIpcError,
  parseQtyMilli,
  rupeesToPaise,
  todayIST,
  type CustomerRecord,
  type ProductCatalogItem,
} from "../lib/ipc";
import { useAuth } from "../lib/auth";
import { runTrackedExport } from "../lib/downloads";
import {
  releaseGlobalExport,
  tryAcquireGlobalExport,
  useGlobalExportActive,
} from "../lib/exportLock";
import { CustomerSearchSelect } from "../components/common/CustomerSearchSelect";
import { ProductSearchSelect } from "../components/common/ProductSearchSelect";
import { DateInput } from "../components/common/DateInput";
import { PaginationBar } from "../components/common/PaginationBar";

interface InvLineDraft {
  key: string;
  productId?: string | null;
  desc: string;
  unit: string;
  hsn: string;
  qty: string;
  rate: string;
}

function emptyInvLine(): InvLineDraft {
  return {
    key: `${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
    productId: null,
    desc: "",
    unit: "Pcs",
    hsn: "",
    qty: "1",
    rate: "",
  };
}

export function InvoicePage() {
  const [searchParams, setSearchParams] = useSearchParams();
  const qc = useQueryClient();
  const { profile } = useAuth();
  const globalExporting = useGlobalExportActive();

  const [linkedSaleId, setLinkedSaleId] = useState<string | null>(null);
  const [invoiceNumber, setInvoiceNumber] = useState("");
  const [lastIssuedNumber, setLastIssuedNumber] = useState<string | null>(null);
  const [invoiceDate, setInvoiceDate] = useState(todayIST());
  const [isGstInvoice, setIsGstInvoice] = useState(true);
  const [gstMode, setGstMode] = useState<"intra" | "inter">("intra");

  const [customerId, setCustomerId] = useState<string>("");
  const [custName, setCustName] = useState("");
  const [custBiz, setCustBiz] = useState("");
  const [custAddr1, setCustAddr1] = useState("");
  const [custAddr2, setCustAddr2] = useState("");
  const [custGst, setCustGst] = useState("");

  const [cgstPct, setCgstPct] = useState("9");
  const [sgstPct, setSgstPct] = useState("9");
  const [igstPct, setIgstPct] = useState("18");
  const [discount, setDiscount] = useState("");
  const [transport, setTransport] = useState("");
  const [notes, setNotes] = useState("");
  const [terms, setTerms] = useState("");
  const [lines, setLines] = useState<InvLineDraft[]>([emptyInvLine()]);

  const [invPage, setInvPage] = useState(1);
  const [invLimit, setInvLimit] = useState(50);

  const { data: nextNum } = useQuery({
    queryKey: ["next-invoice-num"],
    queryFn: () => ipc.getNextInvoiceNumber(),
  });

  const { data: historyPage, isFetching: historyFetching } = useQuery({
    queryKey: ["invoices-history", invPage, invLimit],
    queryFn: () => ipc.listInvoicesPaginated(invPage, invLimit),
  });
  const history = historyPage?.data ?? [];

  const [salePage, setSalePage] = useState(1);
  const [saleTerm, setSaleTerm] = useState("");
  const saleSearch = useDebouncedValue(saleTerm.trim(), 200);
  const [linkedRevision, setLinkedRevision] = useState<number | null>(null);
  const [linkedTotal, setLinkedTotal] = useState<number | null>(null);
  const [linkError, setLinkError] = useState("");
  const request = useRef(0);
  const { data: salesData, error: salesError } = useQuery({
    queryKey: ["linkable-sales", salePage, saleSearch],
    queryFn: () => ipc.listSalesRegister({
      transactionType: "sent", includeReversed: false, page: salePage, limit: 50,
      search: saleSearch || undefined,
    }),
  });

  useEffect(() => {
    if (nextNum && !invoiceNumber && nextNum !== lastIssuedNumber) {
      setInvoiceNumber(nextNum);
    }
  }, [nextNum, invoiceNumber, lastIssuedNumber]);

  useEffect(() => {
    if (profile && !terms && profile.invoiceTerms) {
      setTerms(profile.invoiceTerms);
    }
  }, [profile, terms]);

  // Preload from URL ?saleTxId=...
  const paramSaleId = searchParams.get("saleTxId");
  useEffect(() => {
    if (!paramSaleId) return;
    void loadFromSale(paramSaleId);
    setSearchParams({}, { replace: true });
  }, [paramSaleId]);

  function clearLink() {
    request.current++;
    setLinkedSaleId(null);
    setLinkedRevision(null);
    setLinkedTotal(null);
    if (linkedSaleId) {
      setIsGstInvoice(true);
      setGstMode("intra");
      setCgstPct("9");
      setSgstPct("9");
      setIgstPct("18");
    }
    setLinkError("");
    setCustomerId("");
    setCustName("");
    setCustAddr1("");
    setCustAddr2("");
    setCustBiz("");
    setCustGst("");
    setInvoiceDate(todayIST());
    setDiscount("");
    setTransport("");
    setNotes("");
    setLines([emptyInvLine()]);
  }

  async function loadFromSale(saleId: string) {
    clearLink();
    const ticket = request.current;
    setLinkedSaleId(saleId);
    try {
      const tx = await ipc.invoiceSale(saleId);
      const cd = await ipc.getCustomerDetail(tx.customerId);
      if (request.current !== ticket) return;
      // Sales store the posted tax amounts, not the original percentage strings.
      const taxable = tx.subtotalPaise + tx.transportationCostPaise;
      const taxed = tx.cgstPaise + tx.sgstPaise + tx.igstPaise > 0;
      setIsGstInvoice(taxed);
      setGstMode(tx.igstPaise > 0 ? "inter" : "intra");
      setCgstPct(taxed ? inferTaxPctString(tx.cgstPaise, taxable, CGST_SGST_PRESETS) : "9");
      setSgstPct(taxed ? inferTaxPctString(tx.sgstPaise, taxable, CGST_SGST_PRESETS) : "9");
      setIgstPct(taxed ? inferTaxPctString(tx.igstPaise, taxable, IGST_PRESETS) : "18");
      setLinkedTotal(tx.amountPaise);
      setLinkedRevision(tx.revision);
      setInvoiceDate(tx.txDate);
      handleSelectCustomer(cd.customer);
      setDiscount(tx.discountPaise > 0 ? (tx.discountPaise / 100).toFixed(2) : "");
      setTransport(tx.transportationCostPaise > 0 ? (tx.transportationCostPaise / 100).toFixed(2) : "");
      setNotes(tx.notes);
      setLines(
        tx.items.map((it, idx) => ({
          key: `${tx.id}-${idx}`,
          productId: it.productId,
          desc: it.name,
          unit: it.unit || "Pcs",
          hsn: it.hsnCode || "",
          qty: (it.qtyMilli / 1000).toFixed(3).replace(/\.?0+$/, ""),
          rate: (it.pricePaise / 100).toFixed(2).replace(/\.00$/, ""),
        }))
      );
      toast.success("Loaded sale transaction details for linked invoice");
    } catch (error) {
      if (request.current === ticket) setLinkError(parseIpcError(error));
    }
  }

  const handleSelectCustomer = (c: CustomerRecord | null) => {
    if (!c) {
      setCustomerId("");
      return;
    }
    setCustomerId(c.id);
    setCustName(c.name);
    setCustBiz(c.businessName);
    setCustAddr1(c.address);
    setCustAddr2(c.phone);
    setCustGst(c.gstNumber);
  };

  const totals = useMemo(() => {
    let subtotal = 0;
    for (const l of lines) {
      subtotal += calcLineAmountPaise(parseQtyMilli(l.qty), rupeesToPaise(l.rate));
    }
    const discP = discount.trim() ? rupeesToPaise(discount) : 0;
    const transP = transport.trim() ? rupeesToPaise(transport) : 0;
    const taxable = Math.max(0, subtotal - discP + transP);
    const cgstBps = isGstInvoice && gstMode === "intra" ? Math.round((Number(cgstPct) || 0) * 100) : 0;
    const sgstBps = isGstInvoice && gstMode === "intra" ? Math.round((Number(sgstPct) || 0) * 100) : 0;
    const igstBps = isGstInvoice && gstMode === "inter" ? Math.round((Number(igstPct) || 0) * 100) : 0;

    const cgstP = calcTaxPaise(taxable, cgstBps);
    const sgstP = calcTaxPaise(taxable, sgstBps);
    const igstP = calcTaxPaise(taxable, igstBps);
    const grandTotal = taxable + cgstP + sgstP + igstP;
    return {
      subtotal,
      discP,
      transP,
      taxable,
      cgstBps,
      sgstBps,
      igstBps,
      cgstP,
      sgstP,
      igstP,
      grandTotal,
    };
  }, [lines, discount, transport, isGstInvoice, gstMode, cgstPct, sgstPct, igstPct]);

  const genMut = useMutation({
    mutationFn: async () => {
      if (!tryAcquireGlobalExport()) {
        throw new Error("Another export is already in progress. Please wait.");
      }
      try {
        const numLabel = invoiceNumber.trim() || "Invoice";
        const issue = async () => {
            if (linkedSaleId) {
              return ipc.generateLinkedInvoicePdf({
                invoiceNumber: invoiceNumber.trim() || undefined,
                saleTransactionId: linkedSaleId,
                isGstInvoice,
                cgstBps: totals.cgstBps,
                sgstBps: totals.sgstBps,
                igstBps: totals.igstBps,
                notes: notes.trim() || undefined,
                terms: terms.trim() || undefined,
              }, linkedRevision!, totals.grandTotal);
            }
            return ipc.generateInvoicePdf({
              invoiceNumber: invoiceNumber.trim(),
              invoiceDate,
              isGstInvoice,
              customerId: customerId || null,
              customerName: custName.trim(),
              customerBusinessName: custBiz.trim(),
              customerAddr1: custAddr1.trim(),
              customerAddr2: custAddr2.trim(),
              customerGst: custGst.trim(),
              bdesc: profile?.invoiceDescription || "",
              cgstBps: totals.cgstBps,
              sgstBps: totals.sgstBps,
              igstBps: totals.igstBps,
              discountPaise: totals.discP,
              transportationCostPaise: totals.transP,
              notes: notes.trim() || undefined,
              terms: terms.trim() || undefined,
              bankName: profile?.bankName || "",
              bankBranch: profile?.bankBranch || "",
              bankAccount: profile?.bankAccount || "",
              bankIfsc: profile?.bankIfsc || "",
              products: lines.map((l) => ({
                productId: l.productId,
                desc: l.desc.trim(),
                unit: l.unit.trim() || "Pcs",
                hsn: l.hsn.trim(),
                qtyMilli: parseQtyMilli(l.qty),
                ratePaise: rupeesToPaise(l.rate),
              })),
            });
        };
        const issued = await issue();
        try {
          await runTrackedExport(`Invoice PDF (${numLabel})`, async () => issued, ([result]) => result);
          return { invoice: issued[1], downloadError: "" };
        } catch (error) {
          return { invoice: issued[1], downloadError: parseIpcError(error) || "Save failed" };
        }
      } finally {
        releaseGlobalExport();
      }
    },
    onSuccess: ({ invoice: inv, downloadError }) => {
      if (downloadError) {
        toast.error(`Invoice ${inv.invoiceNumber} issued. Download failed. Retry PDF from invoice history. ${downloadError}`, { duration: 10000 });
        setInvPage(1);
      } else toast.success(`Generated Invoice ${inv.invoiceNumber}`);
      clearLink();
      setLastIssuedNumber(inv.invoiceNumber);
      setInvoiceNumber("");
      void qc.invalidateQueries({ queryKey: ["next-invoice-num"] });
      void qc.invalidateQueries({ queryKey: ["invoices-history"] });
      void qc.invalidateQueries({ queryKey: ["linkable-sales"] });
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (genMut.isPending || (linkedSaleId && linkedRevision === null)) return;
    if (!custName.trim()) {
      toast.error("Customer name is required");
      return;
    }
    if (lines.some((l) => !l.desc.trim() || parseQtyMilli(l.qty) <= 0)) {
      toast.error("All invoice lines need a description and positive quantity");
      return;
    }
    genMut.mutate();
  };

  const linkableSales = (salesData?.data ?? []).filter((s) => !s.linkedInvoiceNumber);

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-4 no-print">
        <div>
          <h1 className="text-2xl font-bold text-foreground">Invoices</h1>
          <p className="text-sm text-muted">
            Generate GST or Non-GST PDF invoices standalone or linked directly from a Sale without duplicating balances
          </p>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => window.print()}
            className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl border border-border bg-surface hover:bg-surface-hover text-sm"
          >
            <Printer className="w-4 h-4" /> Print Preview
          </button>
        </div>
      </div>

      {/* Link Existing Sale Banner */}
      {salesError && <p role="alert">{parseIpcError(salesError)}</p>}
      {linkError && <p role="alert">{linkError} Select another sale or choose standalone.</p>}
      {(
        <div className="p-3.5 rounded-2xl bg-surface border border-border flex flex-wrap items-center justify-between gap-3 no-print">
          <div className="flex items-center gap-2 text-xs text-muted">
            <Link2 className="w-4 h-4 text-brand" />
            <span>Generate invoice from an existing Sale (no balance duplication):</span>
          </div>
          <div className="flex items-center gap-2">
            <input type="search" aria-label="Search sales" placeholder="Search sales" value={saleTerm}
              onChange={(e) => { setSaleTerm(e.target.value); setSalePage(1); }} />
            <button type="button" disabled={salePage <= 1} onClick={() => setSalePage(salePage - 1)}>Previous</button>
            <span>{salePage} / {salesData?.totalPages || 1}</span>
            <button type="button" disabled={salePage >= (salesData?.totalPages || 1)} onClick={() => setSalePage(salePage + 1)}>Next</button>
            <select
              disabled={genMut.isPending}
              aria-label="Link existing sale transaction"
              value={linkedSaleId || ""}
              onChange={(e) => {
                const v = e.target.value;
                if (v) void loadFromSale(v);
                else clearLink();
              }}
              className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
            >
              <option value="">Standalone Invoice (Not linked to a sale)</option>
              {linkedSaleId && !linkableSales.some(s => s.id === linkedSaleId) &&
                <option value={linkedSaleId}>{custName || (linkError ? "Unavailable sale" : "Loading sale…")}</option>}
              {linkableSales.map((s) => (
                <option key={s.id} value={s.id}>
                  {formatDateDDMMYYYY(s.txDate)} — {s.customerName} ({formatRupees(s.amountPaise)})
                </option>
              ))}
            </select>
          </div>
        </div>
      )}

      <div className="grid grid-cols-1 xl:grid-cols-12 gap-6">
        {/* Form Builder */}
        <form onSubmit={handleSubmit} className="xl:col-span-6 space-y-4 no-print">
          <div className="p-4 rounded-2xl bg-surface border border-border space-y-4">
            <div className="flex items-center justify-between">
              <span className="text-xs font-semibold uppercase tracking-wider text-muted">
                Invoice Header & Tax Mode
              </span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => setIsGstInvoice(true)}
                  className={`px-3 py-1 rounded-lg text-xs font-semibold ${
                    isGstInvoice ? "bg-brand text-white" : "bg-background border border-border text-muted"
                  }`}
                >
                  GST Tax Invoice
                </button>
                <button
                  type="button"
                  onClick={() => setIsGstInvoice(false)}
                  className={`px-3 py-1 rounded-lg text-xs font-semibold ${
                    !isGstInvoice ? "bg-brand text-white" : "bg-background border border-border text-muted"
                  }`}
                >
                  Non-GST Bill
                </button>
              </div>
            </div>

            <div className="grid grid-cols-2 gap-3">
              <div>
                <label htmlFor="inv-no" className="block text-xs text-muted mb-1">
                  Invoice Number *
                </label>
                <input
                  id="inv-no"
                  type="text"
                  required
                  value={invoiceNumber}
                  onChange={(e) => setInvoiceNumber(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm font-mono"
                />
              </div>
              <fieldset disabled={!!linkedSaleId}>
                <label htmlFor="inv-date" className="block text-xs text-muted mb-1">
                  Invoice Date *
                </label>
                <DateInput
                  id="inv-date"
                  required
                  value={invoiceDate}
                  onChange={setInvoiceDate}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </fieldset>
            </div>

            <fieldset disabled={!!linkedSaleId} className="space-y-4"><div>
              <span className="block text-xs text-muted mb-1">Select Saved Customer</span>
              <CustomerSearchSelect value={customerId} onSelect={handleSelectCustomer} />
            </div>

            <div className="grid grid-cols-2 gap-3">
              <div>
                <label htmlFor="inv-cname" className="block text-xs text-muted mb-1">
                  Customer Name *
                </label>
                <input
                  id="inv-cname"
                  type="text"
                  required
                  value={custName}
                  onChange={(e) => setCustName(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
              <div>
                <label htmlFor="inv-cgst" className="block text-xs text-muted mb-1">
                  Customer GSTIN
                </label>
                <input
                  id="inv-cgst"
                  type="text"
                  value={custGst}
                  onChange={(e) => setCustGst(e.target.value.toUpperCase())}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm font-mono"
                />
              </div>
            </div>

            {/* Product Lines */}
            <div className="space-y-2 pt-2 border-t border-border">
              <div className="flex items-center justify-between">
                <span className="text-xs font-semibold text-muted uppercase">Invoice Items</span>
                {!linkedSaleId && (
                  <button
                    type="button"
                    onClick={() => setLines((p) => [...p, emptyInvLine()])}
                    className="inline-flex items-center gap-1 text-xs text-brand font-medium hover:underline"
                  >
                    <Plus className="w-3.5 h-3.5" /> Add Item
                  </button>
                )}
              </div>

              {lines.map((line, idx) => (
                <div key={line.key} className="grid grid-cols-12 gap-2 items-center">
                  <div className="col-span-5">
                    <ProductSearchSelect
                      value={line.desc}
                      onChangeName={(desc) =>
                        setLines((prev) =>
                          prev.map((l, i) => (i === idx ? { ...l, desc, productId: null } : l))
                        )
                      }
                      onSelectProduct={(p: ProductCatalogItem) =>
                        setLines((prev) =>
                          prev.map((l, i) =>
                            i === idx
                              ? {
                                  ...l,
                                  productId: p.id,
                                  desc: p.name,
                                  unit: p.unit || "Pcs",
                                  hsn: p.hsnCode || "",
                                  rate: (p.defaultSellPricePaise / 100)
                                    .toFixed(2)
                                    .replace(/\.00$/, ""),
                                }
                              : l
                          )
                        )
                      }
                    />
                  </div>
                  {isGstInvoice && (
                    <input
                      type="text"
                      value={line.hsn}
                      onChange={(e) =>
                        setLines((prev) =>
                          prev.map((l, i) => (i === idx ? { ...l, hsn: e.target.value } : l))
                        )
                      }
                      placeholder="HSN"
                      className="col-span-2 px-2 py-2 rounded-xl bg-input border border-input-border text-xs"
                    />
                  )}
                  <input
                    type="text"
                    inputMode="decimal"
                    value={line.qty}
                    onChange={(e) =>
                      setLines((prev) =>
                        prev.map((l, i) => (i === idx ? { ...l, qty: e.target.value } : l))
                      )
                    }
                    placeholder="Qty"
                    className={`${isGstInvoice ? "col-span-2" : "col-span-3"} px-2 py-2 rounded-xl bg-input border border-input-border text-xs`}
                  />
                  <input
                    type="text"
                    inputMode="decimal"
                    value={line.rate}
                    onChange={(e) =>
                      setLines((prev) =>
                        prev.map((l, i) => (i === idx ? { ...l, rate: e.target.value } : l))
                      )
                    }
                    placeholder="Rate ₹"
                    className={`${isGstInvoice ? "col-span-2" : "col-span-3"} px-2 py-2 rounded-xl bg-input border border-input-border text-xs`}
                  />
                  <div className="col-span-1 text-right">
                    {lines.length > 1 && !linkedSaleId && (
                      <button
                        type="button"
                        onClick={() => setLines((prev) => prev.filter((_, i) => i !== idx))}
                        className="p-1 text-muted hover:text-rose-500"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    )}
                  </div>
                </div>
              ))}
            </div>

            </fieldset>
            {isGstInvoice && (
              <div className="grid grid-cols-2 gap-2.5 pt-2 border-t border-border">
                <select
                  aria-label="GST mode"
                  value={gstMode}
                  onChange={(e) => setGstMode(e.target.value as "intra" | "inter")}
                  className="col-span-2 w-full min-w-0 px-2.5 pr-7 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                >
                  <option value="intra">Intra-State (CGST+SGST)</option>
                  <option value="inter">Inter-State (IGST)</option>
                </select>
                {gstMode === "intra" ? (
                  <>
                    <input
                      type="text"
                      value={cgstPct}
                      onChange={(e) => setCgstPct(e.target.value)}
                      placeholder="CGST %"
                      className="px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                    />
                    <input
                      type="text"
                      value={sgstPct}
                      onChange={(e) => setSgstPct(e.target.value)}
                      placeholder="SGST %"
                      className="px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                    />
                  </>
                ) : (
                  <input
                    type="text"
                    value={igstPct}
                    onChange={(e) => setIgstPct(e.target.value)}
                    placeholder="IGST %"
                    className="col-span-2 px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                  />
                )}
              </div>
            )}

            {linkedTotal !== null && totals.grandTotal !== linkedTotal && (
              <p role="alert" className="text-sm text-amber-600">
                Invoice total {formatRupees(totals.grandTotal)} differs from the recorded sale of {formatRupees(linkedTotal)}.
                Check the tax settings. Issuing this invoice will leave the sale balance unchanged.
              </p>
            )}
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label htmlFor="inv-disc" className="block text-xs text-muted mb-1">
                  Discount (₹)
                </label>
                <input
                  id="inv-disc" disabled={!!linkedSaleId}
                  type="text"
                  value={discount}
                  onChange={(e) => setDiscount(e.target.value)}
                  className="w-full px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                />
              </div>
              <div>
                <label htmlFor="inv-trans" className="block text-xs text-muted mb-1">
                  Transport (₹)
                </label>
                <input
                  id="inv-trans" disabled={!!linkedSaleId}
                  type="text"
                  value={transport}
                  onChange={(e) => setTransport(e.target.value)}
                  className="w-full px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                />
              </div>
            </div>

            <button
              type="submit"
              disabled={genMut.isPending || globalExporting || (!!linkedSaleId && linkedRevision === null)}
              className="w-full py-2.5 rounded-xl bg-brand text-white text-sm font-semibold hover:opacity-90 disabled:opacity-50 flex items-center justify-center gap-2"
            >
              <FileText className="w-4 h-4" />
              {genMut.isPending ? "Generating PDF..." : "Save & Export Invoice PDF"}
            </button>
          </div>
        </form>

        {/* Live A4 Preview */}
        <div className="xl:col-span-6 space-y-4">
          <div
            id="a4-invoice"
            className="bg-white text-slate-900 rounded-2xl border border-border p-6 shadow-md space-y-4 text-xs"
          >
            <div className="flex justify-between items-start border-b border-slate-300 pb-3">
              <div>
                <div className="text-lg font-bold">{profile?.name || "Hisab Business"}</div>
                {profile?.address && <div className="text-slate-600">{profile.address}</div>}
                <div className="text-slate-600">
                  {profile?.phone && `Ph: ${profile.phone}`}
                  {isGstInvoice && profile?.gstNumber && ` | GSTIN: ${profile.gstNumber}`}
                </div>
              </div>
              <div className="text-right">
                <div className="text-sm font-bold text-slate-800">
                  {isGstInvoice ? "TAX INVOICE" : "BILL OF SUPPLY"}
                </div>
                <div>No: {invoiceNumber || "—"}</div>
                <div>Date: {formatDateDDMMYYYY(invoiceDate)}</div>
              </div>
            </div>

            <div>
              <div className="font-bold text-slate-700">Bill To:</div>
              <div className="font-semibold text-sm">{custBiz || custName || "Customer Name"}</div>
              {custAddr1 && <div className="text-slate-600">{custAddr1}</div>}
              {custGst && <div className="text-slate-600">GSTIN: {custGst}</div>}
            </div>

            <table className="w-full border-collapse">
              <thead>
                <tr className="border-y border-slate-400 text-left font-bold">
                  <th className="py-1.5">#</th>
                  <th className="py-1.5">Product</th>
                  {isGstInvoice && <th className="py-1.5">HSN</th>}
                  <th className="py-1.5 text-right">Qty</th>
                  <th className="py-1.5 text-right">Rate</th>
                  <th className="py-1.5 text-right">Amount</th>
                </tr>
              </thead>
              <tbody>
                {lines.map((l, idx) => (
                  <tr key={l.key} className="border-b border-slate-200">
                    <td className="py-1.5">{idx + 1}</td>
                    <td className="py-1.5">{l.desc || "—"}</td>
                    {isGstInvoice && <td className="py-1.5">{l.hsn || "—"}</td>}
                    <td className="py-1.5 text-right">
                      {l.qty} {l.unit}
                    </td>
                    <td className="py-1.5 text-right">{formatRupees(rupeesToPaise(l.rate))}</td>
                    <td className="py-1.5 text-right font-semibold">
                      {formatRupees(calcLineAmountPaise(parseQtyMilli(l.qty), rupeesToPaise(l.rate)))}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>

            <div className="flex justify-end">
              <div className="w-60 space-y-1 text-right">
                <div>Subtotal: {formatRupees(totals.subtotal)}</div>
                {totals.discP > 0 && <div>Discount: -{formatRupees(totals.discP)}</div>}
                {totals.transP > 0 && <div>Transport: {formatRupees(totals.transP)}</div>}
                {totals.cgstP > 0 && <div>CGST ({cgstPct}%): {formatRupees(totals.cgstP)}</div>}
                {totals.sgstP > 0 && <div>SGST ({sgstPct}%): {formatRupees(totals.sgstP)}</div>}
                {totals.igstP > 0 && <div>IGST ({igstPct}%): {formatRupees(totals.igstP)}</div>}
                <div className="text-sm font-bold border-t border-slate-400 pt-1">
                  Grand Total: {formatRupees(totals.grandTotal)}
                </div>
              </div>
            </div>

            <div className="text-[11px] font-semibold text-slate-700 pt-1">
              Amount in Words: {numberToWordsIndian(totals.grandTotal)}
            </div>
          </div>

          {/* Saved Invoice History */}
          <div className="p-4 rounded-2xl bg-surface border border-border space-y-2 no-print">
            <div className="text-xs font-semibold uppercase tracking-wider text-muted">
              Generated Invoices ({historyPage?.total ?? history.length})
            </div>
            <div className="space-y-1.5 max-h-52 overflow-y-auto custom-scrollbar">
              {history.map((inv) => (
                <div
                  key={inv.id}
                  className="flex items-center justify-between p-2.5 rounded-xl bg-background border border-border text-xs"
                >
                  <div>
                    <span className="font-semibold text-foreground">{inv.invoiceNumber}</span> •{" "}
                    <span className="text-muted">{inv.customerName}</span> ({formatDateDDMMYYYY(inv.invoiceDate)})
                  </div>
                  <div className="flex items-center gap-3">
                    <span className="font-semibold tabular-nums">
                      {formatRupees(inv.grandTotalPaise)}
                    </span>
                    <button
                      type="button"
                      disabled={globalExporting}
                      onClick={async () => {
                        if (!tryAcquireGlobalExport()) {
                          toast.error("Another export is already in progress. Please wait.");
                          return;
                        }
                        try {
                          const res = await runTrackedExport(
                            `Invoice ${inv.invoiceNumber}.pdf`,
                            () => ipc.getInvoicePdf(inv.id),
                            (r) => r
                          );
                          if (res.filename.includes("legacy_reconstruction")) toast("Legacy copy uses current profile details. Original details were not stored.");
                          else toast.success(`Exported ${res.filename}`);
                        } catch (e) {
                          toast.error(parseIpcError(e));
                        } finally {
                          releaseGlobalExport();
                        }
                      }}
                      className="inline-flex items-center gap-1 text-brand hover:underline disabled:opacity-50"
                    >
                      <Download className="w-3.5 h-3.5" /> PDF
                    </button>
                  </div>
                </div>
              ))}
            </div>
            {historyPage && (
              <PaginationBar
                page={historyPage.page}
                limit={invLimit}
                total={historyPage.total}
                totalPages={historyPage.totalPages}
                itemLabel="invoices"
                isFetching={historyFetching}
                onPageChange={(nextPage) => setInvPage(nextPage)}
                onLimitChange={(nextLimit) => {
                  setInvLimit(nextLimit);
                  setInvPage(1);
                }}
              />
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
