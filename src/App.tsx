import { Suspense, lazy, useState } from "react";
import { HashRouter, Navigate, Route, Routes } from "react-router-dom";
import { Loader2 } from "lucide-react";
import { AuthProvider, useAuth } from "./lib/auth";
import { AppShell } from "./components/layout/AppShell";
import { LoginPage, ReplaceDefaultPinPage } from "./pages/LoginPage";
import { ShortcutsProvider } from "./lib/shortcuts";
import { ShortcutHelpModal } from "./components/layout/ShortcutHelpModal";
import { QuickNavModal } from "./components/layout/QuickNavModal";

const DashboardPage = lazy(() =>
  import("./pages/DashboardPage").then((m) => ({ default: m.DashboardPage })),
);
const EntryPage = lazy(() =>
  import("./pages/EntryPage").then((m) => ({ default: m.EntryPage })),
);
const CustomersPage = lazy(() =>
  import("./pages/CustomersPage").then((m) => ({ default: m.CustomersPage })),
);
const CustomerDetailPage = lazy(() =>
  import("./pages/CustomerDetailPage").then((m) => ({ default: m.CustomerDetailPage })),
);
const SalesPage = lazy(() =>
  import("./pages/SalesPage").then((m) => ({ default: m.SalesPage })),
);
const PaymentsPage = lazy(() =>
  import("./pages/PaymentsPage").then((m) => ({ default: m.PaymentsPage })),
);
const ExpensesPage = lazy(() =>
  import("./pages/ExpensesPage").then((m) => ({ default: m.ExpensesPage })),
);
const LabourPage = lazy(() =>
  import("./pages/LabourPage").then((m) => ({ default: m.LabourPage })),
);
const InvoicePage = lazy(() =>
  import("./pages/InvoicePage").then((m) => ({ default: m.InvoicePage })),
);
const AnalyticsPage = lazy(() =>
  import("./pages/AnalyticsPage").then((m) => ({ default: m.AnalyticsPage })),
);
const SettingsPage = lazy(() =>
  import("./pages/SettingsPage").then((m) => ({ default: m.SettingsPage })),
);

function RouteLoadingFallback() {
  return (
    <div className="min-h-[240px] flex items-center justify-center gap-2 text-muted text-sm">
      <Loader2 className="w-4 h-4 animate-spin text-brand" />
      <span>Loading page...</span>
    </div>
  );
}

function RootRouter() {
  const { session, status, loading } = useAuth();
  const [calcOpen, setCalcOpen] = useState(false);

  if (loading) {
    return (
      <div className="min-h-screen flex items-center justify-center bg-background text-foreground gap-2">
        <Loader2 className="w-5 h-5 animate-spin text-brand" />
        <span className="text-sm text-muted">Starting Hisab Desktop...</span>
      </div>
    );
  }

  if (!session) {
    return <LoginPage />;
  }

  if (session.mustChangePassword || status?.mustChangePassword) {
    return <ReplaceDefaultPinPage />;
  }

  return (
    <ShortcutsProvider authenticated={Boolean(session)} onToggleCalculator={() => setCalcOpen((s) => !s)}>
      <AppShell calcOpen={calcOpen} onToggleCalc={() => setCalcOpen((s) => !s)}>
        <Suspense fallback={<RouteLoadingFallback />}>
          <Routes>
            <Route path="/" element={<Navigate to="/dashboard" replace />} />
            <Route path="/dashboard" element={<DashboardPage />} />
            <Route path="/entry" element={<EntryPage />} />
            <Route path="/customers" element={<CustomersPage />} />
            <Route path="/customers/:customerId" element={<CustomerDetailPage />} />
            <Route path="/sales" element={<SalesPage />} />
            <Route path="/payments" element={<PaymentsPage />} />
            <Route path="/expenses" element={<ExpensesPage />} />
            <Route path="/labour" element={<LabourPage />} />
            <Route path="/invoice" element={<InvoicePage />} />
            <Route path="/analytics" element={<AnalyticsPage />} />
            <Route path="/settings" element={<SettingsPage />} />
            <Route path="*" element={<Navigate to="/dashboard" replace />} />
          </Routes>
        </Suspense>
      </AppShell>
      <ShortcutHelpModal />
      <QuickNavModal />
    </ShortcutsProvider>
  );
}

export default function App() {
  return (
    <AuthProvider>
      <HashRouter>
        <RootRouter />
      </HashRouter>
    </AuthProvider>
  );
}
