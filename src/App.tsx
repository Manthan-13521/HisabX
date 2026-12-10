import { HashRouter, Navigate, Route, Routes } from "react-router-dom";
import { Loader2 } from "lucide-react";
import { AuthProvider, useAuth } from "./lib/auth";
import { AppShell } from "./components/AppShell";
import { LoginPage, ReplaceDefaultPinPage } from "./pages/LoginPage";
import { DashboardPage } from "./pages/DashboardPage";
import { EntryPage } from "./pages/EntryPage";
import { CustomersPage } from "./pages/CustomersPage";
import { CustomerDetailPage } from "./pages/CustomerDetailPage";
import { SalesPage } from "./pages/SalesPage";
import { PaymentsPage } from "./pages/PaymentsPage";
import { ExpensesPage } from "./pages/ExpensesPage";
import { LabourPage } from "./pages/LabourPage";
import { InvoicePage } from "./pages/InvoicePage";
import { AnalyticsPage } from "./pages/AnalyticsPage";
import { SettingsPage } from "./pages/SettingsPage";
import { ShortcutsProvider } from "./lib/shortcuts";
import { ShortcutHelpModal } from "./components/ShortcutHelpModal";
import { QuickNavModal } from "./components/QuickNavModal";
import { useState } from "react";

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
