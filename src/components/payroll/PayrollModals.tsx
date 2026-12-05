import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { CheckCheck, Loader2, RotateCcw, Search } from "lucide-react";
import toast from "react-hot-toast";
import { Modal } from "../Modal";
import { ExportActionButtons } from "../ExportActionButtons";
import {
  formatRupees,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  rupeesToPaise,
  todayIST,
  type AttendanceStatus,
  type DateAttendanceRecord,
  type PaymentMethod,
  type PayrollRegisterWorkerRow,
} from "../../lib/ipc";

function tryParsePaise(raw: string): number {
  const cleaned = raw.trim();
  if (!cleaned) return 0;
  try {
    return rupeesToPaise(cleaned);
  } catch {
    return 0;
  }
}

export function BulkAttendanceModal({
  open,
  onClose,
  defaultDate,
  activeMonthCutoff,
  onSaved,
}: {
  open: boolean;
  onClose: () => void;
  defaultDate: string;
  activeMonthCutoff: string;
  onSaved: () => void;
}) {
  const [date, setDate] = useState(defaultDate);
  const [search, setSearch] = useState("");
  const [drafts, setDrafts] = useState<Record<string, AttendanceStatus>>({});

  useEffect(() => {
    if (open) {
      setDate(defaultDate || todayIST());
      setSearch("");
    }
  }, [open, defaultDate]);

  const { data: dateRows = [], isLoading } = useQuery({
    queryKey: ["bulk-att-date", date, open],
    queryFn: () => ipc.getAttendanceForDate(date),
    enabled: open && Boolean(date),
  });

  useEffect(() => {
    if (!open || dateRows.length === 0) {
      if (open && !isLoading) setDrafts({});
      return;
    }
    const next: Record<string, AttendanceStatus> = {};
    for (const r of dateRows) {
      next[r.labourId] = r.status;
    }
    setDrafts(next);
  }, [dateRows, open, isLoading]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return dateRows;
    return dateRows.filter(
      (r) =>
        r.name.toLowerCase().includes(q) ||
        r.role.toLowerCase().includes(q)
    );
  }, [dateRows, search]);

  const counts = useMemo(() => {
    let present = 0;
    let half = 0;
    let absent = 0;
    let unmarked = 0;
    for (const r of dateRows) {
      const s = drafts[r.labourId] ?? r.status;
      if (s === "present") present++;
      else if (s === "half_day") half++;
      else if (s === "absent") absent++;
      else unmarked++;
    }
    return { present, half, absent, unmarked };
  }, [dateRows, drafts]);

  const saveMut = useMutation({
    mutationFn: async () => {
      const records = dateRows.map((r) => ({
        labourId: r.labourId,
        status: drafts[r.labourId] ?? r.status,
      }));
      return ipc.markAttendance({ date, records });
    },
    onSuccess: (cnt) => {
      toast.success(`Saved attendance for ${cnt} worker(s) on ${date}`);
      onSaved();
      onClose();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const setAllFiltered = (status: AttendanceStatus, onlyUnmarked = false) => {
    setDrafts((prev) => {
      const next = { ...prev };
      for (const r of filtered) {
        const cur = next[r.labourId] ?? r.status;
        if (!onlyUnmarked || cur === "unmarked") {
          next[r.labourId] = status;
        }
      }
      return next;
    });
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      title="Mark Bulk Daily Attendance"
      maxWidthClass="max-w-3xl"
    >
      <div className="space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <label htmlFor="bulk-att-date" className="text-xs font-medium text-muted">
              Attendance Date:
            </label>
            <input
              id="bulk-att-date"
              type="date"
              value={date}
              min={activeMonthCutoff ? `${activeMonthCutoff}-01` : undefined}
              onChange={(e) => setDate(e.target.value)}
              className="px-2.5 py-1.5 rounded-lg bg-input border border-input-border text-xs text-foreground"
            />
          </div>
          <div className="relative flex-1 min-w-48 max-w-xs">
            <Search className="w-3.5 h-3.5 text-muted absolute left-2.5 top-2.5" />
            <input
              id="bulk-att-search"
              type="search"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search worker..."
              className="w-full pl-8 pr-3 py-1.5 rounded-lg bg-input border border-input-border text-xs"
            />
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 p-2.5 rounded-xl bg-background border border-border text-xs">
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => setAllFiltered("present")}
              className="px-3 py-1.5 rounded-lg bg-emerald-600 text-white font-semibold hover:bg-emerald-500 inline-flex items-center gap-1.5"
            >
              <CheckCheck className="w-3.5 h-3.5" />
              Mark All Present
            </button>
            <button
              type="button"
              onClick={() => setAllFiltered("present", true)}
              className="px-2.5 py-1.5 rounded-lg border border-border text-foreground hover:bg-surface-hover"
            >
              Mark Unmarked Present
            </button>
            <button
              type="button"
              onClick={() => setAllFiltered("unmarked")}
              className="px-2.5 py-1.5 rounded-lg border border-border text-muted hover:text-foreground"
            >
              Clear All to Unmarked
            </button>
          </div>
          <div className="flex items-center gap-3 text-[11px] font-medium">
            <span className="text-emerald-500">P: {counts.present}</span>
            <span className="text-amber-500">H: {counts.half}</span>
            <span className="text-rose-500">A: {counts.absent}</span>
            <span className="text-muted">Unmarked: {counts.unmarked}</span>
          </div>
        </div>

        <div className="max-h-80 overflow-y-auto custom-scrollbar border border-border rounded-xl divide-y divide-border-subtle">
          {isLoading ? (
            <div className="py-10 text-center text-xs text-muted">
              <Loader2 className="w-4 h-4 animate-spin inline mr-2 text-brand" />
              Loading attendance for {date}...
            </div>
          ) : filtered.length === 0 ? (
            <div className="py-8 text-center text-xs text-muted">No matching active workers.</div>
          ) : (
            filtered.map((w: DateAttendanceRecord) => {
              const cur = drafts[w.labourId] ?? w.status;
              return (
                <div
                  key={w.labourId}
                  className="flex flex-wrap items-center justify-between gap-2 px-3 py-2.5 hover:bg-surface-hover/40"
                >
                  <div>
                    <div className="text-sm font-medium text-foreground">{w.name}</div>
                    <div className="text-[11px] text-muted">
                      {w.role || "Worker"} • {formatRupees(w.effectiveDailyRatePaise)}
                      {w.wageType === "MONTHLY" ? "/mo" : "/day"}
                    </div>
                  </div>
                  <div className="inline-flex gap-1" role="group" aria-label={`Attendance for ${w.name}`}>
                    {(
                      [
                        { key: "present", label: "Present", activeCls: "bg-emerald-600 text-white border-emerald-600" },
                        { key: "half_day", label: "Half Day", activeCls: "bg-amber-600 text-white border-amber-600" },
                        { key: "absent", label: "Absent", activeCls: "bg-rose-600 text-white border-rose-600" },
                        { key: "unmarked", label: "Unmarked", activeCls: "bg-slate-600 text-white border-slate-600" },
                      ] as const
                    ).map((opt) => (
                      <button
                        key={opt.key}
                        type="button"
                        onClick={() => setDrafts((prev) => ({ ...prev, [w.labourId]: opt.key }))}
                        className={`px-2.5 py-1 rounded-lg text-xs font-medium border transition ${
                          cur === opt.key
                            ? opt.activeCls
                            : "bg-background border-border text-muted hover:text-foreground"
                        }`}
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                </div>
              );
            })
          )}
        </div>

        <div className="flex justify-end gap-2 pt-1">
          <button
            type="button"
            onClick={onClose}
            className="px-4 py-2 rounded-xl border border-border text-sm"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={saveMut.isPending || dateRows.length === 0}
            onClick={() => saveMut.mutate()}
            className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold disabled:opacity-50"
          >
            {saveMut.isPending ? "Saving..." : "Save Attendance"}
          </button>
        </div>
      </div>
    </Modal>
  );
}

export function PayWagesModal({
  open,
  onClose,
  workers,
  initialWorkerId,
  defaultMonth,
  paymentMethods,
  onSuccess,
}: {
  open: boolean;
  onClose: () => void;
  workers: PayrollRegisterWorkerRow[];
  initialWorkerId: string | null;
  defaultMonth: string;
  paymentMethods: PaymentMethod[];
  onSuccess: () => void;
}) {
  const [workerId, setWorkerId] = useState("");
  const [amt, setAmt] = useState("");
  const [method, setMethod] = useState<PaymentMethod>("cash");
  const [payDate, setPayDate] = useState(todayIST());
  const [month, setMonth] = useState(defaultMonth);
  const [notes, setNotes] = useState("");
  const [showExtras, setShowExtras] = useState(false);
  const [overtime, setOvertime] = useState("");
  const [bonus, setBonus] = useState("");
  const [deduction, setDeduction] = useState("");

  const wasOpenRef = useRef(false);
  const idemKeyRef = useRef(generateIdempotencyKey());
  const inFlightRef = useRef(false);

  const selectedWorker = useMemo(
    () => workers.find((w) => w.id === workerId) ?? null,
    [workers, workerId]
  );

  useEffect(() => {
    if (open && !wasOpenRef.current) {
      wasOpenRef.current = true;
      idemKeyRef.current = generateIdempotencyKey();
      inFlightRef.current = false;
      const targetId = initialWorkerId || workers[0]?.id || "";
      setWorkerId(targetId);
      const w = workers.find((x) => x.id === targetId);
      setAmt(
        w && w.outstandingWagesPaise > 0
          ? (w.outstandingWagesPaise / 100).toFixed(2).replace(/\.00$/, "")
          : ""
      );
      setPayDate(todayIST());
      setMonth(defaultMonth);
      setNotes("");
      setShowExtras(false);
      setOvertime("");
      setBonus("");
      setDeduction("");
    } else if (!open) {
      wasOpenRef.current = false;
      inFlightRef.current = false;
    }
  }, [open, initialWorkerId, defaultMonth, workers]);

  const payPaise = tryParsePaise(amt);
  const otPaise = tryParsePaise(overtime);
  const bonPaise = tryParsePaise(bonus);
  const dedPaise = tryParsePaise(deduction);

  const effectiveDueBeforePay = Math.max(
    0,
    (selectedWorker?.outstandingWagesPaise ?? 0) + otPaise + bonPaise - dedPaise
  );
  const willSettlePaise = Math.min(payPaise, effectiveDueBeforePay);
  const willBecomeAdvancePaise = Math.max(0, payPaise - willSettlePaise);

  const payMut = useMutation({
    mutationFn: () =>
      ipc.payLabour({
        labourId: workerId,
        month,
        amountPaise: payPaise,
        overtimePaise: otPaise,
        bonusPaise: bonPaise,
        deductionPaise: dedPaise,
        advanceDeductedPaise: 0,
        paymentMethod: method,
        paymentDate: payDate,
        notes: notes.trim() || undefined,
        idempotencyKey: idemKeyRef.current,
      }),
    onSuccess: (res) => {
      inFlightRef.current = false;
      if (res.excessToAdvancePaise > 0) {
        toast.success(
          `Paid ${formatRupees(res.netPaidPaise)}: settled ${formatRupees(res.settledWagesPaise)} due & ${formatRupees(res.excessToAdvancePaise)} added as advance`
        );
      } else {
        toast.success("Wage payment recorded");
      }
      onSuccess();
      onClose();
    },
    onError: (err) => {
      inFlightRef.current = false;
      toast.error(parseIpcError(err));
    },
  });

  return (
    <Modal open={open} onClose={onClose} title="Pay Wages">
      <form
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          if (inFlightRef.current || payMut.isPending) return;
          if (!workerId) {
            toast.error("Select a worker");
            return;
          }
          if (payPaise <= 0) {
            toast.error("Enter a positive payment amount");
            return;
          }
          inFlightRef.current = true;
          payMut.mutate();
        }}
        className="space-y-4"
      >
        <div>
          <label htmlFor="p-worker" className="block text-xs text-muted mb-1">
            Worker *
          </label>
          <select
            id="p-worker"
            value={workerId}
            onChange={(e) => {
              const id = e.target.value;
              setWorkerId(id);
              const w = workers.find((x) => x.id === id);
              setAmt(
                w && w.outstandingWagesPaise > 0
                  ? (w.outstandingWagesPaise / 100).toFixed(2).replace(/\.00$/, "")
                  : ""
              );
            }}
            className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
          >
            {workers.map((w) => (
              <option key={w.id} value={w.id}>
                {w.name} ({formatRupees(w.outstandingWagesPaise)} due)
              </option>
            ))}
          </select>
        </div>

        {selectedWorker && (
          <div className="grid grid-cols-3 gap-2 p-3 rounded-xl bg-background border border-border text-xs">
            <div>
              <div className="text-muted">Month Earned</div>
              <div className="font-semibold tabular-nums">
                {formatRupees(selectedWorker.monthEarnedPaise)}
              </div>
            </div>
            <div>
              <div className="text-muted">Available Advance</div>
              <div className="font-semibold text-amber-500 tabular-nums">
                {formatRupees(selectedWorker.availableAdvancePaise)}
              </div>
            </div>
            <div>
              <div className="text-muted">Outstanding Due</div>
              <div className="font-bold text-rose-500 tabular-nums">
                {formatRupees(selectedWorker.outstandingWagesPaise)}
              </div>
            </div>
          </div>
        )}

        <div className="grid grid-cols-2 gap-3">
          <div>
            <label htmlFor="p-amt" className="block text-xs text-muted mb-1">
              Cash / Payout Amount (₹) *
            </label>
            <input
              id="p-amt"
              type="text"
              inputMode="decimal"
              required
              value={amt}
              onChange={(e) => setAmt(e.target.value)}
              placeholder="e.g. 5000"
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div>
            <label htmlFor="p-pm" className="block text-xs text-muted mb-1">
              Payment Method
            </label>
            <select
              id="p-pm"
              value={method}
              onChange={(e) => setMethod(e.target.value as PaymentMethod)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            >
              {paymentMethods.map((m) => (
                <option key={m} value={m}>
                  {m.toUpperCase()}
                </option>
              ))}
            </select>
          </div>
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
            <label htmlFor="p-month" className="block text-xs text-muted mb-1">
              Applied Month
            </label>
            <input
              id="p-month"
              type="month"
              value={month}
              onChange={(e) => setMonth(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
        </div>

        <div>
          <label htmlFor="p-notes" className="block text-xs text-muted mb-1">
            Notes
          </label>
          <input
            id="p-notes"
            type="text"
            value={notes}
            onChange={(e) => setNotes(e.target.value)}
            placeholder="Optional payout remark"
            className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
          />
        </div>

        <div>
          <button
            type="button"
            onClick={() => setShowExtras((v) => !v)}
            className="text-xs text-brand hover:underline"
          >
            {showExtras ? "Hide Overtime / Bonus / Deduction" : "+ Add Overtime / Bonus / Deduction"}
          </button>
          {showExtras && (
            <div className="grid grid-cols-3 gap-2 mt-2">
              <div>
                <label htmlFor="p-ot" className="block text-[11px] text-muted mb-1">
                  Overtime (₹)
                </label>
                <input
                  id="p-ot"
                  type="text"
                  inputMode="decimal"
                  value={overtime}
                  onChange={(e) => setOvertime(e.target.value)}
                  placeholder="0"
                  className="w-full px-2.5 py-1.5 rounded-lg bg-input border border-input-border text-xs"
                />
              </div>
              <div>
                <label htmlFor="p-bon" className="block text-[11px] text-muted mb-1">
                  Bonus (₹)
                </label>
                <input
                  id="p-bon"
                  type="text"
                  inputMode="decimal"
                  value={bonus}
                  onChange={(e) => setBonus(e.target.value)}
                  placeholder="0"
                  className="w-full px-2.5 py-1.5 rounded-lg bg-input border border-input-border text-xs"
                />
              </div>
              <div>
                <label htmlFor="p-ded" className="block text-[11px] text-muted mb-1">
                  Deduction (₹)
                </label>
                <input
                  id="p-ded"
                  type="text"
                  inputMode="decimal"
                  value={deduction}
                  onChange={(e) => setDeduction(e.target.value)}
                  placeholder="0"
                  className="w-full px-2.5 py-1.5 rounded-lg bg-input border border-input-border text-xs"
                />
              </div>
            </div>
          )}
        </div>

        {payPaise > 0 && selectedWorker && (
          <div
            className={`p-3 rounded-xl border text-xs space-y-1 ${
              willBecomeAdvancePaise > 0
                ? "bg-amber-500/10 border-amber-500/40 text-amber-300"
                : "bg-emerald-500/10 border-emerald-500/30 text-emerald-300"
            }`}
          >
            <div className="flex justify-between font-medium">
              <span>Wages Due Settled:</span>
              <span className="tabular-nums">{formatRupees(willSettlePaise)}</span>
            </div>
            {willBecomeAdvancePaise > 0 && (
              <div className="flex justify-between font-semibold text-amber-400">
                <span>Excess Converted to Worker Advance:</span>
                <span className="tabular-nums">{formatRupees(willBecomeAdvancePaise)}</span>
              </div>
            )}
          </div>
        )}

        <div className="flex justify-end gap-2">
          <button
            type="button"
            onClick={onClose}
            className="px-4 py-2 rounded-xl border border-border text-sm"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={payMut.isPending}
            className="px-4 py-2 rounded-xl bg-emerald-600 text-white text-sm font-semibold"
          >
            {payMut.isPending ? "Recording..." : "Confirm Wage Payment"}
          </button>
        </div>
      </form>
    </Modal>
  );
}

export function GiveAdvanceModal({
  open,
  onClose,
  workers,
  initialWorkerId,
  paymentMethods,
  onSuccess,
}: {
  open: boolean;
  onClose: () => void;
  workers: PayrollRegisterWorkerRow[];
  initialWorkerId: string | null;
  paymentMethods: PaymentMethod[];
  onSuccess: () => void;
}) {
  const [workerId, setWorkerId] = useState("");
  const [amt, setAmt] = useState("");
  const [method, setMethod] = useState<PaymentMethod>("cash");
  const [entryDate, setEntryDate] = useState(todayIST());
  const [notes, setNotes] = useState("");

  const wasOpenRef = useRef(false);
  const idemKeyRef = useRef(generateIdempotencyKey());
  const inFlightRef = useRef(false);

  useEffect(() => {
    if (open && !wasOpenRef.current) {
      wasOpenRef.current = true;
      idemKeyRef.current = generateIdempotencyKey();
      inFlightRef.current = false;
      setWorkerId(initialWorkerId || workers[0]?.id || "");
      setAmt("");
      setEntryDate(todayIST());
      setNotes("");
    } else if (!open) {
      wasOpenRef.current = false;
      inFlightRef.current = false;
    }
  }, [open, initialWorkerId, workers]);

  const selectedWorker = useMemo(
    () => workers.find((w) => w.id === workerId) ?? null,
    [workers, workerId]
  );
  const advPaise = tryParsePaise(amt);
  const offsetDue = selectedWorker ? Math.min(advPaise, selectedWorker.outstandingWagesPaise) : 0;
  const remainingAdv = Math.max(0, advPaise - offsetDue);

  const advMut = useMutation({
    mutationFn: () =>
      ipc.addLabourAdvanceEntry({
        labourId: workerId,
        amountPaise: advPaise,
        entryDate,
        paymentMethod: method,
        notes: notes.trim() || undefined,
        idempotencyKey: idemKeyRef.current,
      }),
    onSuccess: () => {
      inFlightRef.current = false;
      toast.success("Advance recorded");
      onSuccess();
      onClose();
    },
    onError: (err) => {
      inFlightRef.current = false;
      toast.error(parseIpcError(err));
    },
  });

  return (
    <Modal open={open} onClose={onClose} title="Give Worker Advance">
      <form
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          if (inFlightRef.current || advMut.isPending) return;
          if (!workerId) {
            toast.error("Select a worker");
            return;
          }
          if (advPaise <= 0) {
            toast.error("Enter a positive advance amount");
            return;
          }
          inFlightRef.current = true;
          advMut.mutate();
        }}
        className="space-y-4"
      >
        <div>
          <label htmlFor="adv-worker" className="block text-xs text-muted mb-1">
            Worker *
          </label>
          <select
            id="adv-worker"
            value={workerId}
            onChange={(e) => setWorkerId(e.target.value)}
            className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
          >
            {workers.map((w) => (
              <option key={w.id} value={w.id}>
                {w.name} (Adv: {formatRupees(w.availableAdvancePaise)} • Due:{" "}
                {formatRupees(w.outstandingWagesPaise)})
              </option>
            ))}
          </select>
        </div>

        <div className="grid grid-cols-2 gap-3">
          <div>
            <label htmlFor="adv-amt" className="block text-xs text-muted mb-1">
              Advance Amount (₹) *
            </label>
            <input
              id="adv-amt"
              type="text"
              inputMode="decimal"
              required
              value={amt}
              onChange={(e) => setAmt(e.target.value)}
              placeholder="e.g. 2000"
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div>
            <label htmlFor="adv-pm" className="block text-xs text-muted mb-1">
              Method
            </label>
            <select
              id="adv-pm"
              value={method}
              onChange={(e) => setMethod(e.target.value as PaymentMethod)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            >
              {paymentMethods.map((m) => (
                <option key={m} value={m}>
                  {m.toUpperCase()}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label htmlFor="adv-date" className="block text-xs text-muted mb-1">
              Date
            </label>
            <input
              id="adv-date"
              type="date"
              value={entryDate}
              onChange={(e) => setEntryDate(e.target.value)}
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
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              placeholder="Optional reason"
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
        </div>

        {advPaise > 0 && selectedWorker && (
          <div className="p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-xs space-y-1">
            {offsetDue > 0 && (
              <div className="flex justify-between text-emerald-400 font-medium">
                <span>Auto-Applied to Existing Wage Due:</span>
                <span className="tabular-nums">{formatRupees(offsetDue)}</span>
              </div>
            )}
            <div className="flex justify-between text-amber-400 font-semibold">
              <span>Net New Worker Advance Balance:</span>
              <span className="tabular-nums">
                {formatRupees(selectedWorker.availableAdvancePaise + remainingAdv)}
              </span>
            </div>
          </div>
        )}

        <div className="flex justify-end gap-2">
          <button
            type="button"
            onClick={onClose}
            className="px-4 py-2 rounded-xl border border-border text-sm"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={advMut.isPending}
            className="px-4 py-2 rounded-xl bg-amber-600 text-white text-sm font-semibold"
          >
            {advMut.isPending ? "Saving..." : "Record Advance"}
          </button>
        </div>
      </form>
    </Modal>
  );
}

export function WorkerWageRateModal({
  worker,
  onClose,
  onSuccess,
}: {
  worker: PayrollRegisterWorkerRow | null;
  onClose: () => void;
  onSuccess: () => void;
}) {
  const [rate, setRate] = useState("");
  const [effectiveFrom, setEffectiveFrom] = useState(todayIST());
  const [notes, setNotes] = useState("");

  useEffect(() => {
    if (worker) {
      setRate((worker.currentDailyRatePaise / 100).toFixed(2).replace(/\.00$/, ""));
      setEffectiveFrom(todayIST());
      setNotes("");
    }
  }, [worker]);

  const mut = useMutation({
    mutationFn: () =>
      ipc.setWorkerWageRate({
        labourId: worker!.id,
        dailyRatePaise: rupeesToPaise(rate),
        wageType: worker!.wageType,
        effectiveFrom,
        notes: notes.trim() || undefined,
      }),
    onSuccess: () => {
      toast.success("Effective wage rate saved (past attendance snapshots preserved)");
      onSuccess();
      onClose();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  return (
    <Modal
      open={Boolean(worker)}
      onClose={onClose}
      title={`Update Wage Rate — ${worker?.name || ""}`}
    >
      <form
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          mut.mutate();
        }}
        className="space-y-4"
      >
        <p className="text-xs text-muted">
          Updating a daily rate applies from the chosen effective date forward. Earlier attendance
          dates retain their historical rate snapshots automatically.
        </p>
        <div className="grid grid-cols-2 gap-3">
          <div>
            <label htmlFor="rate-amt" className="block text-xs text-muted mb-1">
              New Daily Rate (₹) *
            </label>
            <input
              id="rate-amt"
              type="text"
              inputMode="decimal"
              required
              value={rate}
              onChange={(e) => setRate(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div>
            <label htmlFor="rate-eff" className="block text-xs text-muted mb-1">
              Effective From Date *
            </label>
            <input
              id="rate-eff"
              type="date"
              required
              value={effectiveFrom}
              onChange={(e) => setEffectiveFrom(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
        </div>
        <div>
          <label htmlFor="rate-notes" className="block text-xs text-muted mb-1">
            Reason / Notes
          </label>
          <input
            id="rate-notes"
            type="text"
            value={notes}
            onChange={(e) => setNotes(e.target.value)}
            placeholder="e.g. Annual increment"
            className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
          />
        </div>
        <div className="flex justify-end gap-2">
          <button
            type="button"
            onClick={onClose}
            className="px-4 py-2 rounded-xl border border-border text-sm"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={mut.isPending}
            className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold"
          >
            Save Rate Change
          </button>
        </div>
      </form>
    </Modal>
  );
}

export function WorkerPayrollDetailModal({
  labourId,
  onClose,
  onSuccess,
}: {
  labourId: string | null;
  onClose: () => void;
  onSuccess: () => void;
}) {
  const [selectedHistMonthIdx, setSelectedHistMonthIdx] = useState(0);

  const { data: detail, isLoading } = useQuery({
    queryKey: ["worker-payroll-detail", labourId],
    queryFn: () => ipc.getWorkerPayrollDetail(labourId!),
    enabled: Boolean(labourId),
  });

  useEffect(() => {
    setSelectedHistMonthIdx(0);
  }, [labourId]);

  const revPayMut = useMutation({
    mutationFn: ({ id, reason }: { id: string; reason?: string }) =>
      ipc.reverseLabourPayment(id, reason),
    onSuccess: () => {
      toast.success("Wage payment reversed cleanly");
      onSuccess();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const revAdvMut = useMutation({
    mutationFn: ({ id, reason }: { id: string; reason?: string }) =>
      ipc.reverseLabourAdvance(id, reason),
    onSuccess: () => {
      toast.success("Advance entry reversed cleanly");
      onSuccess();
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const activeAttMonth = detail?.recentAttendanceMonths[selectedHistMonthIdx];

  return (
    <Modal
      open={Boolean(labourId)}
      onClose={onClose}
      title={`Worker Payroll Details — ${detail?.name || ""}`}
      maxWidthClass="max-w-4xl"
    >
      {isLoading || !detail ? (
        <div className="py-10 text-center text-xs text-muted">
          <Loader2 className="w-4 h-4 animate-spin inline mr-2 text-brand" />
          Loading worker ledger...
        </div>
      ) : (
        <div className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="text-xs text-muted">
              {[detail.role || "Worker", detail.phone, `${detail.wageType} (${formatRupees(detail.currentDailyRatePaise)}/day)`]
                .filter(Boolean)
                .join(" • ")}
            </div>
            <ExportActionButtons
              compact
              onExport={(kind) =>
                kind === "xlsx"
                  ? ipc.exportWorkerStatementXlsx(detail.id)
                  : ipc.exportWorkerStatementPdf(detail.id)
              }
            />
          </div>

          <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-2 text-xs">
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">Lifetime Earned</div>
              <div className="font-bold tabular-nums mt-0.5">
                {formatRupees(detail.lifetimeEarnedPaise)}
              </div>
            </div>
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">Cash Paid</div>
              <div className="font-bold text-emerald-500 tabular-nums mt-0.5">
                {formatRupees(detail.totalCashPaidPaise)}
              </div>
            </div>
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">Advances Given</div>
              <div className="font-bold text-amber-500 tabular-nums mt-0.5">
                {formatRupees(detail.totalAdvancesGivenPaise)}
              </div>
            </div>
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">Advance Applied</div>
              <div className="font-bold text-sky-400 tabular-nums mt-0.5">
                {formatRupees(detail.totalAdvanceAppliedPaise)}
              </div>
            </div>
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">Available Advance</div>
              <div className="font-bold text-amber-400 tabular-nums mt-0.5">
                {formatRupees(detail.availableAdvancePaise)}
              </div>
            </div>
            <div className="p-2.5 rounded-xl bg-background border border-border">
              <div className="text-muted">Outstanding Due</div>
              <div className="font-bold text-rose-500 tabular-nums mt-0.5">
                {formatRupees(detail.outstandingWagesPaise)}
              </div>
            </div>
          </div>

          {/* 3-Month Attendance History */}
          <div>
            <div className="flex flex-wrap items-center justify-between gap-2 mb-2">
              <div className="text-xs font-semibold text-muted uppercase">
                3-Month Detailed Attendance
              </div>
              <div className="flex gap-1">
                {detail.recentAttendanceMonths.map((m, idx) => (
                  <button
                    key={m.month}
                    type="button"
                    onClick={() => setSelectedHistMonthIdx(idx)}
                    className={`px-2.5 py-1 rounded-lg text-xs border ${
                      selectedHistMonthIdx === idx
                        ? "bg-brand text-white border-brand font-semibold"
                        : "bg-background border-border text-muted hover:text-foreground"
                    }`}
                  >
                    {m.month} ({m.presentDays}P / {m.halfDays}H)
                  </button>
                ))}
              </div>
            </div>
            {activeAttMonth && (
              <div className="p-2.5 rounded-xl bg-background border border-border text-xs">
                <div className="flex flex-wrap justify-between gap-2 pb-2 border-b border-border-subtle mb-2">
                  <span>
                    <strong className="text-foreground">{activeAttMonth.label}</strong> — Present:{" "}
                    {activeAttMonth.presentDays}, Half: {activeAttMonth.halfDays}, Absent:{" "}
                    {activeAttMonth.absentDays}, Unmarked: {activeAttMonth.unmarkedDays}
                  </span>
                  <span className="font-semibold text-foreground tabular-nums">
                    Earned: {formatRupees(activeAttMonth.earnedPaise)}
                  </span>
                </div>
                <div className="max-h-32 overflow-y-auto custom-scrollbar flex flex-wrap gap-1.5">
                  {activeAttMonth.records.length === 0 ? (
                    <span className="text-muted">No attendance records marked this month.</span>
                  ) : (
                    activeAttMonth.records.map((r) => (
                      <span
                        key={r.date}
                        className={`px-2 py-0.5 rounded-md border text-[11px] ${
                          r.status === "present"
                            ? "border-emerald-500/40 bg-emerald-500/10 text-emerald-400"
                            : r.status === "half_day"
                            ? "border-amber-500/40 bg-amber-500/10 text-amber-400"
                            : "border-rose-500/40 bg-rose-500/10 text-rose-400"
                        }`}
                      >
                        {r.date}: {r.status.replace("_", " ")} ({formatRupees(r.earnedPaise)})
                      </span>
                    ))
                  )}
                </div>
              </div>
            )}
          </div>

          {/* Wage Rate History */}
          <div>
            <div className="text-xs font-semibold text-muted uppercase mb-1.5">
              Wage Rate History ({detail.wageHistory.length})
            </div>
            <div className="max-h-28 overflow-y-auto custom-scrollbar space-y-1 text-xs">
              {detail.wageHistory.map((wh) => (
                <div
                  key={wh.id}
                  className="flex items-center justify-between px-2.5 py-1.5 rounded-lg bg-background border border-border"
                >
                  <span>
                    From <strong>{wh.effectiveFrom === "1970-01-01" ? "Initial Rate" : wh.effectiveFrom}</strong>{" "}
                    • {wh.wageType} {wh.notes && `(${wh.notes})`}
                  </span>
                  <span className="font-semibold tabular-nums">
                    {formatRupees(wh.dailyRatePaise)}
                  </span>
                </div>
              ))}
            </div>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            {/* Wage Payments & Reversals */}
            <div>
              <div className="text-xs font-semibold text-muted uppercase mb-1.5">
                Wage Payments ({detail.payments.length})
              </div>
              <div className="space-y-1.5 max-h-44 overflow-y-auto custom-scrollbar text-xs">
                {detail.payments.length === 0 ? (
                  <div className="text-muted">No wage payouts recorded.</div>
                ) : (
                  detail.payments.map((p) => (
                    <div
                      key={p.id}
                      className={`p-2 rounded-lg border ${
                        p.isReversed
                          ? "bg-background/40 border-border/50 opacity-60 line-through"
                          : "bg-background border-border"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span>
                          {p.paymentDate} ({p.month}) • {p.paymentMethod.toUpperCase()}
                        </span>
                        <div className="flex items-center gap-2">
                          <span className="font-semibold text-emerald-500 tabular-nums">
                            {formatRupees(p.netPaidPaise)}
                          </span>
                          {!p.isReversed && (
                            <button
                              type="button"
                              onClick={() => revPayMut.mutate({ id: p.id, reason: "User reversal" })}
                              disabled={revPayMut.isPending}
                              title="Reverse Payment"
                              className="p-1 rounded text-muted hover:text-rose-500"
                            >
                              <RotateCcw className="w-3 h-3" />
                            </button>
                          )}
                        </div>
                      </div>
                      {(p.excessToAdvancePaise > 0 || p.isReversed) && (
                        <div className="text-[11px] text-amber-400 mt-0.5 no-underline">
                          {p.isReversed
                            ? `Reversed: ${p.reversalReason}`
                            : `Settled ${formatRupees(p.settledWagesPaise)} due • Excess ${formatRupees(p.excessToAdvancePaise)} -> Advance`}
                        </div>
                      )}
                    </div>
                  ))
                )}
              </div>
            </div>

            {/* Advances & Reversals */}
            <div>
              <div className="text-xs font-semibold text-muted uppercase mb-1.5">
                Advances Given ({detail.advances.length})
              </div>
              <div className="space-y-1.5 max-h-44 overflow-y-auto custom-scrollbar text-xs">
                {detail.advances.length === 0 ? (
                  <div className="text-muted">No advances given.</div>
                ) : (
                  detail.advances.map((a) => (
                    <div
                      key={a.id}
                      className={`p-2 rounded-lg border flex items-center justify-between gap-2 ${
                        a.isReversed
                          ? "bg-background/40 border-border/50 opacity-60 line-through"
                          : "bg-background border-border"
                      }`}
                    >
                      <span>
                        {a.entryDate} • {a.paymentMethod.toUpperCase()}{" "}
                        {a.notes && `(${a.notes})`}
                        {a.isReversed && ` [Reversed]`}
                      </span>
                      <div className="flex items-center gap-2">
                        <span className="font-semibold text-amber-500 tabular-nums">
                          {formatRupees(a.amountPaise)}
                        </span>
                        {!a.isReversed && (
                          <button
                            type="button"
                            onClick={() => revAdvMut.mutate({ id: a.id, reason: "User reversal" })}
                            disabled={revAdvMut.isPending}
                            title="Reverse Advance"
                            className="p-1 rounded text-muted hover:text-rose-500"
                          >
                            <RotateCcw className="w-3 h-3" />
                          </button>
                        )}
                      </div>
                    </div>
                  ))
                )}
              </div>
            </div>
          </div>

          {detail.monthlySummaries.length > 0 && (
            <div>
              <div className="text-xs font-semibold text-muted uppercase mb-1.5">
                Archived Monthly Payroll Summaries ({detail.monthlySummaries.length})
              </div>
              <div className="space-y-1 max-h-28 overflow-y-auto custom-scrollbar text-xs">
                {detail.monthlySummaries.map((ms) => (
                  <div
                    key={ms.id}
                    className="flex items-center justify-between px-2.5 py-1.5 rounded-lg bg-background border border-border"
                  >
                    <span>
                      <strong>{ms.yearMonth}</strong> • {ms.presentDays}P / {ms.halfDays}H /{" "}
                      {ms.absentDays}A
                    </span>
                    <span className="font-semibold tabular-nums">
                      Earned: {formatRupees(ms.earnedWagesPaise + ms.overtimePaise)}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>
      )}
    </Modal>
  );
}
