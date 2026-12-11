import { useState, type KeyboardEvent } from "react";
import { useNavigate } from "react-router-dom";
import { Search } from "lucide-react";
import { Modal } from "../common/Modal";
import { useShortcuts } from "../../lib/shortcuts";

const DESTINATIONS = [
  { label: "Dashboard", to: "/dashboard", hint: "F11" },
  { label: "Entry", to: "/entry", hint: "" },
  { label: "Customers", to: "/customers", hint: "F3 / F7" },
  { label: "Sales", to: "/sales", hint: "F4" },
  { label: "Payments", to: "/payments", hint: "F5" },
  { label: "Expenses", to: "/expenses", hint: "F6" },
  { label: "Payroll", to: "/labour", hint: "F9" },
  { label: "Invoices", to: "/invoice", hint: "F10" },
  { label: "Analysis", to: "/analytics", hint: "F12" },
  { label: "Business Settings", to: "/settings", hint: "" },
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
    <Modal
      open={quickNavOpen}
      onClose={() => setQuickNavOpen(false)}
      title="Quick Navigation (Ctrl+K)"
      maxWidthClass="max-w-md"
      skipDirtyCheck
    >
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
