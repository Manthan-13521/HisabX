import { useEffect, useState, type FormEvent } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Edit2, Loader2, Lock, Plus, Search, Unlock, Users } from "lucide-react";
import toast from "react-hot-toast";
import { formatRupees, ipc, parseIpcError, rupeesToPaise, type CustomerRecord } from "../lib/ipc";
import { resolveDatePreset } from "../lib/ledgerDisplay";
import { Modal } from "../components/common/Modal";
import { ExportActionButtons } from "../components/common/ExportActionButtons";
import { PaginationBar } from "../components/common/PaginationBar";
import { useDebouncedValue } from "../hooks/useDebouncedValue";
import { useShortcutListener } from "../lib/shortcuts";

export function CustomersPage() {
  const navigate = useNavigate();
  const [searchParams, setSearchParams] = useSearchParams();
  const qc = useQueryClient();

  const [search, setSearch] = useState("");
  const debouncedSearch = useDebouncedValue(search, 280);
  const [balanceFilter, setBalanceFilter] = useState<"" | "RECEIVABLE" | "PAYABLE" | "SETTLED">("");
  const [page, setPage] = useState(1);
  const [limit, setLimit] = useState(50);

  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<CustomerRecord | null>(null);
  const [name, setName] = useState("");
  const [city, setCity] = useState("");
  const [phone, setPhone] = useState("");
  const [businessName, setBusinessName] = useState("");
  const [gstNumber, setGstNumber] = useState("");
  const [address, setAddress] = useState("");
  const [notes, setNotes] = useState("");
  const [openingDirection, setOpeningDirection] = useState<"receivable" | "payable">("receivable");
  const [openingAmount, setOpeningAmount] = useState("");
  const [holdReason, setHoldReason] = useState("");

  useEffect(() => {
    if (searchParams.get("shortcut") === "new") {
      openCreate();
      setSearchParams({}, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  useShortcutListener("new_customer", () => openCreate());
  useShortcutListener("new_record", () => openCreate());

  const { data, isLoading, isFetching } = useQuery({
    queryKey: ["customers", debouncedSearch, balanceFilter, page, limit],
    queryFn: () =>
      ipc.listCustomers({
        search: debouncedSearch.trim() || undefined,
        balanceType: balanceFilter || undefined,
        page,
        limit,
      }, true),
    retry: false,
  });

  // Share the initial directory query so filters and paging never change the totals.
  const { data: customerCount } = useQuery({
    queryKey: ["customers", "", "", 1, 50],
    queryFn: () => ipc.listCustomers({ page: 1, limit: 50 }),
    select: (result) => result.total,
    retry: false,
  });
  // Dashboard balances are live across all dates. Bound the unrelated activity query.
  const today = resolveDatePreset("today");
  const { data: balances } = useQuery({
    queryKey: ["dashboard-stats", today],
    queryFn: () => ipc.getDashboardStats(today),
    retry: false,
  });

  function openCreate() {
    setEditing(null);
    setName("");
    setCity("");
    setPhone("");
    setBusinessName("");
    setGstNumber("");
    setAddress("");
    setNotes("");
    setOpeningDirection("receivable");
    setOpeningAmount("");
    setModalOpen(true);
  }

  function openEdit(c: CustomerRecord) {
    setEditing(c);
    setName(c.name);
    setCity(c.city ?? "");
    setPhone(c.phone);
    setBusinessName(c.businessName);
    setGstNumber(c.gstNumber);
    setAddress(c.address);
    setNotes(c.notes || "");
    setOpeningAmount("");
    setHoldReason("");
    setModalOpen(true);
  }

  const { data: editingStatus } = useQuery({
    queryKey: ["customer-data-status", editing?.id],
    queryFn: () => ipc.getCustomerDataStatus(editing!.id),
    enabled: modalOpen && Boolean(editing?.id),
  });

  const holdMutation = useMutation({
    mutationFn: (nextHold: boolean) => {
      if (!editing) throw new Error("No customer selected");
      return ipc.toggleCustomerLegalHold(
        editing.id,
        nextHold,
        nextHold ? holdReason.trim() || "Statutory / dispute hold" : "",
      );
    },
    onSuccess: (_res, nextHold) => {
      toast.success(nextHold ? "Legal Hold enabled" : "Legal Hold removed");
      if (editing) {
        void qc.invalidateQueries({ queryKey: ["customer-data-status", editing.id] });
      }
      void qc.invalidateQueries({ queryKey: ["party-cleanup-preview"] });
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const saveMutation = useMutation({
    mutationFn: async () => {
      if (editing) {
        return ipc.updateCustomer({
          id: editing.id,
          expectedRevision: editing.revision,
          name: name.trim(),
          city: city.trim(),
          phone: phone.trim() || undefined,
          businessName: businessName.trim() || undefined,
          gstNumber: gstNumber.trim() || undefined,
          address: address.trim() || undefined,
          notes: notes.trim() || undefined,
        });
      }
      const mag = openingAmount.trim() ? rupeesToPaise(openingAmount) : 0;
      const signedOpening = openingDirection === "payable" ? -mag : mag;
      return ipc.createCustomer({
        name: name.trim(),
        city: city.trim(),
        phone: phone.trim() || undefined,
        businessName: businessName.trim() || undefined,
        gstNumber: gstNumber.trim() || undefined,
        address: address.trim() || undefined,
        notes: notes.trim() || undefined,
        openingBalancePaise: signedOpening !== 0 ? signedOpening : undefined,
      });
    },
    onSuccess: () => {
      toast.success(editing ? "Customer updated" : "Customer added");
      setModalOpen(false);
      void qc.invalidateQueries({ queryKey: ["customers"] });
      void qc.invalidateQueries({ queryKey: ["customer-search-select"] });
      void qc.invalidateQueries({ queryKey: ["dashboard-stats"] });
    },
    onError: (err) => toast.error(parseIpcError(err)),
  });

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (!name.trim()) {
      toast.error("Customer name is required");
      return;
    }
    saveMutation.mutate();
  };

  const rows = data?.data ?? [];

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-foreground">Customers</h1>
          <p className="text-sm text-muted">
            Unified customer directory tracking receivables, payables, products sent & received
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <ExportActionButtons
            onExport={(kind) =>
              kind === "xlsx"
                ? ipc.exportCustomersXlsx({ search: search || undefined, balanceType: balanceFilter || undefined })
                : ipc.exportCustomersPdf({ search: search || undefined, balanceType: balanceFilter || undefined })
            }
          />
          <button
            type="button"
            onClick={openCreate}
            className="inline-flex items-center gap-2 px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold hover:opacity-90"
          >
            <Plus className="w-4 h-4" />
            Add Customer
          </button>
        </div>
      </div>

      <dl aria-label="Customer totals" className="grid grid-cols-3 gap-3">
        {[
          ["Total Customers", customerCount?.toLocaleString("en-IN"), "text-brand"],
          ["Total Payable", balances && formatRupees(balances.totalPayablesPaise), "text-rose-600 dark:text-rose-400"],
          ["Total Receivable", balances && formatRupees(balances.totalReceivablesPaise), "text-emerald-700 dark:text-emerald-400"],
        ].map(([label, value, color]) => (
          <div key={label} className="min-w-0 rounded-2xl border border-border bg-surface px-4 py-3">
            <dt className="text-xs font-medium text-muted">{label}</dt>
            <dd className={`mt-1 text-lg font-bold tabular-nums break-words xl:text-xl ${color}`}>
              {value ?? "—"}
            </dd>
          </div>
        ))}
      </dl>

      {/* Filters */}
      <div className="flex flex-wrap items-center gap-3">
        <div className="relative flex-1 min-w-60">
          <Search className="w-4 h-4 text-muted absolute left-3 top-2.5" />
          <input
            type="search"
            value={search}
            onChange={(e) => {
              setSearch(e.target.value);
              setPage(1);
            }}
            placeholder="Search by name, business, mobile or #ID..."
            className="w-full pl-9 pr-3 py-2 rounded-xl bg-surface border border-border text-sm text-foreground"
          />
        </div>

        <div className="flex items-center gap-1.5">
          {[
            { k: "", lbl: "All" },
            { k: "RECEIVABLE", lbl: "Receivable" },
            { k: "PAYABLE", lbl: "Payable" },
            { k: "SETTLED", lbl: "Settled" },
          ].map((opt) => (
            <button
              key={opt.k}
              type="button"
              onClick={() => {
                setBalanceFilter(opt.k as typeof balanceFilter);
                setPage(1);
              }}
              className={`px-3 py-1.5 rounded-xl text-xs font-medium border ${
                balanceFilter === opt.k
                  ? "bg-brand text-white border-brand"
                  : "bg-surface border-border text-muted hover:text-foreground"
              }`}
            >
              {opt.lbl}
            </button>
          ))}
        </div>
      </div>

      {/* Customer Table */}
      <div className="bg-surface border border-border rounded-2xl overflow-hidden">
        <div tabIndex={0} role="region" aria-label="Customers directory" className="table-wrapper">
          <table className="w-full text-sm text-left">
            <thead className="bg-surface-hover/80 text-xs text-muted uppercase">
              <tr>
                <th className="px-4 py-3 font-semibold">Customer</th>
                <th className="px-4 py-3 font-semibold">Mobile / GSTIN</th>
                <th className="px-4 py-3 font-semibold text-right">Product Sent / Billed</th>
                <th className="px-4 py-3 font-semibold text-right">Settled / Paid</th>
                <th className="px-4 py-3 font-semibold text-right">Current Balance</th>
                <th className="px-4 py-3 font-semibold text-right">Actions</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border-subtle">
              {isLoading ? (
                <tr>
                  <td colSpan={6} className="px-4 py-10 text-center text-muted">
                    <Loader2 className="w-4 h-4 animate-spin inline mr-2 text-brand" />
                    Loading customers...
                  </td>
                </tr>
              ) : rows.length === 0 ? (
                <tr>
                  <td colSpan={6} className="px-4 py-12 text-center text-muted">
                    <Users className="w-6 h-6 mx-auto mb-2 opacity-40" />
                    No customers match your filters.
                  </td>
                </tr>
              ) : (
                rows.map((c) => {
                  const statusLabel =
                    c.currentDuePaise > 0
                      ? "Receivable"
                      : c.currentDuePaise < 0
                      ? "Payable"
                      : "Settled";
                  return (
                    <tr
                      key={c.id}
                      onClick={() => navigate(`/customers/${c.id}`)}
                      className="hover:bg-surface-hover/60 cursor-pointer"
                    >
                      <td className="px-4 py-3">
                        <div className="font-semibold text-foreground">{c.name}</div>
                        {c.customerCode && (
                          <div className="text-xs font-mono text-muted tabular-nums">#{c.customerCode}</div>
                        )}
                      </td>
                      <td className="px-4 py-3 text-xs text-muted">
                        <div>{c.phone || "—"}</div>
                        {c.gstNumber && <div className="font-mono">{c.gstNumber}</div>}
                      </td>
                      <td className="px-4 py-3 text-right tabular-nums">
                        {formatRupees(c.totalPurchasePaise)}
                      </td>
                      <td className="px-4 py-3 text-right tabular-nums text-muted">
                        {formatRupees(c.totalPaidPaise)}
                      </td>
                      <td className="px-4 py-3 text-right tabular-nums">
                        <div
                          className={`font-bold ${
                            c.currentDuePaise > 0
                              ? "text-emerald-500"
                              : c.currentDuePaise < 0
                              ? "text-rose-500"
                              : "text-muted"
                          }`}
                        >
                          {formatRupees(Math.abs(c.currentDuePaise))}
                        </div>
                        <div className="text-[11px] text-muted">{statusLabel}</div>
                      </td>
                      <td
                        className="px-4 py-3 text-right"
                        onClick={(e) => e.stopPropagation()}
                      >
                        <button
                          type="button"
                          onClick={() => openEdit(c)}
                          aria-label={`Edit ${c.name}`}
                          className="p-1.5 rounded-lg text-muted hover:text-foreground hover:bg-surface-hover"
                        >
                          <Edit2 className="w-4 h-4" />
                        </button>
                      </td>
                    </tr>
                  );
                })
              )}
            </tbody>
          </table>
        </div>

        {data && (
          <PaginationBar
            page={data.page}
            limit={limit}
            total={data.total}
            totalPages={data.totalPages}
            itemLabel="customers"
            isFetching={isFetching}
            onPageChange={(nextPage) => setPage(nextPage)}
            onLimitChange={(nextLimit) => {
              setLimit(nextLimit);
              setPage(1);
            }}
          />
        )}
      </div>

      {/* Add / Edit Customer Modal */}
      <Modal
        open={modalOpen}
        onClose={() => setModalOpen(false)}
        title={editing ? "Edit Customer" : "Add Customer"}
        maxWidthClass="max-w-lg"
      >
        <form onSubmit={handleSubmit} className="space-y-4">
          <div className="grid grid-cols-1 sm:grid-cols-[minmax(0,1.65fr)_minmax(0,1fr)] gap-3">
            <div>
              <label htmlFor="cust-name" className="block text-xs font-medium text-muted mb-1">
                Customer Name *
              </label>
              <input
                id="cust-name"
                type="text"
                required
                value={name}
                onChange={(e) => setName(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
              />
            </div>
            <div>
              <label htmlFor="cust-phone" className="block text-xs font-medium text-muted mb-1">
                Mobile Number
              </label>
              <input
                id="cust-phone"
                type="tel"
                value={phone}
                onChange={(e) => setPhone(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
              />
            </div>
            <div>
              <label htmlFor="cust-city" className="block text-xs font-medium text-muted mb-1">
                City
              </label>
              <input
                id="cust-city"
                type="text"
                maxLength={100}
                value={city}
                onChange={(e) => setCity(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
              />
            </div>
            <div>
              <label htmlFor="cust-gst" className="block text-xs font-medium text-muted mb-1">
                GSTIN
              </label>
              <input
                id="cust-gst"
                type="text"
                value={gstNumber}
                onChange={(e) => setGstNumber(e.target.value.toUpperCase())}
                placeholder="22AAAAA0000A1Z5"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground font-mono"
              />
            </div>
            <div className="sm:col-span-2">
              <label htmlFor="cust-biz" className="block text-xs font-medium text-muted mb-1">
                Business Name
              </label>
              <input
                id="cust-biz"
                type="text"
                value={businessName}
                onChange={(e) => setBusinessName(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
              />
            </div>
          </div>

          <div>
            <label htmlFor="cust-addr" className="block text-xs font-medium text-muted mb-1">
              Address
            </label>
            <input
              id="cust-addr"
              type="text"
              value={address}
              onChange={(e) => setAddress(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
            />
          </div>

          {!editing && (
            <fieldset className="p-3 rounded-xl bg-background border border-border space-y-2">
              <legend className="text-xs font-semibold text-muted px-1">
                Optional Opening Balance
              </legend>
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label htmlFor="cust-open-dir" className="block text-xs text-muted mb-1">
                    Balance Direction
                  </label>
                  <select
                    id="cust-open-dir"
                    value={openingDirection}
                    onChange={(e) => setOpeningDirection(e.target.value as "receivable" | "payable")}
                    className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
                  >
                    <option value="receivable">Receivable (They owe us)</option>
                    <option value="payable">Payable (We owe them)</option>
                  </select>
                </div>
                <div>
                  <label htmlFor="cust-open-amt" className="block text-xs text-muted mb-1">
                    Amount (₹)
                  </label>
                  <input
                    id="cust-open-amt"
                    type="text"
                    inputMode="decimal"
                    value={openingAmount}
                    onChange={(e) => setOpeningAmount(e.target.value)}
                    placeholder="0.00"
                    className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
                  />
                </div>
              </div>
            </fieldset>
          )}

          <div>
            <label htmlFor="cust-notes" className="block text-xs font-medium text-muted mb-1">
              Notes
            </label>
            <textarea
              id="cust-notes"
              rows={2}
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
            />
          </div>

          {editing && editingStatus && (
            <div className="p-3 rounded-xl bg-background border border-border flex flex-wrap items-center justify-between gap-2 text-xs">
              <div>
                <div className="font-semibold text-foreground">Legal Hold Protection</div>
                <div className="text-[11px] text-muted">
                  {editingStatus.legalHold
                    ? `Enabled${editingStatus.legalHoldReason ? `: ${editingStatus.legalHoldReason}` : ""}`
                    : "Prevent accidental deletion or carry-forward cleanup"}
                </div>
              </div>
              <div className="flex items-center gap-2">
                {!editingStatus.legalHold && (
                  <input
                    type="text"
                    value={holdReason}
                    onChange={(e) => setHoldReason(e.target.value)}
                    placeholder="Hold reason (opt)"
                    aria-label="Legal hold reason"
                    className="px-2 py-1 rounded-lg bg-input border border-input-border text-xs w-32"
                  />
                )}
                <button
                  type="button"
                  disabled={holdMutation.isPending}
                  onClick={() => holdMutation.mutate(!editingStatus.legalHold)}
                  className={`inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-[11px] font-semibold ${
                    editingStatus.legalHold
                      ? "bg-amber-500/20 text-amber-400 hover:bg-amber-500/30"
                      : "border border-border hover:bg-surface-hover text-muted hover:text-foreground"
                  }`}
                >
                  {editingStatus.legalHold ? (
                    <>
                      <Lock className="w-3 h-3" /> Legal Hold On (Release)
                    </>
                  ) : (
                    <>
                      <Unlock className="w-3 h-3" /> Legal Hold
                    </>
                  )}
                </button>
              </div>
            </div>
          )}

          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={() => setModalOpen(false)}
              className="px-4 py-2 rounded-xl border border-border text-sm text-foreground"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={saveMutation.isPending}
              className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold disabled:opacity-50"
            >
              {saveMutation.isPending ? "Saving..." : editing ? "Save Changes" : "Create Customer"}
            </button>
          </div>
        </form>
      </Modal>
    </div>
  );
}
