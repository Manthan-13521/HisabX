import { useMemo, useState, type FormEvent } from "react";
import { useNavigate } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ArrowDownUp,
  CalendarDays,
  ChevronLeft,
  ChevronRight,
  Clock,
} from "lucide-react";
import toast from "react-hot-toast";
import {
  fileToBase64,
  formatDateDDMMYYYY,
  formatRupees,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  type TransactionRecord,
} from "../lib/ipc";
import { AttachmentViewer } from "../components/AttachmentViewer";
import { Modal } from "../components/Modal";
import { SaleTransactionModal } from "../components/SaleTransactionModal";
import { PaymentTransactionModal } from "../components/PaymentTransactionModal";
import {
  LedgerTransactionTable,
  type EntryRowMeta,
} from "../components/LedgerTransactionTable";

export function EntryPage() {
  const navigate = useNavigate();
  const qc = useQueryClient();

  const [mode, setMode] = useState<"day" | "week">("day");
  const [selectedDateIst, setSelectedDateIst] = useState<string | undefined>(undefined);
  const [sortDir, setSortDir] = useState<"desc" | "asc">("desc");
  const [page, setPage] = useState(1);
  const [uploadingTxId, setUploadingTxId] = useState<string | null>(null);
  const [viewerAttachmentId, setViewerAttachmentId] = useState<string | null>(null);
  const [editingSaleTx, setEditingSaleTx] = useState<TransactionRecord | null>(null);
  const [editingPaymentTx, setEditingPaymentTx] = useState<TransactionRecord | null>(null);
  const [reverseTxId, setReverseTxId] = useState<string | null>(null);
  const [reverseReason, setReverseReason] = useState("");

  const { data, isLoading } = useQuery({
    queryKey: ["entry-activity", mode, selectedDateIst ?? "today", sortDir, page],
    queryFn: () =>
      ipc.getEntryActivity({
        mode,
        dateIst: mode === "day" ? selectedDateIst : undefined,
        sortDir,
        page,
        limit: 200,
      }),
  });

  const orderedDays = useMemo(() => {
    if (!data?.availableDays) return [];
    // Display Today, Yesterday, and the previous five dates left-to-right
    return [...data.availableDays].reverse();
  }, [data?.availableDays]);

  const entryMetaByTxId = useMemo(() => {
    const map: Record<string, EntryRowMeta> = {};
    for (const item of data?.data ?? []) {
      map[item.id] = {
        entrySeq: item.entrySeq,
        entryDateIst: item.entryDateIst,
        enteredAt: item.enteredAt,
        canEdit: item.canEdit,
        editDisabledReason: item.editDisabledReason,
      };
    }
    return map;
  }, [data?.data]);

  const invalidateRelated = () => {
    void qc.invalidateQueries({ queryKey: ["entry-activity"] });
    void qc.invalidateQueries({ queryKey: ["customer-detail"] });
    void qc.invalidateQueries({ queryKey: ["customer-ledger"] });
    void qc.invalidateQueries({ queryKey: ["customers"] });
    void qc.invalidateQueries({ queryKey: ["sales-register"] });
    void qc.invalidateQueries({ queryKey: ["payments-register"] });
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    void qc.invalidateQueries({ queryKey: ["hisab-analysis"] });
    void qc.invalidateQueries({ queryKey: ["sales-trends"] });
  };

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
      invalidateRelated();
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
      invalidateRelated();
    } catch (err) {
      toast.error(parseIpcError(err));
    } finally {
      setUploadingTxId(null);
    }
  };

  const handleEditTx = (tx: TransactionRecord) => {
    if (tx.category === "SALE") {
      setEditingSaleTx(tx);
    } else if (tx.category === "PAYMENT") {
      setEditingPaymentTx(tx);
    } else {
      toast.error("Only Sales, Product Received, and Payment transactions can be edited.");
    }
  };

  const summary = data?.summary ?? {
    productSentPaise: 0,
    paymentReceivedPaise: 0,
    productReceivedPaise: 0,
    paymentGivenPaise: 0,
    totalEntries: 0,
  };

  const activeDayLabel = useMemo(() => {
    if (!data) return "";
    if (mode === "week") {
      return `${formatDateDDMMYYYY(data.windowStartIst)} — ${formatDateDDMMYYYY(data.windowEndIst)}`;
    }
    const found = orderedDays.find((d) => d.dateIst === data.selectedDateIst);
    return found
      ? `${found.label} (${formatDateDDMMYYYY(found.dateIst)})`
      : formatDateDDMMYYYY(data.selectedDateIst);
  }, [data, mode, orderedDays]);

  return (
    <div className="p-6 max-w-7xl mx-auto space-y-5">
      {/* Header + Day/Week Switch & Sort */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="flex items-center gap-2">
            <h1 className="text-xl font-bold text-foreground">Entry</h1>
            <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md bg-brand/10 text-brand text-[11px] font-medium">
              <Clock className="w-3 h-3" /> Last 7 IST Days
            </span>
          </div>
          <p className="text-xs text-muted mt-0.5">
            Chronological log by actual entry time · Independent of transaction-date accounting totals
          </p>
        </div>

        <div className="flex items-center gap-2">
          <div
            role="tablist"
            aria-label="Entry view range"
            className="inline-flex items-center p-0.5 rounded-xl bg-surface border border-border"
          >
            <button
              type="button"
              role="tab"
              aria-selected={mode === "day"}
              onClick={() => {
                setMode("day");
                setPage(1);
              }}
              className={`px-3 py-1.5 rounded-lg text-xs font-semibold transition-colors ${
                mode === "day"
                  ? "bg-brand text-white shadow-sm"
                  : "text-muted hover:text-foreground"
              }`}
            >
              Day
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === "week"}
              onClick={() => {
                setMode("week");
                setPage(1);
              }}
              className={`px-3 py-1.5 rounded-lg text-xs font-semibold transition-colors ${
                mode === "week"
                  ? "bg-brand text-white shadow-sm"
                  : "text-muted hover:text-foreground"
              }`}
            >
              Week
            </button>
          </div>

          <button
            type="button"
            onClick={() => {
              setSortDir((d) => (d === "desc" ? "asc" : "desc"));
              setPage(1);
            }}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-surface border border-border hover:bg-surface-hover text-xs font-medium text-foreground transition-colors"
            title="Toggle entry sequence sort order"
          >
            <ArrowDownUp className="w-3.5 h-3.5 text-brand" />
            {sortDir === "desc" ? "Newest First" : "Oldest First"}
          </button>
        </div>
      </div>

      {/* Day selector strip (7 calendar days) OR Week span banner */}
      {mode === "day" ? (
        <div
          aria-label="Select entry day"
          className="grid grid-cols-2 sm:grid-cols-4 lg:grid-cols-7 gap-2"
        >
          {orderedDays.map((day) => {
            const isSelected = data?.selectedDateIst === day.dateIst;
            return (
              <button
                key={day.dateIst}
                type="button"
                onClick={() => {
                  setSelectedDateIst(day.dateIst);
                  setPage(1);
                }}
                className={`px-3 py-2 rounded-xl border text-left transition-colors ${
                  isSelected
                    ? "bg-brand/12 border-brand text-foreground shadow-sm"
                    : "bg-surface border-border hover:bg-surface-hover text-foreground"
                }`}
              >
                <div className="flex items-center justify-between gap-1">
                  <span className={`text-xs font-semibold truncate ${isSelected ? "text-brand" : "text-foreground"}`}>
                    {day.label}
                  </span>
                  <span
                    className={`text-[10px] px-1.5 py-0.5 rounded-md tabular-nums font-medium ${
                      isSelected
                        ? "bg-brand text-white"
                        : "bg-slate-200/80 dark:bg-slate-800 text-muted"
                    }`}
                  >
                    {day.count}
                  </span>
                </div>
                <div className="text-[11px] text-muted mt-0.5 tabular-nums">
                  {formatDateDDMMYYYY(day.dateIst)} · {day.weekday}
                </div>
              </button>
            );
          })}
        </div>
      ) : (
        <div className="flex items-center justify-between px-3.5 py-2 rounded-xl bg-surface border border-border text-xs">
          <div className="flex items-center gap-2 text-foreground font-medium">
            <CalendarDays className="w-4 h-4 text-brand" />
            <span>Rolling 7 Calendar Days: {activeDayLabel}</span>
          </div>
          <span className="text-muted tabular-nums">
            {summary.totalEntries} {summary.totalEntries === 1 ? "entry" : "entries"}
          </span>
        </div>
      )}

      {/* 4 Summary Cards — Exact totals across the full selected Entry period */}
      <div className="grid grid-cols-2 md:grid-cols-4 gap-3">
        <div className="p-3.5 rounded-xl bg-surface border border-border">
          <div className="text-[11px] text-muted uppercase font-semibold tracking-wide">
            Product Sent
          </div>
          <div className="text-base font-bold text-foreground mt-1 tabular-nums">
            {formatRupees(summary.productSentPaise)}
          </div>
          <div className="text-[10px] text-muted mt-0.5 truncate">Entered · {activeDayLabel || "Selected"}</div>
        </div>

        <div className="p-3.5 rounded-xl bg-surface border border-border">
          <div className="text-[11px] text-muted uppercase font-semibold tracking-wide">
            Payment Received
          </div>
          <div className="text-base font-bold text-emerald-500 mt-1 tabular-nums">
            {formatRupees(summary.paymentReceivedPaise)}
          </div>
          <div className="text-[10px] text-muted mt-0.5 truncate">Entered · Includes inline receipts</div>
        </div>

        <div className="p-3.5 rounded-xl bg-surface border border-border">
          <div className="text-[11px] text-muted uppercase font-semibold tracking-wide">
            Product Received
          </div>
          <div className="text-base font-bold text-foreground mt-1 tabular-nums">
            {formatRupees(summary.productReceivedPaise)}
          </div>
          <div className="text-[10px] text-muted mt-0.5 truncate">Entered · {activeDayLabel || "Selected"}</div>
        </div>

        <div className="p-3.5 rounded-xl bg-surface border border-border">
          <div className="text-[11px] text-muted uppercase font-semibold tracking-wide">
            Payment Given
          </div>
          <div className="text-base font-bold text-rose-500 mt-1 tabular-nums">
            {formatRupees(summary.paymentGivenPaise)}
          </div>
          <div className="text-[10px] text-muted mt-0.5 truncate">Entered · Includes inline payouts</div>
        </div>
      </div>

      {/* Exact 10-Column Ledger Table Reusing Customer Detail Design */}
      <LedgerTransactionTable
        transactions={data?.data ?? []}
        loading={isLoading}
        loadingLabel="Loading entry activity..."
        emptyMessage={
          mode === "day"
            ? "No transactions were entered on this day."
            : "No transactions were entered in the last 7 days."
        }
        ariaLabel="Entry activity ledger"
        showEntryColumns={true}
        entryMetaByTxId={entryMetaByTxId}
        weekGroupByDay={mode === "week"}
        sortDir={sortDir}
        onToggleEntrySort={() => {
          setSortDir((d) => (d === "desc" ? "asc" : "desc"));
          setPage(1);
        }}
        onCustomerClick={(cid) => navigate(`/customers/${cid}`)}
        uploadingTxId={uploadingTxId}
        onViewReceipt={(attId) => setViewerAttachmentId(attId)}
        onUploadReceipt={(txId, file) => void handleAttachReceipt(txId, file)}
        onEditTx={handleEditTx}
        onReverseTx={(txId) => setReverseTxId(txId)}
      />

      {data && data.totalPages > 1 && (
        <div className="flex items-center justify-between text-xs text-muted pt-1">
          <span>
            Showing page {data.page} of {data.totalPages} ({data.total} total entries)
          </span>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={page <= 1}
              onClick={() => setPage((p) => Math.max(1, p - 1))}
              className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-border bg-surface hover:bg-surface-hover disabled:opacity-40"
            >
              <ChevronLeft className="w-3.5 h-3.5" /> Prev
            </button>
            <button
              type="button"
              disabled={page >= data.totalPages}
              onClick={() => setPage((p) => Math.min(data.totalPages, p + 1))}
              className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-border bg-surface hover:bg-surface-hover disabled:opacity-40"
            >
              Next <ChevronRight className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      )}

      {/* Prefilled Edit Modals */}
      <SaleTransactionModal
        open={Boolean(editingSaleTx)}
        onClose={() => setEditingSaleTx(null)}
        editingTransaction={editingSaleTx}
        onSaved={invalidateRelated}
      />

      <PaymentTransactionModal
        open={Boolean(editingPaymentTx)}
        onClose={() => setEditingPaymentTx(null)}
        editingTransaction={editingPaymentTx}
        onSaved={invalidateRelated}
      />

      {/* Reverse Transaction Modal */}
      <Modal
        open={Boolean(reverseTxId)}
        onClose={() => setReverseTxId(null)}
        title="Reverse Transaction"
      >
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            if (reverseTxId) reverseMutation.mutate(reverseTxId);
          }}
          className="space-y-4"
        >
          <p className="text-xs text-muted">
            Accounting records are immutable: reversal posts a compensating counter-entry preserving audit integrity.
          </p>
          <div>
            <label htmlFor="entry-rev-reason" className="block text-xs text-muted mb-1">
              Reason for Reversal *
            </label>
            <input
              id="entry-rev-reason"
              type="text"
              required
              value={reverseReason}
              onChange={(e) => setReverseReason(e.target.value)}
              placeholder="e.g., Wrong item quantity / returned goods"
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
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

      {viewerAttachmentId && (
        <AttachmentViewer
          attachmentId={viewerAttachmentId}
          onClose={() => setViewerAttachmentId(null)}
        />
      )}
    </div>
  );
}
