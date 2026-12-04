import { useEffect, useState, type FormEvent } from "react";
import { useSearchParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  CalendarCheck,
  Edit2,
  FileText,
  IndianRupee,
  Loader2,
  Plus,
  Search,
  Trash2,
  Wallet,
} from "lucide-react";
import toast from "react-hot-toast";
import {
  currentMonthIST,
  formatRupees,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  rupeesToPaise,
  todayIST,
  type LabourStaffView,
  type PaymentMethod,
} from "../lib/ipc";
import { useAuth } from "../lib/auth";
import { Modal } from "../components/Modal";
import { ExportActionButtons } from "../components/ExportActionButtons";

export function LabourPage() {
  const [searchParams, setSearchParams] = useSearchParams();
  const qc = useQueryClient();
  const { profile } = useAuth();

  const [month, setMonth] = useState(currentMonthIST());
  const [attDate, setAttDate] = useState(todayIST());
  const [search, setSearch] = useState("");

  // Worker modal
  const [workerOpen, setWorkerOpen] = useState(false);
  const [editing, setEditing] = useState<LabourStaffView | null>(null);
  const [wName, setWName] = useState("");
  const [wRole, setWRole] = useState("");
  const [wPhone, setWPhone] = useState("");
  const [wType, setWType] = useState<"DAILY" | "MONTHLY">("DAILY");
  const [wSalary, setWSalary] = useState("");
  const [wNotes, setWNotes] = useState("");

  // Advance modal
  const [advWorker, setAdvWorker] = useState<LabourStaffView | null>(null);
  const [advAmt, setAdvAmt] = useState("");
  const [advMethod, setAdvMethod] = useState<PaymentMethod>("cash");
  const [advDate, setAdvDate] = useState(todayIST());
  const [advNotes, setAdvNotes] = useState("");

  // Pay salary modal
  const [payWorker, setPayWorker] = useState<LabourStaffView | null>(null);
  const [payAmt, setPayAmt] = useState("");
  const [payOvertime, setPayOvertime] = useState("");
  const [payBonus, setPayBonus] = useState("");
  const [payDeduction, setPayDeduction] = useState("");
  const [payAdvDeduct, setPayAdvDeduct] = useState("");
  const [payMethod, setPayMethod] = useState<PaymentMethod>("cash");
  const [payDate, setPayDate] = useState(todayIST());
  const [payNotes, setPayNotes] = useState("");

  // Worker Statement modal
  const [statementWorkerId, setStatementWorkerId] = useState<string | null>(null);

  useEffect(() => {
    if (searchParams.get("shortcut") === "new") {
      openCreateWorker();
      setSearchParams({}, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  const { data, isLoading } = useQuery({
    queryKey: ["payroll-list", search, attDate, month],
    queryFn: () =>
      ipc.getLabourList({
        search: search.trim() || undefined,
        date: attDate,
        month,
        page: 1,
        limit: 100,
      }),
  });

  const { data: stmtSummary } = useQuery({
    queryKey: ["worker-summary", statementWorkerId],
    queryFn: () => ipc.getLabourSummary(statementWorkerId!),
    enabled: Boolean(statementWorkerId),
  });

  const { data: stmtPayments = [] } = useQuery({
    queryKey: ["worker-payments", statementWorkerId],
    queryFn: () => ipc.listLabourPayments(statementWorkerId!),
    enabled: Boolean(statementWorkerId),
  });

  const { data: stmtAdvances = [] } = useQuery({
    queryKey: ["worker-advances", statementWorkerId],
    queryFn: () => ipc.listLabourAdvanceEntries(statementWorkerId!),
    enabled: Boolean(statementWorkerId),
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

  function openEditWorker(w: LabourStaffView) {
    setEditing(w);
    setWName(w.name);
    setWRole(w.role);
    setWPhone(w.phone);
    setWType(w.wageType);
    setWSalary((w.salaryPaise / 100).toFixed(2).replace(/\.00$/, ""));
    setWNotes(w.notes || "");
    setWorkerOpen(true);
  }

  const invalidateAll = () => {
    void qc.invalidateQueries({ queryKey: ["payroll-list"] });
    void qc.invalidateQueries({ queryKey: ["worker-summary"] });
    void qc.invalidateQueries({ queryKey: ["worker-payments"] });
    void qc.invalidateQueries({ queryKey: ["worker-advances"] });
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
  };

  const saveWorkerMut = useMutation({
    mutationFn: async () => {
      if (editing) {
        await ipc.updateLabourStaff({
          id: editing.id,
          name: wName.trim(),
          role: wRole.trim(),
          phone: wPhone.trim(),
          wageType: wType,
          salaryPaise: rupeesToPaise(wSalary),
          notes: wNotes.trim(),
        });
        return;
      }
      await ipc.createLabourStaff({
        name: wName.trim(),
        role: wRole.trim() || undefined,
        phone: wPhone.trim() || undefined,
        wageType: wType,
        salaryPaise: rupeesToPaise(wSalary),
        notes: wNotes.trim() || undefined,
      });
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

  const attMut = useMutation({
    mutationFn: ({ labourId, status }: { labourId: string; status: string }) =>
      ipc.markAttendance({
        date: attDate,
        records: [{ labourId, status }],
      }),
    onSuccess: () => {
      toast.success("Attendance updated");
      invalidateAll();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const advMut = useMutation({
    mutationFn: () =>
      ipc.addLabourAdvanceEntry({
        labourId: advWorker!.id,
        amountPaise: rupeesToPaise(advAmt),
        entryDate: advDate,
        paymentMethod: advMethod,
        notes: advNotes.trim() || undefined,
      }),
    onSuccess: () => {
      toast.success("Advance recorded");
      setAdvWorker(null);
      setAdvAmt("");
      setAdvNotes("");
      invalidateAll();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const payMut = useMutation({
    mutationFn: () =>
      ipc.payLabour({
        labourId: payWorker!.id,
        month,
        amountPaise: rupeesToPaise(payAmt),
        overtimePaise: payOvertime.trim() ? rupeesToPaise(payOvertime) : 0,
        bonusPaise: payBonus.trim() ? rupeesToPaise(payBonus) : 0,
        deductionPaise: payDeduction.trim() ? rupeesToPaise(payDeduction) : 0,
        advanceDeductedPaise: payAdvDeduct.trim() ? rupeesToPaise(payAdvDeduct) : 0,
        paymentMethod: payMethod,
        paymentDate: payDate,
        notes: payNotes.trim() || undefined,
        idempotencyKey: generateIdempotencyKey(),
      }),
    onSuccess: () => {
      toast.success("Salary payout recorded");
      setPayWorker(null);
      setPayAmt("");
      setPayOvertime("");
      setPayBonus("");
      setPayDeduction("");
      setPayAdvDeduct("");
      setPayNotes("");
      invalidateAll();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const paymentMethods = (profile?.paymentMethods?.length
    ? profile.paymentMethods
    : ["cash", "bank", "upi", "cheque", "other"]) as PaymentMethod[];

  const staff = data?.staff ?? [];
  const summary = data?.summary;

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-foreground">Payroll</h1>
          <p className="text-sm text-muted">
            Manage daily & monthly staff attendance, advances, bonuses, deductions & salary payouts
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <ExportActionButtons
            onExport={(kind) =>
              kind === "xlsx"
                ? ipc.exportPayrollRegisterXlsx(month)
                : ipc.exportPayrollRegisterPdf(month)
            }
          />
          <button
            type="button"
            onClick={openCreateWorker}
            className="inline-flex items-center gap-2 px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold hover:opacity-90"
          >
            <Plus className="w-4 h-4" />
            Add Worker
          </button>
        </div>
      </div>

      {/* Summary Cards: Distinguishing Payroll Expense vs Payroll Cash Paid */}
      {summary && (
        <div className="grid grid-cols-2 lg:grid-cols-5 gap-3">
          <div className="p-3.5 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Active Workers ({summary.presentToday} present)</div>
            <div className="text-lg font-bold text-foreground mt-0.5">{summary.totalStaff}</div>
          </div>
          <div className="p-3.5 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Payroll Expense (Earned)</div>
            <div className="text-lg font-bold tabular-nums text-foreground mt-0.5">
              {formatRupees(summary.totalPayrollExpensePaise)}
            </div>
          </div>
          <div className="p-3.5 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Salary Cash Paid</div>
            <div className="text-lg font-bold tabular-nums text-emerald-500 mt-0.5">
              {formatRupees(summary.totalPaidPaise)}
            </div>
          </div>
          <div className="p-3.5 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Open Advances</div>
            <div className="text-lg font-bold tabular-nums text-amber-500 mt-0.5">
              {formatRupees(summary.totalAdvancePaise)}
            </div>
          </div>
          <div className="p-3.5 rounded-2xl bg-surface border border-border">
            <div className="text-xs text-muted">Outstanding Due</div>
            <div className="text-lg font-bold tabular-nums text-rose-500 mt-0.5">
              {formatRupees(summary.totalDuePaise)}
            </div>
          </div>
        </div>
      )}

      {/* Controls */}
      <div className="flex flex-wrap items-center gap-3 p-4 rounded-2xl bg-surface border border-border">
        <div className="relative flex-1 min-w-52">
          <Search className="w-3.5 h-3.5 text-muted absolute left-3 top-2.5" />
          <input
            type="search"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Search worker by name, role or mobile..."
            className="w-full pl-8 pr-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
          />
        </div>
        <div className="flex items-center gap-2 text-xs">
          <CalendarCheck className="w-4 h-4 text-brand" />
          <label htmlFor="att-date" className="text-muted">
            Attendance Date:
          </label>
          <input
            id="att-date"
            type="date"
            value={attDate}
            onChange={(e) => setAttDate(e.target.value)}
            className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-foreground"
          />
        </div>
        <div className="flex items-center gap-2 text-xs">
          <label htmlFor="payroll-month" className="text-muted">
            Payroll Month:
          </label>
          <input
            id="payroll-month"
            type="month"
            value={month}
            onChange={(e) => setMonth(e.target.value)}
            className="px-2.5 py-1 rounded-lg bg-input border border-input-border text-foreground"
          />
        </div>
      </div>

      {/* Staff Table */}
      <div className="bg-surface border border-border rounded-2xl overflow-hidden">
        <div tabIndex={0} role="region" aria-label="Payroll staff roster" className="table-wrapper">
          <table className="w-full text-sm text-left">
            <thead className="bg-surface-hover/80 text-xs text-muted uppercase">
              <tr>
                <th className="px-4 py-3 font-semibold">Worker</th>
                <th className="px-4 py-3 font-semibold">Wage Rate</th>
                <th className="px-4 py-3 font-semibold">Attendance ({attDate})</th>
                <th className="px-4 py-3 font-semibold text-right">Month Earned</th>
                <th className="px-4 py-3 font-semibold text-right">Advance</th>
                <th className="px-4 py-3 font-semibold text-right">Due Balance</th>
                <th className="px-4 py-3 font-semibold text-right">Actions</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border-subtle">
              {isLoading ? (
                <tr>
                  <td colSpan={7} className="px-4 py-10 text-center text-muted">
                    <Loader2 className="w-4 h-4 animate-spin inline mr-2 text-brand" />
                    Loading payroll...
                  </td>
                </tr>
              ) : staff.length === 0 ? (
                <tr>
                  <td colSpan={7} className="px-4 py-10 text-center text-muted">
                    No active workers. Click &quot;Add Worker&quot; to get started.
                  </td>
                </tr>
              ) : (
                staff.map((w) => (
                  <tr key={w.id} className="hover:bg-surface-hover/50">
                    <td className="px-4 py-3">
                      <button
                        type="button"
                        onClick={() => setStatementWorkerId(w.id)}
                        className="font-semibold text-foreground hover:text-brand text-left"
                      >
                        {w.name}
                      </button>
                      <div className="text-xs text-muted">
                        {[w.role, w.phone].filter(Boolean).join(" • ") || "Staff"}
                      </div>
                    </td>
                    <td className="px-4 py-3 text-xs">
                      <div className="font-medium tabular-nums">{formatRupees(w.salaryPaise)}</div>
                      <div className="text-muted">
                        {w.wageType === "MONTHLY" ? "Monthly" : "Per Day"} ({w.monthPresentDays}P /{" "}
                        {w.monthHalfDays}H)
                      </div>
                    </td>
                    <td className="px-4 py-3">
                      <div className="inline-flex gap-1">
                        {[
                          { key: "present", lbl: "P", cls: "bg-emerald-500 text-white" },
                          { key: "half_day", lbl: "H", cls: "bg-amber-500 text-white" },
                          { key: "absent", lbl: "A", cls: "bg-rose-500 text-white" },
                        ].map((btn) => (
                          <button
                            key={btn.key}
                            type="button"
                            onClick={() => attMut.mutate({ labourId: w.id, status: btn.key })}
                            className={`w-7 h-7 rounded-lg text-xs font-bold border ${
                              w.todayStatus === btn.key
                                ? btn.cls + " border-transparent"
                                : "border-border bg-background text-muted hover:text-foreground"
                            }`}
                          >
                            {btn.lbl}
                          </button>
                        ))}
                      </div>
                    </td>
                    <td className="px-4 py-3 text-right tabular-nums">
                      {formatRupees(w.monthEarnedPaise)}
                    </td>
                    <td className="px-4 py-3 text-right tabular-nums text-amber-500">
                      {formatRupees(w.advancePaise)}
                    </td>
                    <td className="px-4 py-3 text-right tabular-nums font-bold">
                      {formatRupees(w.duePaise)}
                    </td>
                    <td className="px-4 py-3 text-right whitespace-nowrap">
                      <div className="inline-flex items-center gap-1">
                        <button
                          type="button"
                          onClick={() => setAdvWorker(w)}
                          className="px-2 py-1 rounded-lg bg-amber-500/10 text-amber-500 text-xs hover:bg-amber-500/20"
                          title="Record Advance"
                        >
                          <Wallet className="w-3.5 h-3.5 inline mr-0.5" /> Adv
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            setPayWorker(w);
                            setPayAmt(
                              w.duePaise > 0
                                ? (w.duePaise / 100).toFixed(2).replace(/\.00$/, "")
                                : ""
                            );
                          }}
                          className="px-2 py-1 rounded-lg bg-emerald-500/10 text-emerald-500 text-xs hover:bg-emerald-500/20"
                          title="Pay Salary"
                        >
                          <IndianRupee className="w-3.5 h-3.5 inline mr-0.5" /> Pay
                        </button>
                        <button
                          type="button"
                          onClick={() => setStatementWorkerId(w.id)}
                          className="p-1.5 rounded-lg text-muted hover:text-brand"
                          title="Worker Statement"
                        >
                          <FileText className="w-3.5 h-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => openEditWorker(w)}
                          className="p-1.5 rounded-lg text-muted hover:text-foreground"
                          title="Edit Worker"
                        >
                          <Edit2 className="w-3.5 h-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => archiveMut.mutate(w.id)}
                          className="p-1.5 rounded-lg text-muted hover:text-rose-500"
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
          </table>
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
                placeholder="Helper, Driver, Accountant..."
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="w-type" className="block text-xs text-muted mb-1">
                Wage Type *
              </label>
              <select
                id="w-type"
                value={wType}
                onChange={(e) => setWType(e.target.value as "DAILY" | "MONTHLY")}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="DAILY">Daily Wage</option>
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
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label htmlFor="w-phone" className="block text-xs text-muted mb-1">
                Mobile Number
              </label>
              <input
                id="w-phone"
                type="tel"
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

      {/* Advance Modal */}
      <Modal
        open={Boolean(advWorker)}
        onClose={() => setAdvWorker(null)}
        title={`Give Advance — ${advWorker?.name || ""}`}
      >
        <form
          onSubmit={(e) => {
            e.preventDefault();
            advMut.mutate();
          }}
          className="space-y-4"
        >
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label htmlFor="adv-amt" className="block text-xs text-muted mb-1">
                Amount (₹) *
              </label>
              <input
                id="adv-amt"
                type="text"
                inputMode="decimal"
                required
                value={advAmt}
                onChange={(e) => setAdvAmt(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="adv-pm" className="block text-xs text-muted mb-1">
                Method
              </label>
              <select
                id="adv-pm"
                value={advMethod}
                onChange={(e) => setAdvMethod(e.target.value as PaymentMethod)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                {paymentMethods.map((m) => (
                  <option key={m} value={m}>
                    {m.toUpperCase()}
                  </option>
                ))}
              </select>
            </div>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label htmlFor="adv-date" className="block text-xs text-muted mb-1">
                Date
              </label>
              <input
                id="adv-date"
                type="date"
                value={advDate}
                onChange={(e) => setAdvDate(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="adv-notes" className="block text-xs text-muted mb-1">
                Notes
              </label>
              <input
                id="adv-notes"
                type="text"
                value={advNotes}
                onChange={(e) => setAdvNotes(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setAdvWorker(null)}
              className="px-4 py-2 rounded-xl border border-border text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={advMut.isPending}
              className="px-4 py-2 rounded-xl bg-amber-600 text-white text-sm font-semibold"
            >
              Record Advance
            </button>
          </div>
        </form>
      </Modal>

      {/* Pay Salary Modal */}
      <Modal
        open={Boolean(payWorker)}
        onClose={() => setPayWorker(null)}
        title={`Pay Salary — ${payWorker?.name || ""}`}
      >
        <form
          onSubmit={(e) => {
            e.preventDefault();
            payMut.mutate();
          }}
          className="space-y-4"
        >
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label htmlFor="p-amt" className="block text-xs text-muted mb-1">
                Net Cash Paid (₹) *
              </label>
              <input
                id="p-amt"
                type="text"
                inputMode="decimal"
                required
                value={payAmt}
                onChange={(e) => setPayAmt(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="p-advd" className="block text-xs text-muted mb-1">
                Advance Deducted (₹)
              </label>
              <input
                id="p-advd"
                type="text"
                inputMode="decimal"
                value={payAdvDeduct}
                onChange={(e) => setPayAdvDeduct(e.target.value)}
                placeholder="0"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="p-ot" className="block text-xs text-muted mb-1">
                Overtime (₹)
              </label>
              <input
                id="p-ot"
                type="text"
                inputMode="decimal"
                value={payOvertime}
                onChange={(e) => setPayOvertime(e.target.value)}
                placeholder="0"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="p-bon" className="block text-xs text-muted mb-1">
                Bonus (₹)
              </label>
              <input
                id="p-bon"
                type="text"
                inputMode="decimal"
                value={payBonus}
                onChange={(e) => setPayBonus(e.target.value)}
                placeholder="0"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="p-ded" className="block text-xs text-muted mb-1">
                Deduction (₹)
              </label>
              <input
                id="p-ded"
                type="text"
                inputMode="decimal"
                value={payDeduction}
                onChange={(e) => setPayDeduction(e.target.value)}
                placeholder="0"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="p-pm" className="block text-xs text-muted mb-1">
                Payment Method
              </label>
              <select
                id="p-pm"
                value={payMethod}
                onChange={(e) => setPayMethod(e.target.value as PaymentMethod)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                {paymentMethods.map((m) => (
                  <option key={m} value={m}>
                    {m.toUpperCase()}
                  </option>
                ))}
              </select>
            </div>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label htmlFor="p-date" className="block text-xs text-muted mb-1">
                Payment Date
              </label>
              <input
                id="p-date"
                type="date"
                value={payDate}
                onChange={(e) => setPayDate(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label htmlFor="p-notes" className="block text-xs text-muted mb-1">
                Notes
              </label>
              <input
                id="p-notes"
                type="text"
                value={payNotes}
                onChange={(e) => setPayNotes(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setPayWorker(null)}
              className="px-4 py-2 rounded-xl border border-border text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={payMut.isPending}
              className="px-4 py-2 rounded-xl bg-emerald-600 text-white text-sm font-semibold"
            >
              Confirm Salary Payout
            </button>
          </div>
        </form>
      </Modal>

      {/* Worker Statement Modal */}
      <Modal
        open={Boolean(statementWorkerId)}
        onClose={() => setStatementWorkerId(null)}
        title={`Worker Statement — ${stmtSummary?.name || ""}`}
        maxWidthClass="max-w-2xl"
      >
        {stmtSummary && (
          <div className="space-y-4">
            <div className="flex items-center justify-between">
              <div className="text-xs text-muted">
                Wage Type: {stmtSummary.wageType} • Rate: {formatRupees(stmtSummary.salaryPaise)}
              </div>
              <div className="flex gap-2">
                <ExportActionButtons
                  compact
                  onExport={(kind) =>
                    kind === "xlsx"
                      ? ipc.exportWorkerStatementXlsx(statementWorkerId!)
                      : ipc.exportWorkerStatementPdf(statementWorkerId!)
                  }
                />
              </div>
            </div>

            <div className="grid grid-cols-3 gap-2">
              {stmtSummary.months.map((m) => (
                <div key={m.month} className="p-3 rounded-xl bg-background border border-border text-xs">
                  <div className="font-semibold text-foreground">{m.month}</div>
                  <div className="text-muted mt-1">
                    Present: {m.presentDays} • Half: {m.halfDays}
                  </div>
                  <div className="mt-1">Earned: {formatRupees(m.earnedPaise)}</div>
                  <div className="text-emerald-500">Paid: {formatRupees(m.paidPaise)}</div>
                  <div className="font-semibold text-rose-500">
                    Due: {formatRupees(m.dueAmountPaise)}
                  </div>
                </div>
              ))}
            </div>

            <div>
              <div className="text-xs font-semibold text-muted uppercase mb-1.5">
                Recent Salary Payouts ({stmtPayments.length})
              </div>
              <div className="space-y-1 max-h-40 overflow-y-auto custom-scrollbar text-xs">
                {stmtPayments.length === 0 ? (
                  <div className="text-muted">No salary payouts recorded.</div>
                ) : (
                  stmtPayments.map((p) => (
                    <div
                      key={p.id}
                      className="flex items-center justify-between p-2 rounded-lg bg-background border border-border"
                    >
                      <span>
                        {p.paymentDate} ({p.month}) • {p.paymentMethod.toUpperCase()}
                      </span>
                      <span className="font-semibold text-emerald-500">
                        {formatRupees(p.netPaidPaise)}
                      </span>
                    </div>
                  ))
                )}
              </div>
            </div>

            <div>
              <div className="text-xs font-semibold text-muted uppercase mb-1.5">
                Advances ({stmtAdvances.length})
              </div>
              <div className="space-y-1 max-h-32 overflow-y-auto custom-scrollbar text-xs">
                {stmtAdvances.length === 0 ? (
                  <div className="text-muted">No advances given.</div>
                ) : (
                  stmtAdvances.map((a) => (
                    <div
                      key={a.id}
                      className="flex items-center justify-between p-2 rounded-lg bg-background border border-border"
                    >
                      <span>
                        {a.entryDate} • {a.paymentMethod.toUpperCase()} {a.notes && `(${a.notes})`}
                      </span>
                      <span className="font-semibold text-amber-500">
                        {formatRupees(a.amountPaise)}
                      </span>
                    </div>
                  ))
                )}
              </div>
            </div>
          </div>
        )}
      </Modal>
    </div>
  );
}
