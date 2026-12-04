import { useEffect, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router-dom";
import { Search, Plus, FileSpreadsheet, FileText, ChevronLeft, ChevronRight, Users, ExternalLink } from "lucide-react";
import toast from "react-hot-toast";
import { DateRangePickerPopover } from "../components/DateRangePickerPopover";
import { Modal } from "../components/Modal";
import { downloadExportResult, formatRupees, ipc, parseIpcError } from "../lib/ipc";
import { useShortcutListener } from "../lib/shortcuts";

export function CustomersPage() {
  const qc = useQueryClient();
  const [searchParams, setSearchParams] = useSearchParams();
  const [search, setSearch] = useState("");
  const [debouncedSearch, setDebouncedSearch] = useState("");
  const [hasDueOnly, setHasDueOnly] = useState(false);
  const [startDate, setStartDate] = useState("");
  const [endDate, setEndDate] = useState("");
  const [page, setPage] = useState(1);
  const [showAdd, setShowAdd] = useState(false);
  const [exporting, setExporting] = useState<"xlsx" | "pdf" | null>(null);

  useEffect(() => {
    if (searchParams.get("shortcut") === "new") {
      setShowAdd(true);
      setSearchParams({}, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  useShortcutListener("new_record", () => setShowAdd(true));
  useShortcutListener("new_customer", () => setShowAdd(true));

  useEffect(() => {
    const t = window.setTimeout(() => setDebouncedSearch(search), 250);
    return () => window.clearTimeout(t);
  }, [search]);

  const [name, setName] = useState("");
  const [phone, setPhone] = useState("");
  const [businessName, setBusinessName] = useState("");
  const [gstNumber, setGstNumber] = useState("");
  const [address, setAddress] = useState("");

  const filter = {
    search: debouncedSearch.trim() || undefined,
    hasDue: hasDueOnly,
    startDate: startDate || undefined,
    endDate: endDate || undefined,
    page,
    limit: 25,
  };

  const { data, isLoading } = useQuery({
    queryKey: ["customers", filter],
    queryFn: () => ipc.listCustomers(filter),
  });

  const createMut = useMutation({
    mutationFn: () =>
      ipc.createCustomer({
        name,
        phone: phone || undefined,
        businessName: businessName || undefined,
        gstNumber: gstNumber || undefined,
        address: address || undefined,
      }),
    onSuccess: () => {
      toast.success("Customer created");
      setShowAdd(false);
      setName("");
      setPhone("");
      setBusinessName("");
      setGstNumber("");
      setAddress("");
      void qc.invalidateQueries({ queryKey: ["customers"] });
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const handleExport = async (kind: "xlsx" | "pdf") => {
    if (exporting) return;
    setExporting(kind);
    try {
      const res =
        kind === "xlsx"
          ? await ipc.exportCustomersXlsx(filter)
          : await ipc.exportCustomersPdf(filter);
      downloadExportResult(res);
      toast.success(`Exported ${res.filename}`);
    } catch (e) {
      toast.error(parseIpcError(e));
    } finally {
      setExporting(null);
    }
  };

  const handleCreate = (e: FormEvent) => {
    e.preventDefault();
    createMut.mutate();
  };

  return (
    <div className="space-y-5 max-w-7xl mx-auto">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2">
            <Users className="w-6 h-6 text-brand" /> Customers
          </h1>
          <p className="text-sm text-muted">{data?.total ?? 0} profiles in local database</p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            disabled={exporting !== null}
            onClick={() => void handleExport("xlsx")}
            className="flex items-center gap-1.5 px-3.5 py-2 rounded-xl bg-surface border border-border hover:bg-surface-hover text-sm disabled:opacity-50"
          >
            <FileSpreadsheet className="w-4 h-4 text-emerald-400" /> {exporting === "xlsx" ? "Exporting..." : "Export Excel"}
          </button>
          <button
            disabled={exporting !== null}
            onClick={() => void handleExport("pdf")}
            className="flex items-center gap-1.5 px-3.5 py-2 rounded-xl bg-surface border border-border hover:bg-surface-hover text-sm disabled:opacity-50"
          >
            <FileText className="w-4 h-4 text-rose-400" /> {exporting === "pdf" ? "Exporting..." : "Export PDF"}
          </button>
          <button
            onClick={() => setShowAdd(true)}
            title="Add Customer (F7 / Ctrl+N)"
            className="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium hover:opacity-90"
          >
            <Plus className="w-4 h-4" /> Add Customer
          </button>
        </div>
      </div>

      {/* Filters */}
      <div className="flex flex-wrap items-center justify-between gap-3 bg-surface p-3.5 rounded-2xl border border-border">
        <div className="flex items-center gap-2">
          <button
            onClick={() => { setHasDueOnly(false); setPage(1); }}
            className={`px-3.5 py-1.5 rounded-xl text-xs font-medium ${!hasDueOnly ? "bg-brand text-white" : "bg-surface-hover text-muted"}`}
          >
            All Profiles
          </button>
          <button
            onClick={() => { setHasDueOnly(true); setPage(1); }}
            className={`px-3.5 py-1.5 rounded-xl text-xs font-medium ${hasDueOnly ? "bg-brand text-white" : "bg-surface-hover text-muted"}`}
          >
            Has Dues
          </button>
        </div>

        <div className="flex flex-wrap items-center gap-2 flex-1 justify-end">
          <div className="relative w-full sm:w-64">
            <Search className="w-4 h-4 text-muted absolute left-3 top-2.5" />
            <input
              type="text"
              value={search}
              onChange={(e) => { setSearch(e.target.value); setPage(1); }}
              placeholder="Search name, phone, business..."
              className="w-full pl-9 pr-3 py-1.5 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <DateRangePickerPopover
            startDate={startDate}
            endDate={endDate}
            onChange={(s, e) => {
              if (s && e && s > e) {
                toast.error("Start date cannot be after end date");
                return;
              }
              setStartDate(s);
              setEndDate(e);
              setPage(1);
            }}
          />
        </div>
      </div>

      {/* Table */}
      <div className="rounded-2xl bg-surface border border-border overflow-hidden">
        <div className="overflow-x-auto">
          <table className="w-full text-sm">
            <thead className="bg-background/60 text-xs text-muted uppercase border-b border-border">
              <tr>
                <th className="text-left px-4 py-3">Customer / Business</th>
                <th className="text-left px-4 py-3">Phone</th>
                <th className="text-left px-4 py-3">Last Sale</th>
                <th className="text-left px-4 py-3">Last Payment</th>
                <th className="text-right px-4 py-3">Current Due</th>
                <th className="text-right px-4 py-3">Action</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {isLoading ? (
                <tr>
                  <td colSpan={6} className="px-4 py-10 text-center text-muted">Loading customers...</td>
                </tr>
              ) : !data || data.data.length === 0 ? (
                <tr>
                  <td colSpan={6} className="px-4 py-10 text-center text-muted">No customers match your filters.</td>
                </tr>
              ) : (
                data.data.map((c) => (
                  <tr key={c.id} className="hover:bg-surface-hover/50">
                    <td className="px-4 py-3">
                      <Link to={`/customers/${c.id}`} className="font-semibold text-foreground hover:text-brand">
                        {c.name}
                      </Link>
                      {c.businessName && <div className="text-xs text-muted">{c.businessName}</div>}
                    </td>
                    <td className="px-4 py-3 text-muted font-mono text-xs">{c.phone || "—"}</td>
                    <td className="px-4 py-3 text-xs">
                      {c.lastSale ? (
                        <div>
                          <div className="font-mono">{formatRupees(c.lastSale.amountPaise)}</div>
                          <div className="text-muted">{c.lastSale.date}</div>
                        </div>
                      ) : "—"}
                    </td>
                    <td className="px-4 py-3 text-xs">
                      {c.lastPayment ? (
                        <div>
                          <div className="font-mono text-emerald-400">{formatRupees(c.lastPayment.amountPaise)}</div>
                          <div className="text-muted">{c.lastPayment.date}</div>
                        </div>
                      ) : "—"}
                    </td>
                    <td className={`px-4 py-3 text-right font-mono font-semibold ${
                      c.currentDuePaise > 0 ? "text-amber-400" : c.currentDuePaise < 0 ? "text-emerald-400" : "text-muted"
                    }`}>
                      {formatRupees(c.currentDuePaise)}
                    </td>
                    <td className="px-4 py-3 text-right">
                      <Link
                        to={`/customers/${c.id}`}
                        className="inline-flex items-center gap-1 px-3 py-1 rounded-lg bg-brand/15 text-brand text-xs font-medium hover:bg-brand/25"
                      >
                        Ledger <ExternalLink className="w-3 h-3" />
                      </Link>
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>

        {/* Pagination */}
        {data && data.totalPages > 1 && (
          <div className="px-4 py-3 border-t border-border flex items-center justify-between text-xs text-muted">
            <span>Page {data.page} of {data.totalPages} ({data.total} total)</span>
            <div className="flex gap-1.5">
              <button
                disabled={page <= 1}
                onClick={() => setPage((p) => p - 1)}
                className="p-1.5 rounded-lg border border-border disabled:opacity-40 hover:bg-surface-hover"
              >
                <ChevronLeft className="w-4 h-4" />
              </button>
              <button
                disabled={page >= data.totalPages}
                onClick={() => setPage((p) => p + 1)}
                className="p-1.5 rounded-lg border border-border disabled:opacity-40 hover:bg-surface-hover"
              >
                <ChevronRight className="w-4 h-4" />
              </button>
            </div>
          </div>
        )}
      </div>

      {/* Add Customer Modal */}
      <Modal open={showAdd} onClose={() => setShowAdd(false)} title="Add Customer Profile">
        <form onSubmit={handleCreate} className="space-y-3.5">
          <div>
            <label className="block text-xs text-muted mb-1">Full Name *</label>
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
              <label className="block text-xs text-muted mb-1">GSTIN (optional)</label>
              <input
                value={gstNumber}
                onChange={(e) => setGstNumber(e.target.value)}
                placeholder="22AAAAA0000A1Z5"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm uppercase"
              />
            </div>
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Business Name</label>
            <input
              value={businessName}
              onChange={(e) => setBusinessName(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">Address</label>
            <textarea
              rows={2}
              value={address}
              onChange={(e) => setAddress(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
            />
          </div>
          <div className="flex justify-end gap-2 pt-2">
            <button type="button" onClick={() => setShowAdd(false)} className="px-4 py-2 rounded-xl bg-surface-hover text-sm">
              Cancel
            </button>
            <button
              type="submit"
              disabled={createMut.isPending}
              className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-medium"
            >
              {createMut.isPending ? "Saving..." : "Save Customer"}
            </button>
          </div>
        </form>
      </Modal>
    </div>
  );
}
