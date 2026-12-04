import { useState, type ReactNode } from "react";
import { NavLink } from "react-router-dom";
import {
  LayoutDashboard,
  Users,
  ShoppingCart,
  CreditCard,
  Receipt,
  HardHat,
  FileText,
  BarChart3,
  Settings,
  Calculator,
  Sun,
  Moon,
  LogOut,
  AlertTriangle,
  ChevronLeft,
  ChevronRight,
  BookOpenCheck,
  Keyboard,
} from "lucide-react";
import { useAuth } from "../lib/auth";
import { useShortcuts } from "../lib/shortcuts";
import { CalculatorWidget } from "./CalculatorWidget";

const HISAB_NAV_ITEMS = [
  { to: "/dashboard", label: "Dashboard", icon: LayoutDashboard, shortcutId: "dashboard" },
  { to: "/customers", label: "Customers", icon: Users, shortcutId: "customer_search" },
  { to: "/sales", label: "Sales", icon: ShoppingCart, shortcutId: "new_sale" },
  { to: "/payments", label: "Payments", icon: CreditCard, shortcutId: "new_payment" },
  { to: "/expenses", label: "Expenses", icon: Receipt, shortcutId: "new_expense" },
  { to: "/labour", label: "Payroll", icon: HardHat, shortcutId: "payroll" },
  { to: "/invoice", label: "Invoices", icon: FileText, shortcutId: "invoice" },
  { to: "/analytics", label: "Analysis", icon: BarChart3, shortcutId: "analysis" },
  { to: "/settings", label: "Business Settings", icon: Settings, shortcutId: "" },
];

