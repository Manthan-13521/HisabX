import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Search, X, ChevronDown, Building2 } from "lucide-react";
import { formatRupees, ipc, type CustomerRecord } from "../lib/ipc";

interface SupplierSearchSelectProps {
  value: string;
  onSelect: (supplier: CustomerRecord | null) => void;
  placeholder?: string;
  required?: boolean;
  allowClear?: boolean;
}

export function SupplierSearchSelect({
  value,
  onSelect,
  placeholder = "Search supplier by name, business or phone...",
  required = false,
  allowClear = true,
}: SupplierSearchSelectProps) {
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [debounced, setDebounced] = useState("");
  const [selectedLabel, setSelectedLabel] = useState("");
  const boxRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const t = window.setTimeout(() => setDebounced(search.trim()), 180);
    return () => window.clearTimeout(t);
  }, [search]);

  useEffect(() => {
    if (!value) setSelectedLabel("");
  }, [value]);

  useEffect(() => {
    const handler = (e: MouseEvent) => {
      if (boxRef.current && !boxRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", handler);
    return () => document.removeEventListener("mousedown", handler);
  }, []);

  const { data } = useQuery({
    queryKey: ["supplier-search-select", debounced],
    queryFn: () =>
      ipc.listParties(
        {
          search: debounced || undefined,
          selector: true,
          page: 1,
          limit: 50,
        },
        "SUPPLIER",
      ),
    enabled: open || (Boolean(value) && !selectedLabel),
  });

  useEffect(() => {
    if (value && data?.data) {
      const match = data.data.find((c) => c.id === value);
      if (match) {
        setSelectedLabel(match.businessName ? `${match.name} (${match.businessName})` : match.name);
      }
    }
  }, [value, data?.data]);

  const results = data?.data ?? [];

  return (
    <div ref={boxRef} className="relative">
      <div
        onClick={() => setOpen((o) => !o)}
        className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm flex items-center justify-between gap-2 cursor-pointer hover:border-brand/50 transition-colors"
      >
        <span className={`flex items-center gap-2 min-w-0 ${selectedLabel ? "text-foreground" : "text-muted"}`}>
          <Building2 className="w-3.5 h-3.5 text-muted shrink-0" />
          <span className="truncate">{selectedLabel || placeholder}</span>
        </span>
        <div className="flex items-center gap-1 shrink-0">
          {allowClear && value && (
            <button
              type="button"
              aria-label="Clear supplier selection"
              onClick={(e) => {
                e.stopPropagation();
                setSelectedLabel("");
                setSearch("");
                onSelect(null);
              }}
              className="p-0.5 text-muted hover:text-rose-400"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
          <ChevronDown className="w-4 h-4 text-muted" />
        </div>
      </div>

      {required && (
        <input
          tabIndex={-1}
          required
          value={value}
          onChange={() => {}}
          className="sr-only"
          aria-hidden="true"
        />
      )}

      {open && (
        <div className="absolute left-0 right-0 mt-1.5 bg-popover border border-border rounded-xl shadow-2xl z-50 overflow-hidden min-w-[260px]">
          <div className="p-2 border-b border-border flex items-center gap-2">
            <Search className="w-3.5 h-3.5 text-muted shrink-0" />
            <input
              autoFocus
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search supplier name, business or phone..."
              className="w-full bg-transparent text-xs text-foreground outline-none"
            />
          </div>
          <div className="max-h-56 overflow-y-auto custom-scrollbar divide-y divide-border/50">
            {results.length === 0 ? (
              <div className="p-3 text-xs text-muted text-center">No matching suppliers</div>
            ) : (
              results.map((s) => (
                <button
                  key={s.id}
                  type="button"
                  onClick={() => {
                    setSelectedLabel(s.businessName ? `${s.name} (${s.businessName})` : s.name);
                    setOpen(false);
                    onSelect(s);
                  }}
                  className="w-full text-left px-3 py-2 text-xs hover:bg-surface-hover flex items-center justify-between gap-2"
                >
                  <div className="min-w-0">
                    <div className="font-semibold text-foreground truncate">{s.name}</div>
                    {(s.businessName || s.phone) && (
                      <div className="text-[11px] text-muted truncate">
                        {[s.businessName, s.phone].filter(Boolean).join(" • ")}
                      </div>
                    )}
                  </div>
                  <span className="text-[11px] font-mono text-muted shrink-0">
                    To Pay {formatRupees(s.supplierPayablePaise ?? 0, false)}
                  </span>
                </button>
              ))
            )}
          </div>
        </div>
      )}
    </div>
  );
}
