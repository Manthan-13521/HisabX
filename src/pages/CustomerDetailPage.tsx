import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ArrowLeft,
  CalendarX2,
  ChevronDown,
  Download,
  FileSpreadsheet,
  FileText,
  Loader2,
  Plus,
  RotateCcw,
  Scale,
  Search,
  Trash2,
} from "lucide-react";
import toast from "react-hot-toast";
import {
  fileToBase64,
  formatRupees,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  rupeesToPaise,
  todayIST,
} from "../lib/ipc";
import {
  resolveDatePreset,
  type DatePresetKey,
} from "../lib/ledgerDisplay";
import { useAuth } from "../lib/auth";
import { runTrackedExport } from "../lib/downloads";
import { AttachmentViewer } from "../components/common/AttachmentViewer";
import { DateInput } from "../components/common/DateInput";
import { Modal } from "../components/common/Modal";
import { SaleTransactionModal } from "../components/transactions/SaleTransactionModal";
import { PaymentTransactionModal } from "../components/transactions/PaymentTransactionModal";
import { LedgerTransactionTable } from "../components/transactions/LedgerTransactionTable";
import { PaginationBar } from "../components/common/PaginationBar";
import { useDebouncedValue } from "../hooks/useDebouncedValue";
import {
  releaseGlobalExport,
  tryAcquireGlobalExport,
  useGlobalExportActive,
} from "../lib/exportLock";
import type { LedgerPageCursor, TransactionRecord } from "../lib/ipc";
import {
  PartyLedgerCleanupModal,
  type PartyCleanupMode,
} from "../components/customers/PartyLedgerCleanupModal";
import { MaintenanceStatusBanner } from "../components/layout/MaintenanceStatusBanner";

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
  const [editingTx, setEditingTx] = useState<TransactionRecord | null>(null);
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
  const globalExporting = useGlobalExportActive();
  const [page, setPage] = useState(1);
  const [limit, setLimit] = useState(50);
  const [cursorState, setCursorState] = useState<{
    cursor: LedgerPageCursor;
    dir: "next" | "prev";
  } | null>(null);
  const debouncedSearch = useDebouncedValue(search, 280);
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

  const workspace = useQuery({
    queryKey: ["customer-detail", customerId],
    queryFn: () => ipc.getCustomerWorkspace(customerId),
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

  useEffect(() => {
    setPage(1);
    setCursorState(null);
  }, [customerId, dateRange.startDate, dateRange.endDate, txTypeFilter, methodFilter, debouncedSearch, sortBy, sortDir, limit]);

  const txFilter = useMemo(
    () => ({
      customerId,
      startDate: dateRange.startDate,
      endDate: dateRange.endDate,
      transactionType: txTypeFilter || undefined,
      paymentMethod: methodFilter || undefined,
      search: debouncedSearch.trim() || undefined,
      sortBy,
      sortDir,
      includeReversed: false,
      page,
      limit,
      cursorEpochMs: cursorState?.cursor.epochMs,
      cursorCreatedAt: cursorState?.cursor.createdAt,
      cursorId: cursorState?.cursor.id,
      cursorDir: cursorState?.dir,
    }),
    [customerId, dateRange, txTypeFilter, methodFilter, debouncedSearch, sortBy, sortDir, page, limit, cursorState]
  );

  const initialLedger = page === 1 && limit === 50 && sortBy === "date" && sortDir === "desc"
    && !dateRange.startDate && !dateRange.endDate && !txTypeFilter && !methodFilter
    && !debouncedSearch.trim() && !cursorState;
  const filteredLedger = useQuery({
    queryKey: ["customer-ledger", customerId, txFilter],
    queryFn: () => ipc.listTransactions(txFilter, true),
    enabled: Boolean(workspace.data) && !initialLedger,
    retry: false,
  });
  const detail = workspace.data?.detail;
  const txData = initialLedger ? workspace.data?.ledger : filteredLedger.data;
  const txLoading = !initialLedger && filteredLedger.isLoading;
  const txFetching = initialLedger ? workspace.isFetching : filteredLedger.isFetching;

  const invalidateAll = () => {
    void qc.invalidateQueries({ queryKey: ["entry-activity"] });
    void qc.invalidateQueries({ queryKey: ["customer-detail", customerId] });
    void qc.invalidateQueries({ queryKey: ["customer-ledger", customerId] });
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
    if (exportingKind || globalExporting) return;
    if (!tryAcquireGlobalExport()) {
      toast.error("Another export is already in progress. Please wait.");
      return;
    }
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
      const res = await runTrackedExport(
        kind === "xlsx" ? "Customer Ledger Excel" : "Customer Ledger PDF",
        () => ipc.exportCustomerHistoryDownload(filter, kind),
        (r) => r
      );
      toast.success(`Exported ${res.filename}`);
    } catch (err) {
      toast.error(parseIpcError(err));
    } finally {
      setExportingKind(null);
      releaseGlobalExport();
    }
  };

  if (workspace.isError && !detail) {
    return (
      <div className="p-12 space-y-3 text-sm" role="alert">
        <p>{parseIpcError(workspace.error)}</p>
        <button type="button" className="text-brand" onClick={() => void workspace.refetch()}>
          Retry loading customer
        </button>
        <button type="button" className="ml-4 text-muted" onClick={() => navigate("/customers")}>
          Back to Customers
        </button>
      </div>
    );
  }

  if (!detail) {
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
              disabled={exportingKind !== null || globalExporting}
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
      <div className="grid grid-cols-2 sm:grid-cols-3 xl:grid-cols-5 gap-3">
        <div className="p-3.5 rounded-2xl bg-surface border border-border min-w-0">
          <div className="text-xs text-muted">Product Sent</div>
          <div className="text-lg font-bold tabular-nums text-foreground mt-0.5 break-all">
            {formatRupees(financials.productSentPaise)}
          </div>
        </div>
        <div className="p-3.5 rounded-2xl bg-surface border border-border min-w-0">
          <div className="text-xs text-muted">Product Received</div>
          <div className="text-lg font-bold tabular-nums text-foreground mt-0.5 break-all">
            {formatRupees(financials.productReceivedPaise)}
          </div>
        </div>
        <div className="p-3.5 rounded-2xl bg-surface border border-border min-w-0">
          <div className="text-xs text-muted">Payment Received</div>
          <div className="text-lg font-bold tabular-nums text-emerald-700 dark:text-emerald-400 mt-0.5 break-all">
            {formatRupees(financials.paymentReceivedPaise)}
          </div>
        </div>
        <div className="p-3.5 rounded-2xl bg-surface border border-border min-w-0">
          <div className="text-xs text-muted">Payment Given</div>
          <div className="text-lg font-bold tabular-nums text-amber-700 dark:text-amber-400 mt-0.5 break-all">
            {formatRupees(financials.paymentGivenPaise)}
          </div>
        </div>
        <div className="p-3.5 rounded-2xl bg-surface border border-border col-span-2 sm:col-span-1 min-w-0">
          <div className="text-xs text-muted">Current Balance ({balLabel})</div>
          <div className={`text-lg font-bold tabular-nums mt-0.5 break-all ${balColor}`}>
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
      {!initialLedger && filteredLedger.isError && (
        <div className="text-sm text-rose-500" role="alert">
          {parseIpcError(filteredLedger.error)}{" "}
          <button type="button" className="underline" onClick={() => void filteredLedger.refetch()}>
            Retry ledger
          </button>
        </div>
      )}
      <LedgerTransactionTable
        transactions={txData?.data ?? []}
        loading={txLoading}
        loadingLabel="Loading ledger..."
        emptyMessage="No ledger entries matched the current filters."
        ariaLabel="Customer account ledger"
        sortBy={sortBy}
        sortDir={sortDir}
        onToggleSort={toggleSort}
        uploadingTxId={uploadingTxId}
        onViewReceipt={(attId) => setViewerAttachmentId(attId)}
        onUploadReceipt={(txId, file) => void handleAttachReceipt(txId, file)}
        onEditTx={setEditingTx}
        onReverseTx={(txId) => setReverseTxId(txId)}
      />

      {txData && (
        <PaginationBar
          page={txData.page}
          limit={limit}
          total={txData.total}
          totalPages={txData.totalPages}
          itemLabel="transactions"
          isFetching={txFetching}
          onPageChange={(nextPage, dir) => {
            if (dir === "next" && txData.nextCursor) {
              setCursorState({ cursor: txData.nextCursor, dir: "next" });
            } else if (dir === "prev" && txData.prevCursor) {
              setCursorState({ cursor: txData.prevCursor, dir: "prev" });
            } else {
              setCursorState(null);
            }
            setPage(nextPage);
          }}
          onLimitChange={(nextLimit) => {
            setLimit(nextLimit);
            setPage(1);
            setCursorState(null);
          }}
        />
      )}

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
        open={saleOpen || editingTx?.category === "SALE"}
        editingTransaction={editingTx?.category === "SALE" ? editingTx : null}
        onClose={() => {
          setSaleOpen(false);
          setEditingTx(null);
        }}
        fixedCustomer={{ id: customer.id, name: customer.name }}
      />

      <PaymentTransactionModal
        open={paymentOpen || editingTx?.category === "PAYMENT"}
        editingTransaction={editingTx?.category === "PAYMENT" ? editingTx : null}
        onClose={() => {
          setPaymentOpen(false);
          setEditingTx(null);
        }}
        fixedCustomer={{ id: customer.id, name: customer.name }}
        onSaved={() => { void qc.invalidateQueries({ queryKey: ["sales-trends"] }); }}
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
