import { useEffect, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "react-router-dom";
import { AlertTriangle, FileText, Plus, Trash2, Printer, Download, Eye, Edit3 } from "lucide-react";
import toast from "react-hot-toast";
import { CustomerSearchSelect } from "../components/CustomerSearchSelect";
import { useAuth } from "../lib/auth";
import {
  calcLineAmountPaise,
  calcTaxPaise,
  downloadExportResult,
  formatRupees,
  ipc,
  numberToWordsIndian,
  parseIpcError,
  parseQtyMilli,
  rupeesToPaise,
  todayIST,
} from "../lib/ipc";

interface DraftLine {
  desc: string;
  hsn: string;
  qty: string;
  rate: string;
}

export function InvoicePage() {
  const { profile } = useAuth();
  const qc = useQueryClient();

  const [showPreview, setShowPreview] = useState(false);

  const [linkedSaleId, setLinkedSaleId] = useState("");
  const [invNumTouched, setInvNumTouched] = useState(false);
  const [invoiceNumber, setInvoiceNumber] = useState(`INV-${Date.now().toString().slice(-6)}`);
  const [invoiceDate, setInvoiceDate] = useState(todayIST());
  const [dcNumber, setDcNumber] = useState("");
  const [orderNumber, setOrderNumber] = useState("");
  const [vehicleNumber, setVehicleNumber] = useState("");
  const [waybillNumber, setWaybillNumber] = useState("");
  const [bdesc, setBdesc] = useState("");

  const [customerId, setCustomerId] = useState("");
  const [customerName, setCustomerName] = useState("");
  const [customerBusinessName, setCustomerBusinessName] = useState("");
  const [customerAddr1, setCustomerAddr1] = useState("");
  const [customerAddr2, setCustomerAddr2] = useState("");
  const [customerGst, setCustomerGst] = useState("");

  const [cgstPct, setCgstPct] = useState("9");
  const [sgstPct, setSgstPct] = useState("9");
  const [igstPct, setIgstPct] = useState("0");

  const [bankName, setBankName] = useState("");
  const [bankBranch, setBankBranch] = useState("");
  const [bankAccount, setBankAccount] = useState("");
  const [bankIfsc, setBankIfsc] = useState("");

  const [products, setProducts] = useState<DraftLine[]>([{ desc: "", hsn: "", qty: "1", rate: "" }]);

  const nextNumQuery = useQuery({
    queryKey: ["next-invoice-number"],
    queryFn: () => ipc.getNextInvoiceNumber(),
  });

  const salesQuery = useQuery({
    queryKey: ["invoice-sales-link-list"],
    queryFn: () => ipc.listTransactions({ category: "SALE", page: 1, limit: 100 }),
  });

  useEffect(() => {
    if (!invNumTouched && nextNumQuery.data) {
      setInvoiceNumber(nextNumQuery.data);
    }
  }, [invNumTouched, nextNumQuery.data]);

  const isNonTaxGst =
    profile?.gstRegistrationType === "UNREGISTERED" || profile?.gstRegistrationType === "COMPOSITION";
  const isGstPending = !profile?.gstRegistrationType || profile.gstRegistrationType === "PENDING_CONFIRMATION";

  useEffect(() => {
    if (!profile) return;
    setBdesc((prev) => prev || profile.invoiceDescription);
    if (profile.gstRegistrationType === "UNREGISTERED" || profile.gstRegistrationType === "COMPOSITION") {
      setCgstPct("0");
      setSgstPct("0");
      setIgstPct("0");
    } else if (profile.igstBps > 0 && profile.cgstBps === 0 && profile.sgstBps === 0) {
      setCgstPct("0");
      setSgstPct("0");
      setIgstPct((profile.igstBps / 100).toString());
    } else {
      setCgstPct((profile.cgstBps / 100).toString());
      setSgstPct((profile.sgstBps / 100).toString());
      setIgstPct("0");
    }
    setBankName((prev) => prev || profile.bankName);
    setBankBranch((prev) => prev || profile.bankBranch);
    setBankAccount((prev) => prev || profile.bankAccount);
    setBankIfsc((prev) => prev || profile.bankIfsc);
  }, [profile]);

  const vehiclesQuery = useQuery({
    queryKey: ["vehicles"],
    queryFn: () => ipc.listVehicles(),
  });

  const recentInvoicesQuery = useQuery({
    queryKey: ["invoices-list"],
    queryFn: () => ipc.listInvoices(10),
  });

  const handleLinkSaleSelect = async (txId: string) => {
    setLinkedSaleId(txId);
    if (!txId) return;
    const tx = (salesQuery.data?.data ?? []).find((t) => t.id === txId);
    if (!tx) return;
    setCustomerId(tx.customerId);
    setCustomerName(tx.customerName);
    setInvoiceDate(tx.txDate);
    if (tx.items.length > 0) {
      setProducts(
        tx.items.map((it) => ({
          desc: it.name,
          hsn: "",
          qty: (it.qtyMilli / 1000).toString(),
          rate: (it.pricePaise / 100).toFixed(2),
        })),
      );
    }
    try {
      const detail = await ipc.getCustomerDetail(tx.customerId);
      const c = detail.customer;
      setCustomerName(c.name);
      setCustomerBusinessName(c.businessName);
      setCustomerGst(c.gstNumber);
      const lines = c.address.split(/\n|,/);
      setCustomerAddr1(lines[0]?.trim() || "");
      setCustomerAddr2(lines.slice(1).join(", ").trim());
    } catch {
      // Keep basic tx fields if customer lookup fails
    }
  };

  const subtotalPaise = products.reduce(
    (sum, p) => sum + calcLineAmountPaise(parseQtyMilli(p.qty), rupeesToPaise(p.rate)),
    0,
  );
  const cgstBps = Math.round((parseFloat(cgstPct) || 0) * 100);
  const sgstBps = Math.round((parseFloat(sgstPct) || 0) * 100);
  const igstBps = Math.round((parseFloat(igstPct) || 0) * 100);
  const cgstPaise = calcTaxPaise(subtotalPaise, cgstBps);
  const sgstPaise = calcTaxPaise(subtotalPaise, sgstBps);
  const igstPaise = calcTaxPaise(subtotalPaise, igstBps);
  const grandTotalPaise = subtotalPaise + cgstPaise + sgstPaise + igstPaise;

  const generateMut = useMutation({
    mutationFn: async () => {
      if (linkedSaleId) {
        const [exportRes] = await ipc.generateLinkedInvoicePdf({
          invoiceNumber: invoiceNumber.trim() || undefined,
          saleTransactionId: linkedSaleId,
          dcNumber,
          orderNumber,
          vehicleNumber,
          waybillNumber,
          cgstBps,
          sgstBps,
          igstBps,
        });
        return exportRes;
      }
      const [exportRes] = await ipc.generateInvoicePdf({
        invoiceNumber,
        invoiceDate,
        dcNumber,
        orderNumber,
        vehicleNumber,
        waybillNumber,
        customerId: customerId || undefined,
        customerName,
        customerBusinessName,
        customerAddr1,
        customerAddr2,
        customerGst,
        bdesc,
        cgstBps,
        sgstBps,
        igstBps,
        bankName,
        bankBranch,
        bankAccount,
        bankIfsc,
        products: products.map((p) => ({
          desc: p.desc,
          hsn: p.hsn,
          qtyMilli: parseQtyMilli(p.qty),
          ratePaise: rupeesToPaise(p.rate),
        })),
      });
      return exportRes;
    },
    onSuccess: (exportRes) => {
      downloadExportResult(exportRes);
      toast.success(
        linkedSaleId
          ? `Linked Tax Invoice saved (${exportRes.filename})`
          : `Generated & saved ${exportRes.filename}`,
      );
      setInvNumTouched(false);
      void qc.invalidateQueries({ queryKey: ["invoices-list"] });
      void qc.invalidateQueries({ queryKey: ["next-invoice-number"] });
      void qc.invalidateQueries({ queryKey: ["sales-list"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const monogram = (profile?.name || "AQ")
    .split(/\s+/)
    .slice(0, 2)
    .map((w) => w[0]?.toUpperCase() || "")
    .join("");

  return (
    <div className="space-y-6 max-w-7xl mx-auto">
      <div className="no-print flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2">
            <FileText className="w-6 h-6 text-brand" /> GST Tax Invoice Generator
          </h1>
          <p className="text-sm text-muted">Offline A4 Tax Invoice preview, printing & PDF export</p>
        </div>
        <div className="flex gap-2">
          <button
            type="button"
            onClick={() => setShowPreview((p) => !p)}
            className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-brand/15 text-brand border border-brand/30 hover:bg-brand/25 text-sm font-medium"
          >
            {showPreview ? (
              <>
                <Edit3 className="w-4 h-4" /> Edit Details
              </>
            ) : (
              <>
                <Eye className="w-4 h-4" /> Preview A4 Invoice
              </>
            )}
          </button>
          {showPreview && (
            <>
              <button
                type="button"
                onClick={() => window.print()}
                className="flex items-center gap-1.5 px-3.5 py-2 rounded-xl bg-surface border border-border hover:bg-surface-hover text-sm"
              >
                <Printer className="w-4 h-4" /> Print A4
              </button>
              <button
                type="button"
                disabled={generateMut.isPending}
                onClick={() => generateMut.mutate()}
                className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium hover:opacity-90"
              >
                <Download className="w-4 h-4" />
                {generateMut.isPending ? "Saving PDF..." : "Save & Download PDF"}
              </button>
            </>
          )}
        </div>
      </div>

      {showPreview ? (
        <div className="flex justify-center pb-10">
          <div
            id="a4-invoice"
            className="w-[210mm] min-h-[297mm] bg-white text-slate-900 p-[14mm] shadow-2xl flex flex-col justify-between box-border text-xs"
          >
            <div className="space-y-6">
              {/* Header */}
              <div className="flex justify-between items-start border-b-2 border-slate-900 pb-5">
                <div className="flex items-start gap-4">
                  <div className="w-16 h-16 rounded-2xl bg-slate-900 text-white flex items-center justify-center text-2xl font-extrabold shrink-0">
                    {monogram}
                  </div>
                  <div className="space-y-1">
                    <h2 className="text-2xl font-extrabold uppercase tracking-tight text-slate-900">
                      {profile?.name || "AQUASYNC BUSINESS"}
                    </h2>
                    {bdesc && <p className="text-slate-600 font-medium">{bdesc}</p>}
                    <p className="text-slate-600">{profile?.address || "Address not set"}</p>
                    <p className="text-slate-600">
                      Ph: {profile?.phone || "N/A"} {profile?.gstNumber ? `• GSTIN: ${profile.gstNumber}` : ""}
                    </p>
                  </div>
                </div>
                <div className="text-right space-y-1">
                  <div className="text-2xl font-extrabold tracking-wide text-slate-900">TAX INVOICE</div>
                  <div><span className="font-semibold">Invoice No:</span> {invoiceNumber}</div>
                  <div><span className="font-semibold">Date:</span> {invoiceDate}</div>
                  {dcNumber && <div><span className="font-semibold">DC No:</span> {dcNumber}</div>}
                  {orderNumber && <div><span className="font-semibold">Order No:</span> {orderNumber}</div>}
                  {vehicleNumber && <div><span className="font-semibold">Vehicle:</span> {vehicleNumber}</div>}
                  {waybillNumber && <div><span className="font-semibold">Way Bill:</span> {waybillNumber}</div>}
                </div>
              </div>

              {/* Bill To */}
              <div>
                <div className="inline-block px-3 py-1 rounded-full bg-indigo-100 text-slate-900 font-bold text-[11px] uppercase mb-2">
                  Billed To
                </div>
                <div className="text-base font-bold text-slate-900">
                  {customerBusinessName || customerName || "Customer Name"}{" "}
                  {customerBusinessName && customerName ? `(${customerName})` : ""}
                </div>
                <div className="text-slate-600">
                  {customerAddr1}
                  {customerAddr2 ? `, ${customerAddr2}` : ""}
                </div>
                {customerGst && (
                  <div className="text-slate-700 mt-0.5">
                    GSTIN: <span className="font-bold">{customerGst}</span>
                  </div>
                )}
              </div>

              {/* Items Table */}
              <table className="w-full border-collapse border border-slate-300">
                <thead>
                  <tr className="bg-slate-900 text-white text-[10px] uppercase">
                    <th className="p-2.5 text-center border border-slate-700 w-10">#</th>
                    <th className="p-2.5 text-left border border-slate-700">Description of Goods / Services</th>
                    <th className="p-2.5 text-center border border-slate-700 w-20">HSN</th>
                    <th className="p-2.5 text-right border border-slate-700 w-20">Qty</th>
                    <th className="p-2.5 text-right border border-slate-700 w-28">Unit Rate</th>
                    <th className="p-2.5 text-right border border-slate-700 w-28">Amount</th>
                  </tr>
                </thead>
                <tbody>
                  {products.map((p, i) => {
                    const lineAmt = calcLineAmountPaise(parseQtyMilli(p.qty), rupeesToPaise(p.rate));
                    return (
                      <tr key={i} className="border-b border-slate-200">
                        <td className="p-2.5 text-center border-r border-slate-200">{i + 1}</td>
                        <td className="p-2.5 font-medium border-r border-slate-200">{p.desc}</td>
                        <td className="p-2.5 text-center border-r border-slate-200">{p.hsn}</td>
                        <td className="p-2.5 text-right font-mono border-r border-slate-200">{p.qty}</td>
                        <td className="p-2.5 text-right font-mono border-r border-slate-200">
                          {formatRupees(rupeesToPaise(p.rate))}
                        </td>
                        <td className="p-2.5 text-right font-mono font-semibold">
                          {formatRupees(lineAmt)}
                        </td>
                      </tr>
                    );
                  })}
                  {Array.from({ length: Math.max(0, 5 - products.length) }).map((_, i) => (
                    <tr key={`pad-${i}`} className="border-b border-slate-200 h-8">
                      <td className="border-r border-slate-200" />
                      <td className="border-r border-slate-200" />
                      <td className="border-r border-slate-200" />
                      <td className="border-r border-slate-200" />
                      <td className="border-r border-slate-200" />
                      <td />
                    </tr>
                  ))}
                </tbody>
              </table>

              {/* Words & Totals */}
              <div className="grid grid-cols-12 gap-6 items-start">
                <div className="col-span-7 border border-slate-300 rounded-xl p-4">
                  <div className="text-[10px] font-bold uppercase text-slate-500 mb-1">Amount in Words</div>
                  <div className="font-semibold text-slate-800">{numberToWordsIndian(grandTotalPaise)}</div>
                </div>
                <div className="col-span-5 space-y-1.5">
                  <div className="flex justify-between px-2">
                    <span>Subtotal</span>
                    <span className="font-mono font-semibold">{formatRupees(subtotalPaise)}</span>
                  </div>
                  {cgstPaise > 0 && (
                    <div className="flex justify-between px-2">
                      <span>CGST @{cgstPct}%</span>
                      <span className="font-mono">{formatRupees(cgstPaise)}</span>
                    </div>
                  )}
                  {sgstPaise > 0 && (
                    <div className="flex justify-between px-2">
                      <span>SGST @{sgstPct}%</span>
                      <span className="font-mono">{formatRupees(sgstPaise)}</span>
                    </div>
                  )}
                  {igstPaise > 0 && (
                    <div className="flex justify-between px-2">
                      <span>IGST @{igstPct}%</span>
                      <span className="font-mono">{formatRupees(igstPaise)}</span>
                    </div>
                  )}
                  <div className="flex justify-between bg-slate-900 text-white px-3 py-2.5 rounded-lg font-bold text-sm">
                    <span>TOTAL AMOUNT</span>
                    <span className="font-mono">{formatRupees(grandTotalPaise)}</span>
                  </div>
                </div>
              </div>
            </div>

            {/* Bank Details & Signatory Footer */}
            <div className="space-y-4 pt-6 border-t border-slate-200">
              <div className="bg-slate-100 rounded-xl p-4 flex justify-between items-center">
                <div className="space-y-0.5">
                  <div className="font-bold text-[10px] uppercase text-slate-500">Bank Details</div>
                  <div>
                    <span className="font-semibold">Bank:</span> {bankName || "N/A"}{" "}
                    {bankBranch ? `(${bankBranch})` : ""}
                  </div>
                  <div>
                    <span className="font-semibold">A/C No:</span> {bankAccount || "N/A"} •{" "}
                    <span className="font-semibold">IFSC:</span> {bankIfsc || "N/A"}
                  </div>
                </div>
                <div className="text-right">
                  <div className="font-semibold text-slate-700 mb-6">For {profile?.name || "AquaSync Business"}</div>
                  <div className="text-slate-500 border-t border-slate-400 pt-1">Authorised Signatory</div>
                </div>
              </div>
            </div>
          </div>
        </div>
      ) : (
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            generateMut.mutate();
          }}
          className="grid grid-cols-1 lg:grid-cols-3 gap-6"
        >
          {/* Left Form */}
          <div className="lg:col-span-2 space-y-5">
            <div className="p-5 rounded-2xl bg-surface border border-border space-y-3">
              <div className="flex justify-between items-start">
                <div>
                  <div className="font-bold text-base">{profile?.name}</div>
                  <div className="text-xs text-muted">
                    {profile?.address} • GSTIN: {profile?.gstNumber || "Not configured"}
                  </div>
                </div>
                <span className="text-[11px] text-brand bg-brand/10 px-2.5 py-1 rounded-lg">
                  From Settings DB
                </span>
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">Invoice Subtitle / Business Description</label>
                <input
                  value={bdesc}
                  onChange={(e) => setBdesc(e.target.value)}
                  placeholder="Manufacturers & Suppliers of Packaged Drinking Water"
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
            </div>

            <div className="p-5 rounded-2xl bg-surface border border-brand/30 space-y-2">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <span className="font-semibold text-sm">Link to Recorded Sale (Recommended)</span>
                  <p className="text-xs text-muted">
                    Links this GST Tax Invoice 1:1 to an existing sale without deducting stock or adding receivables twice
                  </p>
                </div>
                {linkedSaleId && (
                  <button
                    type="button"
                    onClick={() => setLinkedSaleId("")}
                    className="text-xs text-rose-400 hover:underline"
                  >
                    Unlink Sale
                  </button>
                )}
              </div>
              {isGstPending && (
                <div className="p-2.5 rounded-xl bg-amber-500/10 border border-amber-500/25 text-xs text-amber-300 flex items-center justify-between gap-2">
                  <span className="flex items-center gap-1.5">
                    <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                    GST registration &amp; tax mode are still <strong>Pending Confirmation</strong>.
                  </span>
                  <Link to="/settings" className="underline font-medium shrink-0">
                    Confirm GST Settings →
                  </Link>
                </div>
              )}
              <select
                aria-label="Link to recorded sale"
                value={linkedSaleId}
                onChange={(e) => void handleLinkSaleSelect(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="">Standalone Custom Invoice (No linked sale)</option>
                {(salesQuery.data?.data ?? [])
                  .filter((tx) => !tx.isReversed && tx.transactionType === "sent")
                  .map((tx) => (
                    <option key={tx.id} value={tx.id}>
                      {tx.txDate} — {tx.customerName} ({formatRupees(tx.amountPaise)})
                    </option>
                  ))}
              </select>
            </div>

            <div className="p-5 rounded-2xl bg-surface border border-border grid grid-cols-2 sm:grid-cols-3 gap-3">
              <div>
                <label className="block text-xs text-muted mb-1">Invoice Number *</label>
                <input
                  required
                  value={invoiceNumber}
                  onChange={(e) => {
                    setInvNumTouched(true);
                    setInvoiceNumber(e.target.value);
                  }}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">Invoice Date *</label>
                <input
                  required
                  type="date"
                  value={invoiceDate}
                  onChange={(e) => setInvoiceDate(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">Vehicle Number</label>
                <input
                  list="vehicle-plates"
                  value={vehicleNumber}
                  onChange={(e) => setVehicleNumber(e.target.value)}
                  placeholder="Select or type plate"
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm uppercase"
                />
                <datalist id="vehicle-plates">
                  {(vehiclesQuery.data ?? []).map((v) => (
                    <option key={v.id} value={v.vehicleNumber}>
                      {v.ownerName}
                    </option>
                  ))}
                </datalist>
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">DC Number</label>
                <input
                  value={dcNumber}
                  onChange={(e) => setDcNumber(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">Order Number</label>
                <input
                  value={orderNumber}
                  onChange={(e) => setOrderNumber(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">Waybill Number</label>
                <input
                  value={waybillNumber}
                  onChange={(e) => setWaybillNumber(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
            </div>

            <div className="p-5 rounded-2xl bg-surface border border-border space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="font-semibold text-sm">Bill To (Customer)</span>
                <div className="w-72">
                  <CustomerSearchSelect
                    value={customerId}
                    onSelect={(c) => {
                      if (!c) {
                        setCustomerId("");
                        return;
                      }
                      setCustomerId(c.id);
                      setCustomerName(c.name);
                      setCustomerBusinessName(c.businessName);
                      setCustomerGst(c.gstNumber);
                      const lines = c.address.split(/\n|,/);
                      setCustomerAddr1(lines[0]?.trim() || "");
                      setCustomerAddr2(lines.slice(1).join(", ").trim());
                    }}
                    placeholder="Auto-fill from Customer..."
                  />
                </div>
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                <input
                  required
                  placeholder="Customer Name *"
                  value={customerName}
                  onChange={(e) => setCustomerName(e.target.value)}
                  className="px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
                <input
                  placeholder="Business Name"
                  value={customerBusinessName}
                  onChange={(e) => setCustomerBusinessName(e.target.value)}
                  className="px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
                <input
                  placeholder="Customer GSTIN"
                  value={customerGst}
                  onChange={(e) => setCustomerGst(e.target.value)}
                  className="px-3 py-2 rounded-xl bg-input border border-input-border text-sm uppercase"
                />
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <input
                  placeholder="Address Line 1"
                  value={customerAddr1}
                  onChange={(e) => setCustomerAddr1(e.target.value)}
                  className="px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
                <input
                  placeholder="Address Line 2 / City"
                  value={customerAddr2}
                  onChange={(e) => setCustomerAddr2(e.target.value)}
                  className="px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
            </div>

            <div className="p-5 rounded-2xl bg-surface border border-border space-y-3">
              <div className="flex justify-between items-center">
                <span className="font-semibold text-sm">Invoice Products</span>
                <button
                  type="button"
                  onClick={() => setProducts((p) => [...p, { desc: "", hsn: "", qty: "1", rate: "" }])}
                  className="flex items-center gap-1 text-xs text-brand hover:underline"
                >
                  <Plus className="w-3.5 h-3.5" /> Add Product Line
                </button>
              </div>
              {products.map((line, idx) => {
                const amt = calcLineAmountPaise(parseQtyMilli(line.qty), rupeesToPaise(line.rate));
                return (
                  <div key={idx} className="grid grid-cols-12 gap-2 items-center">
                    <input
                      required
                      placeholder="Description"
                      value={line.desc}
                      onChange={(e) =>
                        setProducts((p) => p.map((r, i) => (i === idx ? { ...r, desc: e.target.value } : r)))
                      }
                      className="col-span-4 px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                    <input
                      placeholder="HSN"
                      value={line.hsn}
                      onChange={(e) =>
                        setProducts((p) => p.map((r, i) => (i === idx ? { ...r, hsn: e.target.value } : r)))
                      }
                      className="col-span-2 px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                    <input
                      required
                      type="number"
                      step="0.001"
                      min="0.001"
                      placeholder="Qty"
                      value={line.qty}
                      onChange={(e) =>
                        setProducts((p) => p.map((r, i) => (i === idx ? { ...r, qty: e.target.value } : r)))
                      }
                      className="col-span-2 px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                    <input
                      required
                      type="number"
                      step="0.01"
                      min="0.01"
                      placeholder="Rate ₹"
                      value={line.rate}
                      onChange={(e) =>
                        setProducts((p) => p.map((r, i) => (i === idx ? { ...r, rate: e.target.value } : r)))
                      }
                      className="col-span-2 px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm"
                    />
                    <div className="col-span-1 text-right font-mono text-xs">{formatRupees(amt, false)}</div>
                    <button
                      type="button"
                      disabled={products.length <= 1}
                      onClick={() => setProducts((p) => p.filter((_, i) => i !== idx))}
                      className="col-span-1 p-1.5 text-rose-400 disabled:opacity-30"
                    >
                      <Trash2 className="w-4 h-4" />
                    </button>
                  </div>
                );
              })}
            </div>
          </div>

          <div className="space-y-5">
            <div className="p-5 rounded-2xl bg-surface border border-border space-y-3">
              <h2 className="font-semibold text-sm">GST Tax & Summary</h2>
              {isNonTaxGst && (
                <div className="p-2.5 rounded-xl bg-sky-500/10 border border-sky-500/25 text-[11px] text-sky-300">
                  {profile?.gstRegistrationType === "UNREGISTERED"
                    ? "Unregistered supplier: Bill of Supply Mode (0% GST enforced)."
                    : "Composition Scheme: 0% GST collection enforced on invoices."}
                </div>
              )}
              <div className="grid grid-cols-3 gap-2">
                <div>
                  <label className="block text-[11px] text-muted mb-1">CGST %</label>
                  <input
                    type="number"
                    step="0.01"
                    min="0"
                    disabled={isNonTaxGst}
                    value={cgstPct}
                    onChange={(e) => {
                      setCgstPct(e.target.value);
                      if (parseFloat(e.target.value) > 0) setIgstPct("0");
                    }}
                    className="w-full px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-sm disabled:opacity-50"
                  />
                </div>
                <div>
                  <label className="block text-[11px] text-muted mb-1">SGST %</label>
                  <input
                    type="number"
                    step="0.01"
                    min="0"
                    disabled={isNonTaxGst}
                    value={sgstPct}
                    onChange={(e) => {
                      setSgstPct(e.target.value);
                      if (parseFloat(e.target.value) > 0) setIgstPct("0");
                    }}
                    className="w-full px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-sm disabled:opacity-50"
                  />
                </div>
                <div>
                  <label className="block text-[11px] text-muted mb-1">IGST %</label>
                  <input
                    type="number"
                    step="0.01"
                    min="0"
                    disabled={isNonTaxGst}
                    value={igstPct}
                    onChange={(e) => {
                      setIgstPct(e.target.value);
                      if (parseFloat(e.target.value) > 0) {
                        setCgstPct("0");
                        setSgstPct("0");
                      }
                    }}
                    className="w-full px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-sm disabled:opacity-50"
                  />
                </div>
              </div>
              <p className="text-[10px] text-muted">
                Within state: CGST + SGST · Outside state: IGST only
              </p>

              <div className="space-y-1.5 pt-2 border-t border-border text-sm">
                <div className="flex justify-between">
                  <span className="text-muted">Subtotal</span>
                  <span className="font-mono">{formatRupees(subtotalPaise)}</span>
                </div>
                <div className="flex justify-between text-xs">
                  <span className="text-muted">CGST</span>
                  <span className="font-mono">{formatRupees(cgstPaise)}</span>
                </div>
                <div className="flex justify-between text-xs">
                  <span className="text-muted">SGST</span>
                  <span className="font-mono">{formatRupees(sgstPaise)}</span>
                </div>
                <div className="flex justify-between text-xs">
                  <span className="text-muted">IGST</span>
                  <span className="font-mono">{formatRupees(igstPaise)}</span>
                </div>
                <div className="flex justify-between text-base font-bold pt-2 border-t border-border">
                  <span>Grand Total</span>
                  <span className="font-mono text-brand">{formatRupees(grandTotalPaise)}</span>
                </div>
                <div className="text-[11px] text-muted italic pt-1">
                  {numberToWordsIndian(grandTotalPaise)}
                </div>
              </div>

              <div className="space-y-2 pt-3 border-t border-border">
                <div className="text-xs font-semibold text-muted">Bank Details</div>
                <input
                  placeholder="Bank Name"
                  value={bankName}
                  onChange={(e) => setBankName(e.target.value)}
                  className="w-full px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                />
                <input
                  placeholder="Branch"
                  value={bankBranch}
                  onChange={(e) => setBankBranch(e.target.value)}
                  className="w-full px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                />
                <div className="grid grid-cols-2 gap-2">
                  <input
                    placeholder="Account No."
                    value={bankAccount}
                    onChange={(e) => setBankAccount(e.target.value)}
                    className="px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                  />
                  <input
                    placeholder="IFSC"
                    value={bankIfsc}
                    onChange={(e) => setBankIfsc(e.target.value)}
                    className="px-2.5 py-1.5 rounded-xl bg-input border border-input-border text-xs uppercase"
                  />
                </div>
              </div>

              <button
                type="submit"
                disabled={generateMut.isPending}
                className="w-full py-2.5 rounded-xl bg-brand text-white font-semibold text-sm hover:opacity-90 flex items-center justify-center gap-2"
              >
                <Download className="w-4 h-4" />
                {generateMut.isPending ? "Generating PDF..." : "Save & Download Invoice PDF"}
              </button>
            </div>

            <div className="p-4 rounded-2xl bg-surface border border-border space-y-2">
              <h3 className="font-semibold text-xs text-muted uppercase">Recent Saved Invoices</h3>
              {(recentInvoicesQuery.data ?? []).map((inv) => (
                <div
                  key={inv.id}
                  className="flex justify-between text-xs py-1.5 border-b border-border last:border-0"
                >
                  <div>
                    <div className="font-semibold flex items-center gap-1.5">
                      {inv.invoiceNumber}
                      {inv.saleTransactionId && (
                        <span className="px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-400 text-[10px]">
                          Linked
                        </span>
                      )}
                    </div>
                    <div className="text-muted">
                      {inv.customerName} • {inv.invoiceDate}
                    </div>
                  </div>
                  <div className="font-mono font-semibold">{formatRupees(inv.grandTotalPaise)}</div>
                </div>
              ))}
            </div>
          </div>
        </form>
      )}
    </div>
  );
}