export function AppShell({
  children,
  calcOpen,
  onToggleCalc,
}: {
  children: ReactNode;
  calcOpen?: boolean;
  onToggleCalc?: () => void;
}) {
  const { status, profile, theme, applyTheme, logout } = useAuth();
  const { getKeyFor, setHelpOpen } = useShortcuts();
  const [collapsed, setCollapsed] = useState(false);
  const [localCalc, setLocalCalc] = useState(false);
  const showCalc = calcOpen ?? localCalc;
  const toggleCalc = onToggleCalc ?? (() => setLocalCalc((s) => !s));

  const toggleTheme = () => {
    const next = theme === "dark" ? "light" : "dark";
    void applyTheme(next, true);
  };

  return (
    <div className="min-h-screen flex bg-background text-foreground">
      {/* Sidebar — Strictly 9 Primary Modules */}
      <aside
        className={`${
          collapsed ? "w-18" : "w-60"
        } shrink-0 border-r border-sidebar-border bg-sidebar flex flex-col transition-all duration-200`}
      >
        <div className="h-14 px-4 flex items-center justify-between border-b border-sidebar-border">
          {!collapsed && (
            <div className="flex items-center gap-2.5 min-w-0">
              <div className="p-1.5 rounded-xl bg-brand/15 text-brand shrink-0">
                <BookOpenCheck className="w-5 h-5" />
              </div>
              <div className="truncate">
                <div className="font-bold text-sm truncate">{profile?.name || "Hisab"}</div>
                <div className="text-[10px] text-muted uppercase tracking-wider">Hisab Accounting</div>
              </div>
            </div>
          )}
          <button
            type="button"
            onClick={() => setCollapsed((c) => !c)}
            aria-label="Toggle sidebar"
            className="p-1.5 rounded-lg text-muted hover:text-foreground hover:bg-surface-hover"
          >
            {collapsed ? <ChevronRight className="w-4 h-4" /> : <ChevronLeft className="w-4 h-4" />}
          </button>
        </div>

        <nav aria-label="Main navigation" className="flex-1 p-2.5 space-y-1 overflow-y-auto custom-scrollbar">
          {HISAB_NAV_ITEMS.map(({ to, label, icon: Icon, shortcutId }) => {
            const keyHint = shortcutId ? getKeyFor(shortcutId) : "";
            return (
              <NavLink
                key={to}
                to={to}
                title={keyHint ? `${label} (${keyHint})` : label}
                className={({ isActive }) =>
                  `flex items-center justify-between gap-2 px-3 py-2 rounded-xl text-sm font-medium transition-colors ${
                    isActive
                      ? "bg-sidebar-accent text-brand"
                      : "text-muted hover:text-foreground hover:bg-surface-hover"
                  }`
                }
              >
                <span className="flex items-center gap-3 min-w-0">
                  <Icon className="w-4 h-4 shrink-0" />
                  {!collapsed && <span className="truncate">{label}</span>}
                </span>
              </NavLink>
            );
          })}
        </nav>

        <div className="p-2.5 border-t border-sidebar-border space-y-1">
          <button
            type="button"
            onClick={toggleTheme}
            className="w-full flex items-center gap-3 px-3 py-2 rounded-xl text-sm text-muted hover:text-foreground hover:bg-surface-hover"
          >
            {theme === "dark" ? <Sun className="w-4 h-4 shrink-0" /> : <Moon className="w-4 h-4 shrink-0" />}
            {!collapsed && <span>{theme === "dark" ? "Light Mode" : "Dark Mode"}</span>}
          </button>
          <button
            type="button"
            onClick={() => void logout()}
            className="w-full flex items-center gap-3 px-3 py-2 rounded-xl text-sm text-rose-400 hover:bg-rose-500/10"
          >
            <LogOut className="w-4 h-4 shrink-0" />
            {!collapsed && <span>Lock / Sign Out</span>}
          </button>
        </div>
      </aside>

      {/* Main Content */}
      <div className="flex-1 flex flex-col min-w-0">
        <header className="h-14 px-6 border-b border-border bg-surface/80 backdrop-blur flex items-center justify-between gap-4 shrink-0">
          <div className="flex items-center gap-3 min-w-0">
            <span className="text-xs px-2.5 py-1 rounded-full bg-emerald-500/10 text-emerald-500 font-medium border border-emerald-500/20">
              Hisab • Offline Local SQLite
            </span>
            {status?.mustChangePassword && (
              <NavLink
                to="/settings"
                className="flex items-center gap-1.5 text-xs px-2.5 py-1 rounded-full bg-amber-500/10 text-amber-500 border border-amber-500/20 hover:bg-amber-500/20"
              >
                <AlertTriangle className="w-3.5 h-3.5" />
                Default PIN active — change PIN in Settings
              </NavLink>
            )}
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setHelpOpen(true)}
              title={`Keyboard Shortcuts (${getKeyFor("help") || "F1"})`}
              className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-xl bg-surface-hover hover:bg-brand/15 text-xs text-muted hover:text-foreground border border-border"
            >
              <Keyboard className="w-3.5 h-3.5 text-brand" />
              <span>Shortcuts ({getKeyFor("help") || "F1"})</span>
            </button>
            <button
              type="button"
              onClick={toggleCalc}
              title="Open Calculator"
              className="flex items-center gap-2 px-3 py-1.5 rounded-xl bg-surface-hover hover:bg-brand/15 text-sm text-foreground border border-border"
            >
              <Calculator className="w-4 h-4 text-brand" />
              <span>Calculator</span>
            </button>
          </div>
        </header>

        {status && status.startupWarnings.length > 0 && (
          <div className="bg-amber-500/10 border-b border-amber-500/20 px-6 py-2 text-xs text-amber-400 flex items-center gap-2">
            <AlertTriangle className="w-4 h-4 shrink-0" />
            <span>{status.startupWarnings.join(" • ")}</span>
          </div>
        )}

        <main className="flex-1 p-6 overflow-y-auto custom-scrollbar">{children}</main>
      </div>

      {showCalc && <CalculatorWidget onClose={toggleCalc} />}
    </div>
  );
}
