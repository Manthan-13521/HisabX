import { useEffect, useState, type FormEvent } from "react";
import { useSearchParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  CalendarCheck,
  CheckCheck,
  Edit2,
  FileText,
  IndianRupee,
  Loader2,
  Plus,
  Search,
  SlidersHorizontal,
  Trash2,
  Wallet,
} from "lucide-react";
import toast from "react-hot-toast";
import {
  currentMonthIST,
  formatDateDDMMYYYY,
  formatRupees,
  ipc,
  parseIpcError,
  rupeesToPaise,
  type AttendanceStatus,
  type PaymentMethod,
  type PayrollRegisterWorkerRow,
} from "../lib/ipc";
import { useAuth } from "../lib/auth";
import { Modal } from "../components/common/Modal";
import { ManageWorkerRecordsModal } from "../components/payroll/ManageWorkerRecordsModal";
import { ExportActionButtons } from "../components/common/ExportActionButtons";
import { useDebouncedValue } from "../hooks/useDebouncedValue";
import {
  BulkAttendanceModal,
  GiveAdvanceModal,
  PayWagesModal,
  WorkerPayrollDetailModal,
  WorkerWageRateModal,
} from "../components/payroll/PayrollModals";

const CYCLE_ORDER: AttendanceStatus[] = ["unmarked", "present", "half_day", "absent"];

function nextAttendanceStatus(cur: AttendanceStatus): AttendanceStatus {
  const idx = CYCLE_ORDER.indexOf(cur);
  return CYCLE_ORDER[(idx + 1) % CYCLE_ORDER.length];
}

function formatPayableDays(payableDaysX2: number): string {
  if (payableDaysX2 % 2 === 0) return `${payableDaysX2 / 2}`;
  return `${Math.floor(payableDaysX2 / 2)}.5`;
}

function cellAppearance(status: AttendanceStatus, isToday: boolean) {
  const ring = isToday ? "ring-1 ring-brand/60" : "";
  switch (status) {
    case "present":
      return {
        label: "P",
        title: "Present (100% rate) — Click to change",
        cls: `bg-emerald-500/20 text-emerald-700 dark:text-emerald-400 border-emerald-500/40 hover:bg-emerald-500/30 font-bold ${ring}`,
      };
    case "half_day":
      return {
        label: "H",
        title: "Half Day (50% rate) — Click to change",
        cls: `bg-amber-500/20 text-amber-800 dark:text-amber-400 border-amber-500/40 hover:bg-amber-500/30 font-bold ${ring}`,
      };
    case "absent":
      return {
        label: "A",
        title: "Absent (₹0) — Click to change",
        cls: `bg-rose-500/20 text-rose-700 dark:text-rose-400 border-rose-500/40 hover:bg-rose-500/30 font-bold ${ring}`,
      };
    default:
      return {
        label: "–",
        title: "Unmarked — Click to mark Present",
        cls: `bg-background/70 text-muted border-border/70 hover:border-brand/50 hover:text-foreground ${ring}`,
      };
  }
}

