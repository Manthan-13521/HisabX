import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Building2, Plus, Search, Wallet, ChevronLeft, ChevronRight } from "lucide-react";
import toast from "react-hot-toast";
import { Modal } from "../components/Modal";
import { DateRangePickerPopover } from "../components/DateRangePickerPopover";
import { ExportActionButtons } from "../components/ExportActionButtons";
import {
  formatRupees,
  generateIdempotencyKey,
  ipc,
  parseIpcError,
  rupeesToPaise,
  todayIST,
  type CustomerRecord,
} from "../lib/ipc";

export function SuppliersPage() {
  const qc = useQueryClient();
  const [search, setSearch] = useState("");
  const [hasDue, setHasDue] = useState(false);
  const [stmtStartDate, setStmtStartDate] = useState("");
  const [stmtEndDate, setStmtEndDate] = useState("");
  const [page, setPage] = useState(1);

  const [showAdd, setShowAdd] = useState(false);
  const [name, setName] = useState("");
  const [phone, setPhone] = useState("");
  const [bizName, setBizName] = useState("");
  const [gst, setGst] = useState("");
  const [address, setAddress] = useState("");
  const [partyRole, setPartyRole] = useState<"SUPPLIER" | "BOTH">("SUPPLIER");

  const [payModal, setPayModal] = useState<CustomerRecord | null>(null);
  const [payAmt, setPayAmt] = useState("");
  const [payMethod, setPayMethod] = useState<"cash" | "upi" | "bank">("cash");
  const [payDate, setPayDate] = useState(todayIST());
  const [payNotes, setPayNotes] = useState("");

  const suppliersQuery = useQuery({
    queryKey: ["suppliers-list", search, hasDue, page],
    queryFn: () =>
      ipc.listParties(
        {
          search: search || undefined,
          hasDue: hasDue || undefined,
          page,
          limit: 25,
        },
        "SUPPLIER",
      ),
  });

  const invalidateAll = () => {
    void qc.invalidateQueries({ queryKey: ["suppliers-list"] });
    void qc.invalidateQueries({ queryKey: ["suppliers-selector"] });
    void qc.invalidateQueries({ queryKey: ["customers"] });
    void qc.invalidateQueries({ queryKey: ["purchases-list"] });
    void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    void qc.invalidateQueries({ queryKey: ["payments-list"] });
  };

  const createMut = useMutation({
    mutationFn: () =>
      ipc.createParty({
        name,
        phone,
        businessName: bizName,
        gstNumber: gst,
        address,
        partyRole,
      }),
    onSuccess: () => {
      toast.success("Supplier added");
      setShowAdd(false);
      setName("");
      setPhone("");
      setBizName("");
      setGst("");
      setAddress("");
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const [payIdemKey, setPayIdemKey] = useState(() => generateIdempotencyKey());
  const payMut = useMutation({
    mutationFn: () => {
      if (!payModal) throw new Error("No supplier");
      return ipc.paySupplier({
        supplierId: payModal.id,
        paymentMethod: payMethod,
        amountPaise: rupeesToPaise(payAmt),
        date: payDate,
        notes: payNotes,
        idempotencyKey: payIdemKey,
      });
    },
    onSuccess: () => {
      toast.success("Supplier payment recorded");
      setPayModal(null);
      setPayAmt("");
      setPayNotes("");
      setPayIdemKey(generateIdempotencyKey());
      invalidateAll();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const suppliers = suppliersQuery.data?.data ?? [];

  return (
    <div className="space-y-5 max-w-7xl mx-auto">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2">
            <Building2 className="w-6 h-6 text-brand" /> Suppliers & Vendors
          </h1>
          <p className="text-sm text-muted">
            Manage material and product vendors, check money you owe them, and record supplier payments
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <ExportActionButtons
            onExport={(kind) => {
              const f = { search: search || undefined, hasDue: hasDue || undefined };
              return kind === "xlsx" ? ipc.exportSuppliersXlsx(f) : ipc.exportSuppliersPdf(f);
            }}
          />
          <button
            onClick={() => setShowAdd(true)}
            className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium hover:opacity-90"
          >
            <Plus className="w-4 h-4" /> Add Supplier
          </button>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-3">
        <div className="relative flex-1 min-w-[220px] max-w-sm">
          <Search className="w-4 h-4 text-muted absolute left-3 top-2.5" />
          <input
            value={search}
            onChange={(e) => {
              setSearch(e.target.value);
              setPage(1);
            }}
            placeholder="Search supplier name, phone, company..."
            className="w-full pl-9 pr-3 py-2 rounded-xl bg-input border border-input-border text-sm"
          />
        </div>
        <label className="flex items-center gap-2 text-xs text-muted cursor-pointer select-none px-3 py-2 rounded-xl bg-surface border border-border">
          <input
            type="checkbox"
            checked={hasDue}
            onChange={(e) => {
              setHasDue(e.target.checked);
              setPage(1);
            }}
          />
          Only With Balance To Pay
        </label>
        <div className="flex items-center gap-2">
          <span className="text-xs text-muted">Statement Period:</span>
          <DateRangePickerPopover
            startDate={stmtStartDate}
            endDate={stmtEndDate}
            onChange={(s, e) => {
              setStmtStartDate(s);
              setStmtEndDate(e);
            }}
          />
        </div>
      </div>

      <div className="rounded-2xl bg-surface border border-border overflow-hidden">
        <div className="overflow-x-auto">
          <table className="w-full text-sm text-left">
            <thead className="bg-surface-hover/60 text-xs text-muted uppercase">
              <tr>
                <th className="px-4 py-3">Supplier Name</th>
                <th className="px-4 py-3">Phone & Business</th>
                <th className="px-4 py-3">Role</th>
                <th className="px-4 py-3 text-right">Total Bought</th>
                <th className="px-4 py-3 text-right">Total Paid</th>
                <th className="px-4 py-3 text-right">Balance To Pay</th>
                <th className="px-4 py-3 text-right">Action</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {suppliers.length === 0 ? (
                <tr>
                  <td colSpan={7} className="px-4 py-10 text-center text-muted">
                    No suppliers found. Click "+ Add Supplier" to add your vendors.
                  </td>
                </tr>
              ) : (
                suppliers.map((s) => (
                  <tr key={s.id} className="hover:bg-surface-hover/40">
                    <td className="px-4 py-3 font-medium">{s.name}</td>
                    <td className="px-4 py-3 text-xs text-muted">
                      {s.phone || "—"} {s.businessName ? `• ${s.businessName}` : ""}
                    </td>
                    <td className="px-4 py-3">
                      <span className="text-[11px] px-2 py-0.5 rounded-full bg-surface-hover text-muted">
                        {s.partyRole === "BOTH" ? "Customer & Supplier" : "Supplier"}
                      </span>
                    </td>
                    <td className="px-4 py-3 text-right font-mono">
                      {formatRupees(s.supplierTotalPurchasePaise ?? 0)}
                    </td>
                    <td className="px-4 py-3 text-right font-mono text-emerald-400">
                      {formatRupees(s.supplierTotalPaidPaise ?? 0)}
                    </td>
                    <td className="px-4 py-3 text-right font-mono font-bold text-amber-400">
                      {formatRupees(s.supplierPayablePaise ?? 0)}
                    </td>
                    <td className="px-4 py-3 text-right">
                      <div className="inline-flex items-center justify-end gap-1.5">
                        <ExportActionButtons
                          compact
                          xlsxLabel="Excel"
                          pdfLabel="PDF"
                          onExport={(kind) => {
                            const f = {
                              supplierId: s.id,
                              startDate: stmtStartDate || undefined,
                              endDate: stmtEndDate || undefined,
                            };
                            return kind === "xlsx"
                              ? ipc.exportSupplierHistoryXlsx(f)
                              : ipc.exportSupplierHistoryPdf(f);
                          }}
                        />
                        <button
                          onClick={() => {
                            setPayModal(s);
                            setPayAmt(
                              (s.supplierPayablePaise ?? 0) > 0
                                ? ((s.supplierPayablePaise ?? 0) / 100).toString()
                                : "",
                            );
                          }}
                          className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-brand/15 text-brand text-xs font-medium hover:bg-brand/25"
                        >
                          <Wallet className="w-3 h-3" /> Pay
                        </button>
                      </div>
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
        {(suppliersQuery.data?.totalPages ?? 1) > 1 && (
          <div className="px-4 py-3 border-t border-border flex items-center justify-between text-xs text-muted">
            <span>
              Page {page} of {suppliersQuery.data?.totalPages}
            </span>
            <div className="flex gap-2">
              <button
                disabled={page <= 1}
                onClick={() => setPage((p) => p - 1)}
                className="p-1.5 rounded-lg border border-border disabled:opacity-40"
              >
                <ChevronLeft className="w-4 h-4" />
              </button>
              <button
                disabled={page >= (suppliersQuery.data?.totalPages ?? 1)}
                onClick={() => setPage((p) => p + 1)}
                className="p-1.5 rounded-lg border border-border disabled:opacity-40"
              >
                <ChevronRight className="w-4 h-4" />
              </button>
            </div>
          </div>
        )}
      </div>

      <Modal open={showAdd} title="Add New Supplier" onClose={() => setShowAdd(false)}>
          <form
            onSubmit={(e: FormEvent) => {
              e.preventDefault();
              createMut.mutate();
            }}
            className="space-y-3"
          >
            <div>
              <label className="block text-xs text-muted mb-1">Supplier Name *</label>
              <input
                required
                value={name}
                onChange={(e) => setName(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-muted mb-1">Phone</label>
                <input
                  value={phone}
                  onChange={(e) => setPhone(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">Role</label>
                <select
                  value={partyRole}
                  onChange={(e) => setPartyRole(e.target.value as "SUPPLIER" | "BOTH")}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                >
                  <option value="SUPPLIER">Supplier Only</option>
                  <option value="BOTH">Both Supplier & Customer</option>
                </select>
              </div>
            </div>
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-muted mb-1">Company / Business Name</label>
                <input
                  value={bizName}
                  onChange={(e) => setBizName(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">GST Number</label>
                <input
                  value={gst}
                  onChange={(e) => setGst(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm uppercase"
                />
              </div>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Address</label>
              <input
                value={address}
                onChange={(e) => setAddress(e.target.value)}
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
                {createMut.isPending ? "Saving..." : "Save Supplier"}
              </button>
            </div>
          </form>
        </Modal>

      <Modal open={Boolean(payModal)} title={`Pay Supplier — ${payModal?.name ?? ""}`} onClose={() => setPayModal(null)}>
          <form
            onSubmit={(e: FormEvent) => {
              e.preventDefault();
              payMut.mutate();
            }}
            className="space-y-3"
          >
            <div className="p-3 rounded-xl bg-surface-hover text-xs flex justify-between">
              <span className="text-muted">Current Balance To Pay:</span>
              <span className="font-mono font-bold text-amber-400">
                {formatRupees(payModal?.supplierPayablePaise ?? 0)}
              </span>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Amount Paid (₹) *</label>
              <input
                required
                type="number"
                step="0.01"
                value={payAmt}
                onChange={(e) => setPayAmt(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-muted mb-1">Method</label>
                <select
                  value={payMethod}
                  onChange={(e) => setPayMethod(e.target.value as "cash" | "upi" | "bank")}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                >
                  <option value="cash">Cash</option>
                  <option value="upi">UPI</option>
                  <option value="bank">Bank Transfer</option>
                </select>
              </div>
              <div>
                <label className="block text-xs text-muted mb-1">Date</label>
                <input
                  type="date"
                  value={payDate}
                  onChange={(e) => setPayDate(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">Notes</label>
              <input
                value={payNotes}
                onChange={(e) => setPayNotes(e.target.value)}
                placeholder="Bill reference or remarks"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
              />
            </div>
            <div className="flex justify-end gap-2 pt-2">
              <button
                type="button"
                onClick={() => setPayModal(null)}
                className="px-4 py-2 rounded-xl border border-border text-sm"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={payMut.isPending}
                className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium"
              >
                {payMut.isPending ? "Saving..." : "Record Payment"}
              </button>
            </div>
          </form>
        </Modal>
    </div>
  );
}
