import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ShieldCheck,
  AlertTriangle,
  CheckCircle2,
  XCircle,
  Clock,
  History,
  FileText,
  Edit3,
  ChevronLeft,
  ChevronRight,
  RotateCcw,
  RefreshCw,
} from "lucide-react";
import toast from "react-hot-toast";
import {
  formatRupees,
  ipc,
  paiseToRupeesInput,
  parseIpcError,
  parseQtyMilli,
  rupeesToPaise,
  type ProposalItemRecord,
  type ProposalReceipt,
} from "../lib/ipc";
import { Modal } from "../components/Modal";

type ConfirmAction =
  | { kind: "approve_and_apply"; batchId: string; itemIds?: string[]; message: string }
  | { kind: "approve_only"; batchId: string; itemIds?: string[]; message: string }
  | { kind: "apply_approved"; batchId: string; message: string }
  | { kind: "reject_batch"; batchId: string; message: string };

function statusBadge(status: string): string {
  switch (status) {
    case "APPLIED":
      return "bg-emerald-500/15 text-emerald-400 border-emerald-500/30";
    case "APPROVED":
    case "PARTIALLY_APPROVED":
      return "bg-sky-500/15 text-sky-400 border-sky-500/30";
    case "BLOCKED_VERIFICATION":
    case "FAILED":
      return "bg-amber-500/15 text-amber-400 border-amber-500/30";
    case "REJECTED":
    case "EXPIRED":
      return "bg-rose-500/15 text-rose-400 border-rose-500/30";
    default:
      return "bg-brand/15 text-brand border-brand/30";
  }
}

