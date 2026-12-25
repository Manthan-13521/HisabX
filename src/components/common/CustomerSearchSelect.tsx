import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Search, X, ChevronDown } from "lucide-react";
import { ipc, type CustomerRecord } from "../../lib/ipc";

interface CustomerSearchSelectProps {
  value: string;
  initialLabel?: string;
  onSelect: (customer: CustomerRecord | null) => void;
  placeholder?: string;
  required?: boolean;
  allowClear?: boolean;
}

export function CustomerSearchSelect({
  value,
  initialLabel,
  onSelect,
  placeholder = "Search customer by name, business or phone...",
  required = false,
  allowClear = true,
}: CustomerSearchSelectProps) {
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [debounced, setDebounced] = useState("");
  const [selectedLabel, setSelectedLabel] = useState(initialLabel || "");
  const boxRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const t = window.setTimeout(() => setDebounced(search.trim()), 200);
    return () => window.clearTimeout(t);
  }, [search]);

  useEffect(() => {
    if (!value) {
      setSelectedLabel("");
    } else if (initialLabel) {
      setSelectedLabel(initialLabel);
    }
  }, [value, initialLabel]);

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
    queryKey: ["customer-search-select", debounced],
    queryFn: () =>
      ipc.listCustomers({
        search: debounced || undefined,
        selector: true,
        page: 1,
        limit: 50,
      }),
    enabled: open || (Boolean(value) && !selectedLabel),
  });

  useEffect(() => {
    if (value && data?.data) {
      const match = data.data.find((c) => c.id === value);
      if (match) {
        setSelectedLabel(match.customerCode ? `${match.name} #${match.customerCode}` : match.businessName ? `${match.name} (${match.businessName})` : match.name);
      }
    }
  }, [value, data?.data]);

  const results = search.trim() === debounced ? data?.data ?? [] : [];

  return (
    <div ref={boxRef} className="relative">
      <div
        onClick={() => setOpen((o) => !o)}
        className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm flex items-center justify-between gap-2 cursor-pointer"
      >
        <span className={selectedLabel ? "text-foreground truncate" : "text-muted truncate"}>
          {selectedLabel || placeholder}
        </span>
        <div className="flex items-center gap-1 shrink-0">
          {allowClear && value && (
            <button
              type="button"
              aria-label="Clear customer selection"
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

      {/* Hidden native input for HTML required form validation parity */}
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
        <div className="absolute left-0 right-0 mt-1.5 bg-popover border border-border rounded-xl shadow-2xl z-50 overflow-hidden">
          <div className="p-2 border-b border-border flex items-center gap-2">
            <Search className="w-3.5 h-3.5 text-muted shrink-0" />
            <input
              autoFocus
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search by name, mobile or #ID..."
              className="w-full bg-transparent text-xs text-foreground outline-none"
            />
          </div>
          <div className="max-h-56 overflow-y-auto custom-scrollbar divide-y divide-border/50">
            {results.length === 0 ? (
              <div className="p-3 text-xs text-muted text-center">No matching customers</div>
            ) : (
              results.map((c) => (
                <button
                  key={c.id}
                  type="button"
                  onClick={() => {
                    setSelectedLabel(c.customerCode ? `${c.name} #${c.customerCode}` : c.businessName ? `${c.name} (${c.businessName})` : c.name);
                    setOpen(false);
                    onSelect(c);
                  }}
                  className="w-full text-left px-3 py-2 text-xs hover:bg-surface-hover flex items-center justify-between gap-2"
                >
                  <div className="min-w-0">
                    <div className="font-semibold text-foreground truncate">{c.name}</div>
                    {(c.customerCode || c.businessName || c.phone) && (
                      <div className="text-[11px] text-muted truncate">
                        {[c.customerCode && `#${c.customerCode}`, c.city, c.businessName, c.phone].filter(Boolean).join(" • ")}
                      </div>
                    )}
                  </div>
                  <span className="text-[11px] font-mono text-muted shrink-0">
                    Due ₹{(c.currentDuePaise / 100).toLocaleString("en-IN")}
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
