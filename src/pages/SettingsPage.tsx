import { useEffect, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Settings, ShieldCheck, Database, HardDrive, Lock, CheckCircle2, AlertTriangle, FileJson, Keyboard, Bot } from "lucide-react";
import toast from "react-hot-toast";
import { Modal } from "../components/Modal";
import { useAuth } from "../lib/auth";
import { downloadExportResult, ipc, parseIpcError } from "../lib/ipc";
import { eventToChord, useShortcuts } from "../lib/shortcuts";

export function SettingsPage() {
  const { profile, theme, applyTheme, refreshProfile, refreshStatus } = useAuth();
  const { bindings, refreshBindings } = useShortcuts();
  const qc = useQueryClient();
  const [capturingActionId, setCapturingActionId] = useState<string | null>(null);

  const [name, setName] = useState("");
  const [phone, setPhone] = useState("");
  const [address, setAddress] = useState("");
  const [gstNumber, setGstNumber] = useState("");
  const [invoiceDescription, setInvoiceDescription] = useState("");
  const [cgstPct, setCgstPct] = useState("9");
  const [sgstPct, setSgstPct] = useState("9");
  const [igstPct, setIgstPct] = useState("0");
  const [bankName, setBankName] = useState("");
  const [bankBranch, setBankBranch] = useState("");
  const [bankAccount, setBankAccount] = useState("");
  const [bankIfsc, setBankIfsc] = useState("");
  const [autoBackup, setAutoBackup] = useState(true);
  const [backupDir, setBackupDir] = useState("");
  const [retentionDays, setRetentionDays] = useState("30");
  const [valuationMethod, setValuationMethod] = useState<"WEIGHTED_AVG" | "FIFO">("WEIGHTED_AVG");
  const [gstRegType, setGstRegType] = useState<
    "PENDING_CONFIRMATION" | "REGULAR_ITC" | "COMPOSITION" | "UNREGISTERED"
  >("PENDING_CONFIRMATION");
  const [gstPriceMode, setGstPriceMode] = useState<"PENDING_CONFIRMATION" | "EXCLUSIVE" | "INCLUSIVE">(
    "PENDING_CONFIRMATION",
  );
  const [fyStartMonth, setFyStartMonth] = useState("4");
  const [invoicePrefix, setInvoicePrefix] = useState("INV-");
  const [allowNegativeStock, setAllowNegativeStock] = useState(false);

  const [confirmRestore, setConfirmRestore] = useState<{ backupId: string; path: string } | null>(null);
  const [confirmRevokeAgents, setConfirmRevokeAgents] = useState(false);

  const [curPw, setCurPw] = useState("");
  const [newPw, setNewPw] = useState("");
  const [confirmPw, setConfirmPw] = useState("");

  useEffect(() => {
    if (!profile) return;
    setName(profile.name);
    setPhone(profile.phone);
    setAddress(profile.address);
    setGstNumber(profile.gstNumber);
    setInvoiceDescription(profile.invoiceDescription);
    setCgstPct((profile.cgstBps / 100).toString());
    setSgstPct((profile.sgstBps / 100).toString());
    setIgstPct((profile.igstBps / 100).toString());
    setBankName(profile.bankName);
    setBankBranch(profile.bankBranch);
    setBankAccount(profile.bankAccount);
    setBankIfsc(profile.bankIfsc);
    setAutoBackup(profile.autoBackupEnabled);
    setBackupDir(profile.backupDir);
    setRetentionDays(String(profile.backupRetentionDays));
    if (profile.inventoryValuationMethod) setValuationMethod(profile.inventoryValuationMethod);
    if (profile.gstRegistrationType) setGstRegType(profile.gstRegistrationType);
    if (profile.gstPriceMode) setGstPriceMode(profile.gstPriceMode);
    if (profile.financialYearStartMonth) setFyStartMonth(String(profile.financialYearStartMonth));
    if (profile.invoicePrefix) setInvoicePrefix(profile.invoicePrefix);
    setAllowNegativeStock(Boolean(profile.allowNegativeStock));
  }, [profile]);

  const backupsQuery = useQuery({
    queryKey: ["backups-list", backupDir],
    queryFn: () => ipc.listBackups(backupDir || undefined),
  });

  const diagQuery = useQuery({
    queryKey: ["diagnostics"],
    queryFn: () => ipc.getDiagnostics(),
  });

  const dbInfoQuery = useQuery({
    queryKey: ["db-instance-info"],
    queryFn: async () => {
      try {
        return await ipc.getDbInstanceInfo();
      } catch {
        return null;
      }
    },
  });

  const agentSessionsQuery = useQuery({
    queryKey: ["agent-sessions"],
    queryFn: async () => {
      try {
        return await ipc.listAgentSessions();
      } catch {
        return [];
      }
    },
  });

  const revokeAgentsMut = useMutation({
    mutationFn: () => ipc.revokeAllAgentSessions(),
    onSuccess: (count) => {
      toast.success(`Revoked ${count} active agent session(s)`);
      void qc.invalidateQueries({ queryKey: ["agent-sessions"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const saveShortcutMut = useMutation({
    mutationFn: ({ actionId, keys }: { actionId: string; keys: string }) =>
      ipc.saveShortcuts([{ actionId, keys }]),
    onSuccess: async () => {
      toast.success("Shortcut updated");
      setCapturingActionId(null);
      await refreshBindings();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const resetShortcutsMut = useMutation({
    mutationFn: () => ipc.resetShortcuts(),
    onSuccess: async () => {
      toast.success("Shortcuts reset to defaults");
      setCapturingActionId(null);
      await refreshBindings();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const saveProfileMut = useMutation({
    mutationFn: () =>
      ipc.updateBusinessProfile({
        name,
        phone,
        address,
        gstNumber,
        invoiceDescription,
        cgstBps: Math.round((parseFloat(cgstPct) || 0) * 100),
        sgstBps: Math.round((parseFloat(sgstPct) || 0) * 100),
        igstBps: Math.round((parseFloat(igstPct) || 0) * 100),
        bankName,
        bankBranch,
        bankAccount,
        bankIfsc,
        autoBackupEnabled: autoBackup,
        backupDir,
        backupRetentionDays: parseInt(retentionDays, 10) || 30,
        inventoryValuationMethod: valuationMethod,
        gstRegistrationType: gstRegType,
        gstPriceMode,
        financialYearStartMonth: parseInt(fyStartMonth, 10) || 4,
        invoicePrefix: invoicePrefix.trim() || "INV-",
        allowNegativeStock,
      }),
    onSuccess: async () => {
      toast.success("Business settings saved");
      await refreshProfile();
      void qc.invalidateQueries({ queryKey: ["backups-list"] });
      void qc.invalidateQueries({ queryKey: ["inventory"] });
      void qc.invalidateQueries({ queryKey: ["advanced-analytics"] });
      void qc.invalidateQueries({ queryKey: ["product-cost-analysis"] });
      void qc.invalidateQueries({ queryKey: ["purchase-plan"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const changePwMut = useMutation({
    mutationFn: () => {
      if (newPw !== confirmPw) throw new Error("New passwords do not match");
      return ipc.changePassword(curPw, newPw);
    },
    onSuccess: async () => {
      toast.success("Password updated");
      setCurPw("");
      setNewPw("");
      setConfirmPw("");
      await refreshStatus();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const createBackupMut = useMutation({
    mutationFn: () => ipc.createBackup(backupDir || undefined, "manual"),
    onSuccess: (entry) => {
      toast.success(`Backup created: ${entry.backupId}`);
      void qc.invalidateQueries({ queryKey: ["backups-list"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const restoreMut = useMutation({
    mutationFn: (path: string) => ipc.restoreBackup(path),
    onSuccess: async () => {
      toast.success("Backup verified & restored cleanly!");
      await refreshProfile();
      void qc.invalidateQueries();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const handleExportJson = async () => {
    try {
      const res = await ipc.exportFullJson();
      downloadExportResult(res);
      toast.success(`Exported ${res.filename}`);
    } catch (e) {
      toast.error(parseIpcError(e));
    }
  };

  const diag = diagQuery.data;

  return (
    <div className="space-y-6 max-w-6xl mx-auto">
      <div>
        <h1 className="text-2xl font-bold flex items-center gap-2">
          <Settings className="w-6 h-6 text-brand" /> Enterprise Settings, Security & Backups
        </h1>
        <p className="text-sm text-muted">Configure business identity, GST defaults, password, backups & integrity diagnostics</p>
      </div>

      {/* Business Profile */}
      <form
        onSubmit={(e: FormEvent) => { e.preventDefault(); saveProfileMut.mutate(); }}
        className="p-6 rounded-2xl bg-surface border border-border space-y-4"
      >
        <div className="flex items-center justify-between">
          <h2 className="font-semibold text-base">Enterprise Overview & Tax Defaults</h2>
          <span className="text-xs text-muted font-mono">Slug: {profile?.slug}</span>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div>
            <label className="block text-xs text-muted mb-1">Business Name *</label>
            <input required value={name} onChange={(e) => setName(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Phone</label>
            <input value={phone} onChange={(e) => setPhone(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">GSTIN (15-char Indian format)</label>
            <input value={gstNumber} onChange={(e) => setGstNumber(e.target.value)} placeholder="22AAAAA0000A1Z5" className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm uppercase" />
          </div>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label className="block text-xs text-muted mb-1">Business Address</label>
            <input value={address} onChange={(e) => setAddress(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Default Invoice Subtitle</label>
            <input value={invoiceDescription} onChange={(e) => setInvoiceDescription(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
        </div>

        <div className="grid grid-cols-3 sm:grid-cols-7 gap-3">
          <div>
            <label className="block text-xs text-muted mb-1">CGST %</label>
            <input type="number" step="0.01" value={cgstPct} onChange={(e) => setCgstPct(e.target.value)} className="w-full px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">SGST %</label>
            <input type="number" step="0.01" value={sgstPct} onChange={(e) => setSgstPct(e.target.value)} className="w-full px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">IGST %</label>
            <input type="number" step="0.01" value={igstPct} onChange={(e) => setIgstPct(e.target.value)} className="w-full px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Bank Name</label>
            <input value={bankName} onChange={(e) => setBankName(e.target.value)} className="w-full px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Branch</label>
            <input value={bankBranch} onChange={(e) => setBankBranch(e.target.value)} className="w-full px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Account No.</label>
            <input value={bankAccount} onChange={(e) => setBankAccount(e.target.value)} className="w-full px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">IFSC</label>
            <input value={bankIfsc} onChange={(e) => setBankIfsc(e.target.value)} className="w-full px-2.5 py-2 rounded-xl bg-input border border-input-border text-sm uppercase" />
          </div>
        </div>

        {/* Backup Config & Theme */}
        <div className="pt-3 border-t border-border grid grid-cols-1 sm:grid-cols-4 gap-3 items-end">
          <div>
            <label className="block text-xs text-muted mb-1">Display Theme</label>
            <select
              value={theme}
              onChange={(e) => void applyTheme(e.target.value as "light" | "dark" | "system", true)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            >
              <option value="dark">Dark</option>
              <option value="light">Light</option>
              <option value="system">System</option>
            </select>
          </div>
          <div className="sm:col-span-2">
            <label className="block text-xs text-muted mb-1">Custom / External Backup Directory (optional)</label>
            <input value={backupDir} onChange={(e) => setBackupDir(e.target.value)} placeholder="Default: LocalAppData/backups" className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div className="flex items-center justify-between gap-2">
            <label className="flex items-center gap-2 text-xs cursor-pointer">
              <input type="checkbox" checked={autoBackup} onChange={(e) => setAutoBackup(e.target.checked)} />
              Auto Daily Backup
            </label>
            <input type="number" min="1" max="3650" value={retentionDays} onChange={(e) => setRetentionDays(e.target.value)} className="w-16 px-2 py-1.5 rounded-lg bg-input border border-input-border text-xs" title="Retention Days" />
          </div>
        </div>

        {/* V1.2 Accounting & GST Policy */}
        <div className="pt-3 border-t border-border space-y-3">
          <div className="flex items-center justify-between">
            <h3 className="text-sm font-semibold">Inventory Valuation & GST Accounting Policy</h3>
            {(gstRegType === "PENDING_CONFIRMATION" || gstPriceMode === "PENDING_CONFIRMATION") && (
              <span className="px-2.5 py-0.5 rounded-full bg-amber-500/15 text-amber-300 text-[11px] font-medium">
                Owner Confirmation Pending
              </span>
            )}
          </div>
          {(gstRegType === "PENDING_CONFIRMATION" || gstPriceMode === "PENDING_CONFIRMATION") && (
            <div className="p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-xs text-amber-300 flex items-start gap-2">
              <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5" />
              <span>
                Tax-accounting automation is paused until you explicitly confirm your GST Registration Type and Price
                Mode below and click Save Settings.
              </span>
            </div>
          )}
          <div className="grid grid-cols-1 sm:grid-cols-5 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Stock Costing Method</label>
              <select
                aria-label="Stock Costing Method"
                value={valuationMethod}
                onChange={(e) => setValuationMethod(e.target.value as "WEIGHTED_AVG" | "FIFO")}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="WEIGHTED_AVG">Moving Weighted Avg</option>
                <option value="FIFO">FIFO Lots</option>
              </select>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">GST Registration</label>
              <select
                aria-label="GST Registration Type"
                value={gstRegType}
                onChange={(e) =>
                  setGstRegType(
                    e.target.value as
                      | "PENDING_CONFIRMATION"
                      | "REGULAR_ITC"
                      | "COMPOSITION"
                      | "UNREGISTERED",
                  )
                }
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="PENDING_CONFIRMATION">Pending Confirmation</option>
                <option value="REGULAR_ITC">Regular (ITC Eligible)</option>
                <option value="COMPOSITION">Composition Scheme</option>
                <option value="UNREGISTERED">Unregistered</option>
              </select>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">GST Pricing Mode</label>
              <select
                aria-label="GST Pricing Mode"
                value={gstPriceMode}
                onChange={(e) =>
                  setGstPriceMode(
                    e.target.value as "PENDING_CONFIRMATION" | "EXCLUSIVE" | "INCLUSIVE",
                  )
                }
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="PENDING_CONFIRMATION">Pending Confirmation</option>
                <option value="EXCLUSIVE">Tax Exclusive (+GST)</option>
                <option value="INCLUSIVE">Tax Inclusive (MRP)</option>
              </select>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">FY Start Month</label>
              <select
                aria-label="Financial Year Start Month"
                value={fyStartMonth}
                onChange={(e) => setFyStartMonth(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="4">April (India FY)</option>
                <option value="1">January (Calendar)</option>
              </select>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Invoice Prefix</label>
              <input
                aria-label="Invoice Prefix"
                value={invoicePrefix}
                onChange={(e) => setInvoicePrefix(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm uppercase"
              />
            </div>
          </div>
          {(gstRegType === "UNREGISTERED" || gstRegType === "COMPOSITION") && (
            <div className="p-3 rounded-xl bg-sky-500/10 border border-sky-500/25 text-xs text-sky-300">
              {gstRegType === "UNREGISTERED"
                ? "Unregistered suppliers issue regular Bills of Supply with 0% GST tax charged on sales invoices."
                : "Composition dealers cannot collect GST on outward invoices — GST rates are enforced at 0%."}
            </div>
          )}
          <label className="flex items-start gap-2.5 p-3 rounded-xl bg-background/60 border border-border cursor-pointer text-xs">
            <input
              type="checkbox"
              checked={allowNegativeStock}
              onChange={(e) => setAllowNegativeStock(e.target.checked)}
              className="mt-0.5 rounded border-input-border"
            />
            <div>
              <span className="font-medium text-foreground">Allow selling items with insufficient stock</span>
              <p className="text-muted mt-0.5">
                Keep unchecked (recommended) so AquaSync prevents accidental negative physical stock and prompts stock purchases or manufacturing first.
              </p>
            </div>
          </label>
        </div>

        <div className="flex justify-end">
          <button type="submit" disabled={saveProfileMut.isPending} className="px-5 py-2 rounded-xl bg-brand text-white text-sm font-medium">
            {saveProfileMut.isPending ? "Saving..." : "Save Settings"}
          </button>
        </div>
      </form>

      {/* Password & Backups Row */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-6">
        {/* Change Password */}
        <form
          onSubmit={(e: FormEvent) => { e.preventDefault(); changePwMut.mutate(); }}
          className="p-6 rounded-2xl bg-surface border border-border space-y-3.5"
        >
          <h2 className="font-semibold text-base flex items-center gap-2">
            <Lock className="w-4 h-4 text-brand" /> Account Security (business)
          </h2>
          <div>
            <label className="block text-xs text-muted mb-1">Current Password *</label>
            <input required type="password" value={curPw} onChange={(e) => setCurPw(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">New Password (min 6) *</label>
              <input required type="password" minLength={6} value={newPw} onChange={(e) => setNewPw(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Confirm New Password *</label>
              <input required type="password" minLength={6} value={confirmPw} onChange={(e) => setConfirmPw(e.target.value)} className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm" />
            </div>
          </div>
          <button type="submit" disabled={changePwMut.isPending} className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium">
            {changePwMut.isPending ? "Updating..." : "Update Password"}
          </button>
        </form>

        {/* Backup Management */}
        <div className="p-6 rounded-2xl bg-surface border border-border space-y-4">
          <div className="flex items-center justify-between">
            <h2 className="font-semibold text-base flex items-center gap-2">
              <HardDrive className="w-4 h-4 text-brand" /> Data Backups & Restore
            </h2>
            <div className="flex gap-2">
              <button
                type="button"
                onClick={() => void handleExportJson()}
                className="flex items-center gap-1 px-3 py-1.5 rounded-xl bg-surface-hover border border-border text-xs font-medium hover:opacity-80"
              >
                <FileJson className="w-3.5 h-3.5 text-brand" /> Export JSON
              </button>
              <button
                onClick={() => createBackupMut.mutate()}
                disabled={createBackupMut.isPending}
                className="px-3.5 py-1.5 rounded-xl bg-emerald-600 text-white text-xs font-medium hover:bg-emerald-500"
              >
                {createBackupMut.isPending ? "Backing up..." : "+ Backup Now"}
              </button>
            </div>
          </div>
          <div className="space-y-2 max-h-56 overflow-y-auto custom-scrollbar">
            {(backupsQuery.data ?? []).length === 0 ? (
              <p className="text-xs text-muted">No backups found yet.</p>
            ) : (
              backupsQuery.data!.map((b) => (
                <div key={b.backupId} className="p-3 rounded-xl bg-background/60 border border-border flex items-center justify-between gap-3 text-xs">
                  <div className="min-w-0">
                    <div className="font-semibold truncate">{b.backupId}</div>
                    <div className="text-muted">
                      {(b.dbSizeBytes / 1024).toFixed(1)} KB DB • {b.attachmentCount} attachments •{" "}
                      <span className={b.manifestValid ? "text-emerald-400" : "text-rose-400"}>
                        {b.manifestValid ? "Database SHA-256 verified ✓" : "Database checksum invalid"}
                      </span>
                    </div>
                  </div>
                  <button
                    disabled={!b.manifestValid || restoreMut.isPending}
                    onClick={() => setConfirmRestore({ backupId: b.backupId, path: b.path })}
                    className="px-3 py-1.5 rounded-lg bg-brand/15 text-brand hover:bg-brand/25 font-medium shrink-0 disabled:opacity-40"
                  >
                    Restore
                  </button>
                </div>
              ))
            )}
          </div>
        </div>
      </div>

      {/* Integrity Diagnostics */}
      <div className="p-6 rounded-2xl bg-surface border border-border space-y-3">
        <div className="flex items-center justify-between">
          <h2 className="font-semibold text-base flex items-center gap-2">
            <Database className="w-4 h-4 text-brand" /> Database Integrity & Storage Diagnostics
          </h2>
          <button onClick={() => void diagQuery.refetch()} className="text-xs text-brand hover:underline">
            Run Check Now
          </button>
        </div>
        {diag && (
          <div className="grid grid-cols-2 sm:grid-cols-4 gap-3 text-xs">
            <div className="p-3 rounded-xl bg-background/60 border border-border">
              <div className="text-muted">SQLite Integrity</div>
              <div className="font-semibold mt-1 flex items-center gap-1">
                {diag.dbIntegrityOk ? <CheckCircle2 className="w-4 h-4 text-emerald-400" /> : <AlertTriangle className="w-4 h-4 text-rose-400" />}
                {diag.dbIntegrityOk ? "OK (WAL FULL)" : "FAILED"}
              </div>
            </div>
            <div className="p-3 rounded-xl bg-background/60 border border-border">
              <div className="text-muted">Balance Reconciliation</div>
              <div className="font-semibold mt-1 flex items-center gap-1">
                <ShieldCheck className={`w-4 h-4 ${diag.customerBalanceMismatches === 0 ? "text-emerald-400" : "text-rose-400"}`} />
                {diag.customerBalanceMismatches} mismatches
              </div>
            </div>
            <div className="p-3 rounded-xl bg-background/60 border border-border">
              <div className="text-muted">DB + WAL Size</div>
              <div className="font-mono font-semibold mt-1">
                {((diag.dbSizeBytes + diag.walSizeBytes) / 1024).toFixed(1)} KB (v{diag.schemaVersion})
              </div>
            </div>
            <div className="p-3 rounded-xl bg-background/60 border border-border">
              <div className="text-muted">Attachments / Quarantine</div>
              <div className="font-mono font-semibold mt-1">
                {diag.attachmentCount} files • {diag.quarantinedFiles} quarantined
              </div>
            </div>
            <div className="col-span-2 sm:col-span-4 text-[11px] text-muted font-mono truncate">
              Data Directory: {diag.dataDir}
              {dbInfoQuery.data?.dbInstanceId ? ` • Instance ID: ${dbInfoQuery.data.dbInstanceId}` : ""}
            </div>
          </div>
        )}
      </div>

      {/* V1.1 Active AI Agent Sessions */}
      <div className="p-6 rounded-2xl bg-surface border border-border space-y-3">
        <div className="flex items-center justify-between gap-3">
          <h2 className="font-semibold text-base flex items-center gap-2">
            <Bot className="w-4 h-4 text-brand" /> Scoped AI / CLI Agent Sessions
          </h2>
          <button
            type="button"
            disabled={revokeAgentsMut.isPending}
            onClick={() => setConfirmRevokeAgents(true)}
            className="px-3 py-1.5 rounded-xl bg-rose-500/15 text-rose-400 text-xs font-medium hover:bg-rose-500/25"
          >
            Revoke All Sessions
          </button>
        </div>
        {(agentSessionsQuery.data ?? []).length === 0 ? (
          <p className="text-xs text-muted">No active external CLI/AI sessions.</p>
        ) : (
          <div className="space-y-2">
            {agentSessionsQuery.data!.map((s, idx) => (
              <div key={idx} className="p-3 rounded-xl bg-background/60 border border-border flex items-center justify-between text-xs">
                <div>
                  <span className="font-semibold">{s.agentSource}</span> • scope{" "}
                  <span className="font-mono px-1.5 py-0.5 rounded bg-surface border border-border">{s.scope}</span>{" "}
                  • token <span className="font-mono">{s.tokenPrefix}…</span>
                </div>
                <span className="text-muted">Expires {new Date(s.expiresAt).toLocaleTimeString()}</span>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* V1.1 Keyboard Shortcuts Customization */}
      <div className="p-6 rounded-2xl bg-surface border border-border space-y-4">
        <div className="flex items-center justify-between gap-3">
          <h2 className="font-semibold text-base flex items-center gap-2">
            <Keyboard className="w-4 h-4 text-brand" /> Keyboard Shortcuts
          </h2>
          <button
            type="button"
            disabled={resetShortcutsMut.isPending}
            onClick={() => resetShortcutsMut.mutate()}
            className="px-3 py-1.5 rounded-xl bg-surface-hover border border-border text-xs font-medium hover:text-foreground"
          >
            Reset to Defaults
          </button>
        </div>
        <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5 text-xs">
          {bindings.map((b) => {
            const isCapturing = capturingActionId === b.actionId;
            return (
              <div key={b.actionId} className="p-2.5 rounded-xl bg-background/60 border border-border flex items-center justify-between gap-2">
                <span>{b.label}</span>
                {b.actionId === "cancel_modal" ? (
                  <kbd className="px-2 py-1 rounded bg-surface border border-border font-mono">{b.keys}</kbd>
                ) : (
                  <button
                    type="button"
                    data-shortcut-capture={isCapturing ? "true" : undefined}
                    onClick={() => setCapturingActionId(isCapturing ? null : b.actionId)}
                    onKeyDown={(e) => {
                      if (!isCapturing) return;
                      e.preventDefault();
                      e.stopPropagation();
                      if (e.key === "Escape") {
                        setCapturingActionId(null);
                        return;
                      }
                      const chord = eventToChord(e.nativeEvent);
                      if (chord) saveShortcutMut.mutate({ actionId: b.actionId, keys: chord });
                    }}
                    className={`px-2.5 py-1 rounded border font-mono ${
                      isCapturing
                        ? "bg-brand text-white border-brand animate-pulse"
                        : "bg-surface border-border hover:border-brand"
                    }`}
                  >
                    {isCapturing ? "Press new key..." : b.keys}
                  </button>
                )}
              </div>
            );
          })}
        </div>
      </div>

      {/* Non-blocking Backup Restore Confirmation */}
      <Modal
        open={Boolean(confirmRestore)}
        onClose={() => setConfirmRestore(null)}
        title="Restore Verified Backup"
      >
        <div className="space-y-4 text-sm">
          <p className="text-muted">
            Restore backup <strong className="text-foreground">{confirmRestore?.backupId}</strong>? Your current
            state will be preserved in a pre_restore backup automatically.
          </p>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setConfirmRestore(null)}
              className="px-4 py-2 rounded-xl bg-surface-hover text-sm"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={restoreMut.isPending}
              onClick={() => {
                if (confirmRestore) {
                  restoreMut.mutate(confirmRestore.path);
                  setConfirmRestore(null);
                }
              }}
              className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium"
            >
              Confirm Restore
            </button>
          </div>
        </div>
      </Modal>

      {/* Non-blocking Revoke Sessions Confirmation */}
      <Modal
        open={confirmRevokeAgents}
        onClose={() => setConfirmRevokeAgents(false)}
        title="Revoke AI / CLI Sessions"
      >
        <div className="space-y-4 text-sm">
          <p className="text-muted">
            Revoke all active external AI / CLI sessions immediately? Any connected agent will need to re-authenticate.
          </p>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setConfirmRevokeAgents(false)}
              className="px-4 py-2 rounded-xl bg-surface-hover text-sm"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={revokeAgentsMut.isPending}
              onClick={() => {
                revokeAgentsMut.mutate();
                setConfirmRevokeAgents(false);
              }}
              className="px-4 py-2 rounded-xl bg-rose-600 text-white text-sm font-medium"
            >
              Revoke All
            </button>
          </div>
        </div>
      </Modal>
    </div>
  );
}
