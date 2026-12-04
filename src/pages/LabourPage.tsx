import { useEffect, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router-dom";
import {
  HardHat,
  Plus,
  Search,
  Truck,
  Trash2,
  ChevronDown,
  ChevronRight,
  ChevronLeft,
  CheckCircle2,
  Edit3,
  Archive,
} from "lucide-react";
import toast from "react-hot-toast";
import { Modal } from "../components/Modal";
import {
  currentMonthIST,
  formatRupees,
  ipc,
  parseIpcError,
  rupeesToPaise,
  todayIST,
  type LabourStaffView,
} from "../lib/ipc";
import { useShortcutListener } from "../lib/shortcuts";

const ROLE_PRESETS = ["Staff", "Operator", "Cleaner", "Driver", "Guard", "Other"];

function LabourRow({
  staff,
  selected,
  onToggleSelect,
  onEdit,
  onArchive,
  attDate,
  month,
}: {
  staff: LabourStaffView;
  selected: boolean;
  onToggleSelect: () => void;
  onEdit: (s: LabourStaffView) => void;
  onArchive: (s: LabourStaffView) => void;
  attDate: string;
  month: string;
}) {
  const qc = useQueryClient();
  const [expanded, setExpanded] = useState(false);
  const [payAmount, setPayAmount] = useState("");
  const [advAmount, setAdvAmount] = useState((staff.monthAdvancePaise / 100).toString());
  const [showAdvModal, setShowAdvModal] = useState(false);
  const [newAdvAmount, setNewAdvAmount] = useState("");
  const [newAdvMethod, setNewAdvMethod] = useState<"cash" | "upi" | "bank">("cash");
  const [newAdvNotes, setNewAdvNotes] = useState("");

  useEffect(() => {
    setAdvAmount((staff.monthAdvancePaise / 100).toString());
  }, [staff.monthAdvancePaise, month]);

  const summaryQuery = useQuery({
    queryKey: ["labour-summary", staff.id],
    queryFn: () => ipc.getLabourSummary(staff.id),
    enabled: expanded,
  });

  const advanceEntriesQuery = useQuery({
    queryKey: ["labour-advance-entries", staff.id, month],
    queryFn: () => ipc.listLabourAdvanceEntries(staff.id, month),
    enabled: expanded || showAdvModal,
  });

  const invalidateAll = () => {
    void qc.invalidateQueries({ queryKey: ["labour-list"] });
    void qc.invalidateQueries({ queryKey: ["labour-summary", staff.id] });
    void qc.invalidateQueries({ queryKey: ["labour-advance-entries", staff.id] });
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    void qc.invalidateQueries({ queryKey: ["advanced-analytics"] });
  };

  const attMut = useMutation({
    mutationFn: (status: "present" | "half_day" | "absent") =>
      ipc.markAttendance({ date: attDate, records: [{ labourId: staff.id, status }] }),
    onSuccess: () => {
      toast.success(`Marked ${staff.name}`);
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const payMut = useMutation({
    mutationFn: () => ipc.payLabour({ labourId: staff.id, amountPaise: rupeesToPaise(payAmount) }),
    onSuccess: () => {
      toast.success("Wage payment recorded");
      setPayAmount("");
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const advMut = useMutation({
    mutationFn: () =>
      ipc.updateAdvance({ labourId: staff.id, month, amountPaise: rupeesToPaise(advAmount) }),
    onSuccess: () => {
      toast.success("Advance updated");
      setShowAdvModal(false);
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const addAdvEntryMut = useMutation({
    mutationFn: () =>
      ipc.addLabourAdvanceEntry({
        labourId: staff.id,
        amountPaise: rupeesToPaise(newAdvAmount),
        entryDate: todayIST(),
        paymentMethod: newAdvMethod,
        notes: newAdvNotes.trim() || undefined,
      }),
    onSuccess: () => {
      toast.success("Advance disbursement recorded");
      setNewAdvAmount("");
      setNewAdvNotes("");
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  return (
    <div className="border-b border-border last:border-b-0">
      <div className="px-4 py-3 flex flex-wrap items-center justify-between gap-3 hover:bg-surface-hover/40">
        <div className="flex items-center gap-3 min-w-[220px]">
          <input type="checkbox" checked={selected} onChange={onToggleSelect} className="rounded" />
          <button onClick={() => setExpanded((e) => !e)} className="text-muted hover:text-foreground">
            {expanded ? <ChevronDown className="w-4 h-4" /> : <ChevronRight className="w-4 h-4" />}
          </button>
          <div>
            <div className="font-semibold text-sm flex items-center gap-2">
              {staff.name}
              <span className="text-[10px] px-1.5 py-0.5 rounded bg-surface-hover text-muted uppercase">
                {staff.statusLabel}
              </span>
            </div>
            <div className="text-xs text-muted">
              {staff.role} • {formatRupees(staff.salaryPaise)}/day {staff.phone ? `• ${staff.phone}` : ""}
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {(["present", "half_day", "absent"] as const).map((st) => {
            const active = staff.todayStatus === st;
            const colors =
              st === "present"
                ? active
                  ? "bg-emerald-600 text-white"
                  : "bg-surface-hover text-muted"
                : st === "half_day"
                  ? active
                    ? "bg-amber-600 text-white"
                    : "bg-surface-hover text-muted"
                  : active
                    ? "bg-rose-600 text-white"
                    : "bg-surface-hover text-muted";
            return (
              <button
                key={st}
                disabled={attMut.isPending}
                onClick={() => attMut.mutate(st)}
                className={`px-2.5 py-1 rounded-lg text-xs font-medium capitalize disabled:opacity-50 ${colors}`}
              >
                {st.replace("_", " ")}
              </button>
            );
          })}
        </div>

        <div className="flex items-center gap-3 text-xs font-mono">
          <div>
            <span className="text-muted">Paid: </span>
            <span className="text-emerald-400">{formatRupees(staff.totalPaidPaise)}</span>
          </div>
          <div>
            <span className="text-muted">Due: </span>
            <span className={staff.duePaise > 0 ? "text-amber-400 font-bold" : "text-emerald-400"}>
              {formatRupees(staff.duePaise)}
            </span>
          </div>
          <button
            onClick={() => onEdit(staff)}
            title="Edit staff"
            className="p-1.5 rounded-lg text-muted hover:text-brand hover:bg-surface-hover"
          >
            <Edit3 className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={() => onArchive(staff)}
            title="Archive staff"
            className="p-1.5 rounded-lg text-muted hover:text-rose-400 hover:bg-rose-500/10"
          >
            <Archive className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {expanded && (
        <div className="px-6 py-4 bg-background/50 border-t border-border space-y-4">
          <div className="flex flex-wrap items-center gap-3">
            <form
              onSubmit={(e) => {
                e.preventDefault();
                payMut.mutate();
              }}
              className="flex items-center gap-2"
            >
              <input
                type="number"
                step="0.01"
                min="1"
                required
                placeholder="Pay wage ₹"
                value={payAmount}
                onChange={(e) => setPayAmount(e.target.value)}
                className="w-32 px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
              />
              <button
                type="submit"
                disabled={payMut.isPending}
                className="px-3 py-1.5 rounded-xl bg-emerald-600 text-white text-xs font-medium"
              >
                Pay Wage
              </button>
            </form>
            <button
              onClick={() => setShowAdvModal(true)}
              className="px-3 py-1.5 rounded-xl bg-surface border border-border text-xs hover:bg-surface-hover"
            >
              Month Advance: {formatRupees(staff.monthAdvancePaise)} (Edit)
            </button>
            <div className="text-xs text-muted">
              Month Present: {staff.monthPresentDays}d ({staff.monthHalfDays}h) • Lifetime Earned:{" "}
              <span className="font-mono text-foreground">{formatRupees(staff.lifetimeEarnedPaise)}</span>
            </div>
          </div>

          <div>
            <div className="text-xs font-semibold text-muted mb-2">
              Last 3 Months Summary (Full History Preserved)
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
              {(summaryQuery.data?.months ?? []).map((m) => (
                <div
                  key={`${m.month}-${m.year}`}
                  className="p-3 rounded-xl bg-surface border border-border text-xs space-y-1"
                >
                  <div className="font-semibold flex justify-between">
                    <span>
                      {m.month} {m.year}
                    </span>
                    <span className="text-brand">{m.status}</span>
                  </div>
                  <div className="text-muted">
                    Present: {m.presentDays} • Half: {m.halfDays}
                  </div>
                  <div>
                    Earned: <span className="font-mono">{formatRupees(m.earnedPaise)}</span>
                  </div>
                  <div>
                    Paid: <span className="font-mono text-emerald-400">{formatRupees(m.paidPaise)}</span>
                  </div>
                  <div>
                    Advance: <span className="font-mono">{formatRupees(m.advanceAmountPaise)}</span>
                  </div>
                </div>
              ))}
            </div>
          </div>
        </div>
      )}

      <Modal open={showAdvModal} onClose={() => setShowAdvModal(false)} title={`Monthly Advance — ${staff.name}`}>
        <div className="space-y-4">
          <form
            onSubmit={(e: FormEvent) => {
              e.preventDefault();
              addAdvEntryMut.mutate();
            }}
            className="space-y-2.5 p-3 rounded-xl bg-background/60 border border-border"
          >
            <div className="text-xs font-semibold">Give New Advance (Append-Only Audit Entry)</div>
            <div className="grid grid-cols-2 gap-2">
              <input
                type="number"
                step="0.01"
                min="1"
                required
                placeholder="Amount (₹)"
                value={newAdvAmount}
                onChange={(e) => setNewAdvAmount(e.target.value)}
                className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-sm"
              />
              <select
                value={newAdvMethod}
                onChange={(e) => setNewAdvMethod(e.target.value as "cash" | "upi" | "bank")}
                className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-sm"
              >
                <option value="cash">Cash</option>
                <option value="upi">UPI</option>
                <option value="bank">Bank</option>
              </select>
            </div>
            <div className="flex gap-2">
              <input
                placeholder="Notes (optional)"
                value={newAdvNotes}
                onChange={(e) => setNewAdvNotes(e.target.value)}
                className="flex-1 px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
              />
              <button
                type="submit"
                disabled={addAdvEntryMut.isPending}
                className="px-3 py-1.5 rounded-xl bg-emerald-600 text-white text-xs font-medium"
              >
                + Record Advance
              </button>
            </div>
          </form>

          {(advanceEntriesQuery.data?.length ?? 0) > 0 && (
            <div className="space-y-1.5 max-h-32 overflow-y-auto text-xs border-t border-border pt-2">
              <div className="text-[11px] text-muted font-semibold">Advance Entries ({month})</div>
              {advanceEntriesQuery.data?.map((ent) => (
                <div key={ent.id} className="flex justify-between py-1 border-b border-border/50 last:border-0">
                  <span>
                    {ent.entryDate} · {ent.paymentMethod.toUpperCase()} {ent.notes ? `— ${ent.notes}` : ""}
                  </span>
                  <span className="font-mono font-semibold">{formatRupees(ent.amountPaise)}</span>
                </div>
              ))}
            </div>
          )}

          <form
            onSubmit={(e: FormEvent) => {
              e.preventDefault();
              advMut.mutate();
            }}
            className="space-y-3 border-t border-border pt-3"
          >
            <div>
              <label className="block text-xs text-muted mb-1">Month ({month}) Total Advance Override (₹)</label>
              <input
                type="number"
                step="0.01"
                min="0"
                required
                value={advAmount}
                onChange={(e) => setAdvAmount(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
              <p className="text-[11px] text-muted mt-1">
                Daily wage changes apply only to future attendance — past days preserve their rate snapshot.
              </p>
            </div>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setShowAdvModal(false)}
                className="px-4 py-2 rounded-xl bg-surface-hover text-sm"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={advMut.isPending}
                className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium"
              >
                Update
              </button>
            </div>
          </form>
        </div>
      </Modal>
    </div>
  );
}

export function LabourPage() {
  const qc = useQueryClient();
  const [searchParams, setSearchParams] = useSearchParams();
  const [search, setSearch] = useState("");
  const [page, setPage] = useState(1);
  const [attDate, setAttDate] = useState(todayIST());
  const [month, setMonth] = useState(currentMonthIST());
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [showHire, setShowHire] = useState(false);

  useEffect(() => {
    if (searchParams.get("shortcut") === "new") {
      setShowHire(true);
      setSearchParams({}, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  useShortcutListener("labour_entry", () => setShowHire(true));
  useShortcutListener("new_record", () => setShowHire(true));
  const [showVehicles, setShowVehicles] = useState(false);

  const [newName, setNewName] = useState("");
  const [newRole, setNewRole] = useState("Staff");
  const [customRole, setCustomRole] = useState("");
  const [newSalary, setNewSalary] = useState("500");
  const [newPhone, setNewPhone] = useState("");

  const [editingStaff, setEditingStaff] = useState<LabourStaffView | null>(null);
  const [editName, setEditName] = useState("");
  const [editRole, setEditRole] = useState("");
  const [editSalary, setEditSalary] = useState("");
  const [editPhone, setEditPhone] = useState("");
  const [archiveConfirm, setArchiveConfirm] = useState<LabourStaffView | null>(null);

  const [vehOwner, setVehOwner] = useState("");
  const [vehPlate, setVehPlate] = useState("");

  const labourQuery = useQuery({
    queryKey: ["labour-list", search, attDate, month, page],
    queryFn: () =>
      ipc.getLabourList({ search: search || undefined, date: attDate, month, page, limit: 50 }),
  });

  const vehiclesQuery = useQuery({
    queryKey: ["vehicles"],
    queryFn: () => ipc.listVehicles(),
    enabled: showVehicles,
  });

  const hireMut = useMutation({
    mutationFn: () => {
      const role = newRole === "Other" ? customRole.trim() : newRole;
      return ipc.createLabourStaff({
        name: newName,
        role,
        salaryPaise: rupeesToPaise(newSalary),
        phone: newPhone,
      });
    },
    onSuccess: () => {
      toast.success("Staff member hired");
      setShowHire(false);
      setNewName("");
      setNewRole("Staff");
      setNewSalary("");
      setNewPhone("");
      setCustomRole("");
      void qc.invalidateQueries({ queryKey: ["labour-list"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const editMut = useMutation({
    mutationFn: () => {
      if (!editingStaff) throw new Error("No staff selected");
      return ipc.updateLabourStaff({
        id: editingStaff.id,
        name: editName,
        role: editRole,
        salaryPaise: rupeesToPaise(editSalary),
        phone: editPhone,
      });
    },
    onSuccess: () => {
      toast.success("Staff details updated");
      setEditingStaff(null);
      void qc.invalidateQueries({ queryKey: ["labour-list"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const archiveMut = useMutation({
    mutationFn: (id: string) => ipc.archiveLabourStaff(id),
    onSuccess: () => {
      toast.success("Staff member archived");
      void qc.invalidateQueries({ queryKey: ["labour-list"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const bulkPresentMut = useMutation({
    mutationFn: () =>
      ipc.markAttendance({
        date: attDate,
        records: selectedIds.map((id) => ({ labourId: id, status: "present" })),
      }),
    onSuccess: () => {
      toast.success(`Marked ${selectedIds.length} present`);
      setSelectedIds([]);
      void qc.invalidateQueries({ queryKey: ["labour-list"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const addVehMut = useMutation({
    mutationFn: () => ipc.createVehicle({ ownerName: vehOwner, vehicleNumber: vehPlate }),
    onSuccess: () => {
      toast.success("Vehicle registered");
      setVehOwner("");
      setVehPlate("");
      void qc.invalidateQueries({ queryKey: ["vehicles"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const delVehMut = useMutation({
    mutationFn: (id: string) => ipc.deleteVehicle(id),
    onSuccess: () => {
      toast.success("Vehicle deleted");
      void qc.invalidateQueries({ queryKey: ["vehicles"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const summary = labourQuery.data?.summary;

  return (
    <div className="space-y-6 max-w-7xl mx-auto">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2">
            <HardHat className="w-6 h-6 text-brand" /> Workforce & Fleet
          </h1>
          <p className="text-sm text-muted">Attendance, wages, advances & vehicle registry</p>
        </div>
        <div className="flex gap-2">
          <button
            onClick={() => setShowVehicles((v) => !v)}
            className="flex items-center gap-1.5 px-3.5 py-2 rounded-xl bg-surface border border-border hover:bg-surface-hover text-sm"
          >
            <Truck className="w-4 h-4 text-brand" /> {showVehicles ? "Hide Vehicles" : "Manage Vehicles"}
          </button>
          <button
            onClick={() => setShowHire(true)}
            className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium hover:opacity-90"
          >
            <Plus className="w-4 h-4" /> Hire Staff
          </button>
        </div>
      </div>

      {/* 5 Summary Cards */}
      <div className="grid grid-cols-2 lg:grid-cols-5 gap-4">
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Total Staff</div>
          <div className="text-2xl font-bold mt-1">{summary?.totalStaff ?? 0}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Present on {attDate}</div>
          <div className="text-2xl font-bold text-emerald-400 mt-1">{summary?.presentToday ?? 0}</div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Total Paid</div>
          <div className="text-xl font-bold font-mono text-emerald-400 mt-1">
            {formatRupees(summary?.totalPaidPaise ?? 0)}
          </div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Total Advance</div>
          <div className="text-xl font-bold font-mono mt-1">
            {formatRupees(summary?.totalAdvancePaise ?? 0)}
          </div>
        </div>
        <div className="p-4 rounded-2xl bg-surface border border-border">
          <div className="text-xs text-muted">Total Due</div>
          <div className="text-xl font-bold font-mono text-amber-400 mt-1">
            {formatRupees(summary?.totalDuePaise ?? 0)}
          </div>
        </div>
      </div>

      {/* Vehicle Management Section */}
      {showVehicles && (
        <div className="p-5 rounded-2xl bg-surface border border-border space-y-4">
          <h2 className="font-semibold text-sm flex items-center gap-2">
            <Truck className="w-4 h-4 text-brand" /> Vehicle Registry
          </h2>
          <form
            onSubmit={(e: FormEvent) => {
              e.preventDefault();
              addVehMut.mutate();
            }}
            className="flex flex-wrap gap-2"
          >
            <input
              required
              placeholder="Owner Name"
              value={vehOwner}
              onChange={(e) => setVehOwner(e.target.value)}
              className="px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
            <input
              required
              placeholder="Plate (e.g. KA01AB1234)"
              value={vehPlate}
              onChange={(e) => setVehPlate(e.target.value)}
              className="px-3 py-2 rounded-xl bg-input border border-input-border text-sm uppercase"
            />
            <button
              type="submit"
              disabled={addVehMut.isPending}
              className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium"
            >
              Add Vehicle
            </button>
          </form>
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
            {(vehiclesQuery.data ?? []).map((v) => (
              <div
                key={v.id}
                className="p-3 rounded-xl bg-background/60 border border-border flex items-center justify-between"
              >
                <div>
                  <div className="font-mono font-bold text-sm">{v.vehicleNumber}</div>
                  <div className="text-xs text-muted">{v.ownerName}</div>
                </div>
                <button
                  disabled={delVehMut.isPending}
                  onClick={() => delVehMut.mutate(v.id)}
                  className="p-1.5 text-rose-400 hover:bg-rose-500/10 rounded-lg disabled:opacity-50"
                >
                  <Trash2 className="w-4 h-4" />
                </button>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* Controls */}
      <div className="flex flex-wrap items-center justify-between gap-3 bg-surface p-3.5 rounded-2xl border border-border">
        <div className="flex items-center gap-2">
          <div className="relative w-60">
            <Search className="w-4 h-4 text-muted absolute left-3 top-2.5" />
            <input
              value={search}
              onChange={(e) => {
                setSearch(e.target.value);
                setPage(1);
              }}
              placeholder="Search staff..."
              className="w-full pl-9 pr-3 py-1.5 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          {selectedIds.length > 0 && (
            <button
              disabled={bulkPresentMut.isPending}
              onClick={() => bulkPresentMut.mutate()}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-emerald-600 text-white text-xs font-medium disabled:opacity-50"
            >
              <CheckCircle2 className="w-3.5 h-3.5" /> Mark {selectedIds.length} Present
            </button>
          )}
        </div>
        <div className="flex items-center gap-2 text-xs">
          <label className="text-muted">Attendance Date:</label>
          <input
            type="date"
            value={attDate}
            onChange={(e) => {
              setAttDate(e.target.value);
              setMonth(e.target.value.slice(0, 7));
            }}
            className="px-2.5 py-1.5 rounded-xl bg-input border border-input-border"
          />
        </div>
      </div>

      {/* Staff List */}
      <div className="rounded-2xl bg-surface border border-border overflow-hidden">
        {labourQuery.isLoading ? (
          <div className="p-8 text-center text-muted text-sm">Loading workforce...</div>
        ) : !labourQuery.data || labourQuery.data.staff.length === 0 ? (
          <div className="p-8 text-center text-muted text-sm">
            No active staff found. Click Hire Staff to add workers.
          </div>
        ) : (
          labourQuery.data.staff.map((st) => (
            <LabourRow
              key={st.id}
              staff={st}
              selected={selectedIds.includes(st.id)}
              onToggleSelect={() =>
                setSelectedIds((prev) =>
                  prev.includes(st.id) ? prev.filter((x) => x !== st.id) : [...prev, st.id],
                )
              }
              onEdit={(s) => {
                setEditingStaff(s);
                setEditName(s.name);
                setEditRole(s.role);
                setEditSalary((s.salaryPaise / 100).toString());
                setEditPhone(s.phone);
              }}
              onArchive={(s) => setArchiveConfirm(s)}
              attDate={attDate}
              month={month}
            />
          ))
        )}
        {labourQuery.data && labourQuery.data.totalPages > 1 && (
          <div className="px-4 py-3 border-t border-border flex items-center justify-between text-xs text-muted">
            <span>
              Page {labourQuery.data.page} of {labourQuery.data.totalPages} ({labourQuery.data.total} staff)
            </span>
            <div className="flex gap-1.5">
              <button
                disabled={page <= 1}
                onClick={() => setPage((p) => p - 1)}
                className="p-1.5 rounded-lg border border-border disabled:opacity-40"
              >
                <ChevronLeft className="w-4 h-4" />
              </button>
              <button
                disabled={page >= labourQuery.data.totalPages}
                onClick={() => setPage((p) => p + 1)}
                className="p-1.5 rounded-lg border border-border disabled:opacity-40"
              >
                <ChevronRight className="w-4 h-4" />
              </button>
            </div>
          </div>
        )}
      </div>

      {/* Hire Staff Modal */}
      <Modal open={showHire} onClose={() => setShowHire(false)} title="Hire Staff Member">
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            hireMut.mutate();
          }}
          className="space-y-3"
        >
          <div>
            <label className="block text-xs text-muted mb-1">Full Name *</label>
            <input
              required
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Role *</label>
              <select
                value={newRole}
                onChange={(e) => setNewRole(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              >
                {ROLE_PRESETS.map((r) => (
                  <option key={r} value={r}>
                    {r}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Daily Wage (₹) *</label>
              <input
                required
                type="number"
                step="0.01"
                min="1"
                value={newSalary}
                onChange={(e) => setNewSalary(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          {newRole === "Other" && (
            <div>
              <label className="block text-xs text-muted mb-1">Custom Role *</label>
              <input
                required
                value={customRole}
                onChange={(e) => setCustomRole(e.target.value)}
                placeholder="Enter custom role"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          )}
          <div>
            <label className="block text-xs text-muted mb-1">Phone</label>
            <input
              value={newPhone}
              onChange={(e) => setNewPhone(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={() => setShowHire(false)}
              className="px-4 py-2 rounded-xl bg-surface-hover text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={hireMut.isPending}
              className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium"
            >
              Save
            </button>
          </div>
        </form>
      </Modal>

      {/* Edit Staff Modal */}
      <Modal
        open={Boolean(editingStaff)}
        onClose={() => setEditingStaff(null)}
        title={`Edit Staff — ${editingStaff?.name || ""}`}
      >
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            editMut.mutate();
          }}
          className="space-y-3"
        >
          <div>
            <label className="block text-xs text-muted mb-1">Full Name *</label>
            <input
              required
              value={editName}
              onChange={(e) => setEditName(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-muted mb-1">Role *</label>
              <input
                required
                value={editRole}
                onChange={(e) => setEditRole(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Daily Wage (₹) *</label>
              <input
                required
                type="number"
                step="0.01"
                min="1"
                value={editSalary}
                onChange={(e) => setEditSalary(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Phone</label>
            <input
              value={editPhone}
              onChange={(e) => setEditPhone(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <p className="text-[11px] text-muted">
            Changing the daily wage applies only to future attendance; past days keep their recorded rate snapshot.
          </p>
          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={() => setEditingStaff(null)}
              className="px-4 py-2 rounded-xl bg-surface-hover text-sm"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={editMut.isPending}
              className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium"
            >
              Save Changes
            </button>
          </div>
        </form>
      </Modal>

      {/* Non-blocking Archive Staff Confirmation */}
      <Modal
        open={Boolean(archiveConfirm)}
        onClose={() => setArchiveConfirm(null)}
        title="Archive Staff Member"
      >
        <div className="space-y-4 text-sm">
          <p className="text-muted">
            Archive staff member <strong className="text-foreground">{archiveConfirm?.name}</strong>? Their
            attendance and payroll history will be preserved.
          </p>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setArchiveConfirm(null)}
              className="px-4 py-2 rounded-xl bg-surface-hover text-sm"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={archiveMut.isPending}
              onClick={() => {
                if (archiveConfirm) {
                  archiveMut.mutate(archiveConfirm.id);
                  setArchiveConfirm(null);
                }
              }}
              className="px-4 py-2 rounded-xl bg-rose-600 text-white text-sm font-medium"
            >
              Archive Staff
            </button>
          </div>
        </div>
      </Modal>
    </div>
  );
}
