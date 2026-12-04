import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  BookOpen,
  Scale,
  TrendingUp,
  FileSpreadsheet,
  Plus,
  CheckCircle2,
  AlertTriangle,
  Wallet,
} from "lucide-react";
import {
  formatRupees,
  generateIdempotencyKey,
  ipc,
  rupeesToPaise,
  todayIST,
} from "../lib/ipc";
import { Modal } from "../components/Modal";
import { ExportActionButtons } from "../components/ExportActionButtons";

type AccTab = "pnl" | "bs" | "tb" | "daybook" | "gl" | "coa" | "cashflow";

export function AccountsPage() {
  const qc = useQueryClient();
  const [tab, setTab] = useState<AccTab>("pnl");
  const [startDate, setStartDate] = useState("");
  const [endDate, setEndDate] = useState(todayIST());
  const [selectedAccountId, setSelectedAccountId] = useState("acc_cash");
  const [banner, setBanner] = useState<{ kind: "ok" | "err"; msg: string } | null>(null);

  // Manual Journal Voucher Modal
  const [voucherOpen, setVoucherOpen] = useState(false);
  const [vDate, setVDate] = useState(todayIST());
  const [vNarration, setVNarration] = useState("");
  const [vDrAccount, setVDrAccount] = useState("acc_cash");
  const [vCrAccount, setVCrAccount] = useState("acc_owner_capital");
  const [vAmountRupees, setVAmountRupees] = useState("");
  const [vIdemKey, setVIdemKey] = useState(() => generateIdempotencyKey());

  // New Custom Account Modal
  const [accOpen, setAccOpen] = useState(false);
  const [accCode, setAccCode] = useState("");
  const [accName, setAccName] = useState("");
  const [accType, setAccType] = useState("EXPENSE");

  const coaQuery = useQuery({
    queryKey: ["accounts-coa"],
    queryFn: () => ipc.listAccounts(),
  });
  const pnlQuery = useQuery({
    queryKey: ["accounts-pnl", startDate, endDate],
    queryFn: () => ipc.getProfitAndLoss(startDate || undefined, endDate || undefined),
    enabled: tab === "pnl",
  });
  const bsQuery = useQuery({
    queryKey: ["accounts-bs", endDate],
    queryFn: () => ipc.getBalanceSheet(endDate || undefined),
    enabled: tab === "bs",
  });
  const tbQuery = useQuery({
    queryKey: ["accounts-tb", endDate],
    queryFn: () => ipc.getTrialBalance(endDate || undefined),
    enabled: tab === "tb",
  });
  const dbQuery = useQuery({
    queryKey: ["accounts-daybook", startDate, endDate],
    queryFn: () =>
      ipc.getDayBook({
        startDate: startDate || undefined,
        endDate: endDate || undefined,
        page: 1,
        limit: 50,
      }),
    enabled: tab === "daybook",
  });
  const glQuery = useQuery({
    queryKey: ["accounts-gl", selectedAccountId, startDate, endDate],
    queryFn: () =>
      ipc.getGeneralLedger(selectedAccountId, startDate || undefined, endDate || undefined),
    enabled: tab === "gl" && Boolean(selectedAccountId),
  });
  const cfQuery = useQuery({
    queryKey: ["accounts-cf", startDate, endDate],
    queryFn: () => ipc.getCashFlowStatement(startDate || undefined, endDate || undefined),
    enabled: tab === "cashflow",
  });

  const invalidateAll = () => {
    void qc.invalidateQueries({ queryKey: ["accounts-coa"] });
    void qc.invalidateQueries({ queryKey: ["accounts-pnl"] });
    void qc.invalidateQueries({ queryKey: ["accounts-bs"] });
    void qc.invalidateQueries({ queryKey: ["accounts-tb"] });
    void qc.invalidateQueries({ queryKey: ["accounts-daybook"] });
    void qc.invalidateQueries({ queryKey: ["accounts-gl"] });
    void qc.invalidateQueries({ queryKey: ["accounts-cf"] });
  };

  const voucherMut = useMutation({
    mutationFn: () => {
      const amt = rupeesToPaise(vAmountRupees);
      return ipc.postManualJournal({
        entryDate: vDate,
        narration: vNarration.trim(),
        lines: [
          { accountId: vDrAccount, debitPaise: amt, creditPaise: 0 },
          { accountId: vCrAccount, debitPaise: 0, creditPaise: amt },
        ],
        idempotencyKey: vIdemKey,
      });
    },
    onSuccess: () => {
      setVoucherOpen(false);
      setVNarration("");
      setVAmountRupees("");
      setVIdemKey(generateIdempotencyKey());
      setBanner({ kind: "ok", msg: "Balanced journal entry posted to General Ledger." });
      invalidateAll();
    },
    onError: (err) => setBanner({ kind: "err", msg: String(err) }),
  });

  const accMut = useMutation({
    mutationFn: () =>
      ipc.createAccount({
        code: accCode.trim(),
        name: accName.trim(),
        accountType: accType,
        subType: "CUSTOM",
      }),
    onSuccess: (acc) => {
      setAccOpen(false);
      setAccCode("");
      setAccName("");
      setBanner({ kind: "ok", msg: `Account "${acc.code} — ${acc.name}" added to Chart of Accounts.` });
      invalidateAll();
    },
    onError: (err) => setBanner({ kind: "err", msg: String(err) }),
  });

  const warningBanner = pnlQuery.data?.completenessWarning ?? bsQuery.data?.completenessWarning;

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight flex items-center gap-2">
            <BookOpen className="w-6 h-6 text-brand" />
            Accounts & Financial Books
          </h1>
          <p className="text-sm text-muted">
            Automatic double-entry Profit & Loss, Balance Sheet, Trial Balance, Day Book, and Cash Flow.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <ExportActionButtons
            onExport={(kind) => {
              const input = {
                reportKind: tab,
                startDate: startDate || undefined,
                endDate: endDate || undefined,
                accountId: selectedAccountId || undefined,
              };
              return kind === "xlsx"
                ? ipc.exportAccountingXlsx(input)
                : ipc.exportAccountingPdf(input);
            }}
            onError={(msg) => setBanner({ kind: "err", msg })}
          />
          <button
            type="button"
            onClick={() => setAccOpen(true)}
            className="flex items-center gap-2 px-3 py-2 rounded-xl border border-border text-sm hover:bg-surface-hover"
          >
            <Plus className="w-4 h-4" />
            New Account
          </button>
          <button
            type="button"
            onClick={() => setVoucherOpen(true)}
            className="flex items-center gap-2 px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold hover:bg-brand-hover"
          >
            <Plus className="w-4 h-4" />
            Manual Entry
          </button>
        </div>
      </div>

      {banner && (
        <div
          className={`p-3.5 rounded-xl border text-sm flex items-center justify-between ${
            banner.kind === "ok"
              ? "bg-emerald-500/10 border-emerald-500/30 text-emerald-300"
              : "bg-rose-500/10 border-rose-500/30 text-rose-300"
          }`}
        >
          <span>{banner.msg}</span>
          <button type="button" onClick={() => setBanner(null)} className="text-xs underline ml-4">
            Dismiss
          </button>
        </div>
      )}

      {warningBanner && (
        <div className="p-3.5 rounded-xl bg-amber-500/10 border border-amber-500/30 text-amber-300 text-xs flex items-center gap-2">
          <AlertTriangle className="w-4 h-4 shrink-0" />
          <span>{warningBanner}</span>
        </div>
      )}

      {/* Date Range & Tabs */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border pb-3">
        <div className="flex flex-wrap gap-1.5">
          {[
            { id: "pnl", label: "Profit & Loss", icon: TrendingUp },
            { id: "bs", label: "Balance Sheet", icon: Scale },
            { id: "tb", label: "Trial Balance", icon: CheckCircle2 },
            { id: "daybook", label: "Day Book", icon: FileSpreadsheet },
            { id: "gl", label: "Account Ledger", icon: BookOpen },
            { id: "cashflow", label: "Cash Flow", icon: Wallet },
            { id: "coa", label: "Chart of Accounts", icon: BookOpen },
          ].map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id as AccTab)}
              className={`flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs font-medium ${
                tab === id ? "bg-brand text-white" : "text-muted hover:text-foreground hover:bg-surface-hover"
              }`}
            >
              <Icon className="w-3.5 h-3.5" />
              {label}
            </button>
          ))}
        </div>

        <div className="flex items-center gap-2 text-xs">
          {["pnl", "daybook", "gl", "cashflow"].includes(tab) && (
            <>
              <span className="text-muted">From</span>
              <input
                type="date"
                value={startDate}
                onChange={(e) => setStartDate(e.target.value)}
                className="px-2.5 py-1.5 rounded-lg bg-input border border-input-border text-xs"
              />
            </>
          )}
          {tab !== "coa" && (
            <>
              <span className="text-muted">{["bs", "tb"].includes(tab) ? "As of" : "To"}</span>
              <input
                type="date"
                value={endDate}
                onChange={(e) => setEndDate(e.target.value)}
                className="px-2.5 py-1.5 rounded-lg bg-input border border-input-border text-xs"
              />
            </>
          )}
        </div>
      </div>

      {/* Profit & Loss */}
      {tab === "pnl" && pnlQuery.data && (
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-6">
          <div className="p-5 rounded-2xl bg-surface border border-border space-y-3">
            <h2 className="font-semibold text-base text-emerald-400">Income & Gross Profit</h2>
            <div className="space-y-2 text-sm">
              <div className="flex justify-between"><span>Sales Revenue</span><span className="font-mono">{formatRupees(pnlQuery.data.salesRevenuePaise)}</span></div>
              <div className="flex justify-between text-rose-400"><span>Less: Sales Returns</span><span className="font-mono">-{formatRupees(pnlQuery.data.salesReturnsPaise)}</span></div>
              <div className="flex justify-between font-semibold border-t border-border pt-2"><span>Net Revenue</span><span className="font-mono">{formatRupees(pnlQuery.data.netRevenuePaise)}</span></div>
              <div className="flex justify-between text-amber-300"><span>Less: Cost of Sold Goods (COGS)</span><span className="font-mono">-{formatRupees(pnlQuery.data.cogsPaise)}</span></div>
              <div className="flex justify-between font-bold text-base border-t border-border pt-2">
                <span>Gross Profit</span>
                <span className="font-mono text-emerald-400">{formatRupees(pnlQuery.data.grossProfitPaise)}</span>
              </div>
              {pnlQuery.data.otherIncomePaise > 0 && (
                <div className="flex justify-between text-xs text-muted pt-1"><span>Other Income (Freight Recovered)</span><span className="font-mono">{formatRupees(pnlQuery.data.otherIncomePaise)}</span></div>
              )}
            </div>
          </div>

          <div className="p-5 rounded-2xl bg-surface border border-border space-y-3">
            <h2 className="font-semibold text-base text-rose-400">Operating Expenses & Net Profit</h2>
            <div className="space-y-2 text-sm">
              {(pnlQuery.data.operatingExpenses ?? []).length === 0 ? (
                <div className="text-muted text-xs py-2">No operating expenses recorded in this period.</div>
              ) : (
                (pnlQuery.data.operatingExpenses ?? []).map((ex) => (
                  <div key={ex.accountId} className="flex justify-between">
                    <span>{ex.name}</span>
                    <span className="font-mono">{formatRupees(ex.amountPaise)}</span>
                  </div>
                ))
              )}
              <div className="flex justify-between font-semibold border-t border-border pt-2">
                <span>Total Operating Expenses</span>
                <span className="font-mono">{formatRupees(pnlQuery.data.totalOperatingExpensesPaise)}</span>
              </div>
              <div className="flex justify-between font-bold text-lg border-t border-border pt-3">
                <span>Net Profit</span>
                <span className={`font-mono ${pnlQuery.data.netProfitPaise >= 0 ? "text-emerald-400" : "text-rose-400"}`}>
                  {formatRupees(pnlQuery.data.netProfitPaise)}
                </span>
              </div>
            </div>
          </div>
        </div>
      )}

      {/* Balance Sheet */}
      {tab === "bs" && bsQuery.data && (
        <div className="space-y-4">
          <div className="flex items-center justify-between p-3.5 rounded-xl bg-surface border border-border text-sm">
            <span>Accounting Equation Check (Assets = Liabilities + Equity + Net Profit)</span>
            <span className={`font-semibold ${bsQuery.data.isBalanced ? "text-emerald-400" : "text-rose-400"}`}>
              {bsQuery.data.isBalanced ? "Balanced ✓" : `Difference: ${formatRupees(bsQuery.data.differencePaise)}`}
            </span>
          </div>
          <div className="grid grid-cols-1 lg:grid-cols-2 gap-6">
            <div className="p-5 rounded-2xl bg-surface border border-border space-y-3">
              <h2 className="font-semibold text-base">Assets (What the business owns & receives)</h2>
              <div className="space-y-2 text-sm">
                {bsQuery.data.assets.map((r) => (
                  <div key={r.accountId} className="flex justify-between">
                    <span>{r.name}</span>
                    <span className="font-mono">{formatRupees(r.amountPaise)}</span>
                  </div>
                ))}
                <div className="flex justify-between font-bold text-base border-t border-border pt-2">
                  <span>Total Assets</span>
                  <span className="font-mono text-brand">{formatRupees(bsQuery.data.totalAssetsPaise)}</span>
                </div>
              </div>
            </div>

            <div className="p-5 rounded-2xl bg-surface border border-border space-y-3">
              <h2 className="font-semibold text-base">Liabilities & Equity (What is owed + Owner share)</h2>
              <div className="space-y-2 text-sm">
                {bsQuery.data.liabilities.map((r) => (
                  <div key={r.accountId} className="flex justify-between">
                    <span>{r.name}</span>
                    <span className="font-mono">{formatRupees(r.amountPaise)}</span>
                  </div>
                ))}
                <div className="flex justify-between font-semibold border-t border-border pt-2">
                  <span>Total Liabilities</span>
                  <span className="font-mono">{formatRupees(bsQuery.data.totalLiabilitiesPaise)}</span>
                </div>
                {bsQuery.data.equity.map((r) => (
                  <div key={r.accountId} className="flex justify-between">
                    <span>{r.name}</span>
                    <span className="font-mono">{formatRupees(r.amountPaise)}</span>
                  </div>
                ))}
                <div className="flex justify-between">
                  <span>Current Period Net Profit</span>
                  <span className="font-mono">{formatRupees(bsQuery.data.currentNetProfitPaise)}</span>
                </div>
                <div className="flex justify-between font-bold text-base border-t border-border pt-2">
                  <span>Total Liabilities + Equity</span>
                  <span className="font-mono text-brand">
                    {formatRupees(bsQuery.data.totalLiabilitiesPaise + bsQuery.data.totalEquityAndProfitPaise)}
                  </span>
                </div>
              </div>
            </div>
          </div>
        </div>
      )}

      {/* Trial Balance */}
      {tab === "tb" && tbQuery.data && (
        <div className="rounded-2xl bg-surface border border-border overflow-hidden">
          <div className="p-4 border-b border-border flex items-center justify-between text-sm">
            <span className="font-semibold">Trial Balance as of {tbQuery.data.asOfDate}</span>
            <span className={`font-semibold ${tbQuery.data.isBalanced ? "text-emerald-400" : "text-rose-400"}`}>
              {tbQuery.data.isBalanced ? "Debits = Credits ✓" : "Out of Balance!"}
            </span>
          </div>
          <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead className="text-xs text-muted bg-background/50 border-b border-border">
                <tr>
                  <th className="p-3 text-left">Code</th>
                  <th className="p-3 text-left">Account Name</th>
                  <th className="p-3 text-left">Type</th>
                  <th className="p-3 text-right">Debit</th>
                  <th className="p-3 text-right">Credit</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border/50">
                {tbQuery.data.rows.map((r) => (
                  <tr key={r.accountId}>
                    <td className="p-3 font-mono text-xs">{r.code}</td>
                    <td className="p-3 font-medium">{r.name}</td>
                    <td className="p-3 text-xs text-muted">{r.accountType}</td>
                    <td className="p-3 text-right font-mono">{r.debitPaise > 0 ? formatRupees(r.debitPaise) : "—"}</td>
                    <td className="p-3 text-right font-mono">{r.creditPaise > 0 ? formatRupees(r.creditPaise) : "—"}</td>
                  </tr>
                ))}
              </tbody>
              <tfoot className="font-bold border-t border-border bg-background/40">
                <tr>
                  <td colSpan={3} className="p-3">Total</td>
                  <td className="p-3 text-right font-mono">{formatRupees(tbQuery.data.totalDebitsPaise)}</td>
                  <td className="p-3 text-right font-mono">{formatRupees(tbQuery.data.totalCreditsPaise)}</td>
                </tr>
              </tfoot>
            </table>
          </div>
        </div>
      )}

      {/* Day Book */}
      {tab === "daybook" && dbQuery.data && (
        <div className="space-y-3">
          {(dbQuery.data.data ?? []).length === 0 ? (
            <div className="p-8 rounded-2xl bg-surface border border-border text-center text-sm text-muted">
              No journal entries recorded in this range.
            </div>
          ) : (
            (dbQuery.data.data ?? []).map((je) => (
              <div key={je.id} className={`p-4 rounded-2xl bg-surface border border-border space-y-2 ${je.isReversed ? "opacity-55" : ""}`}>
                <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                  <div className="flex items-center gap-2">
                    <span className="font-mono px-2 py-0.5 rounded bg-background border border-border">#{je.entryNo}</span>
                    <span className="font-semibold">{je.entryDate}</span>
                    <span className="px-2 py-0.5 rounded bg-brand/10 text-brand font-semibold">{je.sourceType}</span>
                    <span className="text-foreground">{je.narration}</span>
                  </div>
                  <span className="font-mono font-semibold">{formatRupees(je.totalPaise)}</span>
                </div>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-1.5 text-xs pt-1 border-t border-border/50">
                  {je.lines.map((ln) => (
                    <div key={ln.id} className="flex justify-between px-2 py-1 rounded bg-background/50">
                      <span>{ln.accountName}{ln.partyName ? ` (${ln.partyName})` : ""}</span>
                      <span className="font-mono">
                        {ln.debitPaise > 0 ? `Dr ${formatRupees(ln.debitPaise)}` : `Cr ${formatRupees(ln.creditPaise)}`}
                      </span>
                    </div>
                  ))}
                </div>
              </div>
            ))
          )}
        </div>
      )}

      {/* General Ledger */}
      {tab === "gl" && (
        <div className="space-y-4">
          <div className="flex items-center gap-3">
            <label className="text-xs text-muted">Select Account:</label>
            <select
              value={selectedAccountId}
              onChange={(e) => setSelectedAccountId(e.target.value)}
              className="px-3 py-2 rounded-xl bg-input border border-input-border text-sm min-w-[260px]"
            >
              {(coaQuery.data ?? []).map((a) => (
                <option key={a.id} value={a.id}>
                  {a.code} — {a.name} ({a.accountType})
                </option>
              ))}
            </select>
          </div>
          {glQuery.data && (
            <div className="rounded-2xl bg-surface border border-border overflow-hidden">
              <div className="p-4 border-b border-border flex justify-between text-xs">
                <span>Opening Balance: <b className="font-mono">{formatRupees(glQuery.data.openingBalancePaise)}</b></span>
                <span>Closing Balance: <b className="font-mono text-brand">{formatRupees(glQuery.data.closingBalancePaise)}</b></span>
              </div>
              <table className="w-full text-sm">
                <thead className="text-xs text-muted bg-background/50 border-b border-border">
                  <tr>
                    <th className="p-3 text-left">Date</th>
                    <th className="p-3 text-left">Particulars</th>
                    <th className="p-3 text-right">Debit</th>
                    <th className="p-3 text-right">Credit</th>
                    <th className="p-3 text-right">Running Balance</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border/50">
                  {glQuery.data.lines.map((l, i) => (
                    <tr key={`${l.entryId}_${i}`}>
                      <td className="p-3 text-xs">{l.entryDate}</td>
                      <td className="p-3">{l.narration}</td>
                      <td className="p-3 text-right font-mono">{l.debitPaise > 0 ? formatRupees(l.debitPaise) : "—"}</td>
                      <td className="p-3 text-right font-mono">{l.creditPaise > 0 ? formatRupees(l.creditPaise) : "—"}</td>
                      <td className="p-3 text-right font-mono">{formatRupees(l.runningBalancePaise)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}

      {/* Cash Flow */}
      {tab === "cashflow" && cfQuery.data && (
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
          <div className="p-4 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Money Inflows (+)</div>
            <div className="text-xl font-bold font-mono mt-1 text-emerald-400">{formatRupees(cfQuery.data.cashInflowsPaise)}</div>
          </div>
          <div className="p-4 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Money Outflows (-)</div>
            <div className="text-xl font-bold font-mono mt-1 text-rose-400">{formatRupees(cfQuery.data.cashOutflowsPaise)}</div>
          </div>
          <div className="p-4 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Net Cash Flow</div>
            <div className={`text-xl font-bold font-mono mt-1 ${cfQuery.data.netCashFlowPaise >= 0 ? "text-emerald-400" : "text-rose-400"}`}>
              {formatRupees(cfQuery.data.netCashFlowPaise)}
            </div>
          </div>
          <div className="p-4 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Total Cash + Bank</div>
            <div className="text-xl font-bold font-mono mt-1 text-brand">{formatRupees(cfQuery.data.totalCashAndBankPaise)}</div>
            <div className="text-[11px] text-muted mt-0.5">
              Cash: {formatRupees(cfQuery.data.cashInHandPaise)} · Bank: {formatRupees(cfQuery.data.bankAndUpiPaise)}
            </div>
          </div>
        </div>
      )}

      {/* Chart of Accounts */}
      {tab === "coa" && (
        <div className="rounded-2xl bg-surface border border-border overflow-hidden">
          <table className="w-full text-sm">
            <thead className="text-xs text-muted bg-background/50 border-b border-border">
              <tr>
                <th className="p-3 text-left">Code</th>
                <th className="p-3 text-left">Account Name</th>
                <th className="p-3 text-left">Category</th>
                <th className="p-3 text-right">Net Balance</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border/50">
              {(coaQuery.data ?? []).map((a) => (
                <tr key={a.id}>
                  <td className="p-3 font-mono text-xs">{a.code}</td>
                  <td className="p-3 font-medium">{a.name}</td>
                  <td className="p-3 text-xs text-muted">{a.accountType}</td>
                  <td className="p-3 text-right font-mono">{formatRupees(a.balancePaise)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {/* Manual Journal Entry Modal */}
      <Modal open={voucherOpen} onClose={() => setVoucherOpen(false)} title="Manual Double-Entry Voucher" maxWidthClass="max-w-lg">
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            voucherMut.mutate();
          }}
          className="space-y-4"
        >
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="text-xs text-muted block mb-1">Date</label>
              <input type="date" value={vDate} onChange={(e) => setVDate(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Amount (₹)</label>
              <input type="number" step="0.01" min="0.01" required value={vAmountRupees} onChange={(e) => setVAmountRupees(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
          </div>
          <div>
            <label className="text-xs text-muted block mb-1">Debit Account (To / Receiving)</label>
            <select value={vDrAccount} onChange={(e) => setVDrAccount(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm">
              {(coaQuery.data ?? []).map((a) => (
                <option key={a.id} value={a.id}>{a.code} — {a.name}</option>
              ))}
            </select>
          </div>
          <div>
            <label className="text-xs text-muted block mb-1">Credit Account (From / Source)</label>
            <select value={vCrAccount} onChange={(e) => setVCrAccount(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm">
              {(coaQuery.data ?? []).map((a) => (
                <option key={a.id} value={a.id}>{a.code} — {a.name}</option>
              ))}
            </select>
          </div>
          <div>
            <label className="text-xs text-muted block mb-1">Description / Narration</label>
            <input required value={vNarration} onChange={(e) => setVNarration(e.target.value)} placeholder="e.g. Owner capital deposited to bank" className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => setVoucherOpen(false)} className="px-4 py-2 rounded-xl border border-border text-sm">Cancel</button>
            <button type="submit" disabled={voucherMut.isPending} className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold">
              {voucherMut.isPending ? "Posting..." : "Post Balanced Entry"}
            </button>
          </div>
        </form>
      </Modal>

      {/* Create Custom Account Modal */}
      <Modal open={accOpen} onClose={() => setAccOpen(false)} title="Add Account to Chart of Accounts" maxWidthClass="max-w-md">
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            accMut.mutate();
          }}
          className="space-y-4"
        >
          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="text-xs text-muted block mb-1">Code</label>
              <input required value={accCode} onChange={(e) => setAccCode(e.target.value)} placeholder="5400" className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
            <div className="col-span-2">
              <label className="text-xs text-muted block mb-1">Type</label>
              <select value={accType} onChange={(e) => setAccType(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm">
                <option value="ASSET">Asset</option>
                <option value="LIABILITY">Liability</option>
                <option value="EQUITY">Equity</option>
                <option value="INCOME">Income</option>
                <option value="EXPENSE">Expense</option>
              </select>
            </div>
          </div>
          <div>
            <label className="text-xs text-muted block mb-1">Account Name</label>
            <input required value={accName} onChange={(e) => setAccName(e.target.value)} placeholder="e.g. Packaging Materials Expense" className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => setAccOpen(false)} className="px-4 py-2 rounded-xl border border-border text-sm">Cancel</button>
            <button type="submit" disabled={accMut.isPending} className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold">
              {accMut.isPending ? "Saving..." : "Create Account"}
            </button>
          </div>
        </form>
      </Modal>
    </div>
  );
}
