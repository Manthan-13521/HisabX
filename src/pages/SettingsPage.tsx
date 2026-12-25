import { useEffect, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Activity,
  ArchiveRestore,
  Copy,
  DatabaseBackup,
  Download,
  FolderOpen,
  History,
  KeyRound,
  Package,
  Plus,
  Save,
  ShieldAlert,
  ShieldCheck,
} from "lucide-react";
import toast from "react-hot-toast";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { CloudBackupSection } from "../components/backup/CloudBackupSection";
import { Modal } from "../components/common/Modal";
import {
  formatDateTimeDDMMYYYY,
  formatRupees,
  ipc,
  parseIpcError,
  rupeesToPaise,
} from "../lib/ipc";
import { runTrackedExport } from "../lib/downloads";
import { releaseGlobalExport, tryAcquireGlobalExport } from "../lib/exportLock";
import { useAuth } from "../lib/auth";
import { useShortcuts } from "../lib/shortcuts";

export function SettingsPage() {
  const qc = useQueryClient();
  const { profile, theme, applyTheme, refreshProfile, refreshStatus } = useAuth();
  const { bindings, refreshBindings } = useShortcuts();

  // Business Profile fields
  const [backupTime, setBackupTime] = useState("10:00");
  const [name, setName] = useState("");
  const [phone, setPhone] = useState("");
  const [address, setAddress] = useState("");
  const [gstNumber, setGstNumber] = useState("");
  const [gstRegType, setGstRegType] = useState("REGULAR_ITC");
  const [fyStartMonth, setFyStartMonth] = useState(4);
  const [currencySymbol, setCurrencySymbol] = useState("₹");
  const [invoicePrefix, setInvoicePrefix] = useState("HSB-");
  const [invoiceNextSeq, setInvoiceNextSeq] = useState(1);
  const [invoiceTerms, setInvoiceTerms] = useState("");
  const [bankName, setBankName] = useState("");
  const [bankBranch, setBankBranch] = useState("");
  const [bankAccount, setBankAccount] = useState("");
  const [bankIfsc, setBankIfsc] = useState("");
  const [autoBackup, setAutoBackup] = useState(true);
  const [backupDir, setBackupDir] = useState("");
  const [paymentMethodsText, setPaymentMethodsText] = useState("cash, bank, upi, cheque, other");

  // Catalog quick-add
  const [prodName, setProdName] = useState("");
  const [prodUnit, setProdUnit] = useState("Pcs");
  const [prodPrice, setProdPrice] = useState("");
  const [prodCost, setProdCost] = useState("");
  const [prodHsn, setProdHsn] = useState("");

  // Password Change
  const [curPin, setCurPin] = useState("");
  const [newPin, setNewPin] = useState("");

  // Restore backup path & strict confirmation modal state
  const [restorePath, setRestorePath] = useState("");
  const [pendingRestoreTarget, setPendingRestoreTarget] = useState<{
    path: string;
    label: string;
    kind: "backup" | "pre_restore" | "custom";
  } | null>(null);
  const [restorePin, setRestorePin] = useState("");
  const [restoreConfirmText, setRestoreConfirmText] = useState("");

  useEffect(() => {
    if (!profile) return;
    setName(profile.name);
    setPhone(profile.phone);
    setAddress(profile.address);
    setGstNumber(profile.gstNumber);
    setGstRegType(profile.gstRegistrationType || "REGULAR_ITC");
    setFyStartMonth(profile.financialYearStartMonth || 4);
    setCurrencySymbol(profile.currencySymbol || "₹");
    setInvoicePrefix(profile.invoicePrefix || "HSB-");
    setInvoiceNextSeq(profile.invoiceNextSeq || 1);
    setInvoiceTerms(profile.invoiceTerms || "");
    setBankName(profile.bankName);
    setBankBranch(profile.bankBranch);
    setBankAccount(profile.bankAccount);
    setBankIfsc(profile.bankIfsc);
    setAutoBackup(profile.autoBackupEnabled);
    setBackupTime(profile.autoBackupTime || "10:00");
    setBackupDir(profile.backupDir);
    if (profile.paymentMethods?.length) {
      setPaymentMethodsText(profile.paymentMethods.join(", "));
    }
  }, [profile]);

  const { data: catalog = [] } = useQuery({
    queryKey: ["product-catalog"],
    queryFn: () => ipc.listProductCatalog(undefined, true),
  });

  const backupList = useQuery({
    queryKey: ["backups-list"],
    queryFn: () => ipc.listBackups(),
  });

  const snapshotList = useQuery({
    queryKey: ["pre-restores-list"],
    queryFn: () => ipc.listPreRestores(),
  });

  const recentBackups = backupList.data?.slice(0, 3) ?? [];
  const recentRestores = snapshotList.data?.slice(0, 3) ?? [];

  const { data: healthSummary, isFetching: healthFetching, refetch: refetchHealth } = useQuery({
    queryKey: ["system-health-summary"],
    queryFn: () => ipc.getSystemHealthSummary(),
    staleTime: 60_000,
  });

  const [integrityReport, setIntegrityReport] = useState<import("../lib/ipc").SystemIntegrityReport | null>(null);
  const integrityMut = useMutation({
    mutationFn: () => ipc.runSystemIntegrityCheck(),
    onSuccess: (report) => {
      setIntegrityReport(report);
      void qc.invalidateQueries({ queryKey: ["system-health-summary"] });
      if (report.healthy) {
        toast.success(`Integrity verified in ${report.elapsedMs} ms`);
      } else {
        toast.error("Database integrity check detected issues");
      }
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const saveProfileMut = useMutation({
    mutationFn: () => {
      const methods = paymentMethodsText
        .split(",")
        .map((s) => s.trim().toLowerCase())
        .filter((s) => ["cash", "bank", "upi", "cheque", "other"].includes(s));
      return ipc.updateBusinessProfile({
        name: name.trim(),
        phone: phone.trim(),
        address: address.trim(),
        gstNumber: gstNumber.trim(),
        gstRegistrationType: gstRegType,
        financialYearStartMonth: Number(fyStartMonth),
        currencySymbol: currencySymbol.trim() || "₹",
        invoicePrefix: invoicePrefix.trim() || "HSB-",
        invoiceNextSeq: Number(invoiceNextSeq) || 1,
        invoiceTerms: invoiceTerms.trim(),
        bankName: bankName.trim(),
        bankBranch: bankBranch.trim(),
        bankAccount: bankAccount.trim(),
        bankIfsc: bankIfsc.trim(),
        paymentMethods: methods.length ? methods : ["cash", "bank", "upi", "cheque", "other"],
        autoBackupEnabled: autoBackup,
        autoBackupTime: backupTime,
        backupDir: backupDir.trim(),
      });
    },
    onSuccess: async () => {
      toast.success("Business settings saved");
      await refreshProfile();
      void qc.invalidateQueries({ queryKey: ["sales-trends"] });
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const upsertProdMut = useMutation({
    mutationFn: () =>
      ipc.upsertProductCatalog({
        name: prodName.trim(),
        unit: prodUnit.trim() || "Pcs",
        defaultSellPricePaise: prodPrice.trim() ? rupeesToPaise(prodPrice) : 0,
        defaultDirectCostPaise: prodCost.trim() ? rupeesToPaise(prodCost) : null,
        hsnCode: prodHsn.trim(),
        isActive: true,
      }),
    onSuccess: () => {
      toast.success("Product saved to catalog");
      setProdName("");
      setProdPrice("");
      setProdCost("");
      setProdHsn("");
      void qc.invalidateQueries({ queryKey: ["product-catalog"] });
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const [backupProgress, setBackupProgress] = useState<{
    operation: "backup" | "restore";
    phase: string;
    elapsedMs: number;
  } | null>(null);

  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    const listener = listen<NonNullable<typeof backupProgress>>("hisab-backup-progress", ({ payload }) => {
      if (active) setBackupProgress(payload);
    });
    void listener.catch((error: unknown) => console.error("Backup progress unavailable", error));
    return () => {
      active = false;
      void listener.then((unlisten) => unlisten(), () => undefined);
    };
  }, []);

  const createBackupMut = useMutation({
    onMutate: () => setBackupProgress(null),
    mutationFn: () => ipc.createBackup(backupDir.trim() || undefined, "manual"),
    onSuccess: (b) => {
      toast.success(`Backup created: ${b.backupId}`);
      void qc.invalidateQueries({ queryKey: ["backups-list"] });
      void qc.invalidateQueries({ queryKey: ["pre-restores-list"] });
      void qc.invalidateQueries({ queryKey: ["cloud-storage-usage"] });
      void qc.invalidateQueries({ queryKey: ["cloud-overview"] });
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const restoreMut = useMutation({
    onMutate: () => setBackupProgress(null),
    mutationFn: (vars: { path: string; password: string; confirmText: string }) =>
      ipc.restoreBackup(vars.path, {
        password: vars.password,
        confirmText: vars.confirmText,
      }),
    onSuccess: async () => {
      setPendingRestoreTarget(null);
      setRestorePin("");
      setRestoreConfirmText("");
      setRestorePath("");
      await refreshStatus();
      toast.success("Backup restored cleanly! Please sign in to continue.");
    },
    onError: () => {
      setRestorePin("");
      setRestoreConfirmText("");
    },
  });

  const toggleAutoBackupMut = useMutation({
    mutationFn: (enabled: boolean) => ipc.updateBusinessProfile({ autoBackupEnabled: enabled }),
    onSuccess: async (updated) => {
      setAutoBackup(updated.autoBackupEnabled);
      await refreshProfile();
      toast.success(
        updated.autoBackupEnabled
          ? "Daily automatic backup enabled"
          : "Daily automatic backup disabled",
      );
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const openRestoreConfirm = (
    path: string,
    label: string,
    kind: "backup" | "pre_restore" | "custom",
  ) => {
    setRestorePin("");
    setRestoreConfirmText("");
    restoreMut.reset();
    setPendingRestoreTarget({ path, label, kind });
  };

  const closeRestoreConfirm = () => {
    if (restoreMut.isPending) return;
    setPendingRestoreTarget(null);
    setRestorePin("");
    setRestoreConfirmText("");
  };

  const changePinMut = useMutation({
    mutationFn: () => ipc.changePassword(curPin, newPin),
    onSuccess: async () => {
      toast.success("Password / PIN updated");
      setCurPin("");
      setNewPin("");
      await refreshStatus();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  return (
    <div className="space-y-6 max-w-5xl">
      <div>
        <h1 className="text-2xl font-bold text-foreground">Business Settings</h1>
        <p className="text-sm text-muted">
          Business identity, invoices, product catalog, theme, backups, restore & security
        </p>
      </div>

      {/* 1. Business Profile & Invoice Preferences */}
      <form
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          saveProfileMut.mutate();
        }}
        className="p-5 rounded-2xl bg-surface border border-border space-y-4"
      >
        <div className="flex items-center justify-between">
          <h2 className="font-semibold text-base text-foreground">
            Business Profile & Invoice Setup
          </h2>
          <button
            type="submit"
            disabled={saveProfileMut.isPending}
            className="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold"
          >
            <Save className="w-4 h-4" /> Save Settings
          </button>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
          <div>
            <label className="block text-xs text-muted mb-1">Business Name</label>
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Phone</label>
            <input
              type="text"
              value={phone}
              onChange={(e) => setPhone(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">GSTIN</label>
            <input
              type="text"
              value={gstNumber}
              onChange={(e) => setGstNumber(e.target.value.toUpperCase())}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm font-mono"
            />
          </div>
          <div className="md:col-span-2">
            <label className="block text-xs text-muted mb-1">Address</label>
            <input
              type="text"
              value={address}
              onChange={(e) => setAddress(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">GST Mode</label>
            <select
              value={gstRegType}
              onChange={(e) => setGstRegType(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            >
              <option value="REGULAR_ITC">Regular GST</option>
              <option value="COMPOSITION">Composition</option>
              <option value="UNREGISTERED">Unregistered (Non-GST)</option>
            </select>
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">FY Start Month (1-12)</label>
            <input
              type="number"
              min={1}
              max={12}
              value={fyStartMonth}
              onChange={(e) => setFyStartMonth(Number(e.target.value))}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Invoice Prefix</label>
            <input
              type="text"
              value={invoicePrefix}
              onChange={(e) => setInvoicePrefix(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Next Invoice Sequence</label>
            <input
              type="number"
              min={1}
              value={invoiceNextSeq}
              onChange={(e) => setInvoiceNextSeq(Number(e.target.value))}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div className="md:col-span-2">
            <label className="block text-xs text-muted mb-1">
              Payment Methods (cash, bank, upi, cheque, other)
            </label>
            <input
              type="text"
              value={paymentMethodsText}
              onChange={(e) => setPaymentMethodsText(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Currency Symbol</label>
            <input
              type="text"
              value={currencySymbol}
              onChange={(e) => setCurrencySymbol(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
        </div>

        <div className="grid grid-cols-2 md:grid-cols-4 gap-3 pt-2 border-t border-border">
          <input
            type="text"
            value={bankName}
            onChange={(e) => setBankName(e.target.value)}
            placeholder="Bank Name"
            className="px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
          />
          <input
            type="text"
            value={bankBranch}
            onChange={(e) => setBankBranch(e.target.value)}
            placeholder="Branch"
            className="px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
          />
          <input
            type="text"
            value={bankAccount}
            onChange={(e) => setBankAccount(e.target.value)}
            placeholder="Account Number"
            className="px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
          />
          <input
            type="text"
            value={bankIfsc}
            onChange={(e) => setBankIfsc(e.target.value)}
            placeholder="IFSC"
            className="px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
          />
        </div>
      </form>

      {/* 2. Reusable Product Catalog (No Inventory Stock Management) */}
      <div className="p-5 rounded-2xl bg-surface border border-border space-y-4">
        <div className="flex items-center gap-2">
          <Package className="w-4 h-4 text-brand" />
          <h2 className="font-semibold text-base">Product Name Catalog (Autocomplete)</h2>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            upsertProdMut.mutate();
          }}
          className="grid grid-cols-2 sm:grid-cols-6 gap-2.5"
        >
          <input
            type="text"
            required
            value={prodName}
            onChange={(e) => setProdName(e.target.value)}
            placeholder="Product name *"
            className="sm:col-span-2 px-3 py-2 rounded-xl bg-input border border-input-border text-xs"
          />
          <input
            type="text"
            value={prodUnit}
            onChange={(e) => setProdUnit(e.target.value)}
            placeholder="Unit (Pcs, Kg)"
            className="px-3 py-2 rounded-xl bg-input border border-input-border text-xs"
          />
          <input
            type="text"
            inputMode="decimal"
            value={prodPrice}
            onChange={(e) => setProdPrice(e.target.value)}
            placeholder="Sell Rate ₹"
            className="px-3 py-2 rounded-xl bg-input border border-input-border text-xs"
          />
          <input
            type="text"
            inputMode="decimal"
            value={prodCost}
            onChange={(e) => setProdCost(e.target.value)}
            placeholder="Direct Cost ₹ (opt)"
            className="px-3 py-2 rounded-xl bg-input border border-input-border text-xs"
          />
          <button
            type="submit"
            disabled={upsertProdMut.isPending}
            className="inline-flex items-center justify-center gap-1 px-3 py-2 rounded-xl bg-brand text-white text-xs font-semibold"
          >
            <Plus className="w-3.5 h-3.5" /> Add
          </button>
        </form>

        <div className="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 gap-2 max-h-48 overflow-y-auto custom-scrollbar">
          {catalog.map((p) => (
            <div
              key={p.id}
              className="p-2.5 rounded-xl bg-background border border-border text-xs flex justify-between items-center"
            >
              <div>
                <div className="font-semibold text-foreground">{p.name}</div>
                <div className="text-muted">
                  Rate: {formatRupees(p.defaultSellPricePaise)} / {p.unit}
                  {p.defaultDirectCostPaise != null &&
                    ` • Cost: ${formatRupees(p.defaultDirectCostPaise)}`}
                </div>
              </div>
            </div>
          ))}
        </div>
      </div>

      {/* 3. Appearance & Backups / Data Export */}
      <div className="grid grid-cols-1 md:grid-cols-2 gap-5">
        <div className="p-5 rounded-2xl bg-surface border border-border space-y-4">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <DatabaseBackup className="w-4 h-4 text-brand" />
              <h2 className="font-semibold text-base">Backups, Restore & Data Export</h2>
            </div>
            <label className="inline-flex items-center gap-2 text-xs text-muted cursor-pointer select-none">
              <input
                type="checkbox"
                checked={autoBackup}
                disabled={toggleAutoBackupMut.isPending}
                onChange={(e) => toggleAutoBackupMut.mutate(e.target.checked)}
                className="rounded border-input-border accent-brand"
              />
              <span>Daily Auto-Backup</span>
            </label>
          </div>

          <div className="p-2.5 rounded-xl bg-background border border-border text-xs space-y-1">
            <div className="flex items-center justify-between gap-2">
              <span className="inline-flex items-center gap-1.5 font-medium text-foreground">
                <FolderOpen className="w-3.5 h-3.5 text-brand" />
                Backup & Restore Storage Folder
              </span>
              {healthSummary?.backupsDir && (
                <button
                  type="button"
                  onClick={() => {
                    void navigator.clipboard?.writeText(healthSummary.backupsDir);
                    toast.success("Backup folder path copied");
                  }}
                  className="inline-flex items-center gap-1 px-2 py-0.5 rounded-lg border border-border hover:bg-surface-hover text-[11px] text-muted"
                >
                  <Copy className="w-3 h-3" /> Copy Path
                </button>
              )}
            </div>
            <div className="font-mono text-[11px] text-muted break-all">
              {healthSummary?.backupsDir || "Loading folder path..."}
            </div>
            <div className="text-[11px] text-muted">
              Hisab keeps the latest 3 verified managed recovery points in total, including
              pre-restore snapshots.
            </div>
            <div className="text-[11px] text-muted">
              <label>Daily backup time (this computer)
                <input type="time" aria-label="Daily backup time" value={backupTime}
                  onChange={(e) => setBackupTime(e.target.value)} required />
              </label>
              <p>Use Save Settings to apply. Runs at this time or when opened later that day. Old copies may contain deleted records until replacement.</p>
              {autoBackup
                ? `Everyday automatic backup is ON${profile?.lastAutoBackupAt ? ` • Last daily run: ${profile.lastAutoBackupAt.slice(0, 16).replace("T", " ")} UTC` : " • Runs automatically once per day"}`
                : "Daily automatic backup is OFF. Pending cleanup still replaces managed backups at the scheduled time."}
            </div>
          </div>

          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              onClick={() => createBackupMut.mutate()}
              disabled={createBackupMut.isPending}
              className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl bg-brand text-white text-xs font-semibold"
            >
              <DatabaseBackup className="w-3.5 h-3.5" /> Create Backup Now
            </button>
            {createBackupMut.isPending && (
              <span role="status" className="self-center text-xs text-muted">
                {backupProgress?.operation === "backup" ? backupProgress.phase : "Waiting for backup access"}
                {backupProgress?.operation === "backup" && ` · ${Math.floor(backupProgress.elapsedMs / 1000)}s elapsed`}
              </span>
            )}
            <button
              type="button"
              onClick={async () => {
                if (!tryAcquireGlobalExport()) {
                  toast.error("Another export is already in progress. Please wait.");
                  return;
                }
                try {
                  await runTrackedExport(
                    "Business summary and counts (JSON)",
                    () => ipc.exportFullJson(),
                    (r) => r
                  );
                  toast.success("Business summary exported");
                } catch (e) {
                  toast.error(parseIpcError(e));
                } finally {
                  releaseGlobalExport();
                }
              }}
              className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl border border-border bg-background hover:bg-surface-hover text-xs font-medium"
            >
              <Download className="w-3.5 h-3.5" /> Export JSON summary (transaction counts, not a backup)
            </button>
          </div>

          <div className="space-y-1.5 text-xs">
            <div className="flex items-center justify-between text-[11px] font-semibold uppercase tracking-wide text-muted">
              <span>Regular Backups (Latest 3)</span>
              <span>{backupList.isSuccess ? `${recentBackups.length} / 3` : "—"}</span>
            </div>
            {backupList.isPending ? (
              <p role="status">Loading regular backups…</p>
            ) : backupList.isError ? (
              <div role="alert" className="space-y-1 text-amber-500">
                <p>Could not read regular backups. Check access to the backup folder.</p>
                <button type="button" className="underline" onClick={() => void backupList.refetch()}>
                  Retry regular backups
                </button>
              </div>
            ) : recentBackups.length === 0 ? (
              <div className="p-2.5 rounded-xl bg-background border border-border text-muted">
                No backups created yet. Click &quot;Create Backup Now&quot; to create one.
              </div>
            ) : (
              recentBackups.map((b) => (
                <div
                  key={b.backupId}
                  className="p-2 rounded-xl bg-background border border-border flex items-center justify-between gap-2"
                >
                  <div className="truncate">
                    <div className="font-medium truncate">{b.backupId}</div>
                    <div className="text-muted">
                      {formatDateTimeDDMMYYYY(b.createdAt)} • {(b.dbSizeBytes / 1024).toFixed(0)} KB •{" "}
                      {b.manifestValid ? "Database checksum matched" : "Verification failed"}
                    </div>
                  </div>
                  {b.manifestValid && (
                    <button
                      type="button"
                      onClick={() => openRestoreConfirm(b.path, b.backupId, "backup")}
                      className="px-2 py-1 rounded-lg bg-amber-500/15 text-amber-500 hover:bg-amber-500/25 shrink-0"
                    >
                      <ArchiveRestore className="w-3 h-3 inline mr-1" /> Restore
                    </button>
                  )}
                </div>
              ))
            )}
          </div>

          <div className="space-y-1.5 text-xs">
            <div className="flex items-center justify-between text-[11px] font-semibold uppercase tracking-wide text-muted">
              <span className="inline-flex items-center gap-1">
                <History className="w-3 h-3" /> Pre-Restore Snapshots (Latest 3)
              </span>
              <span>{snapshotList.isSuccess ? `${recentRestores.length} / 3` : "—"}</span>
            </div>
            {snapshotList.isPending ? (
              <p role="status">Loading pre-restore snapshots…</p>
            ) : snapshotList.isError ? (
              <div role="alert" className="space-y-1 text-amber-500">
                <p>Could not read pre-restore snapshots. Check access to the backup folder.</p>
                <button type="button" className="underline" onClick={() => void snapshotList.refetch()}>
                  Retry pre-restore snapshots
                </button>
              </div>
            ) : recentRestores.length === 0 ? (
              <div className="p-2.5 rounded-xl bg-background border border-border text-muted">
                No restore snapshots yet. Hisab automatically saves your previous database here before every restore.
              </div>
            ) : (
              recentRestores.map((r) => (
                <div
                  key={r.snapshotId}
                  className="p-2 rounded-xl bg-background border border-border flex items-center justify-between gap-2"
                >
                  <div className="truncate">
                    <div className="font-medium truncate">{r.snapshotId}</div>
                    <div className="text-muted">
                      {formatDateTimeDDMMYYYY(r.createdAt)} • {(r.dbSizeBytes / 1024).toFixed(0)} KB •{" "}
                      {r.valid ? "Pre-Restore Snapshot" : "Incomplete"}
                    </div>
                  </div>
                  {r.valid && (
                    <button
                      type="button"
                      onClick={() => openRestoreConfirm(r.path, r.snapshotId, "pre_restore")}
                      className="px-2 py-1 rounded-lg bg-amber-500/15 text-amber-500 hover:bg-amber-500/25 shrink-0"
                    >
                      <ArchiveRestore className="w-3 h-3 inline mr-1" /> Restore
                    </button>
                  )}
                </div>
              ))
            )}
          </div>

          <div className="flex gap-2">
            <input
              type="text"
              value={restorePath}
              onChange={(e) => setRestorePath(e.target.value)}
              placeholder="Or paste backup folder path to restore..."
              className="flex-1 px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
            />
            <button
              type="button"
              disabled={!restorePath.trim() || restoreMut.isPending}
              onClick={() =>
                openRestoreConfirm(restorePath.trim(), restorePath.trim(), "custom")
              }
              className="px-3 py-1.5 rounded-xl bg-amber-600 text-white text-xs font-semibold"
            >
              Restore Path
            </button>
          </div>
        </div>

        {/* Security, Theme & Diagnostics */}
        <div className="p-5 rounded-2xl bg-surface border border-border space-y-4">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <KeyRound className="w-4 h-4 text-brand" />
              <h2 className="font-semibold text-base">Security & Appearance</h2>
            </div>
            <select
              aria-label="Theme"
              value={theme}
              onChange={(e) => void applyTheme(e.target.value as "light" | "dark" | "system", true)}
              className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
            >
              <option value="dark">Dark Theme</option>
              <option value="light">Light Theme</option>
              <option value="system">System Default</option>
            </select>
          </div>

          <form
            onSubmit={(e) => {
              e.preventDefault();
              changePinMut.mutate();
            }}
            className="grid grid-cols-3 gap-2"
          >
            <input
              type="password"
              required
              value={curPin}
              onChange={(e) => setCurPin(e.target.value)}
              placeholder="Current PIN"
              className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
            />
            <input
              type="password"
              required
              minLength={6}
              value={newPin}
              onChange={(e) => setNewPin(e.target.value)}
              placeholder="New PIN (6+)"
              className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
            />
            <button
              type="submit"
              disabled={changePinMut.isPending}
              className="px-3 py-1.5 rounded-xl bg-surface-hover border border-border text-xs font-semibold hover:border-brand"
            >
              Update PIN
            </button>
          </form>

          <div className="p-4 rounded-xl bg-background border border-border text-xs space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <Activity className="w-4 h-4 text-emerald-500" />
                <span className="font-semibold text-sm text-foreground">System Health</span>
                {healthSummary && (
                  <span
                    className={`px-2 py-0.5 rounded-full text-[11px] font-medium ${
                      healthSummary.lastIntegrityOk === false
                        ? "bg-rose-500/15 text-rose-500"
                        : "bg-emerald-500/15 text-emerald-500"
                    }`}
                  >
                    {healthSummary.lastIntegrityOk === false ? "Attention Needed" : "Healthy"}
                  </span>
                )}
              </div>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => void refetchHealth()}
                  disabled={healthFetching}
                  className="px-2.5 py-1 rounded-lg border border-border bg-surface hover:bg-surface-hover text-[11px] font-medium disabled:opacity-50"
                >
                  {healthFetching ? "Refreshing..." : "Refresh Stats"}
                </button>
                <button
                  type="button"
                  onClick={() => integrityMut.mutate()}
                  disabled={integrityMut.isPending}
                  className="px-2.5 py-1 rounded-lg bg-brand-600 hover:bg-brand-500 text-white text-[11px] font-semibold disabled:opacity-50"
                >
                  {integrityMut.isPending ? "Checking..." : "Run Integrity Check"}
                </button>
              </div>
            </div>

            {healthSummary && (
              <>
                <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
                  <div className="p-2.5 rounded-lg bg-surface border border-border">
                    <div className="text-[11px] text-muted">Database + WAL</div>
                    <div className="text-sm font-bold text-foreground mt-0.5 tabular-nums">
                      {((healthSummary.dbSizeBytes + healthSummary.walSizeBytes) / (1024 * 1024)).toFixed(2)} MB
                    </div>
                  </div>
                  <div className="p-2.5 rounded-lg bg-surface border border-border">
                    <div className="text-[11px] text-muted">Attachments ({healthSummary.attachmentCount})</div>
                    <div className="text-sm font-bold text-foreground mt-0.5 tabular-nums">
                      {(healthSummary.attachmentBytes / (1024 * 1024)).toFixed(2)} MB
                    </div>
                  </div>
                  <div className="p-2.5 rounded-lg bg-surface border border-border">
                    <div className="text-[11px] text-muted">Financial Records</div>
                    <div className="text-sm font-bold text-foreground mt-0.5 tabular-nums">
                      {healthSummary.transactionCount.toLocaleString("en-IN")}
                    </div>
                  </div>
                  <div className="p-2.5 rounded-lg bg-surface border border-border">
                    <div className="text-[11px] text-muted">Available Disk Space</div>
                    <div className="text-sm font-bold text-foreground mt-0.5 tabular-nums">
                      {healthSummary.availableDiskBytes != null
                        ? `${(healthSummary.availableDiskBytes / (1024 * 1024 * 1024)).toFixed(1)} GB`
                        : "Unavailable"}
                    </div>
                  </div>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-1.5 text-[11px] text-muted pt-1">
                  <div>
                    Local backups: {backupList.isSuccess && snapshotList.isSuccess
                      ? `${healthSummary.localBackupCount} (${(healthSummary.localBackupBytes / (1024 * 1024)).toFixed(2)} MB)`
                      : "Unavailable"} • Customers:{" "}
                    {healthSummary.customerCount.toLocaleString("en-IN")} • Invoices:{" "}
                    {healthSummary.invoiceCount.toLocaleString("en-IN")}
                  </div>
                  <div>
                    Schema v{healthSummary.schemaVersion} • App v{healthSummary.appVersion} • Last integrity check:{" "}
                    {healthSummary.lastIntegrityCheckAt
                      ? `${formatDateTimeDDMMYYYY(healthSummary.lastIntegrityCheckAt)} (${healthSummary.lastIntegrityOk ? "OK" : "Issues"})`
                      : "Not run yet (on demand)"}
                  </div>
                </div>

                {healthSummary.cloudProviders.length > 0 && (
                  <div className="flex flex-wrap gap-2 pt-1">
                    {healthSummary.cloudProviders.map((cp) => (
                      <div
                        key={cp.provider}
                        className="px-2.5 py-1 rounded-lg bg-surface border border-border text-[11px]"
                      >
                        <span className="font-medium text-foreground">
                          {cp.provider === "google_drive" ? "Google Drive" : "Cloudflare R2"}
                        </span>{" "}
                        <span className="text-muted">
                          ({cp.status} • Cached
                          {cp.lastBackupAt ? ` • ${formatDateTimeDDMMYYYY(cp.lastBackupAt)}` : ""})
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </>
            )}

            {integrityReport && (
              <div className="p-2.5 rounded-lg bg-surface border border-border text-[11px] space-y-1">
                <div className="font-semibold text-foreground">
                  On-Demand Integrity Report ({integrityReport.elapsedMs} ms)
                </div>
                <div className="text-muted">
                  SQLite integrity: {integrityReport.dbIntegrityOk ? "OK" : "FAILED"} • Foreign keys:{" "}
                  {integrityReport.foreignKeyOk ? "OK" : "FAILED"} • Balance mismatches:{" "}
                  {integrityReport.customerBalanceMismatches} • Missing attachments:{" "}
                  {integrityReport.missingAttachments.length}
                </div>
              </div>
            )}
          </div>

          <div className="text-xs text-muted">
            Shortcuts configured: {bindings.length} (
            <button
              type="button"
              onClick={() => void ipc.resetShortcuts().then(refreshBindings).then(() => toast.success("Shortcuts reset"))}
              className="text-brand hover:underline"
            >
              Reset defaults
            </button>
            )
          </div>
        </div>
      </div>

      {/* 4. Dual Cloud Backup & Disaster Recovery */}
      <CloudBackupSection />

      <Modal
        open={Boolean(pendingRestoreTarget)}
        onClose={closeRestoreConfirm}
        title="Confirm Restore Backup"
      >
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (!pendingRestoreTarget) return;
            restoreMut.mutate({
              path: pendingRestoreTarget.path,
              password: restorePin,
              confirmText: restoreConfirmText.trim(),
            });
          }}
          className="space-y-4"
        >
          <div className="p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-xs text-amber-300 flex items-start gap-2.5">
            <ShieldAlert className="w-4 h-4 shrink-0 mt-0.5 text-amber-400" />
            <div className="space-y-1">
              <div className="font-semibold text-amber-200">
                Replacing Live Business Database
              </div>
              <p>
                Restoring replaces all current customers, sales, payments, expenses, payroll, and
                invoices with the selected snapshot. A safety snapshot of your current data will be
                saved automatically before restoring, and you will be asked to sign in again.
              </p>
            </div>
          </div>

          {pendingRestoreTarget && (
            <div className="p-2.5 rounded-xl bg-background border border-border text-xs space-y-0.5">
              <div className="font-semibold text-foreground break-all">
                {pendingRestoreTarget.label}
              </div>
              <div className="font-mono text-[11px] text-muted break-all">
                {pendingRestoreTarget.path}
              </div>
            </div>
          )}

          <div>
            <label
              htmlFor="restore-pin-input"
              className="block text-xs font-medium text-muted mb-1"
            >
              Enter Current PIN / Password *
            </label>
            <input
              id="restore-pin-input"
              type="password"
              required
              autoFocus
              value={restorePin}
              onChange={(e) => setRestorePin(e.target.value)}
              placeholder="Current PIN / password"
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>

          <div>
            <label
              htmlFor="restore-confirm-input"
              className="block text-xs font-medium text-muted mb-1"
            >
              Type <span className="font-mono font-bold text-foreground">RESTORE</span> to confirm *
            </label>
            <input
              id="restore-confirm-input"
              type="text"
              required
              value={restoreConfirmText}
              onChange={(e) => setRestoreConfirmText(e.target.value)}
              placeholder="Type RESTORE"
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm font-mono"
            />
          </div>

          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={closeRestoreConfirm}
              disabled={restoreMut.isPending}
              className="px-4 py-2 rounded-xl border border-border bg-background hover:bg-surface-hover text-xs font-medium"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={
                !restorePin.trim() ||
                restoreConfirmText.trim() !== "RESTORE" ||
                restoreMut.isPending
              }
              className="px-4 py-2 rounded-xl bg-amber-600 hover:bg-amber-500 text-white text-xs font-semibold disabled:opacity-50"
            >
              {restoreMut.isPending ? "Restoring…" : "Confirm Restore"}
            </button>
          </div>
          {restoreMut.isError && (
            <p role="alert" className="text-sm text-rose-500">
              {parseIpcError(restoreMut.error)}
            </p>
          )}
          {restoreMut.isPending && (
            <p role="status" className="text-xs text-muted">
              {backupProgress?.operation === "restore" ? backupProgress.phase : "Waiting for restore access"}
              {backupProgress?.operation === "restore" && ` · ${Math.floor(backupProgress.elapsedMs / 1000)}s elapsed`}
            </p>
          )}
        </form>
      </Modal>
    </div>
  );
}
