import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ArrowLeft,
  ArrowUpDown,
  CalendarX2,
  ChevronDown,
  Download,
  Eye,
  FileSpreadsheet,
  FileText,
  Loader2,
  Plus,
  RotateCcw,
  Scale,
  Search,
  Trash2,
  Upload,
} from "lucide-react";
import toast from "react-hot-toast";
import {
  calcLineAmountPaise,
  downloadExportResult,
  fileToBase64,
  formatDateDDMMYYYY,
  formatRupees,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  rupeesToPaise,
  todayIST,
} from "../lib/ipc";
import {
  buildLedgerDisplayRows,
  resolveDatePreset,
  type DatePresetKey,
} from "../lib/ledgerDisplay";
import { useAuth } from "../lib/auth";
import { AttachmentViewer } from "../components/AttachmentViewer";
import { DateInput } from "../components/DateInput";
import { Modal } from "../components/Modal";
import { SaleTransactionModal } from "../components/SaleTransactionModal";
import { PaymentTransactionModal } from "../components/PaymentTransactionModal";
import {
  PartyLedgerCleanupModal,
  type PartyCleanupMode,
} from "../components/PartyLedgerCleanupModal";
import { MaintenanceStatusBanner } from "../components/MaintenanceStatusBanner";
import { TxTypeBadge } from "../components/TxTypeBadge";

