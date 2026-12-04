import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Search, X, ChevronDown, Package } from "lucide-react";
import { formatMilli, formatRupees, ipc, type InventoryItemRecord } from "../lib/ipc";

interface InventorySearchSelectProps {
  value: string;
  onSelect: (item: InventoryItemRecord | null) => void;
  placeholder?: string;
  required?: boolean;
  allowClear?: boolean;
  excludeItemId?: string;
  itemTypeFilter?: string[];
}

export function InventorySearchSelect({
  value,
  onSelect,
  placeholder = "Search product or material by name or SKU...",
  required = false,
  allowClear = true,
  excludeItemId,
  itemTypeFilter,
}: InventorySearchSelectProps) {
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
    queryKey: ["inventory-search-select", debounced],
    queryFn: () => ipc.getInventory(debounced || undefined, 1, 60),
    enabled: open || (Boolean(value) && !selectedLabel),
  });

  useEffect(() => {
    if (value && data?.items) {
      const match = data.items.find((it) => it.id === value);
      if (match) {
        setSelectedLabel(`${match.name} (${match.sku})`);
      }
    }
  }, [value, data?.items]);

  const rawItems = data?.items ?? [];
  const results = rawItems.filter((it) => {
    if (excludeItemId && it.id === excludeItemId) return false;
    if (itemTypeFilter && itemTypeFilter.length > 0 && it.itemType) {
      return itemTypeFilter.includes(it.itemType);
    }
    return true;
  });

  return (
    <div ref={boxRef} className="relative">
      <div
        onClick={() => setOpen((o) => !o)}
        className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm flex items-center justify-between gap-2 cursor-pointer hover:border-brand/50 transition-colors"
      >
        <span className={`flex items-center gap-2 min-w-0 ${selectedLabel ? "text-foreground" : "text-muted"}`}>
          <Package className="w-3.5 h-3.5 text-muted shrink-0" />
          <span className="truncate">{selectedLabel || placeholder}</span>
        </span>
        <div className="flex items-center gap-1 shrink-0">
          {allowClear && value && (
            <button
              type="button"
              aria-label="Clear product selection"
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
              placeholder="Search product name or SKU..."
              className="w-full bg-transparent text-xs text-foreground outline-none"
            />
          </div>
          <div className="max-h-60 overflow-y-auto custom-scrollbar divide-y divide-border/50">
            {results.length === 0 ? (
              <div className="p-3 text-xs text-muted text-center">No matching products</div>
            ) : (
              results.map((it) => {
                const avail = it.availableStockMilli ?? it.currentStockMilli;
                return (
                  <button
                    key={it.id}
                    type="button"
                    onClick={() => {
                      setSelectedLabel(`${it.name} (${it.sku})`);
                      setOpen(false);
                      onSelect(it);
                    }}
                    className="w-full text-left px-3 py-2 text-xs hover:bg-surface-hover flex items-center justify-between gap-2"
                  >
                    <div className="min-w-0">
                      <div className="font-semibold text-foreground truncate">{it.name}</div>
                      <div className="text-[11px] text-muted truncate">
                        {it.sku}
                        {it.defaultSellPricePaise ? ` • Default ${formatRupees(it.defaultSellPricePaise, false)}` : ""}
                        {it.avgCostPaise ? ` • Cost ${formatRupees(it.avgCostPaise, false)}` : ""}
                      </div>
                    </div>
                    <div className="text-right shrink-0">
                      <span
                        className={`text-[11px] font-mono ${
                          avail <= 0 ? "text-rose-400" : avail <= it.minimumStockMilli ? "text-amber-400" : "text-emerald-400"
                        }`}
                      >
                        {formatMilli(avail)} {it.unit}
                      </span>
                      {it.reservedStockMilli > 0 && (
                        <div className="text-[10px] text-amber-400/90">
                          Res {formatMilli(it.reservedStockMilli)}
                        </div>
                      )}
                    </div>
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}
