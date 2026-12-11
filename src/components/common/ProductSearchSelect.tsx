import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ChevronDown, Clock, PackageCheck } from "lucide-react";
import { formatRupees, ipc, type ProductCatalogItem } from "../../lib/ipc";

interface ProductSearchSelectProps {
  value: string;
  onChangeName: (name: string) => void;
  onSelectProduct: (product: ProductCatalogItem) => void;
  placeholder?: string;
  inputClassName?: string;
}

export function ProductSearchSelect({
  value,
  onChangeName,
  onSelectProduct,
  placeholder = "Type or pick product name...",
  inputClassName = "w-full pr-8 pl-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground",
}: ProductSearchSelectProps) {
  const [open, setOpen] = useState(false);
  const boxRef = useRef<HTMLDivElement>(null);

  const { data: products = [] } = useQuery({
    queryKey: ["product-catalog"],
    queryFn: () => ipc.listProductCatalog(undefined, false),
  });

  useEffect(() => {
    const handler = (e: MouseEvent) => {
      if (boxRef.current && !boxRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", handler);
    return () => document.removeEventListener("mousedown", handler);
  }, []);

  const needle = value.trim().toLowerCase();
  const filtered = needle
    ? products.filter((p) => p.name.toLowerCase().includes(needle))
    : products;

  const recent = products
    .filter((p) => p.lastUsedAt)
    .sort((a, b) => (b.lastUsedAt || "").localeCompare(a.lastUsedAt || ""))
    .slice(0, 5);

  return (
    <div ref={boxRef} className="relative">
      <div className="relative flex items-center">
        <input
          type="text"
          value={value}
          onFocus={() => setOpen(true)}
          onChange={(e) => {
            onChangeName(e.target.value);
            setOpen(true);
          }}
          placeholder={placeholder}
          className={inputClassName}
        />
        <button
          type="button"
          tabIndex={-1}
          aria-label="Toggle product suggestions"
          onClick={() => setOpen((o) => !o)}
          className="absolute right-2 p-1 text-muted hover:text-foreground"
        >
          <ChevronDown className="w-3.5 h-3.5" />
        </button>
      </div>

      {open && (filtered.length > 0 || recent.length > 0) && (
        <div className="absolute left-0 right-0 mt-1 bg-popover border border-border rounded-xl shadow-2xl z-50 max-h-60 overflow-y-auto custom-scrollbar">
          {!needle && recent.length > 0 && (
            <div className="p-1.5 border-b border-border">
              <div className="px-2 py-1 text-[10px] font-semibold uppercase tracking-wider text-muted flex items-center gap-1">
                <Clock className="w-3 h-3" /> Recently Used
              </div>
              {recent.map((p) => (
                <button
                  key={`rec-${p.id}`}
                  type="button"
                  onClick={() => {
                    onSelectProduct(p);
                    setOpen(false);
                  }}
                  className="w-full px-2.5 py-1.5 rounded-lg text-left text-xs hover:bg-surface-hover flex items-center justify-between gap-2"
                >
                  <span className="font-medium text-foreground truncate">{p.name}</span>
                  <span className="text-muted shrink-0">
                    {formatRupees(p.defaultSellPricePaise)} / {p.unit}
                  </span>
                </button>
              ))}
            </div>
          )}

          <div className="p-1.5">
            {filtered.slice(0, 25).map((p) => (
              <button
                key={p.id}
                type="button"
                onClick={() => {
                  onSelectProduct(p);
                  setOpen(false);
                }}
                className="w-full px-2.5 py-1.5 rounded-lg text-left text-xs hover:bg-surface-hover flex items-center justify-between gap-2"
              >
                <span className="flex items-center gap-1.5 min-w-0">
                  <PackageCheck className="w-3.5 h-3.5 text-brand shrink-0" />
                  <span className="font-medium text-foreground truncate">{p.name}</span>
                </span>
                <span className="text-muted shrink-0">
                  {formatRupees(p.defaultSellPricePaise)} / {p.unit}
                </span>
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
