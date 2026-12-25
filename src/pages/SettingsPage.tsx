import { useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Activity,
  ArchiveRestore,
  Building2,
  ChevronRight,
  Cloud,
  Copy,
  DatabaseBackup,
  Download,
  FolderOpen,
  History,
  KeyRound,
  Keyboard,
  Landmark,
  Monitor,
  Moon,
  Package,
  Plus,
  ReceiptText,
  Save,
  ShieldAlert,
  ShieldCheck,
  Sun,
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

type SettingsTabId = "business" | "products" | "backups" | "cloud" | "security" | "health";

const SETTINGS_TABS: {
  id: SettingsTabId;
  label: string;
  desc: string;
  icon: typeof Building2;
}[] = [
  { id: "business", label: "Business", desc: "Name, GST, invoices & bank", icon: Building2 },
  { id: "products", label: "Products", desc: "Saved items & rates", icon: Package },
  { id: "backups", label: "Local Backups", desc: "Daily copies & restore", icon: DatabaseBackup },
  { id: "cloud", label: "Cloud Backup", desc: "Google Drive & R2", icon: Cloud },
  { id: "security", label: "Security", desc: "PIN, shortcuts & AI", icon: KeyRound },
  { id: "health", label: "System Health", desc: "Storage & integrity", icon: Activity },
];

const THEME_OPTIONS: { value: "light" | "dark" | "system"; label: string; icon: typeof Sun }[] = [
  { value: "light", label: "Light", icon: Sun },
  { value: "dark", label: "Dark", icon: Moon },
  { value: "system", label: "System", icon: Monitor },
];

const FIELD_CLS =
  "w-full px-3.5 py-2.5 rounded-xl bg-input border border-input-border text-sm text-foreground placeholder:text-muted/60 transition-colors focus:border-brand";
const LABEL_CLS = "block text-xs font-medium text-muted mb-1.5";
const GROUP_CARD_CLS =
  "rounded-2xl bg-surface border border-border/80 shadow-[0_1px_2px_rgba(15,23,42,0.04)] overflow-hidden";

function PanelHeader({
  icon: Icon,
  title,
  subtitle,
  tone = "brand",
  action,
}: {
  icon: typeof Building2;
  title: string;
  subtitle: string;
  tone?: "brand" | "emerald";
  action?: React.ReactNode;
}) {
  const badgeTone =
    tone === "emerald"
      ? "bg-emerald-500/12 text-emerald-600 dark:text-emerald-400"
      : "bg-brand/12 text-brand";
  return (
    <div className="flex flex-wrap items-center justify-between gap-4 pb-1">
      <div className="flex items-center gap-3.5">
        <div className={`w-10 h-10 rounded-xl flex items-center justify-center shrink-0 ${badgeTone}`}>
          <Icon className="w-5 h-5" />
        </div>
        <div>
          <h2 className="text-lg font-semibold tracking-tight text-foreground leading-tight">
            {title}
          </h2>
          <p className="text-xs text-muted mt-0.5">{subtitle}</p>
        </div>
      </div>
      {action}
    </div>
  );
}

export function SettingsPage() {
  const qc = useQueryClient();
  const { profile, theme, applyTheme, refreshProfile, refreshStatus } = useAuth();
  const { bindings, refreshBindings } = useShortcuts();

  const [activeTab, setActiveTab] = useState<SettingsTabId>("business");
  const tabRefs = useRef<Partial<Record<SettingsTabId, HTMLButtonElement | null>>>({});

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

  const dailySkill = useMutation({ mutationFn: ipc.setDailySkill });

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

  const handleTabKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const idx = SETTINGS_TABS.findIndex((t) => t.id === activeTab);
    let nextIdx = -1;
    if (e.key === "ArrowDown" || e.key === "ArrowRight") {
      nextIdx = (idx + 1) % SETTINGS_TABS.length;
    } else if (e.key === "ArrowUp" || e.key === "ArrowLeft") {
      nextIdx = (idx - 1 + SETTINGS_TABS.length) % SETTINGS_TABS.length;
    } else if (e.key === "Home") {
      nextIdx = 0;
    } else if (e.key === "End") {
      nextIdx = SETTINGS_TABS.length - 1;
    }
    if (nextIdx >= 0) {
      e.preventDefault();
      const target = SETTINGS_TABS[nextIdx].id;
      setActiveTab(target);
      tabRefs.current[target]?.focus();
    }
  };

  const hasBankDetails = Boolean(bankName.trim() || bankAccount.trim() || bankIfsc.trim());
  const hasBackupIssue =
    backupList.isError ||
    snapshotList.isError ||
    recentBackups.some((b) => !b.manifestValid);

  return (
    <div className="max-w-5xl mx-auto pb-8">
      {/* Clean Page Title */}
      <div className="mb-6">
        <h1 className="text-2xl font-bold tracking-tight text-foreground">Business Settings</h1>
        <p className="text-sm text-muted mt-1">
          Pick a category on the left — only what you need, nothing cluttered.
        </p>
      </div>

      {/* 2-Pane Modern Settings Shell */}
      <div className="flex flex-col lg:flex-row gap-6 items-start">
        {/* Left Navigation Sidebar */}
        <aside className="w-full lg:w-60 shrink-0 lg:sticky lg:top-4">
          <div
            role="tablist"
            aria-label="Settings categories"
            aria-orientation="vertical"
            onKeyDown={handleTabKeyDown}
            className="flex lg:flex-col gap-1 overflow-x-auto lg:overflow-visible pb-2 lg:pb-0 custom-scrollbar"
          >
            {SETTINGS_TABS.map((tab) => {
              const Icon = tab.icon;
              const selected = activeTab === tab.id;
              const showHealthDot = tab.id === "health" && healthSummary;
              const showBackupWarn = tab.id === "backups" && hasBackupIssue;
              return (
                <button
                  key={tab.id}
                  ref={(el) => {
                    tabRefs.current[tab.id] = el;
                  }}
                  type="button"
                  role="tab"
                  id={`tab-${tab.id}`}
                  aria-selected={selected}
                  aria-controls={`panel-${tab.id}`}
                  tabIndex={selected ? 0 : -1}
                  onClick={() => setActiveTab(tab.id)}
                  className={`group flex items-center gap-3 px-3 py-2.5 rounded-xl text-left transition-all whitespace-nowrap lg:whitespace-normal shrink-0 border ${
                    selected
                      ? "bg-surface border-border shadow-sm text-foreground"
                      : "border-transparent text-muted hover:text-foreground hover:bg-surface/60"
                  }`}
                >
                  <span
                    className={`w-8 h-8 rounded-lg flex items-center justify-center shrink-0 transition-colors ${
                      selected
                        ? "bg-brand text-white shadow-sm"
                        : "bg-surface-hover/80 text-muted group-hover:text-foreground"
                    }`}
                  >
                    <Icon className="w-4 h-4" />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="flex items-center gap-1.5 text-sm font-medium leading-tight">
                      <span className="truncate">{tab.label}</span>
                      {showBackupWarn && (
                        <span
                          className="w-2 h-2 rounded-full bg-rose-500 shrink-0"
                          aria-label="Backup attention needed"
                        />
                      )}
                      {showHealthDot && (
                        <span
                          className={`w-2 h-2 rounded-full shrink-0 ${
                            healthSummary.lastIntegrityOk === false
                              ? "bg-rose-500"
                              : "bg-emerald-500"
                          }`}
                          aria-hidden="true"
                        />
                      )}
                    </span>
                    <span className="hidden md:block text-[11px] text-muted truncate mt-0.5">
                      {tab.desc}
                    </span>
                  </span>
                </button>
              );
            })}
          </div>

          {healthSummary && (
            <div className="hidden lg:flex items-center justify-between gap-2 mt-4 px-3 py-2.5 rounded-xl bg-surface/60 border border-border/60 text-[11px] text-muted">
              <span className="inline-flex items-center gap-1.5">
                <span
                  className={`w-1.5 h-1.5 rounded-full ${
                    healthSummary.lastIntegrityOk === false ? "bg-rose-500" : "bg-emerald-500"
                  }`}
                />
                {healthSummary.lastIntegrityOk === false ? "Check health" : "All systems ready"}
              </span>
              <span className="font-mono">v{healthSummary.appVersion}</span>
            </div>
          )}
        </aside>

        {/* Right Focused Content Canvas */}
        <div className="flex-1 min-w-0 w-full">
          {/* PANEL 1: BUSINESS */}
          <div
            role="tabpanel"
            id="panel-business"
            aria-labelledby="tab-business"
            hidden={activeTab !== "business"}
            className={activeTab === "business" ? "settings-panel-enter space-y-5" : "hidden"}
          >
            <form
              onSubmit={(e: FormEvent) => {
                e.preventDefault();
                saveProfileMut.mutate();
              }}
              className="space-y-5"
            >
              <PanelHeader
                icon={Building2}
                title="Business"
                subtitle="Details printed on your invoices, bills, and statements."
                action={
                  <button
                    type="submit"
                    disabled={saveProfileMut.isPending}
                    className="inline-flex items-center gap-2 px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold shadow-sm hover:opacity-95 active:scale-[0.98] transition disabled:opacity-50"
                  >
                    <Save className="w-4 h-4" />
                    {saveProfileMut.isPending ? "Saving…" : "Save Settings"}
                  </button>
                }
              />

              {/* Core Identity Card */}
              <div className={`${GROUP_CARD_CLS} p-5 space-y-4`}>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                  <div>
                    <label htmlFor="biz-name" className={LABEL_CLS}>
                      Business Name
                    </label>
                    <input
                      id="biz-name"
                      type="text"
                      value={name}
                      onChange={(e) => setName(e.target.value)}
                      className={FIELD_CLS}
                    />
                  </div>
                  <div>
                    <label htmlFor="biz-phone" className={LABEL_CLS}>
                      Phone
                    </label>
                    <input
                      id="biz-phone"
                      type="text"
                      value={phone}
                      onChange={(e) => setPhone(e.target.value)}
                      className={FIELD_CLS}
                    />
                  </div>
                  <div className="sm:col-span-2">
                    <label htmlFor="biz-address" className={LABEL_CLS}>
                      Address
                    </label>
                    <input
                      id="biz-address"
                      type="text"
                      value={address}
                      onChange={(e) => setAddress(e.target.value)}
                      className={FIELD_CLS}
                    />
                  </div>
                  <div>
                    <label htmlFor="biz-gstin" className={LABEL_CLS}>
                      GSTIN
                    </label>
                    <input
                      id="biz-gstin"
                      type="text"
                      value={gstNumber}
                      onChange={(e) => setGstNumber(e.target.value.toUpperCase())}
                      className={`${FIELD_CLS} font-mono`}
                    />
                  </div>
                  <div>
                    <label htmlFor="biz-gst-mode" className={LABEL_CLS}>
                      GST Mode
                    </label>
                    <select
                      id="biz-gst-mode"
                      value={gstRegType}
                      onChange={(e) => setGstRegType(e.target.value)}
                      className={FIELD_CLS}
                    >
                      <option value="REGULAR_ITC">Regular GST</option>
                      <option value="COMPOSITION">Composition</option>
                      <option value="UNREGISTERED">Unregistered (Non-GST)</option>
                    </select>
                  </div>
                </div>
              </div>

              {/* Optional Collapsible Details */}
              <div className={`${GROUP_CARD_CLS} divide-y divide-border-subtle`}>
                <details className="settings-disclosure group">
                  <summary className="px-5 py-4 flex items-center justify-between gap-3 hover:bg-surface-hover/50">
                    <span className="inline-flex items-center gap-2.5 text-sm font-medium text-foreground">
                      <ChevronRight className="w-4 h-4 text-muted transition-transform duration-200 group-open:rotate-90" />
                      <ReceiptText className="w-4 h-4 text-brand" />
                      Invoice numbering &amp; payment options
                    </span>
                    <span className="text-xs text-muted font-mono">
                      Next: {invoicePrefix}{invoiceNextSeq}
                    </span>
                  </summary>
                  <div className="px-5 pb-5 pt-3 grid grid-cols-1 sm:grid-cols-3 gap-4 border-t border-border-subtle bg-background/30">
                    <div>
                      <label htmlFor="inv-prefix" className={LABEL_CLS}>
                        Invoice Prefix
                      </label>
                      <input
                        id="inv-prefix"
                        type="text"
                        value={invoicePrefix}
                        onChange={(e) => setInvoicePrefix(e.target.value)}
                        className={FIELD_CLS}
                      />
                    </div>
                    <div>
                      <label htmlFor="inv-seq" className={LABEL_CLS}>
                        Next Sequence
                      </label>
                      <input
                        id="inv-seq"
                        type="number"
                        min={1}
                        value={invoiceNextSeq}
                        onChange={(e) => setInvoiceNextSeq(Number(e.target.value))}
                        className={FIELD_CLS}
                      />
                    </div>
                    <div>
                      <label htmlFor="fy-start" className={LABEL_CLS}>
                        FY Start Month
                      </label>
                      <input
                        id="fy-start"
                        type="number"
                        min={1}
                        max={12}
                        value={fyStartMonth}
                        onChange={(e) => setFyStartMonth(Number(e.target.value))}
                        className={FIELD_CLS}
                      />
                    </div>
                    <div className="sm:col-span-2">
                      <label htmlFor="pay-methods" className={LABEL_CLS}>
                        Payment Methods
                      </label>
                      <input
                        id="pay-methods"
                        type="text"
                        value={paymentMethodsText}
                        onChange={(e) => setPaymentMethodsText(e.target.value)}
                        placeholder="cash, bank, upi, cheque, other"
                        className={FIELD_CLS}
                      />
                    </div>
                    <div>
                      <label htmlFor="currency-sym" className={LABEL_CLS}>
                        Currency Symbol
                      </label>
                      <input
                        id="currency-sym"
                        type="text"
                        value={currencySymbol}
                        onChange={(e) => setCurrencySymbol(e.target.value)}
                        className={FIELD_CLS}
                      />
                    </div>
                  </div>
                </details>

                <details className="settings-disclosure group">
                  <summary className="px-5 py-4 flex items-center justify-between gap-3 hover:bg-surface-hover/50">
                    <span className="inline-flex items-center gap-2.5 text-sm font-medium text-foreground">
                      <ChevronRight className="w-4 h-4 text-muted transition-transform duration-200 group-open:rotate-90" />
                      <Landmark className="w-4 h-4 text-brand" />
                      Bank details for invoices
                    </span>
                    <span className="text-xs text-muted">
                      {hasBankDetails ? bankName || "Configured" : "Optional"}
                    </span>
                  </summary>
                  <div className="px-5 pb-5 pt-3 grid grid-cols-1 sm:grid-cols-2 gap-4 border-t border-border-subtle bg-background/30">
                    <div>
                      <label htmlFor="bank-name" className={LABEL_CLS}>
                        Bank Name
                      </label>
                      <input
                        id="bank-name"
                        type="text"
                        value={bankName}
                        onChange={(e) => setBankName(e.target.value)}
                        placeholder="e.g. State Bank of India"
                        className={FIELD_CLS}
                      />
                    </div>
                    <div>
                      <label htmlFor="bank-branch" className={LABEL_CLS}>
                        Branch
                      </label>
                      <input
                        id="bank-branch"
                        type="text"
                        value={bankBranch}
                        onChange={(e) => setBankBranch(e.target.value)}
                        placeholder="Branch name"
                        className={FIELD_CLS}
                      />
                    </div>
                    <div>
                      <label htmlFor="bank-acct" className={LABEL_CLS}>
                        Account Number
                      </label>
                      <input
                        id="bank-acct"
                        type="text"
                        value={bankAccount}
                        onChange={(e) => setBankAccount(e.target.value)}
                        placeholder="Account number"
                        className={`${FIELD_CLS} font-mono`}
                      />
                    </div>
                    <div>
                      <label htmlFor="bank-ifsc" className={LABEL_CLS}>
                        IFSC Code
                      </label>
                      <input
                        id="bank-ifsc"
                        type="text"
                        value={bankIfsc}
                        onChange={(e) => setBankIfsc(e.target.value.toUpperCase())}
                        placeholder="IFSC"
                        className={`${FIELD_CLS} font-mono`}
                      />
                    </div>
                  </div>
                </details>
              </div>
            </form>
          </div>

          {/* PANEL 2: PRODUCTS */}
          <div
            role="tabpanel"
            id="panel-products"
            aria-labelledby="tab-products"
            hidden={activeTab !== "products"}
            className={activeTab === "products" ? "settings-panel-enter space-y-5" : "hidden"}
          >
            <PanelHeader
              icon={Package}
              title="Products"
              subtitle="Save item names and default rates for faster billing (no stock tracking)."
              action={
                <span className="px-3 py-1 rounded-full bg-surface border border-border text-xs font-medium text-muted tabular-nums">
                  {catalog.length} saved
                </span>
              }
            />

            <form
              onSubmit={(e) => {
                e.preventDefault();
                upsertProdMut.mutate();
              }}
              className={`${GROUP_CARD_CLS} p-5 space-y-3`}
            >
              <div className="text-xs font-medium text-muted">Add or update a product</div>
              <div className="grid grid-cols-2 sm:grid-cols-6 gap-2.5">
                <input
                  type="text"
                  required
                  value={prodName}
                  onChange={(e) => setProdName(e.target.value)}
                  placeholder="Product name *"
                  className={`sm:col-span-2 ${FIELD_CLS}`}
                />
                <input
                  type="text"
                  value={prodUnit}
                  onChange={(e) => setProdUnit(e.target.value)}
                  placeholder="Unit (Pcs, Kg)"
                  className={FIELD_CLS}
                />
                <input
                  type="text"
                  inputMode="decimal"
                  value={prodPrice}
                  onChange={(e) => setProdPrice(e.target.value)}
                  placeholder="Sell Rate ₹"
                  className={FIELD_CLS}
                />
                <input
                  type="text"
                  inputMode="decimal"
                  value={prodCost}
                  onChange={(e) => setProdCost(e.target.value)}
                  placeholder="Cost ₹ (opt)"
                  className={FIELD_CLS}
                />
                <button
                  type="submit"
                  disabled={upsertProdMut.isPending}
                  className="inline-flex items-center justify-center gap-1.5 px-4 py-2.5 rounded-xl bg-brand text-white text-sm font-semibold hover:opacity-95 transition disabled:opacity-50"
                >
                  <Plus className="w-4 h-4" /> Add
                </button>
              </div>
            </form>

            {catalog.length === 0 ? (
              <div className="p-8 rounded-2xl bg-surface/50 border border-dashed border-border text-center text-sm text-muted">
                No saved products yet. Add your first item above for quick autocomplete.
              </div>
            ) : (
              <div className={`${GROUP_CARD_CLS} divide-y divide-border-subtle`}>
                {catalog.map((p) => (
                  <div
                    key={p.id}
                    className="px-5 py-3 flex items-center justify-between gap-4 text-sm hover:bg-surface-hover/40 transition-colors"
                  >
                    <div className="min-w-0">
                      <div className="font-medium text-foreground truncate">{p.name}</div>
                      <div className="text-xs text-muted">Per {p.unit}</div>
                    </div>
                    <div className="text-right shrink-0 tabular-nums">
                      <div className="font-semibold text-foreground">
                        {formatRupees(p.defaultSellPricePaise)}
                      </div>
                      {p.defaultDirectCostPaise != null && (
                        <div className="text-[11px] text-muted">
                          Cost {formatRupees(p.defaultDirectCostPaise)}
                        </div>
                      )}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>

          {/* PANEL 3: LOCAL BACKUPS */}
          <div
            role="tabpanel"
            id="panel-backups"
            aria-labelledby="tab-backups"
            hidden={activeTab !== "backups"}
            className={activeTab === "backups" ? "settings-panel-enter space-y-5" : "hidden"}
          >
            <PanelHeader
              icon={DatabaseBackup}
              title="Local Backups"
              subtitle="Hisab keeps the latest 3 verified managed recovery points in total, including pre-restore snapshots."
              action={
                <button
                  type="button"
                  onClick={() => createBackupMut.mutate()}
                  disabled={createBackupMut.isPending}
                  className="inline-flex items-center gap-2 px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold shadow-sm hover:opacity-95 active:scale-[0.98] transition disabled:opacity-50"
                >
                  <DatabaseBackup className="w-4 h-4" />
                  {createBackupMut.isPending ? "Creating…" : "Create Backup Now"}
                </button>
              }
            />

            {createBackupMut.isPending && (
              <div
                role="status"
                className="px-4 py-2.5 rounded-xl bg-brand/10 border border-brand/20 text-xs text-foreground"
              >
                {backupProgress?.operation === "backup"
                  ? backupProgress.phase
                  : "Waiting for backup access"}
                {backupProgress?.operation === "backup" &&
                  ` · ${Math.floor(backupProgress.elapsedMs / 1000)}s elapsed`}
              </div>
            )}

            {/* Schedule Card (row-based) */}
            <div className={`${GROUP_CARD_CLS} divide-y divide-border-subtle`}>
              <div className="px-5 py-4 flex flex-wrap items-center justify-between gap-4">
                <div>
                  <label className="inline-flex items-center gap-2.5 text-sm font-medium text-foreground cursor-pointer select-none">
                    <input
                      type="checkbox"
                      checked={autoBackup}
                      disabled={toggleAutoBackupMut.isPending}
                      onChange={(e) => toggleAutoBackupMut.mutate(e.target.checked)}
                      className="rounded border-input-border accent-brand w-4 h-4"
                    />
                    <span>Daily Auto-Backup</span>
                  </label>
                  <p className="text-xs text-muted mt-0.5 pl-6">
                    {autoBackup
                      ? profile?.lastAutoBackupAt
                        ? `Last run: ${profile.lastAutoBackupAt.slice(0, 16).replace("T", " ")} UTC`
                        : "Runs automatically once every day (catches up if app was closed)."
                      : "Turned off — pending cleanup still updates backups at the scheduled time."}
                  </p>
                </div>

                <div className="flex items-center gap-2">
                  <label className="inline-flex items-center gap-2 text-xs font-medium text-muted">
                    <span className="sr-only">Daily backup time</span>
                    <input
                      type="time"
                      aria-label="Daily backup time"
                      value={backupTime}
                      onChange={(e) => setBackupTime(e.target.value)}
                      required
                      className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-sm text-foreground tabular-nums"
                    />
                  </label>
                  <button
                    type="button"
                    disabled={saveProfileMut.isPending}
                    onClick={() => saveProfileMut.mutate()}
                    className="px-3 py-1.5 rounded-xl border border-border bg-background hover:bg-surface-hover text-xs font-medium transition disabled:opacity-50"
                  >
                    Save Time
                  </button>
                </div>
              </div>

              <div className="px-5 py-3 flex flex-wrap items-center justify-between gap-2 bg-background/30 text-xs">
                <div className="inline-flex items-center gap-2 min-w-0 text-muted">
                  <FolderOpen className="w-3.5 h-3.5 text-brand shrink-0" />
                  <span className="font-mono text-[11px] truncate">
                    {healthSummary?.backupsDir || "Loading folder path..."}
                  </span>
                </div>
                {healthSummary?.backupsDir && (
                  <button
                    type="button"
                    onClick={() => {
                      void navigator.clipboard?.writeText(healthSummary.backupsDir);
                      toast.success("Backup folder path copied");
                    }}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg border border-border bg-surface hover:bg-surface-hover text-[11px] text-muted shrink-0"
                  >
                    <Copy className="w-3 h-3" /> Copy Path
                  </button>
                )}
              </div>
            </div>

            {/* Regular Backups List */}
            <div className="space-y-2">
              <div className="flex items-center justify-between px-1 text-xs font-medium text-muted">
                <span>Regular Backups</span>
                <span className="tabular-nums">
                  {backupList.isSuccess ? `${recentBackups.length} / 3` : "—"}
                </span>
              </div>
              {backupList.isPending ? (
                <p role="status" className="p-4 rounded-2xl bg-surface border border-border text-xs text-muted">
                  Loading regular backups…
                </p>
              ) : backupList.isError ? (
                <div role="alert" className="p-4 rounded-2xl bg-amber-500/10 border border-amber-500/25 space-y-1.5 text-xs text-amber-800 dark:text-amber-300">
                  <p>Could not read regular backups. Check access to the backup folder.</p>
                  <button type="button" className="font-semibold underline" onClick={() => void backupList.refetch()}>
                    Retry regular backups
                  </button>
                </div>
              ) : recentBackups.length === 0 ? (
                <div className="p-5 rounded-2xl bg-surface/50 border border-dashed border-border text-xs text-muted text-center">
                  No backups created yet. Click &quot;Create Backup Now&quot; to create one.
                </div>
              ) : (
                <div className={`${GROUP_CARD_CLS} divide-y divide-border-subtle`}>
                  {recentBackups.map((b) => (
                    <div
                      key={b.backupId}
                      className="px-5 py-3.5 flex items-center justify-between gap-3 text-xs"
                    >
                      <div className="min-w-0">
                        <div className="font-medium text-sm text-foreground truncate">{b.backupId}</div>
                        <div className="text-muted mt-0.5 tabular-nums">
                          {formatDateTimeDDMMYYYY(b.createdAt)} • {(b.dbSizeBytes / 1024).toFixed(0)} KB •{" "}
                          <span className={b.manifestValid ? "text-emerald-700 dark:text-emerald-400" : "text-rose-700 dark:text-rose-400 font-medium"}>
                            {b.manifestValid ? "Database checksum matched" : "Verification failed"}
                          </span>
                        </div>
                      </div>
                      {b.manifestValid && (
                        <button
                          type="button"
                          onClick={() => openRestoreConfirm(b.path, b.backupId, "backup")}
                          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-amber-500/15 text-amber-800 dark:text-amber-400 hover:bg-amber-500/25 font-medium shrink-0 transition"
                        >
                          <ArchiveRestore className="w-3.5 h-3.5" /> Restore
                        </button>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </div>

            {/* Pre-Restore Snapshots List */}
            <div className="space-y-2">
              <div className="flex items-center justify-between px-1 text-xs font-medium text-muted">
                <span className="inline-flex items-center gap-1.5">
                  <History className="w-3.5 h-3.5" /> Pre-Restore Snapshots
                </span>
                <span className="tabular-nums">
                  {snapshotList.isSuccess ? `${recentRestores.length} / 3` : "—"}
                </span>
              </div>
              {snapshotList.isPending ? (
                <p role="status" className="p-4 rounded-2xl bg-surface border border-border text-xs text-muted">
                  Loading pre-restore snapshots…
                </p>
              ) : snapshotList.isError ? (
                <div role="alert" className="p-4 rounded-2xl bg-amber-500/10 border border-amber-500/25 space-y-1.5 text-xs text-amber-500">
                  <p>Could not read pre-restore snapshots. Check access to the backup folder.</p>
                  <button type="button" className="font-semibold underline" onClick={() => void snapshotList.refetch()}>
                    Retry pre-restore snapshots
                  </button>
                </div>
              ) : recentRestores.length === 0 ? (
                <div className="p-5 rounded-2xl bg-surface/50 border border-dashed border-border text-xs text-muted text-center">
                  No restore snapshots yet. Hisab automatically saves your previous database here before every restore.
                </div>
              ) : (
                <div className={`${GROUP_CARD_CLS} divide-y divide-border-subtle`}>
                  {recentRestores.map((r) => (
                    <div
                      key={r.snapshotId}
                      className="px-5 py-3.5 flex items-center justify-between gap-3 text-xs"
                    >
                      <div className="min-w-0">
                        <div className="font-medium text-sm text-foreground truncate">{r.snapshotId}</div>
                        <div className="text-muted mt-0.5 tabular-nums">
                          {formatDateTimeDDMMYYYY(r.createdAt)} • {(r.dbSizeBytes / 1024).toFixed(0)} KB •{" "}
                          {r.valid ? "Pre-Restore Snapshot" : "Incomplete"}
                        </div>
                      </div>
                      {r.valid && (
                        <button
                          type="button"
                          onClick={() => openRestoreConfirm(r.path, r.snapshotId, "pre_restore")}
                          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-amber-500/15 text-amber-500 hover:bg-amber-500/25 font-medium shrink-0 transition"
                        >
                          <ArchiveRestore className="w-3.5 h-3.5" /> Restore
                        </button>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </div>

            {/* Quiet Advanced Disclosure */}
            <details className="settings-disclosure group rounded-2xl bg-surface border border-border/80">
              <summary className="px-5 py-3.5 flex items-center gap-2 text-xs font-medium text-muted hover:text-foreground rounded-2xl">
                <ChevronRight className="w-4 h-4 transition-transform duration-200 group-open:rotate-90" />
                More options (restore from folder path &amp; JSON summary)
              </summary>
              <div className="px-5 pb-5 pt-3 border-t border-border-subtle space-y-3 text-xs bg-background/30">
                <div className="flex flex-wrap gap-2">
                  <input
                    type="text"
                    value={restorePath}
                    onChange={(e) => setRestorePath(e.target.value)}
                    placeholder="Paste backup folder path to restore..."
                    className="flex-1 min-w-[200px] px-3.5 py-2 rounded-xl bg-input border border-input-border text-xs"
                  />
                  <button
                    type="button"
                    disabled={!restorePath.trim() || restoreMut.isPending}
                    onClick={() =>
                      openRestoreConfirm(restorePath.trim(), restorePath.trim(), "custom")
                    }
                    className="px-4 py-2 rounded-xl bg-amber-600 hover:bg-amber-500 text-white text-xs font-semibold disabled:opacity-60"
                  >
                    Restore Path
                  </button>
                </div>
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
                  className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl border border-border bg-surface hover:bg-surface-hover text-xs font-medium"
                >
                  <Download className="w-3.5 h-3.5" /> Export JSON summary (transaction counts, not a backup)
                </button>
              </div>
            </details>
          </div>

          {/* PANEL 4: CLOUD BACKUP */}
          <div
            role="tabpanel"
            id="panel-cloud"
            aria-labelledby="tab-cloud"
            hidden={activeTab !== "cloud"}
            className={activeTab === "cloud" ? "settings-panel-enter" : "hidden"}
          >
            <CloudBackupSection />
          </div>

          {/* PANEL 5: SECURITY & APPEARANCE */}
          <div
            role="tabpanel"
            id="panel-security"
            aria-labelledby="tab-security"
            hidden={activeTab !== "security"}
            className={activeTab === "security" ? "settings-panel-enter space-y-5" : "hidden"}
          >
            <PanelHeader
              icon={ShieldCheck}
              title="Security"
              subtitle="Appearance, login PIN, keyboard shortcuts and AI entry."
            />

            <div className={`${GROUP_CARD_CLS} divide-y divide-border-subtle`}>
              {/* Theme Row */}
              <div className="px-5 py-4 flex flex-wrap items-center justify-between gap-4">
                <div>
                  <div className="text-sm font-medium text-foreground">Appearance</div>
                  <div className="text-xs text-muted mt-0.5">
                    Pick Light, Dark, or match your computer.
                  </div>
                </div>
                <div
                  role="group"
                  aria-label="Theme"
                  className="inline-flex p-1 rounded-xl bg-background border border-border gap-1"
                >
                  {THEME_OPTIONS.map((opt) => {
                    const Icon = opt.icon;
                    const selected = theme === opt.value;
                    return (
                      <button
                        key={opt.value}
                        type="button"
                        aria-pressed={selected}
                        onClick={() => void applyTheme(opt.value, true)}
                        className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium transition ${
                          selected
                            ? "bg-brand text-white shadow-sm"
                            : "text-muted hover:text-foreground hover:bg-surface-hover"
                        }`}
                      >
                        <Icon className="w-3.5 h-3.5" />
                        {opt.label}
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Change PIN Form */}
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  changePinMut.mutate();
                }}
                className="p-5 space-y-3"
              >
                <div>
                  <div className="text-sm font-medium text-foreground">Change PIN / Password</div>
                  <div className="text-xs text-muted mt-0.5">
                    Minimum 6 characters. Required every time Hisab opens.
                  </div>
                </div>
                <div className="flex flex-wrap items-end gap-3">
                  <div className="flex-1 min-w-[160px]">
                    <label htmlFor="cur-pin" className={LABEL_CLS}>
                      Current PIN
                    </label>
                    <input
                      id="cur-pin"
                      type="password"
                      required
                      value={curPin}
                      onChange={(e) => setCurPin(e.target.value)}
                      placeholder="Current PIN"
                      className={FIELD_CLS}
                    />
                  </div>
                  <div className="flex-1 min-w-[160px]">
                    <label htmlFor="new-pin" className={LABEL_CLS}>
                      New PIN (6+)
                    </label>
                    <input
                      id="new-pin"
                      type="password"
                      required
                      minLength={6}
                      value={newPin}
                      onChange={(e) => setNewPin(e.target.value)}
                      placeholder="New PIN (6+)"
                      className={FIELD_CLS}
                    />
                  </div>
                  <button
                    type="submit"
                    disabled={changePinMut.isPending}
                    className="px-5 py-2.5 rounded-xl bg-brand text-white text-sm font-semibold hover:opacity-95 transition disabled:opacity-50 shrink-0 whitespace-nowrap"
                  >
                    {changePinMut.isPending ? "Updating…" : "Update PIN"}
                  </button>
                </div>
              </form>

              <div className="px-5 py-4 flex flex-wrap items-center justify-between gap-3">
                <div className="flex-1 min-w-[220px]">
                  <div className="text-sm font-medium text-foreground">AI daily entry</div>
                  <p className="text-xs text-muted mt-1">
                    Add Hisab instructions to Codex, Claude Code and Antigravity for this Windows user.
                    No records are shared. Screen control requires separate access.
                  </p>
                  {dailySkill.isError && <p role="alert" className="text-xs text-red-500 mt-2">{parseIpcError(dailySkill.error)}</p>}
                  {dailySkill.isSuccess && (
                    <p role="status" className="text-xs text-foreground mt-2">
                      {dailySkill.data.length
                        ? `Could not ${dailySkill.variables ? "install" : "remove"} for ${dailySkill.data.join(", ")}. Check permissions or a different existing skill.`
                        : dailySkill.variables
                          ? "Skill installed. Restart your assistant and ask it to enter a Hisab sheet."
                          : "Skill removed. Restart your assistant."}
                    </p>
                  )}
                </div>
                <div className="flex gap-2">
                  <button type="button" disabled={dailySkill.isPending} onClick={() => dailySkill.mutate(false)}
                    className="px-3 py-2 text-xs font-medium text-muted hover:text-foreground disabled:opacity-50">
                    Remove skill
                  </button>
                  <button type="button" disabled={dailySkill.isPending} onClick={() => dailySkill.mutate(true)}
                    className="px-3 py-2 text-xs font-semibold rounded-xl bg-brand text-white hover:opacity-95 disabled:opacity-50">
                    Install AI skill
                  </button>
                </div>
              </div>

              {/* Shortcuts Row */}
              <div className="px-5 py-4 flex flex-wrap items-center justify-between gap-3">
                <div className="flex items-center gap-2.5">
                  <Keyboard className="w-4 h-4 text-brand shrink-0" />
                  <div>
                    <div className="text-sm font-medium text-foreground">Keyboard Shortcuts</div>
                    <div className="text-xs text-muted">
                      {bindings.length} configured • Press F1 anytime to view all.
                    </div>
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() =>
                    void ipc
                      .resetShortcuts()
                      .then(refreshBindings)
                      .then(() => toast.success("Shortcuts reset"))
                  }
                  className="px-3 py-1.5 rounded-xl border border-border bg-background hover:bg-surface-hover text-xs font-medium text-foreground transition"
                >
                  Reset defaults
                </button>
              </div>
            </div>
          </div>

          {/* PANEL 6: SYSTEM HEALTH */}
          <div
            role="tabpanel"
            id="panel-health"
            aria-labelledby="tab-health"
            hidden={activeTab !== "health"}
            className={activeTab === "health" ? "settings-panel-enter space-y-5" : "hidden"}
          >
            <PanelHeader
              icon={Activity}
              tone="emerald"
              title="System Health"
              subtitle="Live database size, available disk space, and on-demand integrity checks."
              action={
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => void refetchHealth()}
                    disabled={healthFetching}
                    className="px-3.5 py-2 rounded-xl border border-border bg-surface hover:bg-surface-hover text-xs font-medium disabled:opacity-50"
                  >
                    {healthFetching ? "Refreshing..." : "Refresh Stats"}
                  </button>
                  <button
                    type="button"
                    onClick={() => integrityMut.mutate()}
                    disabled={integrityMut.isPending}
                    className="px-3.5 py-2 rounded-xl bg-brand text-white text-xs font-semibold hover:opacity-95 disabled:opacity-50"
                  >
                    {integrityMut.isPending ? "Checking..." : "Run Integrity Check"}
                  </button>
                </div>
              }
            />

            {healthSummary && (
              <>
                <div className="grid grid-cols-2 sm:grid-cols-4 gap-3.5">
                  <div className={`${GROUP_CARD_CLS} p-4`}>
                    <div className="text-[11px] font-medium text-muted">Database + WAL</div>
                    <div className="text-lg font-bold text-foreground mt-1 tabular-nums">
                      {((healthSummary.dbSizeBytes + healthSummary.walSizeBytes) / (1024 * 1024)).toFixed(2)} MB
                    </div>
                  </div>
                  <div className={`${GROUP_CARD_CLS} p-4`}>
                    <div className="text-[11px] font-medium text-muted">
                      Attachments ({healthSummary.attachmentCount})
                    </div>
                    <div className="text-lg font-bold text-foreground mt-1 tabular-nums">
                      {(healthSummary.attachmentBytes / (1024 * 1024)).toFixed(2)} MB
                    </div>
                  </div>
                  <div className={`${GROUP_CARD_CLS} p-4`}>
                    <div className="text-[11px] font-medium text-muted">Financial Records</div>
                    <div className="text-lg font-bold text-foreground mt-1 tabular-nums">
                      {healthSummary.transactionCount.toLocaleString("en-IN")}
                    </div>
                  </div>
                  <div className={`${GROUP_CARD_CLS} p-4`}>
                    <div className="text-[11px] font-medium text-muted">Available Disk Space</div>
                    <div className="text-lg font-bold text-foreground mt-1 tabular-nums">
                      {healthSummary.availableDiskBytes != null
                        ? `${(healthSummary.availableDiskBytes / (1024 * 1024 * 1024)).toFixed(1)} GB`
                        : "Unavailable"}
                    </div>
                  </div>
                </div>

                <div className={`${GROUP_CARD_CLS} divide-y divide-border-subtle text-sm`}>
                  <div className="px-5 py-3.5 flex items-center justify-between gap-2">
                    <span className="text-muted">Overall status</span>
                    <span
                      className={`px-2.5 py-0.5 rounded-full text-xs font-medium ${
                        healthSummary.lastIntegrityOk === false
                          ? "bg-rose-500/15 text-rose-700 dark:text-rose-400"
                          : "bg-emerald-500/15 text-emerald-700 dark:text-emerald-400"
                      }`}
                    >
                      {healthSummary.lastIntegrityOk === false ? "Attention Needed" : "Healthy"}
                    </span>
                  </div>
                  <div className="px-5 py-3.5 flex items-center justify-between gap-2">
                    <span className="text-muted">Customers &amp; Invoices</span>
                    <span className="font-medium text-foreground tabular-nums">
                      {healthSummary.customerCount.toLocaleString("en-IN")} customers •{" "}
                      {healthSummary.invoiceCount.toLocaleString("en-IN")} invoices
                    </span>
                  </div>
                  <div className="px-5 py-3.5 flex items-center justify-between gap-2">
                    <span className="text-muted">Local backups</span>
                    <span className="font-medium text-foreground tabular-nums">
                      {backupList.isSuccess && snapshotList.isSuccess
                        ? `${healthSummary.localBackupCount} (${(healthSummary.localBackupBytes / (1024 * 1024)).toFixed(2)} MB)`
                        : "Unavailable"}
                    </span>
                  </div>
                  <div className="px-5 py-3.5 flex items-center justify-between gap-2">
                    <span className="text-muted">Last integrity check</span>
                    <span className="font-medium text-foreground">
                      {healthSummary.lastIntegrityCheckAt
                        ? `${formatDateTimeDDMMYYYY(healthSummary.lastIntegrityCheckAt)} (${healthSummary.lastIntegrityOk ? "OK" : "Issues"})`
                        : "Not run yet (on demand)"}
                    </span>
                  </div>
                  <div className="px-5 py-3.5 flex items-center justify-between gap-2">
                    <span className="text-muted">Version</span>
                    <span className="font-mono text-xs text-foreground">
                      App v{healthSummary.appVersion} • Schema v{healthSummary.schemaVersion}
                    </span>
                  </div>
                </div>

                {healthSummary.cloudProviders.length > 0 && (
                  <div className="flex flex-wrap gap-2">
                    {healthSummary.cloudProviders.map((cp) => (
                      <div
                        key={cp.provider}
                        className="px-3.5 py-2 rounded-xl bg-surface border border-border/80 text-xs"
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
              <div className={`${GROUP_CARD_CLS} p-5 text-xs space-y-1`}>
                <div className="font-semibold text-sm text-foreground">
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
        </div>
      </div>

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
          <div className="p-3.5 rounded-xl bg-amber-500/10 border border-amber-500/30 text-xs text-amber-800 dark:text-amber-300 flex items-start gap-2.5">
            <ShieldAlert className="w-4 h-4 shrink-0 mt-0.5 text-amber-600 dark:text-amber-400" />
            <div className="space-y-1">
              <div className="font-semibold text-amber-900 dark:text-amber-200">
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
            <div className="p-3 rounded-xl bg-background border border-border text-xs space-y-0.5">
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
              className="block text-xs font-medium text-muted mb-1.5"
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
              className={FIELD_CLS}
            />
          </div>

          <div>
            <label
              htmlFor="restore-confirm-input"
              className="block text-xs font-medium text-muted mb-1.5"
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
              className={`${FIELD_CLS} font-mono`}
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
              className="px-4 py-2 rounded-xl bg-amber-600 hover:bg-amber-500 text-white text-xs font-semibold disabled:opacity-60"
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
