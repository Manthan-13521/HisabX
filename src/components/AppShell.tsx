import { useState, type ReactNode } from "react";
import { NavLink } from "react-router-dom";
import {
  LayoutDashboard,
  Users,
  ShoppingCart,
  CreditCard,
  HardHat,
  Package,
  BarChart3,
  FileText,
  Settings,
  Calculator,
  Sun,
  Moon,
  LogOut,
  AlertTriangle,
  ChevronLeft,
  ChevronRight,
  Droplets,
  ShieldCheck,
  Keyboard,
  Truck,
  Building2,
  RotateCcw,
  Receipt,
  Factory,
  ClipboardCheck,
  BookOpen,
  Activity,
  ChevronDown,
} from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { useAuth } from "../lib/auth";
import { ipc } from "../lib/ipc";
import { useShortcuts } from "../lib/shortcuts";
import { CalculatorWidget } from "./CalculatorWidget";

const NAV_GROUPS = [
  {
    group: "Overview",
    items: [{ to: "/dashboard", label: "Dashboard", icon: LayoutDashboard, shortcutId: "dashboard" }],
  },
  {
    group: "Sales & Orders",
    items: [
      { to: "/customers", label: "Customers", icon: Users, shortcutId: "customer_search" },
      { to: "/orders", label: "Orders", icon: ClipboardCheck, shortcutId: "" },
      { to: "/sales", label: "Sales", icon: ShoppingCart, shortcutId: "new_sale" },
      { to: "/payments", label: "Payments", icon: CreditCard, shortcutId: "new_payment" },
      { to: "/returns", label: "Returns", icon: RotateCcw, shortcutId: "" },
    ],
  },
  {
    group: "Stock & Making",
    items: [
      { to: "/manufacturing", label: "Manufacturing", icon: Factory, shortcutId: "" },
      { to: "/stock", label: "Stock", icon: Package, shortcutId: "stock_entry" },
      { to: "/purchases", label: "Purchases", icon: Truck, shortcutId: "new_purchase" },
      { to: "/suppliers", label: "Suppliers", icon: Building2, shortcutId: "" },
    ],
  },
  {
    group: "Workers & Costs",
    items: [
      { to: "/expenses", label: "Expenses", icon: Receipt, shortcutId: "" },
      { to: "/labour", label: "Workers", icon: HardHat, shortcutId: "labour_entry" },
    ],
  },
  {
    group: "Books & Reports",
    items: [
      { to: "/accounts", label: "Accounts", icon: BookOpen, shortcutId: "" },
      { to: "/invoice", label: "Invoices", icon: FileText, shortcutId: "invoice" },
      { to: "/analytics", label: "Analytics", icon: BarChart3, shortcutId: "" },
    ],
  },
  {
    group: "System & Checks",
    items: [
      { to: "/health", label: "Business Health", icon: Activity, shortcutId: "" },
      { to: "/approvals", label: "Approvals", icon: ShieldCheck, shortcutId: "" },
      { to: "/settings", label: "Settings", icon: Settings, shortcutId: "" },
    ],
  },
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
  const [collapsedGroups, setCollapsedGroups] = useState<Record<string, boolean>>({});
  const [localCalc, setLocalCalc] = useState(false);
  const showCalc = calcOpen ?? localCalc;
  const toggleCalc = onToggleCalc ?? (() => setLocalCalc((s) => !s));

  const pendingQuery = useQuery({
    queryKey: ["pending-proposals-count"],
    queryFn: async () => {
      try {
        const res = await ipc.listProposalBatches({ status: "PENDING_APPROVAL", page: 1, limit: 1 });
        return res.total;
      } catch {
        return 0;
      }
    },
    refetchInterval: 15000,
  });
  const pendingCount = pendingQuery.data ?? 0;

  const healthPulseQuery = useQuery({
    queryKey: ["quick-health-pulse"],
    queryFn: async () => {
      try {
        return await ipc.runQuickHealthPulse();
      } catch {
        return null;
      }
    },
    refetchInterval: 30000,
  });
  const healthAlertCount =
    (healthPulseQuery.data?.criticalCount ?? 0) + (healthPulseQuery.data?.warningCount ?? 0);
  const gstPolicyPending =
    profile?.gstRegistrationType === "PENDING_CONFIRMATION" ||
    profile?.gstPriceMode === "PENDING_CONFIRMATION";

  const toggleTheme = () => {
    const next = theme === "dark" ? "light" : "dark";
    void applyTheme(next, true);
  };

  return (
    <div className="min-h-screen flex bg-background text-foreground">
      {/* Sidebar */}
      <aside
        className={`${
          collapsed ? "w-18" : "w-60"
        } shrink-0 border-r border-sidebar-border bg-sidebar flex flex-col transition-all duration-200`}
      >
        <div className="h-14 px-4 flex items-center justify-between border-b border-sidebar-border">
          {!collapsed && (
            <div className="flex items-center gap-2 min-w-0">
              <div className="p-1.5 rounded-xl bg-brand/15 text-brand shrink-0">
                <Droplets className="w-5 h-5" />
              </div>
              <div className="truncate">
                <div className="font-bold text-sm truncate">{profile?.name || "AquaSync"}</div>
                <div className="text-[10px] text-muted uppercase tracking-wider">Business Desktop</div>
              </div>
            </div>
          )}
          <button
            onClick={() => setCollapsed((c) => !c)}
            aria-label="Toggle sidebar"
            className="p-1.5 rounded-lg text-muted hover:text-foreground hover:bg-surface-hover"
          >
            {collapsed ? <ChevronRight className="w-4 h-4" /> : <ChevronLeft className="w-4 h-4" />}
          </button>
        </div>

        <nav className="flex-1 p-2.5 space-y-2.5 overflow-y-auto custom-scrollbar">
          {NAV_GROUPS.map(({ group, items }) => {
            const isGroupCollapsed = Boolean(collapsedGroups[group]) && !collapsed;
            return (
              <div key={group} className="space-y-0.5">
                {!collapsed && (
                  <button
                    type="button"
                    onClick={() =>
                      setCollapsedGroups((prev) => ({ ...prev, [group]: !prev[group] }))
                    }
                    className="w-full px-3 py-1 flex items-center justify-between text-[10px] font-semibold uppercase tracking-wider text-muted/70 hover:text-foreground"
                  >
                    <span>{group}</span>
                    <ChevronDown
                      className={`w-3 h-3 transition-transform ${isGroupCollapsed ? "-rotate-90" : ""}`}
                    />
                  </button>
                )}
                {!isGroupCollapsed &&
                  items.map(({ to, label, icon: Icon, shortcutId }) => {
                    const keyHint = shortcutId ? getKeyFor(shortcutId) : "";
                    return (
                      <NavLink
                        key={to}
                        to={to}
                        title={keyHint ? `${label} (${keyHint})` : label}
                        className={({ isActive }) =>
                          `flex items-center justify-between gap-2 px-3 py-1.5 rounded-xl text-sm font-medium transition-colors ${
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
                        {!collapsed && to === "/approvals" && pendingCount > 0 && (
                          <span className="text-[10px] px-1.5 py-0.5 rounded-full bg-amber-500 text-black font-bold">
                            {pendingCount}
                          </span>
                        )}
                        {!collapsed && to === "/health" && healthAlertCount > 0 && (
                          <span className="text-[10px] px-1.5 py-0.5 rounded-full bg-rose-500 text-white font-bold">
                            {healthAlertCount}
                          </span>
                        )}
                      </NavLink>
                    );
                  })}
              </div>
            );
          })}
        </nav>

        <div className="p-2.5 border-t border-sidebar-border space-y-1">
          <button
            onClick={toggleTheme}
            className="w-full flex items-center gap-3 px-3 py-2 rounded-xl text-sm text-muted hover:text-foreground hover:bg-surface-hover"
          >
            {theme === "dark" ? <Sun className="w-4 h-4 shrink-0" /> : <Moon className="w-4 h-4 shrink-0" />}
            {!collapsed && <span>{theme === "dark" ? "Light Mode" : "Dark Mode"}</span>}
          </button>
          <button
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
            <span className="text-xs px-2.5 py-1 rounded-full bg-emerald-500/10 text-emerald-400 font-medium border border-emerald-500/20">
              Offline Local SQLite
            </span>
            {status?.mustChangePassword && (
              <NavLink
                to="/settings"
                className="flex items-center gap-1.5 text-xs px-2.5 py-1 rounded-full bg-amber-500/10 text-amber-400 border border-amber-500/20 hover:bg-amber-500/20"
              >
                <AlertTriangle className="w-3.5 h-3.5" />
                Default PIN active — change PIN in Settings
              </NavLink>
            )}
            {gstPolicyPending && (
              <NavLink
                to="/settings"
                className="flex items-center gap-1.5 text-xs px-2.5 py-1 rounded-full bg-sky-500/10 text-sky-300 border border-sky-500/20 hover:bg-sky-500/20"
              >
                <AlertTriangle className="w-3.5 h-3.5" />
                Confirm GST Settings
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
              title={`Calculator (${getKeyFor("calculator") || "F12"})`}
              className="flex items-center gap-2 px-3 py-1.5 rounded-xl bg-surface-hover hover:bg-brand/15 text-sm text-foreground border border-border"
            >
              <Calculator className="w-4 h-4 text-brand" />
              <span>Calculator</span>
            </button>
          </div>
        </header>

        {status && status.startupWarnings.length > 0 && (
          <div className="bg-amber-500/10 border-b border-amber-500/20 px-6 py-2 text-xs text-amber-300 flex items-center gap-2">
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