export function CustomerDetailPage() {
  const { customerId = "" } = useParams();
  const navigate = useNavigate();
  const qc = useQueryClient();
  const { profile } = useAuth();
  const fyStart = profile?.financialYearStartMonth || 4;

  // Filters
  const [datePreset, setDatePreset] = useState<DatePresetKey>("all");
  const [customStart, setCustomStart] = useState("");
  const [customEnd, setCustomEnd] = useState("");
  const [txTypeFilter, setTxTypeFilter] = useState("");
  const [methodFilter, setMethodFilter] = useState("");
  const [search, setSearch] = useState("");
  const [sortBy, setSortBy] = useState<"date" | "amount" | "type">("date");
  const [sortDir, setSortDir] = useState<"desc" | "asc">("desc");

  // Attachment viewer & upload
  const [viewerAttachmentId, setViewerAttachmentId] = useState<string | null>(null);
  const [uploadingTxId, setUploadingTxId] = useState<string | null>(null);

  // Quick Add Sale & Payment modals
  const [saleOpen, setSaleOpen] = useState(false);
  const [paymentOpen, setPaymentOpen] = useState(false);

  // Adjustment modal
  const [adjOpen, setAdjOpen] = useState(false);
  const [adjDirection, setAdjDirection] = useState<"receivable" | "payable">("receivable");
  const [adjAmount, setAdjAmount] = useState("");
  const [adjDate, setAdjDate] = useState(todayIST());
  const [adjNotes, setAdjNotes] = useState("");

  // Reverse modal
  const [reverseTxId, setReverseTxId] = useState<string | null>(null);
  const [reverseReason, setReverseReason] = useState("");
  const [cleanupMode, setCleanupMode] = useState<PartyCleanupMode | null>(null);

  // Header toolbar dropdowns
  const [deleteMenuOpen, setDeleteMenuOpen] = useState(false);
  const [exportMenuOpen, setExportMenuOpen] = useState(false);
  const [exportingKind, setExportingKind] = useState<"xlsx" | "pdf" | null>(null);
  const deleteMenuRef = useRef<HTMLDivElement>(null);
  const exportMenuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!deleteMenuOpen && !exportMenuOpen) return;
    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target as Node;
      if (deleteMenuOpen && deleteMenuRef.current && !deleteMenuRef.current.contains(target)) {
        setDeleteMenuOpen(false);
      }
      if (exportMenuOpen && exportMenuRef.current && !exportMenuRef.current.contains(target)) {
        setExportMenuOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setDeleteMenuOpen(false);
        setExportMenuOpen(false);
      }
    };
    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [deleteMenuOpen, exportMenuOpen]);

  const { data: detail, isLoading: detailLoading } = useQuery({
    queryKey: ["customer-detail", customerId],
    queryFn: () => ipc.getCustomerDetail(customerId),
    enabled: Boolean(customerId),
  });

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

  const txFilter = useMemo(
    () => ({
      customerId,
      startDate: dateRange.startDate,
      endDate: dateRange.endDate,
      transactionType: txTypeFilter || undefined,
      paymentMethod: methodFilter || undefined,
      search: search.trim() || undefined,
      sortBy,
      sortDir,
      includeReversed: false,
      page: 1,
      limit: 500,
    }),
    [customerId, dateRange, txTypeFilter, methodFilter, search, sortBy, sortDir]
  );

  const { data: txData, isLoading: txLoading } = useQuery({
    queryKey: ["customer-ledger", txFilter],
    queryFn: () => ipc.listTransactions(txFilter),
    enabled: Boolean(customerId),
  });

  const { rows: ledgerRows } = useMemo(
    () => buildLedgerDisplayRows(txData?.data ?? []),
    [txData?.data]
  );

  const ledgerGroups = useMemo(() => {
    const groups: Array<{
      txId: string;
      isMultiItem: boolean;
      rows: typeof ledgerRows;
    }> = [];
    for (const row of ledgerRows) {
      const last = groups[groups.length - 1];
      if (last && last.txId === row.txId) {
        last.rows.push(row);
      } else {
        groups.push({
          txId: row.txId,
          isMultiItem: row.isMultiItemTx,
          rows: [row],
        });
      }
    }
    return groups;
  }, [ledgerRows]);

  const renderReceiptActions = (row: (typeof ledgerRows)[number]) => (
    <div className="inline-flex items-center justify-end gap-1">
      {row.receiptAttachmentId ? (
        <button
          type="button"
          onClick={() => setViewerAttachmentId(row.receiptAttachmentId!)}
          title="View Receipt"
          aria-label="View Receipt"
          className="inline-flex items-center justify-center p-1.5 rounded-lg bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 hover:bg-emerald-500/20 transition-colors"
        >
          <Eye className="w-3.5 h-3.5" />
        </button>
      ) : (
        <label
          title={uploadingTxId === row.txId ? "Uploading Receipt..." : "Upload Receipt"}
          aria-label={uploadingTxId === row.txId ? "Uploading Receipt..." : "Upload Receipt"}
          className="inline-flex items-center justify-center p-1.5 rounded-lg text-muted hover:text-foreground hover:bg-surface-hover cursor-pointer transition-colors"
        >
          {uploadingTxId === row.txId ? (
            <Loader2 className="w-3.5 h-3.5 animate-spin text-foreground" />
          ) : (
            <Upload className="w-3.5 h-3.5" />
          )}
          <input
            type="file"
            accept="image/png,image/jpeg,image/webp,image/gif,application/pdf"
            className="hidden"
            disabled={uploadingTxId === row.txId}
            onChange={(e) => {
              const f = e.target.files?.[0];
              if (f) void handleAttachReceipt(row.txId, f);
              e.target.value = "";
            }}
          />
        </label>
      )}
      {!row.isReversed && row.tx.docKind !== "OPENING_RECEIVABLE" && row.tx.docKind !== "OPENING_PAYABLE" && (
        <button
          type="button"
          onClick={() => setReverseTxId(row.txId)}
          title="Reverse transaction"
          aria-label="Reverse transaction"
          className="inline-flex items-center justify-center p-1.5 rounded-lg text-muted hover:text-rose-500 hover:bg-rose-500/10 transition-colors"
        >
          <RotateCcw className="w-3.5 h-3.5" />
        </button>
      )}
    </div>
  );

  const invalidateAll = () => {
    void qc.invalidateQueries({ queryKey: ["customer-detail", customerId] });
    void qc.invalidateQueries({ queryKey: ["customer-ledger"] });
    void qc.invalidateQueries({ queryKey: ["customers"] });
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    void qc.invalidateQueries({ queryKey: ["hisab-analysis"] });
    void qc.invalidateQueries({ queryKey: ["sales-trends"] });
  };

  const adjMutation = useMutation({
    mutationFn: () =>
      ipc.createAdjustment({
        customerId,
        direction: adjDirection,
        amountPaise: rupeesToPaise(adjAmount),
        date: adjDate,
        notes: adjNotes.trim(),
        idempotencyKey: generateIdempotencyKey(),
      }),
    onSuccess: () => {
      toast.success("Adjustment posted");
      setAdjOpen(false);
      setAdjAmount("");
      setAdjNotes("");
      invalidateAll();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const reverseMutation = useMutation({
    mutationFn: (txId: string) =>
      ipc.reverseTransaction({
        originalTxId: txId,
        reason: reverseReason.trim() || "User reversal",
        idempotencyKey: generateIdempotencyKey(),
      }),
    onSuccess: () => {
      toast.success("Transaction reversed");
      setReverseTxId(null);
      setReverseReason("");
      invalidateAll();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const handleAttachReceipt = async (txId: string, file: File) => {
    setUploadingTxId(txId);
    try {
      const b64 = await fileToBase64(file);
      const att = await ipc.storeAttachmentBase64(file.name, b64, false);
      await ipc.attachReceipt(txId, att.id);
      toast.success("Receipt attached");
      invalidateAll();
    } catch (err) {
      toast.error(parseIpcError(err));
    } finally {
      setUploadingTxId(null);
    }
  };

  const handleExport = async (kind: "xlsx" | "pdf") => {
    if (exportingKind) return;
    setExportMenuOpen(false);
    setExportingKind(kind);
    try {
      const filter = {
        customerId,
        startDate: dateRange.startDate,
        endDate: dateRange.endDate,
        transactionType: txTypeFilter || undefined,
        paymentMethod: methodFilter || undefined,
      };
      const res =
        kind === "xlsx"
          ? await ipc.exportCustomerHistoryXlsx(filter)
          : await ipc.exportCustomerHistoryPdf(filter);
      downloadExportResult(res);
      toast.success(`Exported ${res.filename}`);
    } catch (err) {
      toast.error(parseIpcError(err));
    } finally {
      setExportingKind(null);
    }
  };

  if (detailLoading || !detail) {
    return (
      <div className="p-12 flex items-center justify-center gap-2 text-sm text-muted">
        <Loader2 className="w-4 h-4 animate-spin text-brand" /> Loading customer ledger...
      </div>
    );
  }

  const { customer, financials } = detail;
  const bal = financials.currentBalancePaise;
  const balLabel = bal > 0 ? "Receivable" : bal < 0 ? "Payable" : "Settled";
  const balColor = bal > 0 ? "text-emerald-500" : bal < 0 ? "text-rose-500" : "text-muted";

  const toggleSort = (col: "date" | "amount" | "type") => {
    if (sortBy === col) {
      setSortDir((d) => (d === "desc" ? "asc" : "desc"));
    } else {
      setSortBy(col);
      setSortDir("desc");
    }
  };

  return (
    <div className="space-y-5">
      {/* Header */}
      <div className="flex flex-col md:flex-row md:items-stretch justify-between gap-4">
        <div className="flex items-start gap-3">
          <button
            type="button"
            onClick={() => navigate("/customers")}
            aria-label="Back to Customers"
            className="mt-1 p-2 rounded-xl bg-surface border border-border hover:bg-surface-hover text-foreground shrink-0"
          >
            <ArrowLeft className="w-4 h-4" />
          </button>
          <div className="space-y-2.5">
            <div>
              <h1 className="text-2xl font-bold text-foreground">{customer.name}</h1>
              <div className="text-xs text-muted flex flex-wrap items-center gap-3 mt-0.5">
                {customer.businessName && <span>{customer.businessName}</span>}
                {customer.phone && <span>Mobile: {customer.phone}</span>}
                {customer.gstNumber && <span className="font-mono">GSTIN: {customer.gstNumber}</span>}
                {customer.address && <span>{customer.address}</span>}
              </div>
            </div>

            <div ref={deleteMenuRef} className="relative inline-block">
              <button
                type="button"
                aria-haspopup="menu"
                aria-expanded={deleteMenuOpen}
                onClick={() => {
                  setExportMenuOpen(false);
                  setDeleteMenuOpen((o) => !o);
                }}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-surface border border-border hover:bg-surface-hover text-xs font-medium text-foreground"
              >
                <Trash2 className="w-3.5 h-3.5 text-rose-500" />
                Delete
                <ChevronDown className="w-3.5 h-3.5 text-muted" />
              </button>
              {deleteMenuOpen && (
                <div
                  role="menu"
                  aria-label="Delete options"
                  className="absolute left-0 mt-1.5 w-56 rounded-xl bg-surface border border-border shadow-xl py-1 z-30"
                >
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setDeleteMenuOpen(false);
                      setCleanupMode("reset");
                    }}
                    className="w-full px-3 py-2 text-left text-xs text-foreground hover:bg-surface-hover flex items-center gap-2"
                  >
                    <RotateCcw className="w-3.5 h-3.5 text-amber-500 shrink-0" />
                    <span>Carry Forward Balance</span>
                  </button>
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setDeleteMenuOpen(false);
                      setCleanupMode("cutoff");
                    }}
                    className="w-full px-3 py-2 text-left text-xs text-foreground hover:bg-surface-hover flex items-center gap-2"
                  >
                    <CalendarX2 className="w-3.5 h-3.5 text-rose-500 shrink-0" />
                    <span>Delete Records Before Date</span>
                  </button>
                </div>
              )}
            </div>
          </div>
        </div>

        <div className="flex flex-col items-start md:items-end justify-between gap-2.5">
          <div ref={exportMenuRef} className="relative">
            <button
              type="button"
              disabled={exportingKind !== null}
              aria-haspopup="menu"
              aria-expanded={exportMenuOpen}
              onClick={() => {
                setDeleteMenuOpen(false);
                setExportMenuOpen((o) => !o);
              }}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-surface border border-border hover:bg-surface-hover text-xs font-medium text-foreground disabled:opacity-50"
            >
              <Download className="w-3.5 h-3.5 text-brand" />
              {exportingKind ? "Exporting..." : "Export"}
              <ChevronDown className="w-3.5 h-3.5 text-muted" />
            </button>
            {exportMenuOpen && (
              <div
                role="menu"
                aria-label="Export options"
                className="absolute left-0 md:left-auto md:right-0 mt-1.5 w-44 rounded-xl bg-surface border border-border shadow-xl py-1 z-30"
              >
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => void handleExport("xlsx")}
                  className="w-full px-3 py-2 text-left text-xs text-foreground hover:bg-surface-hover flex items-center gap-2"
                >
                  <FileSpreadsheet className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                  <span>Export Excel</span>
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => void handleExport("pdf")}
                  className="w-full px-3 py-2 text-left text-xs text-foreground hover:bg-surface-hover flex items-center gap-2"
                >
                  <FileText className="w-3.5 h-3.5 text-rose-400 shrink-0" />
                  <span>Export PDF</span>
                </button>
              </div>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => setAdjOpen(true)}
              className="inline-flex items-center gap-1.5 px-3 py-2 rounded-xl bg-surface border border-border hover:bg-surface-hover text-xs font-medium text-foreground"
            >
              <Scale className="w-3.5 h-3.5 text-brand" />
              Adjustment
            </button>
            <button
              type="button"
              onClick={() => setPaymentOpen(true)}
              className="inline-flex items-center gap-1.5 px-3 py-2 rounded-xl bg-emerald-600 text-white text-xs font-semibold hover:opacity-90"
            >
              <Plus className="w-3.5 h-3.5" />
              Add Payment
            </button>
            <button
              type="button"
              onClick={() => setSaleOpen(true)}
              className="inline-flex items-center gap-1.5 px-3 py-2 rounded-xl bg-brand text-white text-xs font-semibold hover:opacity-90"
            >
              <Plus className="w-3.5 h-3.5" />
              Add Sale
            </button>
          </div>
        </div>
      </div>

      <MaintenanceStatusBanner />

      {/* Summary KPIs */}
      <div className="grid grid-cols-2 md:grid-cols-5 gap-3">
        <div className="p-3.5 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Product Sent</div>
          <div className="text-lg font-bold tabular-nums text-foreground mt-0.5">
            {formatRupees(financials.productSentPaise)}
          </div>
        </div>
        <div className="p-3.5 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Product Received</div>
          <div className="text-lg font-bold tabular-nums text-foreground mt-0.5">
            {formatRupees(financials.productReceivedPaise)}
          </div>
        </div>
        <div className="p-3.5 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Payment Received</div>
          <div className="text-lg font-bold tabular-nums text-emerald-500 mt-0.5">
            {formatRupees(financials.paymentReceivedPaise)}
          </div>
        </div>
        <div className="p-3.5 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Payment Given</div>
          <div className="text-lg font-bold tabular-nums text-amber-500 mt-0.5">
            {formatRupees(financials.paymentGivenPaise)}
          </div>
        </div>
        <div className="p-3.5 rounded-2xl bg-surface border border-border col-span-2 md:col-span-1">
          <div className="text-xs text-muted">Current Balance ({balLabel})</div>
          <div className={`text-lg font-bold tabular-nums mt-0.5 ${balColor}`}>
            {formatRupees(Math.abs(bal))}
          </div>
        </div>
      </div>

      {/* Combinable Filters */}
      <div className="p-4 rounded-2xl bg-surface border border-border space-y-3">
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5">
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-muted absolute left-3 top-2.5" />
            <input
              type="search"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search notes, ref, product..."
              className="w-full pl-8 pr-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
            />
          </div>

          <select
            aria-label="Filter by transaction type"
            value={txTypeFilter}
            onChange={(e) => setTxTypeFilter(e.target.value)}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
          >
            <option value="">All Transaction Types</option>
            <option value="PRODUCT_SENT">Product Sent</option>
            <option value="PRODUCT_RECEIVED">Product Received</option>
            <option value="PAYMENT_RECEIVED">Payment Received</option>
            <option value="PAYMENT_GIVEN">Payment Given</option>
            <option value="OPENING_BALANCE">Opening Balance</option>
            <option value="ADJUSTMENT">Adjustment</option>
          </select>

          <select
            aria-label="Filter by payment method"
            value={methodFilter}
            onChange={(e) => setMethodFilter(e.target.value)}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
          >
            <option value="">All Methods</option>
            <option value="cash">Cash</option>
            <option value="bank">Bank</option>
            <option value="upi">UPI</option>
            <option value="cheque">Cheque</option>
            <option value="other">Other</option>
          </select>

          <select
            aria-label="Filter by date range"
            value={datePreset}
            onChange={(e) => setDatePreset(e.target.value as DatePresetKey)}
            className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs text-foreground"
          >
            <option value="all">All Time</option>
            <option value="this_fy">This Financial Year</option>
            <option value="this_month">This Month</option>
            <option value="this_week">This Week</option>
            <option value="today">Today</option>
            <option value="yesterday">Yesterday</option>
            <option value="custom">Custom Date Range</option>
          </select>
        </div>

        {datePreset === "custom" && (
          <div className="flex flex-wrap items-center gap-3 pt-1">
            <div className="flex items-center gap-1.5 text-xs">
              <label htmlFor="cd-from" className="text-muted">
                From
              </label>
              <DateInput
                id="cd-from"
                value={customStart}
                onChange={setCustomStart}
                className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-foreground"
              />
            </div>
            <div className="flex items-center gap-1.5 text-xs">
              <label htmlFor="cd-to" className="text-muted">
                To
              </label>
              <DateInput
                id="cd-to"
                value={customEnd}
                onChange={setCustomEnd}
                className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-foreground"
              />
            </div>
          </div>
        )}
      </div>

      {/* Customer Account Ledger Table — Compact 8 columns */}
      <div className="bg-surface border border-slate-400 dark:border-slate-700 rounded-xl overflow-hidden">
        <div tabIndex={0} role="region" aria-label="Customer account ledger" className="table-wrapper">
          <table className="w-full text-sm text-left border-collapse">
            <thead className="bg-slate-100 dark:bg-slate-900/90 text-[11px] text-muted uppercase tracking-wide border-b-2 border-slate-700/80 dark:border-slate-500/80">
              <tr>
                <th className="px-3 py-2 font-semibold whitespace-nowrap border-r border-slate-300 dark:border-slate-700/80">
                  <button
                    type="button"
                    onClick={() => toggleSort("date")}
                    className="inline-flex items-center gap-1 hover:text-foreground"
                  >
                    Date <ArrowUpDown className="w-3 h-3" />
                  </button>
                </th>
                <th className="px-3 py-2 font-semibold whitespace-nowrap border-r border-slate-300 dark:border-slate-700/80">
                  <button
                    type="button"
                    onClick={() => toggleSort("type")}
                    className="inline-flex items-center gap-1 hover:text-foreground"
                  >
                    Transaction Type <ArrowUpDown className="w-3 h-3" />
                  </button>
                </th>
                <th className="px-3 py-2 font-semibold border-r border-slate-300 dark:border-slate-700/80">
                  Particulars / Product
                </th>
                <th className="px-3 py-2 font-semibold text-right whitespace-nowrap border-r border-slate-300 dark:border-slate-700/80">
                  Qty
                </th>
                <th className="px-3 py-2 font-semibold text-right whitespace-nowrap border-r border-slate-300 dark:border-slate-700/80">
                  Unit Price
                </th>
                <th className="px-3 py-2 font-semibold text-right whitespace-nowrap border-r border-slate-300 dark:border-slate-700/80">
                  Subtotal
                </th>
                <th className="px-3 py-2 font-semibold text-right whitespace-nowrap border-r border-slate-300 dark:border-slate-700/80">
                  <button
                    type="button"
                    onClick={() => toggleSort("amount")}
                    className="inline-flex items-center gap-1 hover:text-foreground ml-auto"
                  >
                    Total <ArrowUpDown className="w-3 h-3" />
                  </button>
                </th>
                <th className="px-3 py-2 font-semibold text-right whitespace-nowrap">Receipt</th>
              </tr>
            </thead>
            {txLoading ? (
              <tbody>
                <tr>
                  <td colSpan={8} className="px-4 py-10 text-center text-muted">
                    <Loader2 className="w-4 h-4 animate-spin inline mr-2 text-brand" />
                    Loading ledger...
                  </td>
                </tr>
              </tbody>
            ) : ledgerRows.length === 0 ? (
              <tbody>
                <tr>
                  <td colSpan={8} className="px-4 py-10 text-center text-muted">
                    No ledger entries matched the current filters.
                  </td>
                </tr>
              </tbody>
            ) : (
              ledgerGroups.map((group, groupIdx) => {
                const isAlt = groupIdx % 2 === 1;
                const rowTone = isAlt ? "bg-slate-50/70 dark:bg-slate-900/40" : "bg-surface";
                const isLastGroup = groupIdx === ledgerGroups.length - 1;
                const txSeparatorBorder = isLastGroup
                  ? ""
                  : "border-b-2 border-b-slate-700/80 dark:border-b-slate-500/80";
                const colDivider = "border-r border-slate-300 dark:border-slate-700/80";

                if (!group.isMultiItem) {
                  const row = group.rows[0];
                  const tx = row.tx;
                  const items = tx.items ?? [];
                  const isSingleProduct = items.length === 1;
                  const taxTotal = (tx.cgstPaise || 0) + (tx.sgstPaise || 0) + (tx.igstPaise || 0);

                  let singleSubtotalDisplay = "—";
                  const subtotalCharges: string[] = [];
                  let nonChargeMeta: string[] = [];

                  if (isSingleProduct) {
                    const it = items[0];
                    const itemLinePaise = Math.max(
                      0,
                      calcLineAmountPaise(it.qtyMilli, it.pricePaise) - (it.discountPaise || 0)
                    );
                    const storedSub =
                      tx.subtotalPaise > 0 || taxTotal > 0 || tx.transportationCostPaise > 0
                        ? tx.subtotalPaise
                        : itemLinePaise;
                    singleSubtotalDisplay = formatRupees(storedSub);

                    if (taxTotal > 0) subtotalCharges.push(`GST ${formatRupees(taxTotal)}`);
                    if (tx.transportationCostPaise > 0) {
                      subtotalCharges.push(`Transport ${formatRupees(tx.transportationCostPaise)}`);
                    }
                    if (tx.discountPaise > 0) {
                      subtotalCharges.push(`Discount -${formatRupees(tx.discountPaise)}`);
                    }
                    if (it.discountPaise > 0) {
                      nonChargeMeta.push(`Line disc: -${formatRupees(it.discountPaise)}`);
                    }
                    if (tx.paidAmountPaise > 0 && tx.category === "SALE") {
                      nonChargeMeta.push(
                        `Paid (${(tx.paymentMethod || "cash").toUpperCase()}): ${formatRupees(tx.paidAmountPaise)}`
                      );
                    }
                    if (tx.linkedInvoiceNumber) nonChargeMeta.push(`Invoice: ${tx.linkedInvoiceNumber}`);
                    if (tx.referenceNo?.trim()) nonChargeMeta.push(`Ref: ${tx.referenceNo.trim()}`);
                    if (tx.notes?.trim()) nonChargeMeta.push(tx.notes.trim());
                  } else {
                    nonChargeMeta = row.subDetails;
                  }

                  return (
                    <tbody key={group.txId}>
                      <tr className={`${rowTone} hover:bg-surface-hover/50 align-top ${txSeparatorBorder}`}>
                        <td className={`px-3 py-1.5 text-xs text-muted whitespace-nowrap ${colDivider}`}>
                          {formatDateDDMMYYYY(row.txDate)}
                        </td>
                        <td className={`px-3 py-1.5 whitespace-nowrap ${colDivider}`}>
                          <TxTypeBadge tx={tx} labelOverride={row.txTypeLabel} />
                        </td>
                        <td className={`px-3 py-1.5 ${colDivider}`}>
                          <div className="text-sm font-semibold text-foreground">{row.particulars}</div>
                          {nonChargeMeta.length > 0 && (
                            <div className="text-[11px] text-muted mt-0.5 leading-snug">
                              {nonChargeMeta.join(" · ")}
                            </div>
                          )}
                        </td>
                        <td className={`px-3 py-1.5 text-xs text-right tabular-nums text-foreground whitespace-nowrap ${colDivider}`}>
                          {row.qtyDisplay}
                        </td>
                        <td className={`px-3 py-1.5 text-xs text-right tabular-nums text-foreground whitespace-nowrap ${colDivider}`}>
                          {row.unitPriceDisplay}
                        </td>
                        <td className={`px-3 py-1.5 text-xs text-right tabular-nums whitespace-nowrap ${colDivider}`}>
                          <div className="font-medium text-foreground">{singleSubtotalDisplay}</div>
                          {subtotalCharges.map((line, i) => (
                            <div key={i} className="text-[11px] text-muted leading-tight">
                              {line}
                            </div>
                          ))}
                        </td>
                        <td className={`px-3 py-1.5 text-sm text-right tabular-nums font-bold text-slate-950 dark:text-white whitespace-nowrap ${colDivider}`}>
                          {formatRupees(row.totalPaise)}
                        </td>
                        <td className="px-3 py-1.5 text-right whitespace-nowrap">
                          {renderReceiptActions(row)}
                        </td>
                      </tr>
                    </tbody>
                  );
                }

                const firstRow = group.rows[0];
                const tx = firstRow.tx;
                const taxTotal = (tx.cgstPaise || 0) + (tx.sgstPaise || 0) + (tx.igstPaise || 0);
                const chargeRows: Array<{ key: string; label: string; amountText: string }> = [];
                if (tx.transportationCostPaise > 0) {
                  chargeRows.push({
                    key: `${group.txId}-transport`,
                    label: "Transport",
                    amountText: formatRupees(tx.transportationCostPaise),
                  });
                }
                if (tx.discountPaise > 0) {
                  chargeRows.push({
                    key: `${group.txId}-discount`,
                    label: "Discount",
                    amountText: `-${formatRupees(tx.discountPaise)}`,
                  });
                }
                if (taxTotal > 0) {
                  chargeRows.push({
                    key: `${group.txId}-gst`,
                    label: "GST",
                    amountText: formatRupees(taxTotal),
                  });
                }

                const summaryMeta: string[] = [];
                if (tx.paidAmountPaise > 0 && tx.category === "SALE") {
                  summaryMeta.push(
                    `Paid (${(tx.paymentMethod || "cash").toUpperCase()}): ${formatRupees(tx.paidAmountPaise)}`
                  );
                }
                if (tx.linkedInvoiceNumber) summaryMeta.push(`Invoice: ${tx.linkedInvoiceNumber}`);
                if (tx.referenceNo?.trim()) summaryMeta.push(`Ref: ${tx.referenceNo.trim()}`);
                if (tx.notes?.trim()) summaryMeta.push(tx.notes.trim());

                const blockRowSpan = group.rows.length + chargeRows.length + 1;
                const blockBorderLeft = "border-l-2 border-l-slate-900 dark:border-l-slate-200";
                const innerItemDivider = "border-t border-slate-200 dark:border-slate-800";

                return (
                  <tbody key={group.txId} className={rowTone}>
                    {group.rows.map((row, itemIdx) => (
                      <tr
                        key={row.key}
                        className={`hover:bg-surface-hover/40 align-top transition-colors ${
                          itemIdx > 0 ? innerItemDivider : ""
                        }`}
                      >
                        {itemIdx === 0 && (
                          <td
                            rowSpan={blockRowSpan}
                            className={`px-3 py-1.5 text-xs text-muted whitespace-nowrap align-top ${colDivider} ${blockBorderLeft} ${txSeparatorBorder}`}
                          >
                            {formatDateDDMMYYYY(row.txDate)}
                          </td>
                        )}
                        {itemIdx === 0 && (
                          <td
                            rowSpan={blockRowSpan}
                            className={`px-3 py-1.5 whitespace-nowrap align-top ${colDivider} ${txSeparatorBorder}`}
                          >
                            <TxTypeBadge tx={tx} labelOverride={row.txTypeLabel} />
                          </td>
                        )}
                        <td className={`px-3 py-1 ${colDivider}`}>
                          <div className="text-[13.5px] font-semibold text-foreground">{row.particulars}</div>
                          {row.subDetails.length > 0 && (
                            <div className="text-[11px] text-muted mt-0.5 leading-snug">
                              {row.subDetails.join(" · ")}
                            </div>
                          )}
                        </td>
                        <td className={`px-3 py-1 text-xs text-right tabular-nums text-foreground whitespace-nowrap ${colDivider}`}>
                          {row.qtyDisplay}
                        </td>
                        <td className={`px-3 py-1 text-xs text-right tabular-nums text-foreground whitespace-nowrap ${colDivider}`}>
                          {row.unitPriceDisplay}
                        </td>
                        <td className={`px-3 py-1 text-xs text-right tabular-nums font-medium text-foreground whitespace-nowrap ${colDivider}`}>
                          {formatRupees(row.totalPaise)}
                        </td>
                        <td className={`px-3 py-1 text-xs text-right whitespace-nowrap ${colDivider}`} />
                        {itemIdx === 0 && (
                          <td
                            rowSpan={blockRowSpan}
                            className={`px-3 py-1.5 text-right whitespace-nowrap align-top ${txSeparatorBorder}`}
                          >
                            {renderReceiptActions(row)}
                          </td>
                        )}
                      </tr>
                    ))}
                    {chargeRows.map((ch) => (
                      <tr key={ch.key} className={innerItemDivider}>
                        <td className={`px-3 py-1 text-xs text-muted ${colDivider}`}>{ch.label}</td>
                        <td className={`px-3 py-1 ${colDivider}`} />
                        <td className={`px-3 py-1 ${colDivider}`} />
                        <td className={`px-3 py-1 text-xs text-right tabular-nums text-muted whitespace-nowrap ${colDivider}`}>
                          {ch.amountText}
                        </td>
                        <td className={`px-3 py-1 ${colDivider}`} />
                      </tr>
                    ))}
                    <tr className={`bg-slate-100/90 dark:bg-slate-800/70 border-t border-slate-300 dark:border-slate-700 ${txSeparatorBorder}`}>
                      <td className={`px-3 py-1.5 ${colDivider}`}>
                        <span className="text-xs font-bold uppercase tracking-wide text-slate-900 dark:text-slate-100">
                          Bill Total
                        </span>
                        {summaryMeta.length > 0 && (
                          <span className="ml-2 text-[11px] text-muted">{summaryMeta.join(" · ")}</span>
                        )}
                      </td>
                      <td className={`px-3 py-1.5 ${colDivider}`} />
                      <td className={`px-3 py-1.5 ${colDivider}`} />
                      <td className={`px-3 py-1.5 ${colDivider}`} />
                      <td className={`px-3 py-1.5 text-sm text-right tabular-nums font-bold text-slate-950 dark:text-white whitespace-nowrap ${colDivider}`}>
                        {formatRupees(tx.amountPaise)}
                      </td>
                    </tr>
                  </tbody>
                );
              })
            )}
          </table>
        </div>
      </div>

      {/* Adjustment Modal */}
      <Modal open={adjOpen} onClose={() => setAdjOpen(false)} title="Record Customer Adjustment">
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            adjMutation.mutate();
          }}
          className="space-y-4"
        >
          <div>
            <label htmlFor="adj-dir" className="block text-xs text-muted mb-1">
              Adjustment Direction
            </label>
            <select
              id="adj-dir"
              value={adjDirection}
              onChange={(e) => setAdjDirection(e.target.value as "receivable" | "payable")}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
            >
              <option value="receivable">Increase Receivable (+ Customer owes us)</option>
              <option value="payable">Increase Payable / Credit Note (- Reduces balance / We owe)</option>
            </select>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label htmlFor="adj-amt" className="block text-xs text-muted mb-1">
                Amount (₹) *
              </label>
              <input
                id="adj-amt"
                type="text"
                inputMode="decimal"
                required
                value={adjAmount}
                onChange={(e) => setAdjAmount(e.target.value)}
                placeholder="0.00"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
              />
            </div>
            <div>
              <label htmlFor="adj-date" className="block text-xs text-muted mb-1">
                Date
              </label>
              <DateInput
                id="adj-date"
                value={adjDate}
                onChange={setAdjDate}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
              />
            </div>
          </div>
          <div>
            <label htmlFor="adj-notes" className="block text-xs text-muted mb-1">
              Reason / Notes *
            </label>
            <input
              id="adj-notes"
              type="text"
              required
              value={adjNotes}
              onChange={(e) => setAdjNotes(e.target.value)}
              placeholder="Discount settlement, rate difference, write-off..."
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
            />
          </div>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setAdjOpen(false)}
              className="px-4 py-2 rounded-xl border border-border text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={adjMutation.isPending}
              className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold"
            >
              Post Adjustment
            </button>
          </div>
        </form>
      </Modal>

      {/* Reverse Modal */}
      <Modal
        open={Boolean(reverseTxId)}
        onClose={() => setReverseTxId(null)}
        title="Reverse Transaction"
      >
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (reverseTxId) reverseMutation.mutate(reverseTxId);
          }}
          className="space-y-4"
        >
          <p className="text-xs text-muted">
            Reversing creates an audit-safe compensating reversal entry and updates customer and accounting balances automatically.
          </p>
          <div>
            <label htmlFor="rev-reason" className="block text-xs text-muted mb-1">
              Reason for Reversal *
            </label>
            <input
              id="rev-reason"
              type="text"
              required
              value={reverseReason}
              onChange={(e) => setReverseReason(e.target.value)}
              placeholder="Entered wrong quantity / duplicate entry..."
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
            />
          </div>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setReverseTxId(null)}
              className="px-4 py-2 rounded-xl border border-border text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={reverseMutation.isPending}
              className="px-4 py-2 rounded-xl bg-rose-600 text-white text-sm font-semibold"
            >
              Confirm Reverse
            </button>
          </div>
        </form>
      </Modal>

      <SaleTransactionModal
        open={saleOpen}
        onClose={() => setSaleOpen(false)}
        fixedCustomer={{ id: customer.id, name: customer.name }}
        onSaved={invalidateAll}
      />

      <PaymentTransactionModal
        open={paymentOpen}
        onClose={() => setPaymentOpen(false)}
        fixedCustomer={{ id: customer.id, name: customer.name }}
        onSaved={invalidateAll}
      />

      {viewerAttachmentId && (
        <AttachmentViewer
          attachmentId={viewerAttachmentId}
          onClose={() => setViewerAttachmentId(null)}
        />
      )}

      <PartyLedgerCleanupModal
        open={Boolean(cleanupMode)}
        mode={cleanupMode ?? "reset"}
        onClose={() => setCleanupMode(null)}
        customerId={customer.id}
        customerName={customer.name}
        financials={financials}
        onChanged={invalidateAll}
      />
    </div>
  );
}
