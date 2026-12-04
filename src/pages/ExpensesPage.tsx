import { useEffect, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router-dom";
import { Receipt, Plus, RotateCcw } from "lucide-react";
import toast from "react-hot-toast";
import { Modal } from "../components/Modal";
import { formatRupees, ipc, parseIpcError, rupeesToPaise, todayIST } from "../lib/ipc";
import { useShortcutListener } from "../lib/shortcuts";

const EXPENSE_CATEGORIES = [
  { value: "RENT", label: "Factory / Shop Rent" },
  { value: "ELECTRICITY", label: "Electricity & Power" },
  { value: "TRANSPORT", label: "Delivery / Transport" },
  { value: "MAINTENANCE", label: "Machine Repair & Maintenance" },
  { value: "WAGES", label: "Misc. Casual Wages" },
  { value: "MARKETING", label: "Marketing & Printing" },
  { value: "BANK_CHARGES", label: "Bank / UPI Charges" },
  { value: "OTHER", label: "Other Expenses" },
];

export function ExpensesPage() {
  const qc = useQueryClient();
  const [searchParams, setSearchParams] = useSearchParams();
  const [catFilter, setCatFilter] = useState("");
  const [showAdd, setShowAdd] = useState(false);
  const [confirmReverseId, setConfirmReverseId] = useState<string | null>(null);

  useEffect(() => {
    if (searchParams.get("shortcut") === "new") {
      setShowAdd(true);
      setSearchParams({}, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  useShortcutListener("new_record", () => setShowAdd(true));

  const [expDate, setExpDate] = useState(todayIST());
  const [category, setCategory] = useState("ELECTRICITY");
  const [description, setDescription] = useState("");
  const [amount, setAmount] = useState("");
  const [paymentMethod, setPaymentMethod] = useState("cash");
  const [vendorName, setVendorName] = useState("");
  const [notes, setNotes] = useState("");

  const expQuery = useQuery({
    queryKey: ["expenses-list", catFilter],
    queryFn: () => ipc.listExpenses({ category: catFilter || undefined, page: 1, limit: 100 }),
  });

  const invalidateAll = () => {
    void qc.invalidateQueries({ queryKey: ["expenses-list"] });
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    void qc.invalidateQueries({ queryKey: ["advanced-analytics"] });
  };

  const createMut = useMutation({
    mutationFn: () =>
      ipc.createExpense({
        expenseDate: expDate,
        category,
        description,
        amountPaise: rupeesToPaise(amount),
        paymentMethod,
        vendorName,
        notes,
      }),
    onSuccess: () => {
      toast.success("Expense recorded");
      setShowAdd(false);
      setDescription("");
      setAmount("");
      setVendorName("");
      setNotes("");
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const deleteMut = useMutation({
    mutationFn: (id: string) => ipc.deleteExpense(id),
    onSuccess: () => {
      toast.success("Expense reversed cleanly");
      setConfirmReverseId(null);
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  return (
    <div className="space-y-5 max-w-7xl mx-auto">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2">
            <Receipt className="w-6 h-6 text-brand" /> Business Expenses
          </h1>
          <p className="text-sm text-muted">
            Track rent, electricity, repairs, transport & overhead bills — automatically deducted in Net Profit
          </p>
        </div>
        <button
          onClick={() => setShowAdd(true)}
          className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium hover:opacity-90"
        >
          <Plus className="w-4 h-4" /> Add Expense
        </button>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap gap-1.5">
          <button
            onClick={() => setCatFilter("")}
            className={`px-3 py-1.5 rounded-xl text-xs font-medium border ${
              catFilter === "" ? "bg-brand text-white border-brand" : "bg-surface border-border text-muted"
            }`}
          >
            All Categories
          </button>
          {EXPENSE_CATEGORIES.map((c) => (
            <button
              key={c.value}
              onClick={() => setCatFilter(c.value)}
              className={`px-3 py-1.5 rounded-xl text-xs font-medium border ${
                catFilter === c.value
                  ? "bg-brand text-white border-brand"
                  : "bg-surface border-border text-muted hover:text-foreground"
              }`}
            >
              {c.label}
            </button>
          ))}
        </div>
        <div className="px-4 py-2 rounded-xl bg-surface border border-border text-xs">
          Total Shown:{" "}
          <strong className="font-mono text-rose-400">
            {formatRupees(expQuery.data?.totalAmountPaise ?? 0)}
          </strong>
        </div>
      </div>

      <div className="rounded-2xl bg-surface border border-border overflow-hidden">
        <table className="w-full text-sm text-left">
          <thead className="bg-surface-hover/60 text-xs text-muted uppercase">
            <tr>
              <th className="px-4 py-3">Date</th>
              <th className="px-4 py-3">Category</th>
              <th className="px-4 py-3">Description & Paid To</th>
              <th className="px-4 py-3">Method</th>
              <th className="px-4 py-3 text-right">Amount</th>
              <th className="px-4 py-3 text-right">Action</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border">
            {(expQuery.data?.expenses ?? []).length === 0 ? (
              <tr>
                <td colSpan={6} className="px-4 py-10 text-center text-muted">
                  No expenses logged yet. Click "+ Add Expense" to record rent, electricity, transport, or repairs.
                </td>
              </tr>
            ) : (
              (expQuery.data?.expenses ?? []).map((ex) => (
                <tr key={ex.id} className="hover:bg-surface-hover/40">
                  <td className="px-4 py-3 font-mono text-xs">{ex.expenseDate}</td>
                  <td className="px-4 py-3">
                    <span className="text-[11px] px-2 py-0.5 rounded-full bg-surface-hover text-foreground font-medium">
                      {EXPENSE_CATEGORIES.find((c) => c.value === ex.category)?.label || ex.category}
                    </span>
                  </td>
                  <td className="px-4 py-3">
                    <div className="font-medium">{ex.description}</div>
                    {ex.vendorName && <div className="text-xs text-muted">Paid to: {ex.vendorName}</div>}
                    {ex.notes && <div className="text-xs text-muted">{ex.notes}</div>}
                  </td>
                  <td className="px-4 py-3 uppercase text-xs text-muted">{ex.paymentMethod}</td>
                  <td className="px-4 py-3 text-right font-mono font-semibold text-rose-400">
                    {formatRupees(ex.amountPaise)}
                  </td>
                  <td className="px-4 py-3 text-right">
                    <button
                      onClick={() => setConfirmReverseId(ex.id)}
                      className="inline-flex items-center gap-1 px-2 py-1 rounded-lg text-xs text-rose-400 hover:bg-rose-500/10"
                      title="Reverse expense"
                    >
                      <RotateCcw className="w-3.5 h-3.5" />
                      Reverse
                    </button>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>

      <Modal open={showAdd} title="Record Business Expense" onClose={() => setShowAdd(false)}>
          <form
            onSubmit={(e: FormEvent) => {
              e.preventDefault();
              createMut.mutate();
            }}
            className="space-y-3"
          >
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-muted mb-1">Date</label>
                <input
                  type="date"
                  value={expDate}
                  onChange={(e) => setExpDate(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">Category *</label>
                <select
                  value={category}
                  onChange={(e) => setCategory(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                >
                  {EXPENSE_CATEGORIES.map((c) => (
                    <option key={c.value} value={c.value}>
                      {c.label}
                    </option>
                  ))}
                </select>
              </div>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">What was this expense for? *</label>
              <input
                required
                placeholder="e.g. Monthly factory electricity bill"
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-muted mb-1">Amount (₹) *</label>
                <input
                  required
                  type="number"
                  step="0.01"
                  value={amount}
                  onChange={(e) => setAmount(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">Paid via</label>
                <select
                  value={paymentMethod}
                  onChange={(e) => setPaymentMethod(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                >
                  <option value="cash">Cash</option>
                  <option value="upi">UPI</option>
                  <option value="bank">Bank Transfer</option>
                </select>
              </div>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Paid To (Optional)</label>
              <input
                placeholder="Vendor or biller name"
                value={vendorName}
                onChange={(e) => setVendorName(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Notes (Optional)</label>
              <input
                placeholder="Bill reference or remarks"
                value={notes}
                onChange={(e) => setNotes(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div className="flex justify-end gap-2 pt-2">
              <button
                type="button"
                onClick={() => setShowAdd(false)}
                className="px-4 py-2 rounded-xl border border-border text-sm"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={createMut.isPending}
                className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium"
              >
                {createMut.isPending ? "Saving..." : "Save Expense"}
              </button>
            </div>
          </form>
        </Modal>

      <Modal
        open={Boolean(confirmReverseId)}
        onClose={() => setConfirmReverseId(null)}
        title="Reverse Expense Entry"
        maxWidthClass="max-w-md"
      >
        <div className="space-y-4">
          <p className="text-xs text-muted">
            Reversing this expense posts an audit-safe reversal in your accounts and excludes it from operating expenses and P&L.
          </p>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setConfirmReverseId(null)}
              className="px-4 py-2 rounded-xl border border-border text-sm"
            >
              Keep Expense
            </button>
            <button
              type="button"
              disabled={deleteMut.isPending}
              onClick={() => confirmReverseId && deleteMut.mutate(confirmReverseId)}
              className="px-4 py-2 rounded-xl bg-rose-600 text-white text-sm font-semibold"
            >
              {deleteMut.isPending ? "Reversing..." : "Confirm Reverse"}
            </button>
          </div>
        </div>
      </Modal>
    </div>
  );
}