export function LabourPage() {
  const [searchParams, setSearchParams] = useSearchParams();
  const qc = useQueryClient();
  const { profile } = useAuth();

  const [selectedMonth, setSelectedMonth] = useState(currentMonthIST());
  const [search, setSearch] = useState("");
  const debouncedSearch = useDebouncedValue(search, 280);

  // Worker add / edit modal
  const [workerOpen, setWorkerOpen] = useState(false);
  const [editing, setEditing] = useState<PayrollRegisterWorkerRow | null>(null);
  const [wName, setWName] = useState("");
  const [wRole, setWRole] = useState("");
  const [wPhone, setWPhone] = useState("");
  const [wType, setWType] = useState<"DAILY" | "MONTHLY">("DAILY");
  const [wSalary, setWSalary] = useState("");
  const [wNotes, setWNotes] = useState("");

  // Workflow modals
  const [bulkOpen, setBulkOpen] = useState(false);
  const [payOpen, setPayOpen] = useState(false);
  const [payInitialWorkerId, setPayInitialWorkerId] = useState<string | null>(null);
  const [advOpen, setAdvOpen] = useState(false);
  const [advInitialWorkerId, setAdvInitialWorkerId] = useState<string | null>(null);
  const [rateWorker, setRateWorker] = useState<PayrollRegisterWorkerRow | null>(null);
  const [detailWorkerId, setDetailWorkerId] = useState<string | null>(null);
  const [manageWorker, setManageWorker] = useState<{ id: string; name: string } | null>(null);

  useEffect(() => {
    if (searchParams.get("shortcut") === "new") {
      openCreateWorker();
      setSearchParams({}, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  const { data: register, isLoading } = useQuery({
    queryKey: ["payroll-register", selectedMonth, debouncedSearch],
    queryFn: () =>
      ipc.getPayrollRegister({
        month: selectedMonth,
        search: debouncedSearch.trim() || undefined,
      }),
  });

  function openCreateWorker() {
    setEditing(null);
    setWName("");
    setWRole("");
    setWPhone("");
    setWType("DAILY");
    setWSalary("");
    setWNotes("");
    setWorkerOpen(true);
  }

  function openEditWorker(w: PayrollRegisterWorkerRow) {
    setEditing(w);
    setWName(w.name);
    setWRole(w.role);
    setWPhone(w.phone);
    setWType(w.wageType);
    setWSalary((w.currentDailyRatePaise / 100).toFixed(2).replace(/\.00$/, ""));
    setWNotes(w.notes);
    setWorkerOpen(true);
  }

  const invalidateAll = () => {
    qc.invalidateQueries({ queryKey: ["payroll-register"] });
    qc.invalidateQueries({ queryKey: ["payroll-list"] });
    qc.invalidateQueries({ queryKey: ["worker-payroll-detail"] });
    qc.invalidateQueries({ queryKey: ["bulk-att-date"] });
    qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    qc.invalidateQueries({ queryKey: ["hisab-analysis"] });
  };

  const saveWorkerMut = useMutation({
    mutationFn: async () => {
      const salaryPaise = rupeesToPaise(wSalary);
      if (editing) {
        await ipc.updateLabourStaff({
          id: editing.id,
          name: wName,
          role: wRole,
          phone: wPhone,
          wageType: wType,
          salaryPaise,
          notes: wNotes,
        });
      } else {
        await ipc.createLabourStaff({
          name: wName,
          role: wRole,
          phone: wPhone,
          wageType: wType,
          salaryPaise,
          notes: wNotes,
        });
      }
    },
    onSuccess: () => {
      toast.success(editing ? "Worker updated" : "Worker added");
      setWorkerOpen(false);
      invalidateAll();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const archiveMut = useMutation({
    mutationFn: (id: string) => ipc.archiveLabourStaff(id),
    onSuccess: () => {
      toast.success("Worker archived");
      invalidateAll();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const cellAttMut = useMutation({
    mutationFn: ({
      labourId,
      date,
      status,
    }: {
      labourId: string;
      date: string;
      status: AttendanceStatus;
    }) => ipc.markAttendance({ date, records: [{ labourId, status }] }),
    onSuccess: () => {
      invalidateAll();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const markAllPresentMut = useMutation({
    mutationFn: (targetDate: string) =>
      ipc.markAttendance({
        date: targetDate,
        records: (register?.workers ?? []).map((w) => ({
          labourId: w.id,
          status: "present",
        })),
      }),
    onSuccess: (count, targetDate) => {
      toast.success(`Marked all ${count} worker(s) present for ${targetDate}`);
      invalidateAll();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const paymentMethods = (profile?.paymentMethods?.length
    ? profile.paymentMethods
    : ["cash", "bank", "upi", "cheque", "other"]) as PaymentMethod[];

  const activeMonths = register?.activeMonths ?? [];
  const summary = register?.summary;
  const workers = register?.workers ?? [];
  const daysInMonth = register?.daysInMonth ?? 30;
  const activeMonthMeta = activeMonths.find((m) => m.month === (register?.selectedMonth ?? selectedMonth));
  const todayDate = register?.todayDate ?? `${currentMonthIST()}-01`;
  const todayDay = register?.todayDay ?? null;

  return (
    <div className="space-y-5">
      {/* Header & Top Action Bar */}
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-foreground">Payroll & Attendance</h1>
          <p className="text-xs text-muted mt-0.5">
            3-month daily attendance register with automatic wages, advance adjustments & carry-forward
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => setBulkOpen(true)}
            className="px-3.5 py-2 rounded-xl bg-brand text-white text-sm font-semibold flex items-center gap-1.5 shadow-sm"
          >
            <CalendarCheck className="w-4 h-4" /> Mark Today&apos;s Attendance
          </button>
          <button
            type="button"
            onClick={() => {
              setPayInitialWorkerId(null);
              setPayOpen(true);
            }}
            disabled={workers.length === 0}
            className="px-3.5 py-2 rounded-xl bg-emerald-600 text-white text-sm font-semibold flex items-center gap-1.5 disabled:opacity-50"
          >
            <IndianRupee className="w-4 h-4" /> Pay Wages
          </button>
          <button
            type="button"
            onClick={() => {
              setAdvInitialWorkerId(null);
              setAdvOpen(true);
            }}
            disabled={workers.length === 0}
            className="px-3.5 py-2 rounded-xl bg-amber-600 text-white text-sm font-semibold flex items-center gap-1.5 disabled:opacity-50"
          >
            <Wallet className="w-4 h-4" /> Give Advance
          </button>
          <button
            type="button"
            onClick={openCreateWorker}
            className="px-3.5 py-2 rounded-xl border border-border bg-surface text-foreground hover:bg-surface-hover text-sm font-semibold flex items-center gap-1.5"
          >
            <Plus className="w-4 h-4" /> Add Worker
          </button>
          <ExportActionButtons
            compact
            onExport={(kind) =>
              kind === "xlsx"
                ? ipc.exportPayrollRegisterXlsx(register?.selectedMonth ?? selectedMonth)
                : ipc.exportPayrollRegisterPdf(register?.selectedMonth ?? selectedMonth)
            }
          />
        </div>
      </div>

      {/* Retention Warning (if any) */}
      {summary?.retentionWarning && (
        <div className="flex items-start gap-2.5 p-3 rounded-xl bg-amber-500/10 border border-amber-500/40 text-xs text-amber-800 dark:text-amber-300">
          <AlertTriangle className="w-4 h-4 text-amber-600 dark:text-amber-400 shrink-0 mt-0.5" />
          <div>
            <span className="font-semibold">Attendance Retention Notice:</span>{" "}
            {summary.retentionWarning}
          </div>
        </div>
      )}

      {/* Dashboard Summary Cards */}
      <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-3">
        <div className="p-3.5 rounded-2xl bg-surface border border-border">
          <div className="text-[11px] uppercase tracking-wide text-muted">Active Workers</div>
          <div className="text-xl font-bold mt-1 tabular-nums">
            {summary?.totalActiveWorkers ?? 0}
          </div>
        </div>
        <div className="p-3.5 rounded-2xl bg-surface border border-border">
          <div className="text-[11px] uppercase tracking-wide text-muted">Present Today</div>
          <div className="text-xl font-bold text-emerald-700 dark:text-emerald-400 mt-1 tabular-nums">
            {summary ? `${summary.presentToday + summary.halfDayToday}/${summary.totalActiveWorkers}` : "0/0"}
          </div>
          {summary && summary.halfDayToday > 0 && (
            <div className="text-[11px] text-amber-700 dark:text-amber-400 mt-0.5">
              incl. {summary.halfDayToday} half day
            </div>
          )}
        </div>
        <div className="p-3.5 rounded-2xl bg-surface border border-border">
          <div className="text-[11px] uppercase tracking-wide text-muted">Absent / Unmarked</div>
          <div className="text-xl font-bold mt-1 tabular-nums">
            <span className="text-rose-500">{summary?.absentToday ?? 0}A</span>
            <span className="text-muted mx-1.5">/</span>
            <span className="text-muted">{summary?.unmarkedToday ?? 0}–</span>
          </div>
        </div>
        <div className="p-3.5 rounded-2xl bg-surface border border-border">
          <div className="text-[11px] uppercase tracking-wide text-muted">Month Earned</div>
          <div className="text-xl font-bold mt-1 tabular-nums">
            {formatRupees(summary?.currentMonthEarnedPaise ?? 0)}
          </div>
        </div>
        <div className="p-3.5 rounded-2xl bg-surface border border-border">
          <div className="text-[11px] uppercase tracking-wide text-muted">Outstanding Wages</div>
          <div className="text-xl font-bold text-rose-500 mt-1 tabular-nums">
            {formatRupees(summary?.totalOutstandingWagesPaise ?? 0)}
          </div>
        </div>
        <div className="p-3.5 rounded-2xl bg-surface border border-border min-w-0">
          <div className="text-[11px] uppercase tracking-wide text-muted">Worker Advances</div>
          <div className="text-xl font-bold text-amber-700 dark:text-amber-400 mt-1 tabular-nums">
            {formatRupees(summary?.totalWorkerAdvancesPaise ?? 0)}
          </div>
        </div>
      </div>

      {/* Three-Month Attendance Register Card */}
      <div className="bg-surface border border-border rounded-2xl overflow-hidden">
        {/* Month Tabs + Legend + Search Bar */}
        <div className="p-4 border-b border-border space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-3">
            {/* 3 Clearly Visible Month Tabs */}
            <div className="inline-flex rounded-xl bg-background p-1 border border-border gap-1" role="tablist" aria-label="Three-month attendance register months">
              {activeMonths.map((tab) => {
                const isSelected = tab.month === (register?.selectedMonth ?? selectedMonth);
                return (
                  <button
                    key={tab.month}
                    type="button"
                    role="tab"
                    aria-selected={isSelected}
                    onClick={() => setSelectedMonth(tab.month)}
                    className={`px-3.5 py-1.5 rounded-lg text-xs font-semibold transition ${
                      isSelected
                        ? "bg-brand text-white shadow-sm"
                        : "text-muted hover:text-foreground"
                    }`}
                  >
                    {tab.label}
                    {tab.isCurrent ? " (Current)" : ""}
                  </button>
                );
              })}
            </div>

            <div className="flex flex-wrap items-center gap-3 text-xs">
              <div className="flex items-center gap-2.5 px-3 py-1.5 rounded-xl bg-background border border-border">
                <span className="inline-flex items-center gap-1">
                  <span className="w-2.5 h-2.5 rounded-full bg-emerald-500" />
                  <span className="font-semibold text-emerald-400">P</span> Present
                </span>
                <span className="inline-flex items-center gap-1">
                  <span className="w-2.5 h-2.5 rounded-full bg-amber-500" />
                  <span className="font-semibold text-amber-400">H</span> Half day
                </span>
                <span className="inline-flex items-center gap-1">
                  <span className="w-2.5 h-2.5 rounded-full bg-rose-500" />
                  <span className="font-semibold text-rose-400">A</span> Absent
                </span>
                <span className="inline-flex items-center gap-1 text-muted">
                  <span className="w-2.5 h-2.5 rounded-full bg-slate-500/60" />
                  <span>–</span> Unmarked
                </span>
              </div>

              {todayDay && workers.length > 0 && (
                <button
                  type="button"
                  disabled={markAllPresentMut.isPending}
                  onClick={() => markAllPresentMut.mutate(todayDate)}
                  className="px-3 py-1.5 rounded-xl bg-emerald-600/15 text-emerald-400 border border-emerald-500/30 hover:bg-emerald-600/25 font-semibold inline-flex items-center gap-1.5"
                >
                  <CheckCheck className="w-3.5 h-3.5" />
                  Mark everyone present — Day {todayDay}
                </button>
              )}
            </div>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="relative flex-1 min-w-60 max-w-sm">
              <Search className="w-3.5 h-3.5 text-muted absolute left-3 top-2.5" />
              <input
                type="search"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder="Search worker by name, role or mobile..."
                className="w-full pl-8 pr-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
              />
            </div>
            <div className="text-[11px] text-muted">
              {activeMonthMeta ? `${activeMonthMeta.label} (${daysInMonth} days)` : selectedMonth} • Click any date cell to cycle status (– → P → H → A)
            </div>
          </div>
        </div>

        {/* Sticky Attendance & Wage Matrix */}
        <div className="overflow-x-auto custom-scrollbar" role="region" aria-label="Monthly Attendance & Wage Register">
          <table className="w-full text-xs text-left border-collapse">
            <thead className="bg-surface-hover/90 text-[11px] text-muted uppercase sticky top-0 z-20">
              <tr>
                <th className="px-3 py-2.5 font-semibold sticky left-0 z-30 bg-surface border-r border-border min-w-[170px]">
                  Worker &amp; Rate
                </th>
                {Array.from({ length: daysInMonth }, (_, i) => i + 1).map((day) => {
                  const isToday = todayDay === day;
                  return (
                    <th
                      key={day}
                      className={`px-1 py-2 text-center font-semibold min-w-[34px] border-b border-border ${
                        isToday ? "bg-brand/20 text-brand border-x border-brand/40" : ""
                      }`}
                      title={isToday ? "Today" : undefined}
                    >
                      {day}
                    </th>
                  );
                })}
                <th className="px-2.5 py-2.5 text-center font-semibold border-l border-border whitespace-nowrap">
                  Days (P/H/A)
                </th>
                <th className="px-2.5 py-2.5 text-right font-semibold whitespace-nowrap">
                  Prev Bal
                </th>
                <th className="px-2.5 py-2.5 text-right font-semibold whitespace-nowrap">
                  Earned
                </th>
                <th className="px-2.5 py-2.5 text-right font-semibold whitespace-nowrap">
                  Paid
                </th>
                <th className="px-2.5 py-2.5 text-right font-semibold whitespace-nowrap">
                  Advance
                </th>
                <th className="px-2.5 py-2.5 text-right font-semibold whitespace-nowrap">
                  Due Balance
                </th>
                <th className="px-3 py-2.5 text-right font-semibold whitespace-nowrap">
                  Actions
                </th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border-subtle">
              {isLoading ? (
                <tr>
                  <td colSpan={daysInMonth + 8} className="px-4 py-12 text-center text-muted">
                    <Loader2 className="w-4 h-4 animate-spin inline mr-2 text-brand" />
                    Loading 3-month attendance register...
                  </td>
                </tr>
              ) : workers.length === 0 ? (
                <tr>
                  <td colSpan={daysInMonth + 8} className="px-4 py-12 text-center text-muted">
                    No active workers. Click &quot;Add Worker&quot; to get started.
                  </td>
                </tr>
              ) : (
                workers.map((w) => (
                  <tr key={w.id} className="hover:bg-surface-hover/40">
                    {/* Fixed Sticky Worker Column */}
                    <td className="px-3 py-2 sticky left-0 z-10 bg-surface border-r border-border">
                      <button
                        type="button"
                        onClick={() => setDetailWorkerId(w.id)}
                        className="font-semibold text-sm text-foreground hover:text-brand text-left block truncate max-w-[155px]"
                      >
                        {w.name}
                      </button>
                      <div className="flex items-center gap-1.5 text-[11px] text-muted mt-0.5">
                        <span className="tabular-nums font-medium text-foreground/80">
                          {formatRupees(w.currentDailyRatePaise)}
                          {w.wageType === "MONTHLY" ? "/mo" : "/day"}
                        </span>
                        {w.role && <span className="truncate max-w-[75px]">• {w.role}</span>}
                      </div>
                    </td>

                    {/* Date-wise Attendance Cells */}
                    {w.days.map((cell) => {
                      const isToday = todayDay === cell.day;
                      const app = cellAppearance(cell.status, isToday);
                      return (
                        <td
                          key={cell.date}
                          className={`p-0.5 text-center ${isToday ? "bg-brand/5" : ""}`}
                        >
                          <button
                            type="button"
                            disabled={!cell.editable || cellAttMut.isPending}
                            onClick={() =>
                              cellAttMut.mutate({
                                labourId: w.id,
                                date: cell.date,
                                status: nextAttendanceStatus(cell.status),
                              })
                            }
                            aria-label={`${w.name} ${formatDateDDMMYYYY(cell.date)} (${cell.status})`}
                            title={`${formatDateDDMMYYYY(cell.date)} • ${app.title}${
                              cell.earnedPaise > 0 ? ` • Earned ${formatRupees(cell.earnedPaise)}` : ""
                            }`}
                            className={`w-7 h-7 rounded-md border text-[11px] transition inline-flex items-center justify-center disabled:opacity-50 ${app.cls}`}
                          >
                            {app.label}
                          </button>
                        </td>
                      );
                    })}

                    <td className="px-2.5 py-2 text-center border-l border-border whitespace-nowrap tabular-nums">
                      <div className="font-semibold text-foreground">
                        {formatPayableDays(w.payableDaysX2)}d
                      </div>
                      <div className="text-[10px] text-muted">
                        {w.presentDays}P/{w.halfDays}H/{w.absentDays}A
                      </div>
                    </td>
                    <td className="px-2.5 py-2 text-right whitespace-nowrap tabular-nums">
                      {w.previousBalanceNetPaise > 0 ? (
                        <span className="text-rose-400">
                          {formatRupees(w.previousBalanceNetPaise)}
                        </span>
                      ) : w.previousBalanceNetPaise < 0 ? (
                        <span className="text-amber-400">
                          +{formatRupees(-w.previousBalanceNetPaise)} adv
                        </span>
                      ) : (
                        <span className="text-muted">₹0</span>
                      )}
                    </td>
                    <td className="px-2.5 py-2 text-right whitespace-nowrap tabular-nums font-semibold">
                      {formatRupees(w.monthEarnedPaise)}
                    </td>
                    <td className="px-2.5 py-2 text-right whitespace-nowrap tabular-nums text-emerald-500">
                      {formatRupees(w.monthPaymentsCashPaise)}
                    </td>
                    <td className="px-2.5 py-2 text-right whitespace-nowrap tabular-nums text-amber-500 font-medium">
                      {formatRupees(w.availableAdvancePaise)}
                    </td>
                    <td className="px-2.5 py-2 text-right whitespace-nowrap tabular-nums font-bold">
                      <span className={w.outstandingWagesPaise > 0 ? "text-rose-500" : "text-emerald-500"}>
                        {formatRupees(w.outstandingWagesPaise)}
                      </span>
                    </td>
                    <td className="px-3 py-2 text-right whitespace-nowrap">
                      <div className="inline-flex items-center gap-1">
                        <button
                          type="button"
                          onClick={() => {
                            setPayInitialWorkerId(w.id);
                            setPayOpen(true);
                          }}
                          className="px-2 py-1 rounded-lg bg-emerald-500/10 text-emerald-500 text-[11px] font-medium hover:bg-emerald-500/20"
                          title="Pay Wages"
                        >
                          Pay
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            setAdvInitialWorkerId(w.id);
                            setAdvOpen(true);
                          }}
                          className="px-2 py-1 rounded-lg bg-amber-500/10 text-amber-500 text-[11px] font-medium hover:bg-amber-500/20"
                          title="Give Advance"
                        >
                          Adv
                        </button>
                        <button
                          type="button"
                          onClick={() => setDetailWorkerId(w.id)}
                          className="p-1 rounded-lg text-muted hover:text-brand"
                          title="Worker Details & Statement"
                        >
                          <FileText className="w-3.5 h-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => setRateWorker(w)}
                          className="p-1 rounded-lg text-muted hover:text-amber-400"
                          title="Change Wage Rate (Effective Date)"
                        >
                          <SlidersHorizontal className="w-3.5 h-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => openEditWorker(w)}
                          className="p-1 rounded-lg text-muted hover:text-foreground"
                          title="Edit Worker Profile"
                        >
                          <Edit2 className="w-3.5 h-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => setManageWorker({ id: w.id, name: w.name })}
                          className="px-1.5 py-0.5 rounded-lg border border-border text-[10px] text-muted hover:text-rose-500"
                          title="Manage Worker Records & Ledger Reset"
                        >
                          Reset
                        </button>
                        <button
                          type="button"
                          onClick={() => archiveMut.mutate(w.id)}
                          className="p-1 rounded-lg text-muted hover:text-rose-500"
                          title="Archive Worker"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </td>
                  </tr>
                ))
              )}
            </tbody>
            {workers.length > 0 && (
              <tfoot className="bg-surface-hover/70 border-t border-border font-bold text-xs">
                <tr>
                  <td
                    colSpan={daysInMonth + 1}
                    className="px-3 py-2.5 sticky left-0 bg-surface-hover/70 text-foreground"
                  >
                    TOTAL ({workers.length} worker{workers.length === 1 ? "" : "s"} —{" "}
                    {activeMonthMeta?.label ?? selectedMonth})
                  </td>
                  <td className="px-2.5 py-2.5 text-center border-l border-border tabular-nums">
                    —
                  </td>
                  <td className="px-2.5 py-2.5 text-right tabular-nums">—</td>
                  <td className="px-2.5 py-2.5 text-right tabular-nums text-foreground">
                    {formatRupees(summary?.selectedMonthEarnedPaise ?? 0)}
                  </td>
                  <td className="px-2.5 py-2.5 text-right tabular-nums text-emerald-500">
                    {formatRupees(summary?.totalPaidSelectedMonthPaise ?? 0)}
                  </td>
                  <td className="px-2.5 py-2.5 text-right tabular-nums text-amber-500">
                    {formatRupees(summary?.totalWorkerAdvancesPaise ?? 0)}
                  </td>
                  <td className="px-2.5 py-2.5 text-right tabular-nums text-rose-500">
                    {formatRupees(summary?.totalOutstandingWagesPaise ?? 0)}
                  </td>
                  <td className="px-3 py-2.5" />
                </tr>
              </tfoot>
            )}
          </table>
        </div>

        {/* Footer info about 3-month retention */}
        <div className="px-4 py-2.5 border-t border-border-subtle bg-background/40 flex flex-wrap items-center justify-between gap-2 text-[11px] text-muted">
          <span>
            3-month detailed attendance retention active (from{" "}
            {summary?.retentionCutoffMonth ?? selectedMonth}). Older daily attendance is verified,
            summarized permanently &amp; purged while preserving unpaid wages, advances &amp; payouts
            — export Excel/PDF if multi-year daily muster copies are required.
          </span>
          <span>
            Month Earned Total:{" "}
            <strong className="text-foreground tabular-nums">
              {formatRupees(summary?.selectedMonthEarnedPaise ?? 0)}
            </strong>
          </span>
        </div>
      </div>

      {/* Add / Edit Worker Modal */}
      <Modal
        open={workerOpen}
        onClose={() => setWorkerOpen(false)}
        title={editing ? "Edit Worker" : "Add Worker"}
      >
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            saveWorkerMut.mutate();
          }}
          className="space-y-4"
        >
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label htmlFor="w-name" className="block text-xs text-muted mb-1">
                Name *
              </label>
              <input
                id="w-name"
                type="text"
                required
                value={wName}
                onChange={(e) => setWName(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="w-role" className="block text-xs text-muted mb-1">
                Role
              </label>
              <input
                id="w-role"
                type="text"
                value={wRole}
                onChange={(e) => setWRole(e.target.value)}
                placeholder="e.g. Operator / Helper"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="w-type" className="block text-xs text-muted mb-1">
                Wage Type
              </label>
              <select
                id="w-type"
                value={wType}
                onChange={(e) => setWType(e.target.value as "DAILY" | "MONTHLY")}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="DAILY">Daily Rate</option>
                <option value="MONTHLY">Monthly Salary</option>
              </select>
            </div>
            <div>
              <label htmlFor="w-sal" className="block text-xs text-muted mb-1">
                {wType === "MONTHLY" ? "Monthly Salary (₹)" : "Daily Rate (₹)"} *
              </label>
              <input
                id="w-sal"
                type="text"
                inputMode="decimal"
                required
                value={wSalary}
                onChange={(e) => setWSalary(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="w-phone" className="block text-xs text-muted mb-1">
                Mobile
              </label>
              <input
                id="w-phone"
                type="text"
                value={wPhone}
                onChange={(e) => setWPhone(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="w-notes" className="block text-xs text-muted mb-1">
                Notes
              </label>
              <input
                id="w-notes"
                type="text"
                value={wNotes}
                onChange={(e) => setWNotes(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setWorkerOpen(false)}
              className="px-4 py-2 rounded-xl border border-border text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={saveWorkerMut.isPending}
              className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold"
            >
              Save Worker
            </button>
          </div>
        </form>
      </Modal>

      {/* Bulk Attendance Modal */}
      <BulkAttendanceModal
        open={bulkOpen}
        onClose={() => setBulkOpen(false)}
        defaultDate={todayDate}
        activeMonthCutoff={summary?.retentionCutoffMonth ?? ""}
        onSaved={invalidateAll}
      />

      {/* Pay Wages Modal */}
      <PayWagesModal
        open={payOpen}
        onClose={() => setPayOpen(false)}
        workers={workers}
        initialWorkerId={payInitialWorkerId}
        defaultMonth={register?.selectedMonth ?? selectedMonth}
        paymentMethods={paymentMethods}
        onSuccess={invalidateAll}
      />

      {/* Give Advance Modal */}
      <GiveAdvanceModal
        open={advOpen}
        onClose={() => setAdvOpen(false)}
        workers={workers}
        initialWorkerId={advInitialWorkerId}
        paymentMethods={paymentMethods}
        onSuccess={invalidateAll}
      />

      {/* Change Wage Rate (with Effective Date) Modal */}
      <WorkerWageRateModal
        worker={rateWorker}
        onClose={() => setRateWorker(null)}
        onSuccess={invalidateAll}
      />

      {/* Worker Payroll Detail & Reversals Modal */}
      <WorkerPayrollDetailModal
        labourId={detailWorkerId}
        onClose={() => setDetailWorkerId(null)}
        onSuccess={invalidateAll}
      />

      {manageWorker && (
        <ManageWorkerRecordsModal
          open={Boolean(manageWorker)}
          onClose={() => setManageWorker(null)}
          labourId={manageWorker.id}
          workerName={manageWorker.name}
          onChanged={invalidateAll}
        />
      )}
    </div>
  );
}
