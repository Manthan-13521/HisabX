import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { ipc, type ShortcutBinding } from "./ipc";

export const DEFAULT_SHORTCUT_LIST: ShortcutBinding[] = [
  { actionId: "help", label: "Shortcut Help", category: "General", keys: "F1", defaultKeys: "F1" },
  { actionId: "focus_date", label: "Transaction Date Field", category: "Data Entry", keys: "F2", defaultKeys: "F2" },
  { actionId: "customer_search", label: "Customers Search", category: "Navigation", keys: "F3", defaultKeys: "F3" },
  { actionId: "new_sale", label: "New Sale", category: "Data Entry", keys: "F4", defaultKeys: "F4" },
  { actionId: "new_payment", label: "New Payment", category: "Data Entry", keys: "F5", defaultKeys: "F5" },
  { actionId: "new_expense", label: "New Expense", category: "Data Entry", keys: "F6", defaultKeys: "F6" },
  { actionId: "new_customer", label: "New Customer", category: "Data Entry", keys: "F7", defaultKeys: "F7" },
  { actionId: "payroll", label: "Payroll", category: "Navigation", keys: "F9", defaultKeys: "F9" },
  { actionId: "invoice", label: "Invoices", category: "Navigation", keys: "F10", defaultKeys: "F10" },
  { actionId: "dashboard", label: "Dashboard", category: "Navigation", keys: "F11", defaultKeys: "F11" },
  { actionId: "analysis", label: "Analysis", category: "Navigation", keys: "F12", defaultKeys: "F12" },
  { actionId: "save_form", label: "Save Current Form", category: "Form Actions", keys: "Ctrl+S", defaultKeys: "Ctrl+S" },
  { actionId: "search_current", label: "Search Current Module", category: "Form Actions", keys: "Ctrl+F", defaultKeys: "Ctrl+F" },
  { actionId: "print_report", label: "Print Current Report", category: "Form Actions", keys: "Ctrl+P", defaultKeys: "Ctrl+P" },
  { actionId: "new_record", label: "New Record in Current Module", category: "Form Actions", keys: "Ctrl+N", defaultKeys: "Ctrl+N" },
  { actionId: "quick_nav", label: "Quick Navigation Palette", category: "Navigation", keys: "Ctrl+K", defaultKeys: "Ctrl+K" },
  { actionId: "cancel_modal", label: "Close / Cancel", category: "General", keys: "Escape", defaultKeys: "Escape" },
];

export type ShortcutActionEvent = CustomEvent<{ actionId: string }>;

export function eventToChord(e: KeyboardEvent): string {
  const parts: string[] = [];
  if (e.ctrlKey || e.metaKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey && !e.key.startsWith("F") && e.key !== "Escape") {
    parts.push("Shift");
  }
  const key = e.key === "Esc" ? "Escape" : e.key.length === 1 ? e.key.toUpperCase() : e.key;
  if (!["Control", "Meta", "Alt", "Shift"].includes(key)) {
    parts.push(key);
  }
  return parts.join("+");
}

interface ShortcutsCtxValue {
  bindings: ShortcutBinding[];
  helpOpen: boolean;
  setHelpOpen: (v: boolean) => void;
  quickNavOpen: boolean;
  setQuickNavOpen: (v: boolean) => void;
  getKeyFor: (actionId: string) => string;
  refreshBindings: () => Promise<void>;
}

const ShortcutsContext = createContext<ShortcutsCtxValue | null>(null);

