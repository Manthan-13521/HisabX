import { HashRouter, Navigate, Route, Routes } from "react-router-dom";
import { Loader2 } from "lucide-react";
import { AuthProvider, useAuth } from "./lib/auth";
import { AppShell } from "./components/AppShell";
import { LoginPage } from "./pages/LoginPage";
import { DashboardPage } from "./pages/DashboardPage";
import { CustomersPage } from "./pages/CustomersPage";
import { CustomerDetailPage } from "./pages/CustomerDetailPage";
import { SalesPage } from "./pages/SalesPage";
import { PurchasesPage } from "./pages/PurchasesPage";
import { SuppliersPage } from "./pages/SuppliersPage";
import { ReturnsPage } from "./pages/ReturnsPage";
import { ExpensesPage } from "./pages/ExpensesPage";
import { PaymentsPage } from "./pages/PaymentsPage";
import { LabourPage } from "./pages/LabourPage";
import { StockPage } from "./pages/StockPage";
import { AnalyticsPage } from "./pages/AnalyticsPage";
import { InvoicePage } from "./pages/InvoicePage";
import { SettingsPage } from "./pages/SettingsPage";
import { ApprovalsPage } from "./pages/ApprovalsPage";
import { ManufacturingPage } from "./pages/ManufacturingPage";
import { OrdersPage } from "./pages/OrdersPage";
import { AccountsPage } from "./pages/AccountsPage";
import { BusinessHealthPage } from "./pages/BusinessHealthPage";
import { ShortcutsProvider } from "./lib/shortcuts";
import { ShortcutHelpModal } from "./components/ShortcutHelpModal";
import { QuickNavModal } from "./components/QuickNavModal";
import { useState } from "react";

function RootRouter() {
  const { session, loading } = useAuth();
  const [calcOpen, setCalcOpen] = useState(false);

  if (loading) {
    return (
      <div className="min-h-screen flex items-center justify-center bg-background text-foreground gap-2">
        <Loader2 className="w-5 h-5 animate-spin text-brand" />
        <span className="text-sm text-muted">Starting AquaSync Business Desktop...</span>
      </div>
    );
  }

  if (!session) {
    return <LoginPage />;
  }

  return (
    <ShortcutsProvider authenticated={Boolean(session)} onToggleCalculator={() => setCalcOpen((s) => !s)}>
      <AppShell calcOpen={calcOpen} onToggleCalc={() => setCalcOpen((s) => !s)}>
        <Routes>
          <Route path="/" element={<Navigate to="/dashboard" replace />} />
          <Route path="/dashboard" element={<DashboardPage />} />
          <Route path="/customers" element={<CustomersPage />} />
          <Route path="/customers/:customerId" element={<CustomerDetailPage />} />
          <Route path="/sales" element={<SalesPage />} />
          <Route path="/orders" element={<OrdersPage />} />
          <Route path="/purchases" element={<PurchasesPage />} />
          <Route path="/suppliers" element={<SuppliersPage />} />
          <Route path="/returns" element={<ReturnsPage />} />
          <Route path="/expenses" element={<ExpensesPage />} />
          <Route path="/payments" element={<PaymentsPage />} />
          <Route path="/labour" element={<LabourPage />} />
          <Route path="/manufacturing" element={<ManufacturingPage />} />
          <Route path="/stock" element={<StockPage />} />
          <Route path="/accounts" element={<AccountsPage />} />
          <Route path="/analytics" element={<AnalyticsPage />} />
          <Route path="/invoice" element={<InvoicePage />} />
          <Route path="/approvals" element={<ApprovalsPage />} />
          <Route path="/health" element={<BusinessHealthPage />} />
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
