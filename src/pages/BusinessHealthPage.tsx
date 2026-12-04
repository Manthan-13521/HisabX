import { useEffect, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router-dom";
import {
  Activity,
  RefreshCw,
  AlertTriangle,
  Info,
  CheckCircle2,
  ArrowRight,
  Sliders,
} from "lucide-react";
import { ipc, paiseToRupeesInput, rupeesToPaise } from "../lib/ipc";

export function BusinessHealthPage() {
  const qc = useQueryClient();
  const navigate = useNavigate();
  const [showRules, setShowRules] = useState(false);
  const [multX, setMultX] = useState("2.5");
  const [absRupees, setAbsRupees] = useState("50000");
  const [minMarginPct, setMinMarginPct] = useState("0");
  const [dupDays, setDupDays] = useState("3");
  const [scanOnStartup, setScanOnStartup] = useState(true);
  const [msg, setMsg] = useState<string | null>(null);

  const scanQuery = useQuery({
    queryKey: ["business-health-scan"],
    queryFn: () => ipc.runBusinessHealthScan(),
  });
  const rulesQuery = useQuery({
    queryKey: ["business-health-rules"],
    queryFn: () => ipc.getHealthRules(),
  });

  useEffect(() => {
    if (rulesQuery.data) {
      setMultX(String(rulesQuery.data.unusualExpenseMultiplierBps / 10000));
      setAbsRupees(paiseToRupeesInput(rulesQuery.data.unusualExpenseAbsPaise));
      setMinMarginPct(String(rulesQuery.data.lowMarginThresholdBps / 100));
      setDupDays(String(rulesQuery.data.duplicateWindowDays));
      setScanOnStartup(rulesQuery.data.scanOnStartup);
    }
  }, [rulesQuery.data]);

  const rescanMut = useMutation({
    mutationFn: () => ipc.runBusinessHealthScan(),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: ["business-health-scan"] });
      void qc.invalidateQueries({ queryKey: ["quick-health-pulse"] });
      setMsg("Full business health scan completed.");
    },
  });

  const statusMut = useMutation({
    mutationFn: ({ id, status }: { id: string; status: string }) =>
      ipc.updateHealthIssueStatus(id, status),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: ["business-health-scan"] });
      void qc.invalidateQueries({ queryKey: ["quick-health-pulse"] });
    },
  });

  const saveRulesMut = useMutation({
    mutationFn: () =>
      ipc.updateHealthRules({
        unusualExpenseMultiplierBps: Math.max(10000, Math.round((parseFloat(multX) || 2.5) * 10000)),
        unusualExpenseAbsPaise: rupeesToPaise(absRupees),
        lowMarginThresholdBps: Math.round((parseFloat(minMarginPct) || 0) * 100),
        duplicateWindowDays: Math.max(0, parseInt(dupDays, 10) || 3),
        scanOnStartup,
      }),
    onSuccess: () => {
      setShowRules(false);
      void rescanMut.mutate();
    },
  });

  const scan = scanQuery.data;
  const openIssues = (scan?.issues ?? []).filter((i) => i.status === "OPEN");
  const score = scan?.healthScore ?? 100;

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight flex items-center gap-2">
            <Activity className="w-6 h-6 text-brand" />
            Business Health Check
          </h1>
          <p className="text-sm text-muted">
            Offline deterministic audit checking ledger balances, stock conflicts, low-margin sales, duplicates, and backups.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => setShowRules((s) => !s)}
            className="flex items-center gap-2 px-3 py-2 rounded-xl border border-border text-sm hover:bg-surface-hover"
          >
            <Sliders className="w-4 h-4" />
            Detection Rules
          </button>
          <button
            type="button"
            disabled={rescanMut.isPending}
            onClick={() => rescanMut.mutate()}
            className="flex items-center gap-2 px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold hover:bg-brand-hover"
          >
            <RefreshCw className={`w-4 h-4 ${rescanMut.isPending ? "animate-spin" : ""}`} />
            {rescanMut.isPending ? "Scanning..." : "Scan Now"}
          </button>
        </div>
      </div>

      {msg && (
        <div className="p-3 rounded-xl bg-emerald-500/10 border border-emerald-500/30 text-emerald-300 text-sm flex justify-between">
          <span>{msg}</span>
          <button type="button" onClick={() => setMsg(null)} className="text-xs underline">
            Dismiss
          </button>
        </div>
      )}

      {/* Score + Counts */}
      <div className="grid grid-cols-1 sm:grid-cols-4 gap-4">
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Business Health Score</div>
          <div
            className={`text-3xl font-bold mt-1 ${
              score >= 85 ? "text-emerald-400" : score >= 60 ? "text-amber-400" : "text-rose-400"
            }`}
          >
            {score} / 100
          </div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Critical Alerts</div>
          <div className="text-2xl font-bold mt-1 text-rose-400">{scan?.criticalCount ?? 0}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Warnings</div>
          <div className="text-2xl font-bold mt-1 text-amber-400">{scan?.warningCount ?? 0}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Helpful Notices</div>
          <div className="text-2xl font-bold mt-1 text-blue-400">{scan?.infoCount ?? 0}</div>
        </div>
      </div>

      {showRules && (
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            saveRulesMut.mutate();
          }}
          className="p-5 rounded-2xl bg-surface border border-border space-y-4"
        >
          <h2 className="text-sm font-semibold">Alert Threshold Settings</h2>
          <div className="grid grid-cols-1 sm:grid-cols-4 gap-3">
            <div>
              <label className="text-xs text-muted block mb-1">High Expense Multiplier (x avg)</label>
              <input type="number" step="0.1" min="1" value={multX} onChange={(e) => setMultX(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Min Expense Alert Floor (₹)</label>
              <input type="number" step="100" min="0" value={absRupees} onChange={(e) => setAbsRupees(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Min Sale Margin Alert (%)</label>
              <input type="number" step="0.5" value={minMarginPct} onChange={(e) => setMinMarginPct(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
            <div>
              <label className="text-xs text-muted block mb-1">Duplicate Check Window (days)</label>
              <input type="number" min="0" max="30" value={dupDays} onChange={(e) => setDupDays(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
          </div>
          <div className="flex items-center justify-between">
            <label className="flex items-center gap-2 text-xs">
              <input type="checkbox" checked={scanOnStartup} onChange={(e) => setScanOnStartup(e.target.checked)} />
              <span>Run background checks automatically when opening AquaSync</span>
            </label>
            <button type="submit" disabled={saveRulesMut.isPending} className="px-4 py-2 rounded-xl bg-brand text-white text-xs font-semibold">
              Save Rules & Re-Scan
            </button>
          </div>
        </form>
      )}

      {/* Issues List */}
      {openIssues.length === 0 ? (
        <div className="p-8 rounded-2xl bg-surface border border-border text-center space-y-2">
          <CheckCircle2 className="w-8 h-8 text-emerald-400 mx-auto" />
          <div className="text-base font-semibold">Everything looks clean and reconciled!</div>
          <p className="text-xs text-muted">
            Zero ledger mismatches, balanced double-entry books, and no critical stock or operational alerts.
          </p>
        </div>
      ) : (
        <div className="space-y-3">
          {openIssues.map((iss) => {
            const sevStyles =
              iss.severity === "CRITICAL"
                ? "border-rose-500/40 bg-rose-500/5"
                : iss.severity === "WARNING"
                ? "border-amber-500/35 bg-amber-500/5"
                : "border-blue-500/30 bg-blue-500/5";
            return (
              <div key={iss.id} className={`p-4 rounded-2xl border ${sevStyles} space-y-2`}>
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="flex items-center gap-2">
                    {iss.severity === "INFO" ? (
                      <Info className="w-4 h-4 text-blue-400 shrink-0" />
                    ) : (
                      <AlertTriangle
                        className={`w-4 h-4 shrink-0 ${
                          iss.severity === "CRITICAL" ? "text-rose-400" : "text-amber-400"
                        }`}
                      />
                    )}
                    <span className="font-semibold text-sm">{iss.title}</span>
                    <span className="text-[10px] px-2 py-0.5 rounded-full border border-border uppercase font-semibold">
                      {iss.severity}
                    </span>
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => navigate(iss.navRoute || "/dashboard")}
                      className="inline-flex items-center gap-1 text-xs px-2.5 py-1 rounded-lg bg-brand/15 text-brand font-semibold"
                    >
                      Open
                      <ArrowRight className="w-3 h-3" />
                    </button>
                    <button
                      type="button"
                      disabled={statusMut.isPending}
                      onClick={() => statusMut.mutate({ id: iss.id, status: "ACKNOWLEDGED" })}
                      className="text-xs px-2.5 py-1 rounded-lg border border-border hover:bg-surface-hover disabled:opacity-50"
                    >
                      Acknowledge
                    </button>
                  </div>
                </div>
                <div className="grid grid-cols-1 md:grid-cols-3 gap-3 text-xs pt-1">
                  <div>
                    <div className="text-muted font-semibold">What Happened</div>
                    <p className="mt-0.5">{iss.whatHappened}</p>
                  </div>
                  <div>
                    <div className="text-muted font-semibold">Why It Matters</div>
                    <p className="mt-0.5">{iss.whyItMatters}</p>
                  </div>
                  <div>
                    <div className="text-muted font-semibold">How to Resolve</div>
                    <p className="mt-0.5">{iss.howToResolve}</p>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
