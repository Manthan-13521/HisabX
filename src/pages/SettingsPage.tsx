import { useEffect, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Activity,
  ArchiveRestore,
  DatabaseBackup,
  Download,
  KeyRound,
  Package,
  Plus,
  Save,
  ShieldCheck,
} from "lucide-react";
import toast from "react-hot-toast";
import {
  downloadExportResult,
  formatRupees,
  ipc,
  parseIpcError,
  rupeesToPaise,
} from "../lib/ipc";
import { useAuth } from "../lib/auth";
import { useShortcuts } from "../lib/shortcuts";

export function SettingsPage() {
  const qc = useQueryClient();
  const { profile, theme, applyTheme, refreshProfile, refreshStatus } = useAuth();
  const { bindings, refreshBindings } = useShortcuts();

  // Business Profile fields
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
  const [retentionDays, setRetentionDays] = useState(30);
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

  // Restore backup path
  const [restorePath, setRestorePath] = useState("");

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
    setBackupDir(profile.backupDir);
    setRetentionDays(profile.backupRetentionDays || 30);
    if (profile.paymentMethods?.length) {
      setPaymentMethodsText(profile.paymentMethods.join(", "));
    }
  }, [profile]);

  const { data: catalog = [] } = useQuery({
    queryKey: ["product-catalog"],
    queryFn: () => ipc.listProductCatalog(undefined, true),
  });

  const { data: backups = [] } = useQuery({
    queryKey: ["backups-list"],
    queryFn: () => ipc.listBackups(),
  });

  const { data: diagnostics } = useQuery({
    queryKey: ["diagnostics"],
    queryFn: () => ipc.getDiagnostics(),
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
        backupDir: backupDir.trim(),
        backupRetentionDays: Number(retentionDays) || 30,
      });
    },
    onSuccess: async () => {
      toast.success("Business settings saved");
      await refreshProfile();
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

  const createBackupMut = useMutation({
    mutationFn: () => ipc.createBackup(backupDir.trim() || undefined, "manual"),
    onSuccess: (b) => {
      toast.success(`Backup created: ${b.backupId}`);
      void qc.invalidateQueries({ queryKey: ["backups-list"] });
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const restoreMut = useMutation({
    mutationFn: (path: string) => ipc.restoreBackup(path),
    onSuccess: async () => {
      toast.success("Backup restored cleanly!");
      setRestorePath("");
      await Promise.all([refreshProfile(), refreshStatus()]);
      qc.clear();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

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
          <div className="flex items-center gap-2">
            <DatabaseBackup className="w-4 h-4 text-brand" />
            <h2 className="font-semibold text-base">Backups, Restore & Data Export</h2>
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
            <button
              type="button"
              onClick={async () => {
                try {
                  const res = await ipc.exportFullJson();
                  downloadExportResult(res);
                  toast.success("JSON snapshot exported");
                } catch (e) {
                  toast.error(parseIpcError(e));
                }
              }}
              className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl border border-border bg-background hover:bg-surface-hover text-xs font-medium"
            >
              <Download className="w-3.5 h-3.5" /> Export Full JSON
            </button>
          </div>

          <div className="space-y-1.5 max-h-36 overflow-y-auto custom-scrollbar text-xs">
            {backups.map((b) => (
              <div
                key={b.backupId}
                className="p-2 rounded-xl bg-background border border-border flex items-center justify-between gap-2"
              >
                <div className="truncate">
                  <div className="font-medium truncate">{b.backupId}</div>
                  <div className="text-muted">
                    {b.createdAt.slice(0, 16)} • {b.manifestValid ? "Verified" : "Invalid"}
                  </div>
                </div>
                {b.manifestValid && (
                  <button
                    type="button"
                    onClick={() => restoreMut.mutate(b.path)}
                    className="px-2 py-1 rounded-lg bg-amber-500/15 text-amber-500 hover:bg-amber-500/25 shrink-0"
                  >
                    <ArchiveRestore className="w-3 h-3 inline mr-1" /> Restore
                  </button>
                )}
              </div>
            ))}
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
              onClick={() => restoreMut.mutate(restorePath.trim())}
              className="px-3 py-1.5 rounded-xl bg-amber-600 text-white text-xs font-semibold"
            >
              Restore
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

          {diagnostics && (
            <div className="p-3 rounded-xl bg-background border border-border text-xs space-y-1">
              <div className="font-semibold flex items-center gap-1.5 text-foreground">
                <Activity className="w-3.5 h-3.5 text-emerald-500" />
                System Integrity & Diagnostics
              </div>
              <div className="text-muted">
                App: Hisab v{diagnostics.appVersion} (Schema v{diagnostics.schemaVersion})
              </div>
              <div className="text-muted truncate">Baseline: {diagnostics.sourceBaseline}</div>
              <div className="flex flex-wrap gap-3 pt-1">
                <span className="inline-flex items-center gap-1 text-emerald-500">
                  <ShieldCheck className="w-3.5 h-3.5" />
                  DB Integrity: {diagnostics.dbIntegrityOk ? "OK" : "FAIL"}
                </span>
                <span>FKs: {diagnostics.foreignKeyOk ? "OK" : "FAIL"}</span>
                <span>Balance Mismatches: {diagnostics.customerBalanceMismatches}</span>
              </div>
            </div>
          )}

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
    </div>
  );
}