export function ShortcutsProvider({
  authenticated,
  onToggleCalculator,
  children,
}: {
  authenticated: boolean;
  onToggleCalculator: () => void;
  children: ReactNode;
}) {
  const [bindings, setBindings] = useState<ShortcutBinding[]>(DEFAULT_SHORTCUT_LIST);
  const [helpOpen, setHelpOpen] = useState(false);
  const [quickNavOpen, setQuickNavOpen] = useState(false);
  const navigate = useNavigate();
  const location = useLocation();

  const refreshBindings = useCallback(async () => {
    if (!authenticated) return;
    try {
      const list = await ipc.getShortcuts();
      if (Array.isArray(list) && list.length > 0) {
        setBindings(list);
      }
    } catch {
      // Keep defaults gracefully in isolated test/offline mocks
    }
  }, [authenticated]);

  useEffect(() => {
    void refreshBindings();
  }, [refreshBindings]);

  const chordToAction = useMemo(() => {
    const map = new Map<string, string>();
    for (const b of bindings) {
      map.set(b.keys.toLowerCase(), b.actionId);
    }
    return map;
  }, [bindings]);

  const getKeyFor = useCallback(
    (actionId: string) => bindings.find((b) => b.actionId === actionId)?.keys ?? "",
    [bindings]
  );

  useEffect(() => {
    if (!authenticated) return;

    const handler = (e: KeyboardEvent) => {
      if (e.repeat && e.key !== "Tab") {
        const maybeAction = chordToAction.get(eventToChord(e).toLowerCase());
        if (maybeAction) e.preventDefault();
        return;
      }

      const chord = eventToChord(e).toLowerCase();
      const actionId = chordToAction.get(chord);
      if (!actionId) return;

      const activeEl = document.activeElement as HTMLElement | null;
      if (activeEl?.closest("[data-shortcut-capture='true']")) {
        return;
      }

      if (actionId === "cancel_modal") {
        if (quickNavOpen) {
          e.preventDefault();
          setQuickNavOpen(false);
        } else if (helpOpen) {
          e.preventDefault();
          setHelpOpen(false);
        }
        return;
      }

      if (activeEl?.closest("[data-sensitive-confirm='true']")) {
        return;
      }

      e.preventDefault();

      const dispatchPageEvent = (id: string) => {
        window.dispatchEvent(new CustomEvent("hisab:shortcut", { detail: { actionId: id } }));
      };

      switch (actionId) {
        case "help":
          setHelpOpen((v) => !v);
          break;
        case "quick_nav":
          setQuickNavOpen((v) => !v);
          break;
        case "calculator":
          onToggleCalculator();
          break;
        case "dashboard":
          navigate("/dashboard");
          break;
        case "analysis":
          navigate("/analytics");
          break;
        case "customer_search":
          navigate("/customers");
          window.setTimeout(() => {
            document.querySelector<HTMLInputElement>("input[placeholder*='Search' i]")?.focus();
          }, 40);
          break;
        case "new_sale":
          navigate("/sales?shortcut=new");
          dispatchPageEvent("new_sale");
          break;
        case "new_payment":
          navigate("/payments?shortcut=new");
          dispatchPageEvent("new_payment");
          break;
        case "new_expense":
          navigate("/expenses?shortcut=new");
          dispatchPageEvent("new_expense");
          break;
        case "new_customer":
          navigate("/customers?shortcut=new");
          dispatchPageEvent("new_customer");
          break;
        case "payroll":
          navigate("/labour?shortcut=new");
          dispatchPageEvent("payroll");
          break;
        case "invoice":
          navigate("/invoice");
          break;
        case "focus_date": {
          const dialogDate = document.querySelector<HTMLInputElement>(
            "dialog[open] input[data-hisab-date-input='true'], [role='dialog'] input[data-hisab-date-input='true'], dialog[open] input[type='date']:not([aria-hidden='true']), [role='dialog'] input[type='date']:not([aria-hidden='true'])"
          );
          const pageDate = document.querySelector<HTMLInputElement>(
            "main input[data-hisab-date-input='true'], main input[type='date']:not([aria-hidden='true'])"
          );
          (dialogDate || pageDate)?.focus();
          dispatchPageEvent("focus_date");
          break;
        }
        case "search_current": {
          const searchInp = document.querySelector<HTMLInputElement>(
            "main input[placeholder*='Search' i], main input[type='search']"
          );
          if (searchInp) {
            searchInp.focus();
            searchInp.select();
          } else {
            navigate("/customers");
          }
          break;
        }
        case "new_record":
          dispatchPageEvent("new_record");
          break;
        case "print_report":
          if (location.pathname === "/invoice" || (location.pathname === "/analytics" && document.querySelector('[role="tabpanel"]'))) {
            window.print();
          } else {
            dispatchPageEvent("print_report");
          }
          break;
        case "save_form": {
          const modalForm = document.querySelector<HTMLFormElement>(
            "dialog[open] form, [role='dialog'] form"
          );
          const pageForm =
            modalForm ??
            document.querySelector<HTMLFormElement>("main form:not([data-no-shortcut-submit='true'])");
          if (!pageForm) return;
          const submitBtn = pageForm.querySelector<HTMLButtonElement>("button[type='submit']");
          if (submitBtn?.disabled) return;
          pageForm.requestSubmit();
          break;
        }
      }
    };

    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [authenticated, chordToAction, helpOpen, quickNavOpen, navigate, location.pathname, onToggleCalculator]);

  return (
    <ShortcutsContext.Provider
      value={{ bindings, helpOpen, setHelpOpen, quickNavOpen, setQuickNavOpen, getKeyFor, refreshBindings }}
    >
      {children}
    </ShortcutsContext.Provider>
  );
}

export function useShortcuts() {
  const ctx = useContext(ShortcutsContext);
  if (!ctx) {
    return {
      bindings: DEFAULT_SHORTCUT_LIST,
      helpOpen: false,
      setHelpOpen: () => {},
      quickNavOpen: false,
      setQuickNavOpen: () => {},
      getKeyFor: (id: string) => DEFAULT_SHORTCUT_LIST.find((b) => b.actionId === id)?.keys ?? "",
      refreshBindings: async () => {},
    };
  }
  return ctx;
}

export function useShortcutListener(actionId: string, handler: () => void) {
  useEffect(() => {
    const fn = (e: Event) => {
      const ce = e as CustomEvent<{ actionId: string }>;
      if (ce.detail?.actionId === actionId) {
        handler();
      }
    };
    window.addEventListener("hisab:shortcut", fn);
    return () => window.removeEventListener("hisab:shortcut", fn);
  }, [actionId, handler]);
}
