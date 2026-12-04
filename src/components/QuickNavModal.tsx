import { useState, type KeyboardEvent } from "react";
import { useNavigate } from "react-router-dom";
import { Search } from "lucide-react";
import { Modal } from "./Modal";
import { useShortcuts } from "../lib/shortcuts";

const DESTINATIONS = [
  { label: "Dashboard Command Center", to: "/dashboard", hint: "F11" },
  { label: "Customers Directory", to: "/customers", hint: "F3 / F7" },
  { label: "Sales Ledger", to: "/sales", hint: "F4" },
  { label: "Orders & Delivery", to: "/orders", hint: "" },
  { label: "Manufacturing (Make Products)", to: "/manufacturing", hint: "" },
  { label: "Purchases & Stock Receipts", to: "/purchases", hint: "F6" },
  { label: "Suppliers Directory", to: "/suppliers", hint: "" },
  { label: "Payments Ledger", to: "/payments", hint: "F5" },
  { label: "Stock & Verification", to: "/stock", hint: "F8" },
  { label: "Sales & Purchase Returns", to: "/returns", hint: "" },
  { label: "Business Expenses", to: "/expenses", hint: "" },
  { label: "Workers & Vehicles", to: "/labour", hint: "F9" },
  { label: "Accounts, P&L & Balance Sheet", to: "/accounts", hint: "" },
  { label: "GST Tax Invoice", to: "/invoice", hint: "F10" },
  { label: "Analytics & Profit", to: "/analytics", hint: "" },
  { label: "Business Health Check", to: "/health", hint: "" },
  { label: "AI Approvals & Audit History", to: "/approvals", hint: "" },
  { label: "Settings, Backups & Shortcuts", to: "/settings", hint: "" },
];

export function QuickNavModal() {
  const { quickNavOpen, setQuickNavOpen } = useShortcuts();
  const navigate = useNavigate();
  const [query, setQuery] = useState("");
  const [selectedIdx, setSelectedIdx] = useState(0);

  const filtered = DESTINATIONS.filter((d) =>
    d.label.toLowerCase().includes(query.trim().toLowerCase())
  );

  const go = (to: string) => {
    setQuickNavOpen(false);
    setQuery("");
    setSelectedIdx(0);
    navigate(to);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setSelectedIdx((i) => Math.min(filtered.length - 1, i + 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setSelectedIdx((i) => Math.max(0, i - 1));
    } else if (e.key === "Enter" && filtered[selectedIdx]) {
      e.preventDefault();
      go(filtered[selectedIdx].to);
    }
  };

  return (
    <Modal open={quickNavOpen} onClose={() => setQuickNavOpen(false)} title="Quick Navigation (Ctrl+K)" maxWidthClass="max-w-md">
      <div className="space-y-3">
        <div className="relative">
          <Search className="w-4 h-4 text-muted absolute left-3 top-2.5" />
          <input
            type="text"
            data-autofocus="true"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setSelectedIdx(0);
            }}
            onKeyDown={onKeyDown}
            placeholder="Jump to module..."
            className="w-full pl-9 pr-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground"
          />
        </div>
        <div className="space-y-1 max-h-72 overflow-y-auto custom-scrollbar">
          {filtered.map((item, idx) => (
            <button
              key={item.to}
              type="button"
              onClick={() => go(item.to)}
              className={`w-full flex items-center justify-between px-3 py-2 rounded-xl text-sm text-left ${
                idx === selectedIdx ? "bg-brand/15 text-brand font-medium" : "hover:bg-surface-hover text-foreground"
              }`}
            >
              <span>{item.label}</span>
              {item.hint && (
                <kbd className="text-[11px] px-1.5 py-0.5 rounded bg-background border border-border font-mono text-muted">
                  {item.hint}
                </kbd>
              )}
            </button>
          ))}
        </div>
      </div>
    </Modal>
  );
}