export function ApprovalsPage() {
  const qc = useQueryClient();
  const [tab, setTab] = useState<"proposals" | "audit">("proposals");
  const [statusFilter, setStatusFilter] = useState<string>("");
  const [page, setPage] = useState(1);
  const [auditPage, setAuditPage] = useState(1);
  const [selectedBatchId, setSelectedBatchId] = useState<string | null>(null);
  const [selectedItemIds, setSelectedItemIds] = useState<string[]>([]);
  const [editingItemId, setEditingItemId] = useState<string | null>(null);
  const [editFieldValues, setEditFieldValues] = useState<Record<string, string>>({});
  const [lastReceipt, setLastReceipt] = useState<ProposalReceipt | null>(null);
  const [confirmAction, setConfirmAction] = useState<ConfirmAction | null>(null);
  const [rejectReason, setRejectReason] = useState("Rejected by owner");

  const batchesQuery = useQuery({
    queryKey: ["proposal-batches", statusFilter, page],
    queryFn: () => ipc.listProposalBatches({ status: statusFilter || undefined, page, limit: 20 }),
    refetchInterval: 3000,
  });

  const activeBatchId = selectedBatchId ?? batchesQuery.data?.data[0]?.id ?? null;

  const detailQuery = useQuery({
    queryKey: ["proposal-batch-detail", activeBatchId],
    queryFn: () => ipc.getProposalBatch(activeBatchId!),
    enabled: Boolean(activeBatchId),
  });

  const auditQuery = useQuery({
    queryKey: ["ai-audit-events", auditPage],
    queryFn: () => ipc.listAiAuditEvents({ page: auditPage, limit: 25 }),
    enabled: tab === "audit",
  });

  const invalidateAll = () => {
    void qc.invalidateQueries({ queryKey: ["proposal-batches"] });
    void qc.invalidateQueries({ queryKey: ["proposal-batch-detail"] });
    void qc.invalidateQueries({ queryKey: ["pending-proposals-count"] });
    void qc.invalidateQueries({ queryKey: ["ai-audit-events"] });
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    void qc.invalidateQueries({ queryKey: ["customers"] });
    void qc.invalidateQueries({ queryKey: ["customer-detail"] });
    void qc.invalidateQueries({ queryKey: ["customer-transactions"] });
    void qc.invalidateQueries({ queryKey: ["sales-list"] });
    void qc.invalidateQueries({ queryKey: ["purchases-list"] });
    void qc.invalidateQueries({ queryKey: ["payments-list"] });
    void qc.invalidateQueries({ queryKey: ["returns-list"] });
    void qc.invalidateQueries({ queryKey: ["expenses-list"] });
    void qc.invalidateQueries({ queryKey: ["orders-list"] });
    void qc.invalidateQueries({ queryKey: ["inventory"] });
    void qc.invalidateQueries({ queryKey: ["labour-list"] });
    void qc.invalidateQueries({ queryKey: ["labour-summary"] });
    void qc.invalidateQueries({ queryKey: ["quick-health-pulse"] });
    void qc.invalidateQueries({ queryKey: ["accounts-coa"] });
    void qc.invalidateQueries({ queryKey: ["accounts-pnl"] });
    void qc.invalidateQueries({ queryKey: ["accounts-bs"] });
    void qc.invalidateQueries({ queryKey: ["accounts-tb"] });
    void qc.invalidateQueries({ queryKey: ["accounts-daybook"] });
    void qc.invalidateQueries({ queryKey: ["accounts-gl"] });
    void qc.invalidateQueries({ queryKey: ["accounts-cf"] });
    void qc.invalidateQueries({ queryKey: ["inventory-selector"] });
    void qc.invalidateQueries({ queryKey: ["inventory-search-select"] });
    void qc.invalidateQueries({ queryKey: ["advanced-analytics"] });
    void qc.invalidateQueries({ queryKey: ["purchase-plan"] });
    void qc.invalidateQueries({ queryKey: ["manufacturing-requirements"] });
    void qc.invalidateQueries({ queryKey: ["plan-staleness"] });
    void qc.invalidateQueries({ queryKey: ["product-cost-analysis"] });
  };

  const verifyMut = useMutation({
    mutationFn: (args: {
      batchId: string;
      item: ProposalItemRecord;
      markVerified: boolean;
      overrides?: Record<string, string>;
    }) => {
      let updatedOp: Record<string, unknown> | undefined = undefined;
      if (args.overrides && Object.keys(args.overrides).length > 0) {
        const clone = { ...args.item.payloadJson };
        for (const [k, raw] of Object.entries(args.overrides)) {
          if (k.endsWith("Paise")) {
            const paise = rupeesToPaise(raw);
            if (!Number.isFinite(paise) || paise < 0) {
              throw new Error(`Invalid Rupee amount for ${k}`);
            }
            clone[k] = paise;
          } else if (k.endsWith("Milli")) {
            const milli = parseQtyMilli(raw);
            if (!Number.isFinite(milli) || milli < 0) {
              throw new Error(`Invalid quantity for ${k}`);
            }
            clone[k] = milli;
          } else {
            clone[k] = raw;
          }
        }
        updatedOp = clone;
      }
      return ipc.verifyOrEditProposalItem({
        batchId: args.batchId,
        itemId: args.item.id,
        updatedOperation: updatedOp,
        markVerified: args.markVerified,
      });
    },
    onSuccess: () => {
      toast.success("Row verified & proposal hash updated");
      setEditingItemId(null);
      setEditFieldValues({});
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const approveOnlyMut = useMutation({
    mutationFn: ({ batchId, itemIds }: { batchId: string; itemIds?: string[] }) =>
      ipc.approveProposalBatch(batchId, itemIds),
    onSuccess: (app) => {
      toast.success(`Owner approval issued (${app.id.slice(0, 8)}…)`);
      setSelectedItemIds([]);
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const approveAndApplyMut = useMutation({
    mutationFn: ({ batchId, itemIds }: { batchId: string; itemIds?: string[] }) =>
      ipc.approveAndApplyProposalBatch(batchId, itemIds),
    onSuccess: (receipt) => {
      setLastReceipt(receipt);
      toast.success(`Approved & applied ${receipt.appliedItemIds.length} record(s) with 0 balance mismatches`);
      setSelectedItemIds([]);
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const applyMut = useMutation({
    mutationFn: ({ batchId }: { batchId: string }) => ipc.applyProposalBatch(batchId),
    onSuccess: (receipt) => {
      setLastReceipt(receipt);
      toast.success(`Executed ${receipt.appliedItemIds.length} approved item(s)`);
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const rejectMut = useMutation({
    mutationFn: ({ batchId, itemId, reason }: { batchId: string; itemId?: string; reason?: string }) =>
      ipc.rejectProposal(batchId, itemId, reason),
    onSuccess: () => {
      toast.success("Proposal rejected cleanly");
      setSelectedItemIds([]);
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const detail = detailQuery.data;

  const toggleItemSelection = (id: string) => {
    setSelectedItemIds((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]
    );
  };

  const openEditor = (it: ProposalItemRecord) => {
    const init: Record<string, string> = {};
    for (const u of it.uncertainFields) {
      const cur = it.payloadJson[u.field];
      if (u.field.endsWith("Paise") && typeof cur === "number") {
        init[u.field] = paiseToRupeesInput(cur);
      } else if (u.field.endsWith("Milli") && typeof cur === "number") {
        init[u.field] = (cur / 1000).toString();
      } else {
        init[u.field] = cur !== undefined && cur !== null ? String(cur) : "";
      }
    }
    setEditFieldValues(init);
    setEditingItemId(it.id);
  };

  return (
    <div className="space-y-6 max-w-7xl mx-auto">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-foreground flex items-center gap-2">
            <ShieldCheck className="w-6 h-6 text-brand" /> AI Proposal Approvals & Audit
          </h1>
          <p className="text-sm text-muted">
            Human-in-the-loop gate: inspect proposed changes, verify unclear handwriting, and authorize execution
          </p>
        </div>
        <div className="flex gap-2">
          <button
            type="button"
            onClick={() => invalidateAll()}
            title="Refresh pending proposals"
            className="px-3 py-2 rounded-xl bg-surface border border-border text-muted hover:text-foreground text-sm flex items-center gap-1.5"
          >
            <RefreshCw className="w-4 h-4" /> Refresh
          </button>
          <button
            type="button"
            onClick={() => setTab("proposals")}
            className={`px-4 py-2 rounded-xl text-sm font-medium border ${
              tab === "proposals"
                ? "bg-brand text-white border-brand"
                : "bg-surface border-border text-muted hover:text-foreground"
            }`}
          >
            Proposal Batches
          </button>
          <button
            type="button"
            onClick={() => setTab("audit")}
            className={`px-4 py-2 rounded-xl text-sm font-medium border flex items-center gap-1.5 ${
              tab === "audit"
                ? "bg-brand text-white border-brand"
                : "bg-surface border-border text-muted hover:text-foreground"
            }`}
          >
            <History className="w-4 h-4" /> AI Audit History
          </button>
        </div>
      </div>

      {lastReceipt && (
        <div className="p-4 rounded-2xl bg-emerald-500/10 border border-emerald-500/30 flex items-center justify-between gap-4 text-xs">
          <div className="space-y-1">
            <div className="font-semibold text-emerald-400 flex items-center gap-1.5">
              <CheckCircle2 className="w-4 h-4" /> Execution Receipt Verified ({lastReceipt.status})
            </div>
            <div className="text-foreground">
              Approval ID: <span className="font-mono">{lastReceipt.approvalId}</span> • Applied{" "}
              <strong>{lastReceipt.appliedItemIds.length}</strong> operation(s) • Financial Mismatches:{" "}
              <strong>{lastReceipt.balanceMismatches}</strong>
            </div>
          </div>
          <button
            type="button"
            onClick={() => setLastReceipt(null)}
            className="px-3 py-1 rounded-lg bg-surface border border-border text-muted hover:text-foreground"
          >
            Dismiss
          </button>
        </div>
      )}

      {tab === "proposals" ? (
        <div className="grid grid-cols-1 lg:grid-cols-3 gap-6">
          {/* Batch List */}
          <div className="p-4 rounded-2xl bg-surface border border-border space-y-3 h-fit">
            <div className="flex items-center justify-between gap-2">
              <h2 className="font-semibold text-sm">Batches ({batchesQuery.data?.total ?? 0})</h2>
              <select
                value={statusFilter}
                onChange={(e) => {
                  setStatusFilter(e.target.value);
                  setPage(1);
                }}
                className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-xs"
              >
                <option value="">All Statuses</option>
                <option value="PENDING_APPROVAL">Pending Approval</option>
                <option value="PARTIALLY_APPROVED">Partially Approved</option>
                <option value="APPROVED">Approved</option>
                <option value="APPLIED">Applied</option>
                <option value="REJECTED">Rejected</option>
              </select>
            </div>

            <div className="space-y-2 max-h-[60vh] overflow-y-auto custom-scrollbar">
              {(batchesQuery.data?.data ?? []).length === 0 ? (
                <div className="py-10 text-center text-xs text-muted">
                  No AI proposal batches queued. Use <span className="font-mono">aquasync-agent proposals create</span> to stage proposals.
                </div>
              ) : (
                batchesQuery.data!.data.map((b) => (
                  <button
                    key={b.id}
                    type="button"
                    onClick={() => {
                      setSelectedBatchId(b.id);
                      setSelectedItemIds([]);
                      setEditingItemId(null);
                    }}
                    className={`w-full text-left p-3 rounded-xl border transition-colors space-y-1.5 ${
                      activeBatchId === b.id
                        ? "bg-brand/10 border-brand"
                        : "bg-background/60 border-border hover:bg-surface-hover"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-semibold text-xs truncate">{b.title}</span>
                      <span className={`text-[10px] px-2 py-0.5 rounded-full border shrink-0 ${statusBadge(b.status)}`}>
                        {b.status}
                      </span>
                    </div>
                    <div className="flex items-center justify-between text-[11px] text-muted">
                      <span>{b.agentSource} • {b.itemCount} item(s)</span>
                      {b.pendingVerificationCount > 0 && (
                        <span className="text-amber-400 font-medium">
                          {b.pendingVerificationCount} needs verification
                        </span>
                      )}
                    </div>
                  </button>
                ))
              )}
            </div>

            {batchesQuery.data && batchesQuery.data.totalPages > 1 && (
              <div className="flex items-center justify-between pt-2 border-t border-border text-xs text-muted">
                <span>Page {page}/{batchesQuery.data.totalPages}</span>
                <div className="flex gap-1">
                  <button
                    type="button"
                    disabled={page <= 1}
                    onClick={() => setPage((p) => p - 1)}
                    className="p-1 rounded border border-border disabled:opacity-40"
                  >
                    <ChevronLeft className="w-3.5 h-3.5" />
                  </button>
                  <button
                    type="button"
                    disabled={page >= batchesQuery.data.totalPages}
                    onClick={() => setPage((p) => p + 1)}
                    className="p-1 rounded border border-border disabled:opacity-40"
                  >
                    <ChevronRight className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
            )}
          </div>

          {/* Batch Detail & Review */}
          <div className="lg:col-span-2 p-6 rounded-2xl bg-surface border border-border space-y-5">
            {!detail ? (
              <div className="py-16 text-center text-sm text-muted">
                Select a proposal batch to review customer balances, stock deltas, and verification warnings.
              </div>
            ) : (
              <>
                <div className="flex flex-wrap items-start justify-between gap-4 border-b border-border pb-4">
                  <div className="space-y-1">
                    <div className="flex items-center gap-2 flex-wrap">
                      <h2 className="text-lg font-bold">{detail.title}</h2>
                      <span className={`text-[11px] px-2.5 py-0.5 rounded-full border ${statusBadge(detail.status)}`}>
                        {detail.status}
                      </span>
                    </div>
                    <div className="text-xs text-muted font-mono">
                      Batch: {detail.id.slice(0, 12)} • Source: {detail.agentSource} • Hash: {detail.contentSha256.slice(0, 12)}
                    </div>
                    <div className="text-xs text-muted flex items-center gap-1">
                      <Clock className="w-3.5 h-3.5" /> Expires: {new Date(detail.expiresAt).toLocaleString()}
                    </div>
                  </div>

                  {/* Explicit Owner Batch Buttons — Never Bound To Any Keyboard Shortcut */}
                  {!["APPLIED", "REJECTED", "EXPIRED"].includes(detail.status) && (
                    <div className="flex flex-wrap gap-2" data-sensitive-confirm="true">
                      <button
                        type="button"
                        disabled={approveAndApplyMut.isPending}
                        onClick={() => {
                          const targetIds = selectedItemIds.length > 0 ? selectedItemIds : undefined;
                          const label = targetIds ? `${targetIds.length} selected row(s)` : "all eligible rows in this batch";
                          setConfirmAction({
                            kind: "approve_and_apply",
                            batchId: detail.id,
                            itemIds: targetIds,
                            message: `Authorize and execute ${label}? This commits changes to your accounting database.`,
                          });
                        }}
                        className="px-3.5 py-2 rounded-xl bg-emerald-600 text-white text-xs font-semibold hover:bg-emerald-500 disabled:opacity-40"
                      >
                        {selectedItemIds.length > 0
                          ? `Approve & Apply Selected (${selectedItemIds.length})`
                          : "Approve & Apply Batch"}
                      </button>
                      <button
                        type="button"
                        disabled={approveOnlyMut.isPending}
                        onClick={() => {
                          const targetIds = selectedItemIds.length > 0 ? selectedItemIds : undefined;
                          setConfirmAction({
                            kind: "approve_only",
                            batchId: detail.id,
                            itemIds: targetIds,
                            message: "Issue owner approval token without executing yet (allows CLI apply)?",
                          });
                        }}
                        className="px-3.5 py-2 rounded-xl bg-brand/15 text-brand text-xs font-medium hover:bg-brand/25 disabled:opacity-40"
                      >
                        Approve Only
                      </button>
                      {["APPROVED", "PARTIALLY_APPROVED"].includes(detail.status) && (
                        <button
                          type="button"
                          disabled={applyMut.isPending}
                          onClick={() => {
                            setConfirmAction({
                              kind: "apply_approved",
                              batchId: detail.id,
                              message: "Execute already-approved proposal rows now?",
                            });
                          }}
                          className="px-3.5 py-2 rounded-xl bg-sky-600 text-white text-xs font-medium hover:bg-sky-500"
                        >
                          Execute Approved
                        </button>
                      )}
                      <button
                        type="button"
                        disabled={rejectMut.isPending}
                        onClick={() => {
                          setRejectReason("Rejected by owner");
                          setConfirmAction({
                            kind: "reject_batch",
                            batchId: detail.id,
                            message: "Reject this proposal batch? No ledger or stock changes will be applied.",
                          });
                        }}
                        className="px-3 py-2 rounded-xl bg-rose-500/15 text-rose-400 text-xs font-medium hover:bg-rose-500/25"
                      >
                        Reject Batch
                      </button>
                    </div>
                  )}
                </div>

                {detail.sourceDocument?.extractedText && (
                  <div className="p-3.5 rounded-xl bg-background/70 border border-border text-xs space-y-1">
                    <div className="font-semibold text-muted flex items-center gap-1.5">
                      <FileText className="w-3.5 h-3.5" /> Source Document Extract ({detail.sourceDocument.documentType || "document"}) — Untrusted Data Only
                    </div>
                    <pre className="whitespace-pre-wrap font-mono text-[11px] text-foreground">
                      {detail.sourceDocument.extractedText}
                    </pre>
                  </div>
                )}

                <div className="space-y-3">
                  {detail.items.map((it) => {
                    const isSelectable = !["APPLIED", "REJECTED", "BLOCKED_VERIFICATION"].includes(it.rowStatus);
                    const beforeBal = typeof it.preview.beforeBalancePaise === "number" ? it.preview.beforeBalancePaise : null;
                    const afterBal = typeof it.preview.afterBalancePaise === "number" ? it.preview.afterBalancePaise : null;
                    const needsVerify = it.rowStatus === "BLOCKED_VERIFICATION" || (it.uncertainFields.length > 0 && !it.verifiedByOwner);

                    return (
                      <div key={it.id} className="p-4 rounded-xl bg-background/60 border border-border space-y-2.5">
                        <div className="flex items-start justify-between gap-3">
                          <div className="flex items-start gap-2.5 min-w-0">
                            <input
                              type="checkbox"
                              disabled={!isSelectable}
                              checked={selectedItemIds.includes(it.id)}
                              onChange={() => toggleItemSelection(it.id)}
                              className="mt-1"
                            />
                            <div className="space-y-1 min-w-0">
                              <div className="flex items-center gap-2 flex-wrap">
                                <span className="text-xs font-mono text-muted">#{it.itemIndex + 1}</span>
                                <span className="text-xs font-semibold uppercase px-2 py-0.5 rounded bg-surface border border-border">
                                  {it.operationType}
                                </span>
                                <span className={`text-[10px] px-2 py-0.5 rounded-full border ${statusBadge(it.rowStatus)}`}>
                                  {it.rowStatus}
                                </span>
                                {typeof it.preview.customerId === "string" && (
                                  <span className="text-[11px] font-mono text-muted">
                                    ID: {String(it.preview.customerId).slice(0, 8)}…
                                  </span>
                                )}
                              </div>
                              <div className="text-sm font-medium text-foreground">
                                {String(it.preview.summary ?? it.operationType)}
                              </div>
                              {beforeBal !== null && afterBal !== null && (
                                <div className="text-xs text-muted font-mono">
                                  Balance: {formatRupees(beforeBal)} →{" "}
                                  <strong className="text-foreground">{formatRupees(afterBal)}</strong>
                                </div>
                              )}
                              {typeof it.preview.supplierPayableDeltaPaise === "number" && (
                                <div className="text-xs text-muted font-mono">
                                  Supplier Payable Change:{" "}
                                  <strong className="text-amber-300">
                                    {formatRupees(it.preview.supplierPayableDeltaPaise)}
                                  </strong>
                                </div>
                              )}
                              {(typeof it.preview.estimatedCogsPaise === "number" ||
                                typeof it.preview.estimatedGrossProfitPaise === "number") && (
                                <div className="text-xs text-muted font-mono flex flex-wrap gap-3">
                                  {typeof it.preview.estimatedCogsPaise === "number" && (
                                    <span>Est. COGS: {formatRupees(it.preview.estimatedCogsPaise)}</span>
                                  )}
                                  {typeof it.preview.estimatedGrossProfitPaise === "number" && (
                                    <span className="text-emerald-400">
                                      Est. Gross Profit: {formatRupees(it.preview.estimatedGrossProfitPaise)}
                                    </span>
                                  )}
                                  {typeof it.preview.costStatus === "string" && (
                                    <span>({it.preview.costStatus})</span>
                                  )}
                                </div>
                              )}
                              {Array.isArray(it.preview.stockImpacts) && it.preview.stockImpacts.length > 0 && (
                                <div className="text-[11px] text-sky-300 font-mono">
                                  Stock Impact:{" "}
                                  {(it.preview.stockImpacts as Array<Record<string, unknown>>)
                                    .map((si) => {
                                      const nm = String(si.name ?? si.itemName ?? si.itemId ?? "Item");
                                      const dm =
                                        typeof si.deltaMilli === "number"
                                          ? (si.deltaMilli / 1000).toFixed(si.deltaMilli % 1000 === 0 ? 0 : 2)
                                          : "?";
                                      return `${nm} (${Number(dm) >= 0 ? "+" : ""}${dm})`;
                                    })
                                    .join(", ")}
                                </div>
                              )}
                            </div>
                          </div>

                          {!["APPLIED", "REJECTED"].includes(it.rowStatus) && (
                            <div className="flex gap-1.5 shrink-0">
                              <button
                                type="button"
                                onClick={() => openEditor(it)}
                                className="px-2.5 py-1 rounded-lg bg-surface border border-border text-xs hover:bg-surface-hover flex items-center gap-1"
                              >
                                <Edit3 className="w-3 h-3" /> {needsVerify ? "Verify / Fix" : "Edit"}
                              </button>
                              <button
                                type="button"
                                disabled={rejectMut.isPending}
                                onClick={() => rejectMut.mutate({ batchId: detail.id, itemId: it.id, reason: "Row rejected by owner" })}
                                className="px-2.5 py-1 rounded-lg bg-rose-500/10 text-rose-400 text-xs hover:bg-rose-500/20 flex items-center gap-1 disabled:opacity-50"
                              >
                                <XCircle className="w-3 h-3" /> Reject
                              </button>
                            </div>
                          )}
                        </div>

                        {it.warnings.length > 0 && (
                          <div className="p-2.5 rounded-lg bg-amber-500/10 border border-amber-500/30 text-xs text-amber-300 space-y-1">
                            {it.warnings.map((w, wi) => (
                              <div key={wi} className="flex items-start gap-1.5">
                                <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
                                <span>{w}</span>
                              </div>
                            ))}
                          </div>
                        )}

                        {needsVerify && (
                          <div className="p-3 rounded-lg bg-rose-500/10 border border-rose-500/30 text-xs space-y-2">
                            <div className="font-semibold text-rose-300">
                              NEEDS_USER_VERIFICATION — Approval blocked until owner confirms exact values:
                            </div>
                            {it.uncertainFields.map((u, ui) => (
                              <div key={ui} className="text-foreground space-y-1">
                                <div>
                                  <strong>{u.field}</strong>: extracted <span className="font-mono">"{u.extractedText}"</span> — {u.reason}
                                </div>
                                {u.alternatives.length > 0 && (
                                  <div className="flex flex-wrap gap-1.5">
                                    {u.alternatives.map((alt) => (
                                      <button
                                        key={alt}
                                        type="button"
                                        onClick={() => {
                                          openEditor(it);
                                          setEditFieldValues((prev) => ({ ...prev, [u.field]: alt }));
                                        }}
                                        className="px-2 py-0.5 rounded bg-surface border border-border font-mono text-[11px] hover:border-brand"
                                      >
                                        Use: {alt}
                                      </button>
                                    ))}
                                  </div>
                                )}
                              </div>
                            ))}
                          </div>
                        )}

                        {editingItemId === it.id && (
                          <div className="p-3 rounded-xl bg-surface border border-brand/40 space-y-3 text-xs">
                            <div className="font-semibold text-brand">Verify or Correct Exact Field Values</div>
                            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                              {Object.entries(editFieldValues).map(([field, val]) => {
                                const friendlyLabel = field.endsWith("Paise")
                                  ? `${field.replace(/Paise$/, "")} (₹)`
                                  : field.endsWith("Milli")
                                    ? `${field.replace(/Milli$/, "")} (Units)`
                                    : field;
                                return (
                                  <div key={field}>
                                    <label className="block text-muted mb-1 font-medium">{friendlyLabel}</label>
                                    <input
                                      type={field.endsWith("Paise") || field.endsWith("Milli") ? "number" : "text"}
                                      step={field.endsWith("Paise") ? "0.01" : field.endsWith("Milli") ? "0.001" : undefined}
                                      min={field.endsWith("Paise") || field.endsWith("Milli") ? "0" : undefined}
                                      value={val}
                                      onChange={(e) =>
                                        setEditFieldValues((prev) => ({ ...prev, [field]: e.target.value }))
                                      }
                                      className="w-full px-2.5 py-1.5 rounded-lg bg-input border border-input-border font-mono"
                                    />
                                  </div>
                                );
                              })}
                            </div>
                            <div className="flex gap-2 justify-end">
                              <button
                                type="button"
                                onClick={() => setEditingItemId(null)}
                                className="px-3 py-1.5 rounded-lg bg-surface-hover"
                              >
                                Cancel
                              </button>
                              <button
                                type="button"
                                disabled={verifyMut.isPending}
                                onClick={() =>
                                  verifyMut.mutate({
                                    batchId: detail.id,
                                    item: it,
                                    markVerified: true,
                                    overrides: editFieldValues,
                                  })
                                }
                                className="px-3.5 py-1.5 rounded-lg bg-brand text-white font-medium"
                              >
                                Verify & Unlock Row
                              </button>
                            </div>
                          </div>
                        )}
                      </div>
                    );
                  })}
                </div>
              </>
            )}
          </div>
        </div>
      ) : (
        /* Audit History Tab */
        <div className="p-6 rounded-2xl bg-surface border border-border space-y-4">
          <div className="flex items-center justify-between">
            <h2 className="font-semibold text-base">Immutable AI & Proposal Audit Trail</h2>
            <span className="text-xs text-muted">Total Events: {auditQuery.data?.total ?? 0}</span>
          </div>
          <div className="space-y-2">
            {(auditQuery.data?.data ?? []).length === 0 ? (
              <div className="py-10 text-center text-sm text-muted">No AI audit events recorded yet.</div>
            ) : (
              auditQuery.data!.data.map((ev) => (
                <div key={ev.id} className="p-3.5 rounded-xl bg-background/60 border border-border text-xs space-y-1">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <span className={`px-2 py-0.5 rounded-full border text-[10px] ${statusBadge(ev.status)}`}>
                        {ev.eventType}
                      </span>
                      {ev.operationType && <span className="font-mono font-semibold">{ev.operationType}</span>}
                      <span className="text-muted">via {ev.agentSource}</span>
                    </div>
                    <span className="text-muted font-mono">{new Date(ev.createdAt).toLocaleString()}</span>
                  </div>
                  <div className="text-foreground">{ev.reason}</div>
                  <div className="text-[11px] text-muted font-mono flex flex-wrap gap-3">
                    {ev.affectedEntityId && <span>Entity: {ev.affectedEntityId}</span>}
                    {ev.approvalId && <span>Approval: {ev.approvalId.slice(0, 10)}…</span>}
                    {ev.proposalSnapshotSha256 && <span>SHA: {ev.proposalSnapshotSha256.slice(0, 12)}</span>}
                    {ev.reversalOfId && (
                      <span className="text-amber-400 flex items-center gap-1">
                        <RotateCcw className="w-3 h-3" /> Reversal of {ev.reversalOfId}
                      </span>
                    )}
                  </div>
                </div>
              ))
            )}
          </div>
          {(auditQuery.data?.totalPages ?? 1) > 1 && (
            <div className="pt-3 border-t border-border flex items-center justify-between text-xs text-muted">
              <span>
                Page {auditPage} of {auditQuery.data?.totalPages ?? 1}
              </span>
              <div className="flex gap-2">
                <button
                  type="button"
                  disabled={auditPage <= 1}
                  onClick={() => setAuditPage((p) => p - 1)}
                  className="p-1.5 rounded-lg border border-border disabled:opacity-40"
                >
                  <ChevronLeft className="w-4 h-4" />
                </button>
                <button
                  type="button"
                  disabled={auditPage >= (auditQuery.data?.totalPages ?? 1)}
                  onClick={() => setAuditPage((p) => p + 1)}
                  className="p-1.5 rounded-lg border border-border disabled:opacity-40"
                >
                  <ChevronRight className="w-4 h-4" />
                </button>
              </div>
            </div>
          )}
        </div>
      )}

      {/* Non-blocking In-App Authorization Confirmation Modal (replaces Win32 window.confirm) */}
      <Modal
        open={Boolean(confirmAction)}
        onClose={() => setConfirmAction(null)}
        title={confirmAction?.kind === "reject_batch" ? "Confirm Batch Rejection" : "Confirm Owner Authorization"}
        maxWidthClass="max-w-md"
      >
        {confirmAction && (
          <div className="space-y-4 text-sm" data-sensitive-confirm="true">
            <p className="text-foreground leading-relaxed">{confirmAction.message}</p>
            {confirmAction.kind === "reject_batch" && (
              <div>
                <label className="block text-xs text-muted mb-1">Optional rejection reason</label>
                <input
                  type="text"
                  value={rejectReason}
                  onChange={(e) => setRejectReason(e.target.value)}
                  className="w-full px-3 py-2 text-xs rounded-xl bg-input border border-input-border text-foreground"
                />
              </div>
            )}
            <div className="flex justify-end gap-2 pt-2">
              <button
                type="button"
                data-autofocus="true"
                onClick={() => setConfirmAction(null)}
                className="px-4 py-2 rounded-xl bg-surface border border-border text-xs font-medium text-foreground hover:bg-surface-hover"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={
                  approveAndApplyMut.isPending ||
                  approveOnlyMut.isPending ||
                  applyMut.isPending ||
                  rejectMut.isPending
                }
                onClick={() => {
                  const act = confirmAction;
                  setConfirmAction(null);
                  if (act.kind === "approve_and_apply") {
                    approveAndApplyMut.mutate({ batchId: act.batchId, itemIds: act.itemIds });
                  } else if (act.kind === "approve_only") {
                    approveOnlyMut.mutate({ batchId: act.batchId, itemIds: act.itemIds });
                  } else if (act.kind === "apply_approved") {
                    applyMut.mutate({ batchId: act.batchId });
                  } else if (act.kind === "reject_batch") {
                    rejectMut.mutate({
                      batchId: act.batchId,
                      reason: rejectReason.trim() || "Rejected by owner",
                    });
                  }
                }}
                className={`px-4 py-2 rounded-xl text-xs font-semibold text-white ${
                  confirmAction.kind === "reject_batch"
                    ? "bg-rose-600 hover:bg-rose-500"
                    : "bg-emerald-600 hover:bg-emerald-500"
                }`}
              >
                {confirmAction.kind === "reject_batch" ? "Confirm Rejection" : "Confirm Authorization"}
              </button>
            </div>
          </div>
        )}
      </Modal>
    </div>
  );
}
