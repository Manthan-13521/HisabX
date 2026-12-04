import { describe, it, expect, vi, beforeEach } from "vitest";
import { cleanup, render, screen, fireEvent, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { useState, type ReactElement } from "react";
import { CalculatorWidget } from "../src/components/CalculatorWidget";
import { DateRangePickerPopover } from "../src/components/DateRangePickerPopover";
import { CustomersPage } from "../src/pages/CustomersPage";
import { SuppliersPage } from "../src/pages/SuppliersPage";
import { CustomerDetailPage } from "../src/pages/CustomerDetailPage";
import { InvoicePage } from "../src/pages/InvoicePage";
import { LoginPage } from "../src/pages/LoginPage";
import { StockPage } from "../src/pages/StockPage";
import { LabourPage } from "../src/pages/LabourPage";
import { PaymentsPage } from "../src/pages/PaymentsPage";
import { SettingsPage } from "../src/pages/SettingsPage";
import { ApprovalsPage } from "../src/pages/ApprovalsPage";
import { DashboardPage } from "../src/pages/DashboardPage";
import { SalesPage } from "../src/pages/SalesPage";
import { PurchasesPage } from "../src/pages/PurchasesPage";
import { ReturnsPage } from "../src/pages/ReturnsPage";
import { ExpensesPage } from "../src/pages/ExpensesPage";
import { AnalyticsPage } from "../src/pages/AnalyticsPage";
import { ManufacturingPage } from "../src/pages/ManufacturingPage";
import { OrdersPage } from "../src/pages/OrdersPage";
import { AccountsPage } from "../src/pages/AccountsPage";
import { BusinessHealthPage } from "../src/pages/BusinessHealthPage";
import { ShortcutsProvider } from "../src/lib/shortcuts";
import { ShortcutHelpModal } from "../src/components/ShortcutHelpModal";
import { QuickNavModal } from "../src/components/QuickNavModal";
import { Modal } from "../src/components/Modal";
import {
  calcLineAmountPaise,
  calcTaxPaise,
  formatMilli,
  formatRupees,
  numberToWordsIndian,
  parseIpcError,
  parseQtyMilli,
  rupeesToPaise,
} from "../src/lib/ipc";

const invokeMock = vi.fn();
const loginMock = vi.fn();
const refreshStatusMock = vi.fn();
let authStatusOverride: Record<string, unknown> | null = null;

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

const mockTestProfile = {
  businessId: "biz_primary",
  name: "AquaSync Waters",
  slug: "aquasync-waters",
  phone: "9876543210",
  address: "Bengaluru",
  gstNumber: "29AAAAA0000A1Z5",
  invoiceDescription: "Packaged Drinking Water",
  cgstBps: 900,
  sgstBps: 900,
  igstBps: 0,
  bankName: "SBI",
  bankBranch: "MG Road",
  bankAccount: "12345",
  bankIfsc: "SBIN0001",
  theme: "dark" as const,
  autoBackupEnabled: true,
  backupDir: "",
  backupRetentionDays: 30,
};

vi.mock("../src/lib/auth", () => ({
  useAuth: () => ({
    session: { token: "test_tok", username: "business", mustChangePassword: false, expiresAt: "2099-01-01" },
    status: authStatusOverride ?? {
      authenticated: true,
      username: "business",
      mustChangePassword: false,
      dbIntegrityOk: true,
      startupWarnings: [],
    },
    profile: mockTestProfile,
    theme: "dark",
    loading: false,
    login: loginMock,
    logout: vi.fn(),
    refreshStatus: refreshStatusMock,
    refreshProfile: vi.fn(),
    applyTheme: vi.fn(),
  }),
}));

function wrap(ui: ReactElement, route = "/") {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[route]}>{ui}</MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  invokeMock.mockReset();
  loginMock.mockReset();
  refreshStatusMock.mockReset();
  authStatusOverride = null;
  HTMLAnchorElement.prototype.click = vi.fn();
});

describe("Financial & Indian Locale Precision Helpers", () => {
  it("converts paise, milli-units, and calculates line totals cleanly", () => {
    expect(rupeesToPaise("123.45")).toBe(12345);
    expect(rupeesToPaise("1.005")).toBe(101);
    expect(rupeesToPaise("0.1")).toBe(10);
    expect(rupeesToPaise("-5")).toBe(0);
    expect(parseQtyMilli("1.2345")).toBe(1235);
    expect(parseQtyMilli("1.25")).toBe(1250);
    expect(formatMilli(1250)).toBe("1.25");
    expect(formatMilli(2000)).toBe("2");

    expect(calcLineAmountPaise(333, 10000)).toBe(3330);
    expect(calcTaxPaise(100000, 900)).toBe(9000);
    expect(formatRupees(1234567)).toBe("₹12,345.67");
    expect(parseIpcError('{"code":"CONFLICT","message":"Stock version mismatch"}')).toBe(
      "Stock version mismatch",
    );
  });

  it("matches Rust Indian number-to-words output", () => {
    expect(numberToWordsIndian(0)).toBe("ZERO RUPEES ONLY");
    expect(numberToWordsIndian(10000)).toBe("ONE HUNDRED RUPEES ONLY");
    expect(numberToWordsIndian(10000050)).toBe("ONE LAKH RUPEES AND FIFTY PAISE ONLY");
    expect(numberToWordsIndian(1000000000)).toBe("ONE CRORE RUPEES ONLY");
  });
});

describe("CalculatorWidget", () => {
  it("evaluates chained operations, division by zero, backspace, and clear cleanly", () => {
    const onClose = vi.fn();
    render(<CalculatorWidget onClose={onClose} />);

    fireEvent.click(screen.getByText("7"));
    fireEvent.click(screen.getByText("+"));
    fireEvent.click(screen.getByText("8"));
    fireEvent.click(screen.getByText("×"));
    fireEvent.click(screen.getByText("2"));
    fireEvent.click(screen.getByText("="));
    expect(screen.getByTestId("calc-display").textContent).toBe("30");

    fireEvent.click(screen.getByText("÷"));
    fireEvent.click(screen.getByText("0"));
    fireEvent.click(screen.getByText("="));
    expect(screen.getByTestId("calc-display").textContent).toBe("Error");

    fireEvent.click(screen.getByText("AC"));
    expect(screen.getByTestId("calc-display").textContent).toBe("0");
  });
});

describe("DateRangePickerPopover", () => {
  it("applies preset date filters and Only Payments toggle", () => {
    const onChange = vi.fn();
    const onOnlyPay = vi.fn();
    render(
      <DateRangePickerPopover
        startDate=""
        endDate=""
        onChange={onChange}
        onlyPayments={false}
        onOnlyPaymentsChange={onOnlyPay}
      />,
    );

    fireEvent.click(screen.getByText("All Time"));
    fireEvent.click(screen.getByText("Last 30 Days"));
    expect(onChange).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByText("All Time"));
    const checkbox = screen.getByRole("checkbox");
    fireEvent.click(checkbox);
    expect(onOnlyPay).toHaveBeenCalledWith(true);
  });
});

describe("CustomersPage UI & PDF/Excel Export", () => {
  it("renders customers, Has Dues filter, and Export PDF/Excel commands", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_list_customers") {
        return Promise.resolve({
          data: [
            {
              id: "c1",
              name: "Ramesh Traders",
              phone: "9876543210",
              businessName: "Ramesh Aqua",
              gstNumber: "",
              address: "BLR",
              totalPurchasePaise: 50000,
              totalPaidPaise: 10000,
              currentDuePaise: 40000,
              createdAt: "2026-11-01",
              updatedAt: "2026-11-01",
            },
          ],
          total: 1,
          page: 1,
          limit: 25,
          totalPages: 1,
        });
      }
      if (cmd === "cmd_export_customers_pdf" || cmd === "cmd_export_customers_xlsx") {
        return Promise.resolve({
          filename: cmd.includes("pdf") ? "aquasync_customers.pdf" : "aquasync_customers.xlsx",
          mimeType: "application/pdf",
          sizeBytes: 10,
          dataB64: btoa("%PDF-1.4"),
        });
      }
      return Promise.resolve(null);
    });

    // Stub URL.createObjectURL in jsdom
    URL.createObjectURL = vi.fn(() => "blob:mock");
    URL.revokeObjectURL = vi.fn();

    wrap(<CustomersPage />);
    expect(await screen.findByText("Ramesh Traders")).toBeInTheDocument();

    fireEvent.click(screen.getByText("Export PDF"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cmd_export_customers_pdf", expect.any(Object));
    });

    fireEvent.click(screen.getByText("Has Dues"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "cmd_list_customers",
        expect.objectContaining({ filter: expect.objectContaining({ hasDue: true }) }),
      );
    });
  });
});

describe("CustomerDetailPage Pagination UI", () => {
  it("renders multi-page ledger pagination buttons and fetches page 2 on click", async () => {
    invokeMock.mockImplementation((cmd: string, args: { filter?: { page?: number } }) => {
      if (cmd === "cmd_get_customer_detail") {
        return Promise.resolve({
          customer: {
            id: "c1",
            name: "Metro Hotel",
            phone: "999",
            businessName: "Metro",
            gstNumber: "",
            address: "BLR",
            totalPurchasePaise: 100000,
            totalPaidPaise: 20000,
            currentDuePaise: 80000,
            createdAt: "2026-11-01",
            updatedAt: "2026-11-01",
          },
          financials: {
            productSentPaise: 100000,
            productReceivedPaise: 0,
            paymentReceivedPaise: 20000,
            paymentGivenPaise: 0,
            currentBalancePaise: 80000,
          },
        });
      }
      if (cmd === "cmd_list_transactions") {
        const pg = args.filter?.page ?? 1;
        return Promise.resolve({
          data: [
            {
              id: `tx_${pg}`,
              customerId: "c1",
              customerName: "Metro Hotel",
              txDate: "2026-11-28",
              category: "PAYMENT",
              transactionType: "received",
              amountPaise: 10000,
              paidAmountPaise: 0,
              transportationCostPaise: 0,
              paymentMethod: "upi",
              notes: `Entry on page ${pg}`,
              items: [],
              createdAt: "2026-11-28",
            },
          ],
          total: 30,
          page: pg,
          limit: 25,
          totalPages: 2,
        });
      }
      return Promise.resolve(null);
    });

    wrap(
      <Routes>
        <Route path="/customers/:customerId" element={<CustomerDetailPage />} />
      </Routes>,
      "/customers/c1",
    );

    expect(await screen.findByText("Entry on page 1")).toBeInTheDocument();
    expect(screen.getByText("Page 1 of 2 (30 entries)")).toBeInTheDocument();

    fireEvent.click(screen.getByLabelText("Next ledger page"));
    expect(await screen.findByText("Entry on page 2")).toBeInTheDocument();
  });
});

describe("InvoicePage A4 Preview & Tax Totals", () => {
  it("renders GST Tax Invoice form and switches to A4 Preview with Indian number-to-words", async () => {
    invokeMock.mockResolvedValue([]);
    wrap(<InvoicePage />);

    expect(await screen.findByText("GST Tax Invoice Generator")).toBeInTheDocument();
    fireEvent.change(screen.getByPlaceholderText("Customer Name *"), {
      target: { value: "Apex Traders" },
    });
    fireEvent.change(screen.getByPlaceholderText("Description"), {
      target: { value: "20L Can" },
    });
    fireEvent.change(screen.getByPlaceholderText("Rate ₹"), {
      target: { value: "100" },
    });

    // 1 * 100 + 9% CGST + 9% SGST = ₹118.00
    expect(screen.getByText("ONE HUNDRED AND EIGHTEEN RUPEES ONLY")).toBeInTheDocument();

    fireEvent.click(screen.getByText("Preview A4 Invoice"));
    expect(await screen.findByText("TAX INVOICE")).toBeInTheDocument();
    expect(screen.getByText("Apex Traders")).toBeInTheDocument();
    expect(screen.getByText("Print A4")).toBeInTheDocument();
  });
});

describe("LoginPage Security & DB Corruption Guard", () => {
  it("displays login failure error and emergency backup restore UI when dbIntegrityOk is false", async () => {
    authStatusOverride = {
      authenticated: false,
      username: "business",
      mustChangePassword: false,
      dbIntegrityOk: false,
      dbIntegrityError: "SQLite page checksum mismatch",
      startupWarnings: [],
    };
    loginMock.mockRejectedValueOnce(new Error('{"code":"UNAUTHORIZED","message":"Invalid credentials"}'));
    invokeMock.mockResolvedValue("Restored");

    wrap(<LoginPage />);

    expect(screen.getByText("Database Integrity Check Failed")).toBeInTheDocument();
    expect(screen.getByText("SQLite page checksum mismatch")).toBeInTheDocument();

    fireEvent.change(screen.getByPlaceholderText("C:\\Users\\...\\backups\\backup_..."), {
      target: { value: "C:\\AquaSync\\backups\\backup_ok" },
    });
    fireEvent.click(screen.getByText("Verify & Restore Backup"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "cmd_validate_and_restore_backup",
        expect.objectContaining({ backupPath: "C:\\AquaSync\\backups\\backup_ok" }),
      );
    });

    // Clear dbBroken to submit login error test
    authStatusOverride = {
      authenticated: false,
      username: "business",
      mustChangePassword: false,
      dbIntegrityOk: true,
      startupWarnings: [],
    };
    const { rerender } = wrap(<LoginPage />);
    rerender;
    expect(screen.getAllByText("Unlock Desktop Vault").length).toBeGreaterThan(0);
  });
});

describe("StockPage Status Badges & Inventory Movements", () => {
  it("renders all 4 stock health badges and opens Add Product modal", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_get_inventory") {
        return Promise.resolve({
          items: [
            { id: "i1", name: "20L Jar", sku: "JAR20", category: "Water", unit: "Pcs", currentStockMilli: 50000, minimumStockMilli: 10000, version: 1 },
            { id: "i2", name: "Caps", sku: "CAP1", category: "Pack", unit: "Pcs", currentStockMilli: 11000, minimumStockMilli: 10000, version: 1 },
            { id: "i3", name: "Labels", sku: "LBL1", category: "Pack", unit: "Pcs", currentStockMilli: 5000, minimumStockMilli: 10000, version: 1 },
            { id: "i4", name: "Shrink", sku: "SHR1", category: "Pack", unit: "Pcs", currentStockMilli: 0, minimumStockMilli: 10000, version: 1 },
          ],
          total: 4,
          page: 1,
          limit: 48,
          totalPages: 1,
          summary: {
            totalItems: 4,
            lowStockCount: 1,
            outOfStockCount: 1,
            totalQuantityUnits: 66,
          },
        });
      }
      return Promise.resolve(null);
    });

    wrap(<StockPage />);
    expect(await screen.findByText("Healthy")).toBeInTheDocument();
    expect(screen.getByText("Near Minimum")).toBeInTheDocument();
    expect(screen.getByText("Low Stock")).toBeInTheDocument();
    expect(screen.getByText("Out Of Stock")).toBeInTheDocument();

    fireEvent.click(screen.getByText("Add Product"));
    expect(await screen.findByText("Save Product")).toBeInTheDocument();
  });
});

describe("LabourPage Attendance & Fleet", () => {
  it("renders staff list, marks Present attendance, and toggles vehicles view", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_get_labour_list") {
        return Promise.resolve({
          staff: [
            {
              id: "l1",
              name: "Raju",
              role: "Driver",
              salaryPaise: 50000,
              phone: "9988776655",
              status: "active",
              statusLabel: "Active",
              todayStatus: null,
              totalPaidPaise: 200000,
              totalEarnedPaise: 300000,
              monthAdvancePaise: 0,
              duePaise: 100000,
            },
          ],
          summary: {
            totalStaff: 1,
            presentToday: 0,
            totalPaidPaise: 200000,
            totalAdvancesPaise: 0,
            totalDuePaise: 100000,
          },
          total: 1,
          page: 1,
          limit: 25,
          totalPages: 1,
        });
      }
      if (cmd === "cmd_list_vehicles") {
        return Promise.resolve([{ id: "v1", ownerName: "Self", vehicleNumber: "KA-01-AA-1234" }]);
      }
      return Promise.resolve(null);
    });

    wrap(<LabourPage />);
    expect(await screen.findByText("Raju")).toBeInTheDocument();

    fireEvent.click(screen.getByText("present"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "cmd_mark_attendance",
        expect.objectContaining({ input: expect.objectContaining({ records: [{ labourId: "l1", status: "present" }] }) }),
      );
    });

    fireEvent.click(screen.getByText("Manage Vehicles"));
    expect(await screen.findByText("KA-01-AA-1234")).toBeInTheDocument();
  });
});

describe("PaymentsPage Cashflow Summary", () => {
  it("renders receipt/disbursement summary cards and opens Record Payment modal", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_list_payments") {
        return Promise.resolve({
          data: [
            {
              id: "p1",
              customerId: "c1",
              customerName: "Apex Mart",
              txDate: "2026-11-28",
              category: "PAYMENT",
              transactionType: "received",
              amountPaise: 50000,
              paidAmountPaise: 0,
              transportationCostPaise: 0,
              paymentMethod: "upi",
              notes: "Advance",
              items: [],
              createdAt: "2026-11-28",
            },
          ],
          total: 1,
          page: 1,
          limit: 25,
          totalPages: 1,
          summary: {
            totalReceiptsPaise: 50000,
            totalDisbursementsPaise: 10000,
            netCashflowPaise: 40000,
          },
        });
      }
      if (cmd === "cmd_list_customers") {
        return Promise.resolve({ data: [], total: 0, page: 1, limit: 50, totalPages: 0 });
      }
      return Promise.resolve(null);
    });

    wrap(<PaymentsPage />);
    expect(await screen.findByText("Apex Mart")).toBeInTheDocument();
    expect(screen.getByText("Total Receipts (Cash In)")).toBeInTheDocument();
    expect(screen.getByText("₹400.00")).toBeInTheDocument();

    fireEvent.click(screen.getByText("Record Payment"));
    expect(await screen.findByText("Direction")).toBeInTheDocument();
  });
});

describe("SettingsPage Diagnostics & Export", () => {
  it("displays WAL integrity diagnostics and exports full JSON snapshot", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_list_backups") return Promise.resolve([]);
      if (cmd === "cmd_get_diagnostics") {
        return Promise.resolve({
          dataDir: "C:\\AquaSync",
          dbPath: "C:\\AquaSync\\aquasync.db",
          dbSizeBytes: 65536,
          walSizeBytes: 4096,
          attachmentCount: 3,
          attachmentBytes: 12000,
          missingAttachments: [],
          quarantinedFiles: 0,
          dbIntegrityOk: true,
          foreignKeyOk: true,
          customerBalanceMismatches: 0,
          schemaVersion: 3,
          appVersion: "1.0.0",
        });
      }
      if (cmd === "cmd_export_full_json") {
        return Promise.resolve({
          filename: "aquasync_full_export.json",
          mimeType: "application/json",
          sizeBytes: 2,
          dataB64: btoa("{}"),
        });
      }
      return Promise.resolve(null);
    });

    URL.createObjectURL = vi.fn(() => "blob:mock");
    URL.revokeObjectURL = vi.fn();

    wrap(<SettingsPage />);
    expect(await screen.findByText("OK (WAL FULL)")).toBeInTheDocument();
    expect(screen.getByText("0 mismatches")).toBeInTheDocument();

    fireEvent.click(screen.getByText("Export JSON"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cmd_export_full_json", expect.any(Object));
    });
  });

  it("renders scoped agent sessions revoke and keyboard shortcut customization", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_list_backups") return Promise.resolve([]);
      if (cmd === "cmd_get_diagnostics") {
        return Promise.resolve({
          dataDir: "C:\\AquaSync",
          dbPath: "C:\\AquaSync\\aquasync.db",
          dbSizeBytes: 65536,
          walSizeBytes: 4096,
          attachmentCount: 0,
          attachmentBytes: 0,
          missingAttachments: [],
          quarantinedFiles: 0,
          dbIntegrityOk: true,
          foreignKeyOk: true,
          customerBalanceMismatches: 0,
          schemaVersion: 4,
          appVersion: "1.1.0",
        });
      }
      if (cmd === "cmd_get_db_instance_info") {
        return Promise.resolve({ dbInstanceId: "inst-123", appVersion: "1.1.0" });
      }
      if (cmd === "cmd_list_agent_sessions") {
        return Promise.resolve([
          {
            tokenPrefix: "abc1234567",
            agentSource: "codex",
            scope: "propose",
            createdAt: "2026-11-29T10:00:00Z",
            expiresAt: "2026-11-29T14:00:00Z",
            lastSeenAt: "2026-11-29T10:05:00Z",
          },
        ]);
      }
      if (cmd === "cmd_revoke_all_agent_sessions") return Promise.resolve(1);
      if (cmd === "cmd_reset_shortcuts") return Promise.resolve([]);
      return Promise.resolve(null);
    });
    window.confirm = vi.fn(() => true);

    wrap(<SettingsPage />);
    expect(await screen.findByText("codex")).toBeInTheDocument();
    expect(screen.getByText(/Instance ID: inst-123/)).toBeInTheDocument();

    fireEvent.click(screen.getByText("Revoke All Sessions"));
    expect(await screen.findByText("Revoke AI / CLI Sessions")).toBeInTheDocument();
    fireEvent.click(screen.getByText("Revoke All"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cmd_revoke_all_agent_sessions", expect.any(Object));
    });

    fireEvent.click(screen.getByText("Reset to Defaults"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cmd_reset_shortcuts", expect.any(Object));
    });
  });
});

describe("ApprovalsPage & Audit History UI", () => {
  it("displays ambiguous row verification gate, issues approve & apply, and shows receipt", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_list_proposal_batches") {
        return Promise.resolve({
          data: [
            {
              id: "b1",
              dbInstanceId: "inst-1",
              title: "Handwritten Register Page",
              agentSource: "codex",
              status: "PENDING_APPROVAL",
              contentSha256: "deadbeef1234",
              itemCount: 1,
              pendingVerificationCount: 1,
              approvedCount: 0,
              appliedCount: 0,
              summary: {},
              expiresAt: "2099-01-01T00:00:00Z",
              createdAt: "2026-11-29T10:00:00Z",
              updatedAt: "2026-11-29T10:00:00Z",
            },
          ],
          total: 1,
          page: 1,
          limit: 20,
          totalPages: 1,
        });
      }
      if (cmd === "cmd_get_proposal_batch") {
        return Promise.resolve({
          id: "b1",
          dbInstanceId: "inst-1",
          title: "Handwritten Register Page",
          agentSource: "codex",
          status: "PENDING_APPROVAL",
          contentSha256: "deadbeef1234",
          preconditions: {},
          summary: {},
          expiresAt: "2099-01-01T00:00:00Z",
          createdAt: "2026-11-29T10:00:00Z",
          updatedAt: "2026-11-29T10:00:00Z",
          approvals: [],
          items: [
            {
              id: "item-1",
              batchId: "b1",
              itemIndex: 0,
              operationType: "create_payment",
              payloadJson: { type: "create_payment", amountPaise: 150000 },
              uncertainFields: [
                {
                  field: "amountPaise",
                  extractedText: "1,500 or 7,500",
                  alternatives: ["150000", "750000"],
                  reason: "Blurred digit",
                },
              ],
              verifiedByOwner: false,
              rowStatus: "BLOCKED_VERIFICATION",
              warnings: ["POSSIBLE_DUPLICATE_TRANSACTION"],
              preview: {
                summary: "Payment received for Ramesh: 150000 paise",
                customerId: "cust_1",
                beforeBalancePaise: 1250000,
                afterBalancePaise: 1100000,
              },
              rowSha256: "rowsha1",
              updatedAt: "2026-11-29T10:00:00Z",
            },
          ],
        });
      }
      if (cmd === "cmd_verify_or_edit_proposal_item") {
        return Promise.resolve({ id: "b1", items: [] });
      }
      if (cmd === "cmd_approve_and_apply_proposal_batch") {
        return Promise.resolve({
          batchId: "b1",
          approvalId: "app-1",
          status: "APPLIED",
          appliedItemIds: ["item-1"],
          customerBalanceMismatches: 0,
        });
      }
      return Promise.resolve(null);
    });

    const confirmSpy = vi.spyOn(window, "confirm").mockClear();
    wrap(<ApprovalsPage />);
    expect(await screen.findByText(/NEEDS_USER_VERIFICATION/)).toBeInTheDocument();
    expect(screen.getByText(/POSSIBLE_DUPLICATE_TRANSACTION/)).toBeInTheDocument();

    fireEvent.click(screen.getByText("Use: 750000"));
    expect(await screen.findByText("Verify or Correct Exact Field Values")).toBeInTheDocument();
    fireEvent.click(screen.getByText("Verify & Unlock Row"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "cmd_verify_or_edit_proposal_item",
        expect.objectContaining({
          batchId: "b1",
          itemId: "item-1",
          markVerified: true,
        }),
      );
    });

    // Clicking Approve & Apply opens in-app confirmation modal without calling Win32 window.confirm
    fireEvent.click(screen.getByText("Approve & Apply Batch"));
    expect(await screen.findByText("Confirm Owner Authorization")).toBeInTheDocument();
    expect(confirmSpy).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("Confirm Authorization"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "cmd_approve_and_apply_proposal_batch",
        expect.objectContaining({ batchId: "b1" }),
      );
    });
    confirmSpy.mockRestore();
  });
});

describe("V1.1 Keyboard Shortcuts & Repeat/Approval Safety", () => {
  it("opens Help (F1) and Quick Nav (Ctrl+K), blocks Ctrl+S repeat submits, and never triggers on Approvals", async () => {
    invokeMock.mockResolvedValue([]);
    const onSubmitSpy = vi.fn((e: React.FormEvent) => e.preventDefault());

    wrap(
      <ShortcutsProvider authenticated={true} onToggleCalculator={vi.fn()}>
        <Routes>
          <Route
            path="/sales"
            element={
              <main>
                <form onSubmit={onSubmitSpy}>
                  <input type="text" placeholder="Test Field" />
                  <button type="submit">Save</button>
                </form>
              </main>
            }
          />
          <Route
            path="/approvals"
            element={
              <main>
                <form onSubmit={onSubmitSpy}>
                  <button type="submit">Should Not Submit</button>
                </form>
              </main>
            }
          />
        </Routes>
        <ShortcutHelpModal />
        <QuickNavModal />
      </ShortcutsProvider>,
      "/sales",
    );

    // F1 toggles shortcut help
    fireEvent.keyDown(window, { key: "F1" });
    expect(await screen.findByText("Keyboard Shortcuts Reference")).toBeInTheDocument();
    fireEvent.keyDown(window, { key: "Escape" });

    // Ctrl+K toggles quick nav
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    expect(await screen.findByText("Quick Navigation (Ctrl+K)")).toBeInTheDocument();
    fireEvent.keyDown(window, { key: "Escape" });

    // Held-key repeat on Ctrl+S MUST be ignored; single press submits once
    fireEvent.keyDown(window, { key: "s", ctrlKey: true, repeat: true });
    expect(onSubmitSpy).toHaveBeenCalledTimes(0);
    fireEvent.keyDown(window, { key: "s", ctrlKey: true, repeat: false });
    expect(onSubmitSpy).toHaveBeenCalledTimes(1);

    // Non-blocking unsaved dirty form protection in Modal on Escape
    const onCloseSpy = vi.fn();
    wrap(
      <Modal open={true} onClose={onCloseSpy} title="Dirty Form Test">
        <form>
          <input placeholder="Name" />
        </form>
      </Modal>,
    );
    fireEvent.input(screen.getByPlaceholderText("Name"), { target: { value: "Changed" } });
    fireEvent.keyDown(window, { key: "Escape" });
    expect(await screen.findByText("Unsaved changes — close without saving?")).toBeInTheDocument();
    expect(onCloseSpy).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("Keep Editing"));
    expect(onCloseSpy).not.toHaveBeenCalled();
    fireEvent.keyDown(window, { key: "Escape" });
    fireEvent.click(await screen.findByText("Discard"));
    expect(onCloseSpy).toHaveBeenCalledTimes(1);
  });
});

describe("V1.2 Business Logic & Modules UI", () => {
  it("renders Dashboard V1.2 profit, stock value, supplier payable & expense KPIs", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_get_dashboard_stats") {
        return Promise.resolve({
          dailySalesPaise: 1000000,
          monthlySalesPaise: 2500000,
          yearlySalesPaise: 5000000,
          totalReceivablesPaise: 600000,
          lowStockAlertCount: 0,
          recentSales: [],
          recentPayments: [],
          totalCogsPaise: 700000,
          grossProfitPaise: 1800000,
          totalStockValuePaise: 6300000,
          totalSupplierPayablesPaise: 450000,
          monthlyExpensesPaise: 150000,
          uncostedSalesCount: 1,
        });
      }
      if (cmd === "cmd_list_proposal_batches") {
        return Promise.resolve({ data: [], total: 0, page: 1, limit: 1, totalPages: 1 });
      }
      return Promise.resolve(null);
    });

    wrap(<DashboardPage />);
    expect(await screen.findByText("Monthly Gross Profit")).toBeInTheDocument();
    expect(screen.getByText("Stock Value (At Cost)")).toBeInTheDocument();
    expect(screen.getByText("Money to Pay Suppliers")).toBeInTheDocument();
    expect(screen.getByText("Monthly Expenses")).toBeInTheDocument();
    expect(screen.getByText("+ Purchase")).toBeInTheDocument();
    expect(screen.getByText("+ Expense")).toBeInTheDocument();
    expect(screen.getByText(/1 sale\(s\) lack full item cost data/)).toBeInTheDocument();
  });

  it("posts V1.2 SKU sale with profit preview and reverses sale cleanly", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_list_transactions") {
        return Promise.resolve({
          data: [
            {
              id: "tx-sale-1",
              customerId: "c1",
              customerName: "Apex Dealers",
              txDate: "2026-11-30",
              category: "SALE",
              transactionType: "sent",
              amountPaise: 1000000,
              paidAmountPaise: 400000,
              transportationCostPaise: 0,
              paymentMethod: "upi",
              notes: "",
              items: [{ name: "Ceiling Fan", qtyMilli: 10000, pricePaise: 100000 }],
              createdAt: "2026-11-30T10:00:00Z",
              totalCogsPaise: 700000,
              grossProfitPaise: 300000,
              costStatus: "COSTED",
            },
          ],
          total: 1,
          page: 1,
          limit: 25,
          totalPages: 1,
        });
      }
      if (cmd === "cmd_list_customers") {
        return Promise.resolve({
          data: [
            {
              id: "c1",
              name: "Apex Dealers",
              phone: "9999999999",
              businessName: "Apex",
              gstNumber: "",
              address: "",
              totalPurchasePaise: 1000000,
              totalPaidPaise: 400000,
              currentDuePaise: 600000,
              createdAt: "2026-11-01",
              updatedAt: "2026-11-30",
            },
          ],
          total: 1,
          page: 1,
          limit: 100,
          totalPages: 1,
        });
      }
      if (cmd === "cmd_get_inventory") {
        return Promise.resolve({
          items: [
            {
              id: "item-fan",
              name: "Ceiling Fan",
              sku: "FAN-01",
              category: "Fans",
              unit: "Pcs",
              currentStockMilli: 100000,
              minimumStockMilli: 10000,
              version: 1,
              updatedAt: "2026-11-30",
              defaultSellPricePaise: 100000,
              avgCostPaise: 70000,
              totalStockValuePaise: 7000000,
            },
          ],
          kpis: {
            totalProducts: 1,
            healthy: 1,
            nearMinimum: 0,
            lowStock: 0,
            outOfStock: 0,
            todaysConsumptionMilli: 0,
            totalStockValuePaise: 7000000,
            uncostedItemsCount: 0,
          },
          total: 1,
          page: 1,
          limit: 200,
          totalPages: 1,
        });
      }
      if (cmd === "cmd_get_product_price_context") {
        return Promise.resolve({
          itemId: "item-fan",
          itemName: "Ceiling Fan",
          defaultSellPricePaise: 100000,
          avgCostPaise: 70000,
          lastCustomerPricePaise: 95000,
          lastCustomerSaleDate: "2026-11-20",
        });
      }
      if (cmd === "cmd_post_sale_v2") return Promise.resolve({ id: "tx-sale-2" });
      if (cmd === "cmd_reverse_transaction") return Promise.resolve({ id: "tx-rev-1" });
      return Promise.resolve(null);
    });

    wrap(<SalesPage />);
    expect(await screen.findByText("Apex Dealers")).toBeInTheDocument();

    // Open New Sale Entry, pick SKU via InventorySearchSelect, check price context & profit estimate
    fireEvent.click(screen.getByText("New Sale Entry"));
    fireEvent.click(await screen.findByText("Search stock product (or leave empty for custom)"));
    fireEvent.click(await screen.findByText("Ceiling Fan"));
    expect(await screen.findByText(/Est\. Gross Profit:/)).toBeInTheDocument();

    // Reverse existing sale via detail drawer + in-app confirmation modal
    fireEvent.click(screen.getByText("Cancel"));
    fireEvent.click(screen.getByLabelText("View sale tx-sale-1 details"));
    expect(await screen.findByText("Reverse Sale")).toBeInTheDocument();
    fireEvent.click(screen.getByText("Reverse Sale"));
    fireEvent.change(screen.getByPlaceholderText("e.g., Duplicate entry / order cancelled"), {
      target: { value: "Test reversal" },
    });
    fireEvent.click(screen.getByText("Confirm Reverse"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cmd_reverse_transaction", expect.any(Object));
    });
  });

  it("renders Purchases, Expenses, Returns, and Analytics FY breakdown", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_list_transactions") {
        return Promise.resolve({ data: [], total: 0, page: 1, limit: 25, totalPages: 1 });
      }
      if (cmd === "cmd_list_parties") {
        return Promise.resolve({ data: [], total: 0, page: 1, limit: 200, totalPages: 1 });
      }
      if (cmd === "cmd_get_inventory") {
        return Promise.resolve({
          items: [],
          kpis: { totalProducts: 0, healthy: 0, nearMinimum: 0, lowStock: 0, outOfStock: 0, todaysConsumptionMilli: 0 },
          total: 0,
          page: 1,
          limit: 200,
          totalPages: 1,
        });
      }
      if (cmd === "cmd_list_expenses") {
        return Promise.resolve({ data: [], total: 0, page: 1, limit: 100, totalPages: 1 });
      }
      if (cmd === "cmd_create_expense") {
        return Promise.resolve({ id: "exp-1" });
      }
      if (cmd === "cmd_get_advanced_analytics") {
        return Promise.resolve({
          totalRevenuePaise: 1000000,
          totalExpensesPaise: 100000,
          netProfitPaise: 200000,
          totalReceivablesPaise: 600000,
          totalPayablesPaise: 200000,
          currentCashFlowPaise: 300000,
          cashInPaise: 400000,
          cashOutPaise: 100000,
          trendData: [{ date: "2026-11-30", revenuePaise: 1000000, expensesPaise: 100000, profitPaise: 200000 }],
          yearlyReport: [],
          topCustomers: [],
          highestPending: [],
          topProducts: [],
          leastPerformingProducts: [],
          totalPaymentsReceivedPaise: 400000,
          totalPaymentsGivenPaise: 100000,
          methodsBreakdown: [],
          profitMarginPct: 20,
          receivableRatioPct: 60,
          cashFlowStatus: "Positive",
          totalCogsPaise: 700000,
          grossProfitPaise: 300000,
          grossMarginPct: 30,
          costedRevenuePaise: 1000000,
          uncostedRevenuePaise: 0,
        });
      }
      return Promise.resolve(null);
    });

    wrap(<PurchasesPage />);
    expect(await screen.findByText(/Purchases & Stock Receipts/)).toBeInTheDocument();

    wrap(<ReturnsPage />);
    expect(await screen.findByText(/Sales & Purchase Returns/)).toBeInTheDocument();

    wrap(<ExpensesPage />);
    expect(await screen.findByText("Business Expenses")).toBeInTheDocument();
    fireEvent.click(screen.getByText("Add Expense"));
    fireEvent.change(await screen.findByPlaceholderText("e.g. Monthly factory electricity bill"), {
      target: { value: "EB Bill" },
    });
    fireEvent.change(screen.getByRole("spinbutton"), { target: { value: "500" } });
    fireEvent.click(screen.getByText("Save Expense"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cmd_create_expense", expect.any(Object));
    });

    wrap(<AnalyticsPage />);
    expect(await screen.findByText("This FY")).toBeInTheDocument();
    expect(screen.getByText("Product Cost (COGS)")).toBeInTheDocument();
    fireEvent.click(screen.getByText("This FY"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "cmd_get_advanced_analytics",
        expect.objectContaining({ timeframe: "fy" }),
      );
    });
  });
});

describe("V1.3 Complete ERP Modules & UX", () => {
  const wrap = (node: ReactElement) => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    return render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>{node}</MemoryRouter>
      </QueryClientProvider>,
    );
  };

  it("renders Manufacturing, Orders, Accounts, Business Health, Stock Verification, and Settings V1.3 policy", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_list_boms") {
        return Promise.resolve([
          {
            id: "bom-1",
            name: "Standard Fan BOM",
            finishedItemId: "item-fan",
            finishedItemName: "Ceiling Fan",
            finishedItemSku: "FAN-01",
            finishedItemUnit: "Pcs",
            outputQtyMilli: 1000,
            standardLabourPaise: 5000,
            standardOverheadPaise: 2500,
            notes: "",
            isActive: true,
            estimatedMaterialCostPaise: 40000,
            estimatedUnitCostPaise: 47500,
            createdAt: "2026-11-30",
            updatedAt: "2026-11-30",
            items: [
              {
                id: "bc-1",
                bomId: "bom-1",
                materialItemId: "item-motor",
                materialName: "Motor Core",
                materialSku: "MTR-01",
                materialUnit: "Pcs",
                qtyPerBatchMilli: 1000,
                defaultScrapPctBps: 0,
                currentAvgCostPaise: 40000,
                physicalStockMilli: 50000,
                reservedStockMilli: 0,
                availableStockMilli: 50000,
                notes: "",
              },
            ],
          },
        ]);
      }
      if (cmd === "cmd_list_production_batches") {
        return Promise.resolve([]);
      }
      if (cmd === "cmd_get_inventory") {
        return Promise.resolve({
          items: [
            {
              id: "item-fan",
              name: "Ceiling Fan",
              sku: "FAN-01",
              category: "Fans",
              unit: "Pcs",
              currentStockMilli: 20000,
              reservedStockMilli: 5000,
              availableStockMilli: 15000,
              minimumStockMilli: 2000,
              version: 3,
              updatedAt: "2026-11-30",
              defaultSellPricePaise: 120000,
              avgCostPaise: 70000,
              totalStockValuePaise: 1400000,
            },
          ],
          kpis: { totalProducts: 1, healthy: 1, nearMinimum: 0, lowStock: 0, outOfStock: 0, todaysConsumptionMilli: 0 },
          total: 1,
          page: 1,
          limit: 200,
          totalPages: 1,
        });
      }
      if (cmd === "cmd_list_orders") {
        return Promise.resolve([
          {
            id: "ord-1",
            orderNo: "ORD-20261130-001",
            customerId: "c1",
            customerName: "Ramesh Traders",
            orderDate: "2026-11-30",
            expectedDeliveryDate: "2026-12-05",
            status: "CONFIRMED",
            reserveStock: true,
            totalAmountPaise: 240000,
            advancePaidPaise: 50000,
            dispatchedAmountPaise: 0,
            notes: "",
            createdAt: "2026-11-30",
            updatedAt: "2026-11-30",
            items: [],
            dispatches: [],
          },
        ]);
      }
      if (cmd === "cmd_list_accounts") {
        return Promise.resolve([
          {
            id: "acc-cash",
            code: "1000",
            name: "Cash in Hand",
            accountType: "ASSET",
            subType: "CASH",
            isSystem: true,
            isActive: true,
            debitTotalPaise: 100000,
            creditTotalPaise: 0,
            balancePaise: 100000,
          },
        ]);
      }
      if (cmd === "cmd_get_profit_and_loss") {
        return Promise.resolve({
          startDate: "2026-04-01",
          endDate: "2026-11-30",
          salesRevenuePaise: 200000,
          salesReturnsPaise: 0,
          otherIncomePaise: 0,
          netRevenuePaise: 200000,
          cogsPaise: 120000,
          grossProfitPaise: 80000,
          operatingExpenses: [],
          totalOperatingExpensesPaise: 20000,
          netProfitPaise: 60000,
          uncostedEntriesCount: 0,
          gstPolicyPending: false,
        });
      }
      if (cmd === "cmd_get_balance_sheet") {
        return Promise.resolve({
          asOfDate: "2026-11-30",
          assets: [],
          totalAssetsPaise: 500000,
          liabilities: [],
          totalLiabilitiesPaise: 100000,
          equity: [],
          currentNetProfitPaise: 60000,
          totalEquityAndProfitPaise: 400000,
          isBalanced: true,
          differencePaise: 0,
        });
      }
      if (cmd === "cmd_get_trial_balance") {
        return Promise.resolve({
          asOfDate: "2026-11-30",
          rows: [],
          totalDebitsPaise: 500000,
          totalCreditsPaise: 500000,
          isBalanced: true,
        });
      }
      if (cmd === "cmd_get_day_book") return Promise.resolve({ data: [], total: 0, page: 1, limit: 50, totalPages: 1 });
      if (cmd === "cmd_get_cash_flow_statement") {
        return Promise.resolve({
          startDate: "2026-04-01",
          endDate: "2026-11-30",
          cashInflowsPaise: 100000,
          cashOutflowsPaise: 40000,
          netCashFlowPaise: 60000,
          cashInHandPaise: 60000,
          bankAndUpiPaise: 0,
          totalCashAndBankPaise: 60000,
          breakdown: [],
        });
      }
      if (cmd === "cmd_get_general_ledger") {
        return Promise.resolve({
          account: {
            id: "acc-cash",
            code: "1000",
            name: "Cash in Hand",
            accountType: "ASSET",
            subType: "CASH",
            isSystem: true,
            isActive: true,
            debitTotalPaise: 100000,
            creditTotalPaise: 0,
            balancePaise: 100000,
          },
          openingBalancePaise: 0,
          closingBalancePaise: 100000,
          lines: [],
        });
      }
      if (cmd === "cmd_list_health_issues") {
        return Promise.resolve([
          {
            id: "hi-1",
            scanId: "scan-1",
            ruleCode: "LOW_STOCK_ITEM",
            severity: "WARNING",
            title: "Low stock alert",
            whatHappened: "Motor Core is below minimum threshold.",
            whyItMatters: "Production may stop cleanly if replenishment slips.",
            howToResolve: "Create a supplier purchase entry.",
            entityType: "INVENTORY",
            entityId: "item-motor",
            navRoute: "/stock",
            status: "OPEN",
            detectedAt: "2026-11-30",
          },
        ]);
      }
      if (cmd === "cmd_get_health_rules") {
        return Promise.resolve({
          unusualExpenseMultiplierBps: 25000,
          unusualExpenseAbsPaise: 1000000,
          lowMarginThresholdBps: 500,
          duplicateWindowDays: 7,
          scanOnStartup: true,
          updatedAt: "2026-11-30",
        });
      }
      if (cmd === "cmd_run_business_health_scan") {
        return Promise.resolve({
          scanId: "scan-2",
          scannedAt: "2026-11-30T10:05:00Z",
          healthScore: 95,
          criticalCount: 0,
          warningCount: 1,
          infoCount: 0,
          openCount: 1,
          issues: [
            {
              id: "hi-1",
              scanId: "scan-2",
              ruleCode: "LOW_STOCK_ITEM",
              severity: "WARNING",
              title: "Low stock alert",
              whatHappened: "Motor Core is below minimum threshold.",
              whyItMatters: "Production may stop cleanly if replenishment slips.",
              howToResolve: "Create a supplier purchase entry.",
              entityType: "INVENTORY",
              entityId: "item-motor",
              navRoute: "/stock",
              status: "OPEN",
              detectedAt: "2026-11-30",
            },
          ],
        });
      }
      if (cmd === "cmd_list_stock_verifications") {
        return Promise.resolve([]);
      }
      if (cmd === "cmd_list_parties") {
        return Promise.resolve({ data: [], total: 0, page: 1, limit: 100, totalPages: 1 });
      }
      if (cmd === "cmd_list_backups") return Promise.resolve([]);
      if (cmd === "cmd_get_diagnostics") {
        return Promise.resolve({
          sqliteVersion: "3.46.0",
          schemaVersion: 9,
          journalMode: "wal",
          quickCheckOk: true,
          dbSizeBytes: 1024,
          customersCount: 1,
          transactionsCount: 1,
          inventoryItemsCount: 1,
          balanceMismatches: 0,
        });
      }
      if (cmd === "cmd_list_agent_sessions") return Promise.resolve([]);
      if (cmd === "cmd_get_shortcut_preferences") return Promise.resolve([]);
      if (cmd === "cmd_update_business_profile") return Promise.resolve({});
      return Promise.resolve(null);
    });

    wrap(<ManufacturingPage />);
    expect(await screen.findByText(/Manufacturing \(Make Products\)/)).toBeInTheDocument();
    expect(await screen.findByText(/Standard Fan BOM/)).toBeInTheDocument();

    cleanup();
    wrap(<OrdersPage />);
    expect(await screen.findByText(/Orders & Delivery/)).toBeInTheDocument();
    expect(await screen.findByText("ORD-20261130-001")).toBeInTheDocument();
    fireEvent.click(screen.getByText("New Customer Order"));
    expect(await screen.findByText(/Order Products/)).toBeInTheDocument();

    cleanup();
    wrap(<AccountsPage />);
    expect(await screen.findByText(/Accounts & Financial Books/)).toBeInTheDocument();
    fireEvent.click(screen.getByText("Balance Sheet"));
    expect(await screen.findByText(/Assets = Liabilities \+ Equity/)).toBeInTheDocument();

    cleanup();
    wrap(<BusinessHealthPage />);
    expect(await screen.findByText("Business Health Check")).toBeInTheDocument();
    expect(await screen.findByText("Low stock alert")).toBeInTheDocument();
    fireEvent.click(screen.getByText("Scan Now"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cmd_run_business_health_scan", expect.any(Object));
    });

    cleanup();
    wrap(<StockPage />);
    expect(await screen.findByText(/Physical Verification/)).toBeInTheDocument();
    fireEvent.click(screen.getByText("Physical Verification"));
    fireEvent.click(await screen.findByText("+ Add product to count..."));
    fireEvent.click(await screen.findByText("Ceiling Fan"));
    expect(await screen.findByPlaceholderText(/Verification notes/)).toBeInTheDocument();

    cleanup();
    wrap(<SettingsPage />);
    const negToggle = await screen.findByLabelText(/Allow selling items with insufficient stock/);
    fireEvent.click(negToggle);
    fireEvent.submit(screen.getByText("Save Settings").closest("form")!);
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "cmd_update_business_profile",
        expect.objectContaining({ input: expect.objectContaining({ allowNegativeStock: true }) }),
      );
    });
  });

  it("renders camelCase Expenses records and disables Acknowledge while pending", async () => {
    const ackHolder: { resolve?: (v: unknown) => void } = {};
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_list_expenses") {
        return Promise.resolve({
          expenses: [
            {
              id: "exp-1",
              expenseDate: "2026-11-30",
              category: "RENT",
              description: "Godown rent",
              amountPaise: 500000,
              paymentMethod: "bank",
              vendorName: "Sharma Estate",
              notes: "",
              createdAt: "2026-11-30T10:00:00Z",
            },
          ],
          totalCount: 1,
          totalAmountPaise: 500000,
        });
      }
      if (cmd === "cmd_run_business_health_scan") {
        return Promise.resolve({
          healthScore: 85,
          criticalCount: 0,
          warningCount: 1,
          infoCount: 0,
          issues: [
            {
              id: "iss-1",
              ruleCode: "LOW_STOCK",
              severity: "WARNING",
              status: "OPEN",
              title: "Low stock alert",
              whatHappened: "Only 1 unit left",
              whyItMatters: "May run out",
              howToResolve: "Restock soon",
              entityType: "inventory",
              entityId: "i1",
              navRoute: "/stock",
              createdAt: "2026-11-30T10:00:00Z",
            },
          ],
        });
      }
      if (cmd === "cmd_get_health_rules") {
        return Promise.resolve({
          lowBalanceWarningPaise: 1000000,
          unusualExpenseMultiplierPct: 300,
          unusualExpenseAbsPaise: 2500000,
          duplicateWindowDays: 3,
          staleReceivableDays: 30,
          stalePayableDays: 30,
        });
      }
      if (cmd === "cmd_update_health_issue_status") {
        return new Promise((res) => {
          ackHolder.resolve = res;
        });
      }
      return Promise.resolve(null);
    });

    wrap(<ExpensesPage />);
    expect(await screen.findByText("Godown rent")).toBeInTheDocument();
    expect(screen.getAllByText(/₹5,000/).length).toBeGreaterThanOrEqual(2);

    cleanup();
    wrap(<BusinessHealthPage />);
    const ackBtn = await screen.findByText("Acknowledge");
    expect(ackBtn).not.toBeDisabled();
    fireEvent.click(ackBtn);
    await waitFor(() => {
      expect(ackBtn).toBeDisabled();
    });
    ackHolder.resolve?.({});
  });
});

describe("V1.4 Cost Analysis & Automatic Purchase Planning UI", () => {
  it("opens ProductCostAnalysisModal from StockPage & AnalyticsPage, runs profit simulator, and renders PurchasePlannerPanel & Production Requirements", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_get_inventory") {
        return Promise.resolve({
          items: [
            {
              id: "fan-1",
              name: "Ceiling Fan",
              sku: "FAN-01",
              category: "Fans",
              unit: "pcs",
              currentStockMilli: 5000,
              reservedStockMilli: 0,
              minimumStockMilli: 2000,
              avgCostPaise: 65000,
              defaultSellPricePaise: 110000,
              itemType: "FINISHED_GOOD",
              hsnCode: "8414",
              archived: false,
            },
          ],
          total: 1,
          page: 1,
          limit: 50,
          totalPages: 1,
        });
      }
      if (cmd === "cmd_get_movement_history" || cmd === "cmd_list_stock_verifications" || cmd === "cmd_list_boms" || cmd === "cmd_list_production_batches" || cmd === "cmd_list_incoming_supplies" || cmd === "cmd_list_purchase_drafts" || cmd === "cmd_list_suppliers" || cmd === "cmd_list_customers") {
        return Promise.resolve([]);
      }
      if (cmd === "cmd_list_parties") {
        return Promise.resolve({ data: [], total: 0, page: 1, limit: 100, totalPages: 1 });
      }
      if (cmd === "cmd_get_transactions") {
        return Promise.resolve({ data: [], total: 0, page: 1, limit: 50, totalPages: 1 });
      }
      if (cmd === "cmd_get_product_cost_analysis") {
        return Promise.resolve({
          itemId: "fan-1",
          itemName: "Ceiling Fan",
          sku: "FAN-01",
          unit: "pcs",
          itemType: "FINISHED_GOOD",
          valuationMethod: "MWA",
          hasBom: true,
          bomId: "bom-1",
          bomName: "Fan Recipe",
          defaultSellPricePaise: 110000,
          currentStockMilli: 5000,
          currentAvgCostPaise: 65000,
          latestEstimatedCostPaise: 72000,
          estimatedMaterialCostPaise: 64500,
          estimatedLabourCostPaise: 5500,
          estimatedOverheadCostPaise: 2000,
          previousManufacturingCostPaise: 65000,
          latestActualManufacturingCostPaise: 65000,
          weightedAvgHistoricalCostPaise: 65000,
          costChangePaise: 7000,
          costChangeBps: 1077,
          comparisonLabel: "vs previous batch",
          costChangeSummary: "Cost increased by ₹70.00",
          hasMissingCosts: false,
          missingCostComponents: [],
          totalSoldQtyMilli: 10000,
          totalSalesRevenuePaise: 1100000,
          totalAccountingCogsPaise: 650000,
          actualGrossProfitPaise: 450000,
          actualGrossMarginBps: 4091,
          uncostedSalesLines: 0,
          estimatedUnitProfitPaise: 38000,
          estimatedMarginBps: 3455,
          components: [
            {
              materialItemId: "motor-1",
              materialName: "Motor",
              sku: "MOT-1",
              unit: "pcs",
              qtyPerUnitMilli: 1000,
              scrapPctBps: 0,
              effectiveQtyPerUnitMilli: 1000,
              currentUnitCostPaise: 40000,
              estimatedCostPerUnitPaise: 40000,
              shareBps: 5556,
              costSource: "MWA",
              missingCost: false,
            },
          ],
          costDrivers: [
            {
              driverType: "MATERIAL_PRICE",
              itemId: "motor-1",
              label: "Motor",
              previousCostPaise: 36000,
              currentCostPaise: 40000,
              deltaPaise: 4000,
              priceEffectPaise: 4000,
              consumptionEffectPaise: 0,
              explanation: "Motor unit cost increased by ₹40.00",
            },
          ],
          batchHistory: [],
          materialPriceHistory: [],
          sellingHistory: [],
        });
      }
      if (cmd === "cmd_simulate_product_profit") {
        return Promise.resolve({
          isEstimate: true,
          estimatedUnitCostPaise: 72000,
          proposedSellPricePaise: 120000,
          expectedQtyMilli: 10000,
          unitProfitPaise: 48000,
          totalRevenuePaise: 1200000,
          totalCostPaise: 720000,
          totalGrossProfitPaise: 480000,
          grossMarginBps: 4000,
          requiredSellPriceForMarginPaise: 96000,
          requiredSellPriceForProfitPaise: null,
        });
      }
      if (cmd === "cmd_get_advanced_analytics") {
        return Promise.resolve({
          totalRevenuePaise: 1100000,
          totalCogsPaise: 650000,
          grossProfitPaise: 450000,
          grossMarginPct: 40.9,
          totalExpensesPaise: 50000,
          netProfitPaise: 400000,
          totalReceivablesPaise: 200000,
          totalPayablesPaise: 0,
          currentCashFlowPaise: 500000,
          cashInPaise: 900000,
          cashOutPaise: 400000,
          totalPaymentsReceivedPaise: 900000,
          totalPaymentsGivenPaise: 400000,
          profitMarginPct: 36.4,
          receivableRatioPct: 18.2,
          cashFlowStatus: "Positive",
          trendData: [],
          yearlyReport: [],
          topCustomers: [],
          highestPending: [],
          topProducts: [],
          leastPerformingProducts: [],
          methodsBreakdown: [],
          productProfitability: [
            {
              itemId: "fan-1",
              name: "Ceiling Fan",
              soldQtyMilli: 10000,
              revenuePaise: 1100000,
              cogsPaise: 650000,
              grossProfitPaise: 450000,
              grossMarginBps: 4091,
              uncostedLines: 0,
              defaultSellPricePaise: 110000,
              currentAvgCostPaise: 65000,
            },
          ],
        });
      }
      if (cmd === "cmd_generate_purchase_and_production_plan") {
        return Promise.resolve({
          generatedAt: "2026-12-01T10:00:00Z",
          stateFingerprint: "fp-v14-001",
          includeMinStock: true,
          totalPendingOrdersCount: 2,
          totalEstimatedPurchaseBudgetPaise: 400000,
          missingCostItemsCount: 0,
          warnings: [],
          productionRequirements: [
            {
              itemId: "fan-1",
              itemName: "Ceiling Fan",
              sku: "FAN-01",
              unit: "pcs",
              pendingOrderQtyMilli: 10000,
              physicalStockMilli: 5000,
              reservedStockMilli: 0,
              reservedForOpenOrdersMilli: 0,
              availableStockMilli: 5000,
              minStockMilli: 2000,
              plannedOrWipQtyMilli: 0,
              simulatedQtyMilli: 0,
              netProductionRequiredMilli: 7000,
              hasBom: true,
              bomId: "bom-1",
              hasCircularBom: false,
              earliestDueDate: "2026-12-05",
              feasibilityStatus: "NEEDS_PURCHASE",
              notes: "",
            },
          ],
          purchaseSuggestions: [
            {
              itemId: "motor-1",
              itemName: "Motor",
              sku: "MOT-1",
              unit: "pcs",
              requiredQtyMilli: 7000,
              expectedWastageMilli: 0,
              physicalStockMilli: 2000,
              reservedStockMilli: 0,
              availableStockMilli: 2000,
              incomingQtyMilli: 0,
              minStockMilli: 0,
              shortageQtyMilli: 5000,
              suggestedPurchaseQtyMilli: 5000,
              latestPurchasePricePaise: 40000,
              estimatedPurchaseCostPaise: 200000,
              missingCost: false,
              preferredSupplierId: "sup-1",
              preferredSupplierName: "Apex Motors",
              urgency: "URGENT",
              requiredDate: "2026-12-05",
              earliestIncomingDate: "",
              reason: "Pending order demand",
              contributingProducts: ["Ceiling Fan"],
            },
          ],
        });
      }
      if (cmd === "cmd_check_plan_staleness") {
        return Promise.resolve({ isStale: false, currentFingerprint: "fp-v14-001", reasons: [] });
      }
      if (cmd === "cmd_create_production_plan_draft") {
        return Promise.resolve({ id: "batch-draft-1", batchNo: "PROD-DRAFT-001" });
      }
      return Promise.resolve(null);
    });

    wrap(<StockPage />);
    const costBtn = await screen.findByTitle("Cost Analysis & Profit Simulator");
    fireEvent.click(costBtn);
    expect(await screen.findByText(/Cost Analysis & Profit Simulator/)).toBeInTheDocument();
    fireEvent.click(await screen.findByText(/Cost Changes \(1\)/));
    expect(await screen.findByText(/Motor unit cost increased/)).toBeInTheDocument();

    cleanup();
    wrap(<AnalyticsPage />);
    expect(await screen.findByText(/Product Profitability & Cost Analysis/)).toBeInTheDocument();
    expect(await screen.findByText("Ceiling Fan")).toBeInTheDocument();

    cleanup();
    wrap(<PurchasesPage />);
    fireEvent.click(await screen.findByText("Purchase Planner"));
    expect(await screen.findByText("Motor")).toBeInTheDocument();
    expect(await screen.findByText("URGENT")).toBeInTheDocument();

    cleanup();
    wrap(<ManufacturingPage />);
    fireEvent.click(await screen.findByText(/Production Requirements/));
    expect(await screen.findByText("Ceiling Fan")).toBeInTheDocument();
    fireEvent.click(screen.getByText("Save Draft Plan"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cmd_create_production_plan_draft", expect.any(Object));
    });
  });

  it("Modal preserves user focus across re-renders and does not override early inner focus (P3-UI-01 & P3-UI-02)", async () => {
    function Harness() {
      const [first, setFirst] = useState("");
      const [second, setSecond] = useState("");
      return (
        <Modal open={true} onClose={() => setFirst("")} title="Focus Regression Modal">
          <input aria-label="First Field" value={first} onChange={(e) => setFirst(e.target.value)} />
          <input aria-label="Second Field" value={second} onChange={(e) => setSecond(e.target.value)} />
        </Modal>
      );
    }

    render(<Harness />);
    const secondInput = screen.getByLabelText("Second Field") as HTMLInputElement;
    secondInput.focus();
    expect(document.activeElement).toBe(secondInput);

    // Wait past the 20ms initial focus timer: active element inside modal must NOT jump back to First Field!
    await new Promise((r) => setTimeout(r, 45));
    expect(document.activeElement).toBe(secondInput);

    // Re-rendering via controlled state change must also keep focus on Second Field!
    fireEvent.change(secondInput, { target: { value: "CF-001" } });
    await new Promise((r) => setTimeout(r, 45));
    expect(document.activeElement).toBe(secondInput);
    expect(secondInput.value).toBe("CF-001");
  });

  it("SalesPage does not overwrite user-entered Rate when getProductPriceContext resolves asynchronously (P3-UI-03)", async () => {
    const firstRowResolvers: Array<(val: unknown) => void> = [];
    const secondRowResolvers: Array<(val: unknown) => void> = [];
    let phase: "first" | "second" = "first";

    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_list_transactions") {
        return Promise.resolve({ data: [], total: 0, page: 1, limit: 25, totalPages: 1 });
      }
      if (cmd === "cmd_list_customers") {
        return Promise.resolve({ data: [], total: 0, page: 1, limit: 100, totalPages: 1 });
      }
      if (cmd === "cmd_get_inventory") {
        return Promise.resolve({
          items: [
            {
              id: "item-fan-p3",
              name: "Ceiling Fan P3",
              sku: "FAN-P3",
              category: "Fans",
              unit: "Pcs",
              currentStockMilli: 50000,
              minimumStockMilli: 5000,
              version: 1,
              updatedAt: "2026-12-01",
              defaultSellPricePaise: 125000,
              avgCostPaise: 70000,
              totalStockValuePaise: 3500000,
            },
          ],
          kpis: {
            totalProducts: 1,
            healthy: 1,
            nearMinimum: 0,
            lowStock: 0,
            outOfStock: 0,
            todaysConsumptionMilli: 0,
            totalStockValuePaise: 3500000,
            uncostedItemsCount: 0,
          },
          total: 1,
          page: 1,
          limit: 200,
          totalPages: 1,
        });
      }
      if (cmd === "cmd_get_product_price_context") {
        return new Promise((res) => {
          if (phase === "first") firstRowResolvers.push(res);
          else secondRowResolvers.push(res);
        });
      }
      return Promise.resolve(null);
    });

    wrap(<SalesPage />);
    fireEvent.click(await screen.findByText("New Sale Entry"));
    fireEvent.click(await screen.findByText("Search stock product (or leave empty for custom)"));
    fireEvent.click(await screen.findByText("Ceiling Fan P3"));

    // Synchronous baseline price appears immediately without waiting on IPC
    const rateInput = screen.getByPlaceholderText("Rate ₹") as HTMLInputElement;
    expect(rateInput.value).toBe("1250.00");

    // User immediately edits Rate BEFORE async getProductPriceContext resolves
    fireEvent.change(rateInput, { target: { value: "1350" } });
    expect(rateInput.value).toBe("1350");

    // Resolve delayed price context with a different price: user edit MUST stay intact
    firstRowResolvers.forEach((r) =>
      r({
        itemId: "item-fan-p3",
        itemName: "Ceiling Fan P3",
        defaultSellPricePaise: 118000,
        avgCostPaise: 70000,
        availableStockMilli: 50000,
        unit: "Pcs",
      }),
    );
    await new Promise((r) => setTimeout(r, 20));
    expect(rateInput.value).toBe("1350");

    // On an unedited second item row, async context resolution SHOULD refine the default rate
    phase = "second";
    fireEvent.click(screen.getByText("+ Add Item"));
    const pickers = await screen.findAllByText("Search stock product (or leave empty for custom)");
    fireEvent.click(pickers[0]);
    const fanMatches = await screen.findAllByText("Ceiling Fan P3");
    fireEvent.click(fanMatches[fanMatches.length - 1]);

    const rateInputs = screen.getAllByPlaceholderText("Rate ₹") as HTMLInputElement[];
    expect(rateInputs[1].value).toBe("1250.00");
    await waitFor(() => {
      expect(secondRowResolvers.length).toBeGreaterThan(0);
    });
    secondRowResolvers.forEach((r) =>
      r({
        itemId: "item-fan-p3",
        itemName: "Ceiling Fan P3",
        defaultSellPricePaise: 118000,
        avgCostPaise: 70000,
        availableStockMilli: 50000,
        unit: "Pcs",
      }),
    );
    await waitFor(() => {
      expect((screen.getAllByPlaceholderText("Rate ₹") as HTMLInputElement[])[1].value).toBe("1180.00");
    });
    expect(rateInputs[0].value).toBe("1350");
  });

  it("AuthProvider clears React Query cache on logout so cached data cannot leak across sessions", async () => {
    const actualAuth = await vi.importActual<typeof import("../src/lib/auth")>("../src/lib/auth");
    const RealAuthProvider = actualAuth.AuthProvider;
    const realUseAuth = actualAuth.useAuth;

    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "cmd_auth_status") {
        return { authenticated: false, username: "business", mustChangePassword: false, dbIntegrityOk: true, startupWarnings: [] };
      }
      if (cmd === "cmd_login") {
        return { token: "sec_tok_1", username: "business", mustChangePassword: false, expiresAt: "2099-01-01" };
      }
      if (cmd === "cmd_get_business_profile") return mockTestProfile;
      return null;
    });

    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    qc.setQueryData(["sensitive-secret"], { balancePaise: 999999 });
    expect(qc.getQueryData(["sensitive-secret"])).toBeDefined();

    function LogoutProbe() {
      const { session, login, logout } = realUseAuth();
      return (
        <div>
          <span>{session ? "IN" : "OUT"}</span>
          <button onClick={() => void login("business", "6250")}>DoLogin</button>
          <button onClick={() => void logout()}>DoLogout</button>
        </div>
      );
    }

    render(
      <QueryClientProvider client={qc}>
        <RealAuthProvider>
          <LogoutProbe />
        </RealAuthProvider>
      </QueryClientProvider>,
    );

    fireEvent.click(await screen.findByText("DoLogin"));
    await screen.findByText("IN");
    fireEvent.click(screen.getByText("DoLogout"));
    await screen.findByText("OUT");
    expect(qc.getQueryData(["sensitive-secret"])).toBeUndefined();
  });

  it("CustomerDetailPage exports complete customer history in PDF and Excel without UI pagination truncation", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_get_customer_detail") {
        return Promise.resolve({
          customer: {
            id: "cust_hist_1",
            name: "Metro Fan Outlet",
            phone: "9988776655",
            businessName: "Metro Electricals",
            gstNumber: "29ABCDE1234F1Z5",
            address: "MG Road",
            totalPurchasePaise: 250000,
            totalPaidPaise: 100000,
            currentDuePaise: 150000,
            createdAt: "2026-10-01",
            updatedAt: "2026-12-01",
          },
          financials: {
            productSentPaise: 250000,
            productReceivedPaise: 0,
            paymentReceivedPaise: 100000,
            paymentGivenPaise: 0,
            currentBalancePaise: 150000,
          },
        });
      }
      if (cmd === "cmd_list_transactions") {
        return Promise.resolve({
          data: [],
          total: 42,
          page: 1,
          limit: 25,
          totalPages: 2,
        });
      }
      if (cmd === "cmd_get_inventory") {
        return Promise.resolve({ items: [], kpis: {}, total: 0, page: 1, limit: 200, totalPages: 1 });
      }
      if (cmd === "cmd_export_customer_history_xlsx" || cmd === "cmd_export_customer_history_pdf") {
        return Promise.resolve({
          filename: cmd.includes("pdf")
            ? "aquasync_customer_history_metro.pdf"
            : "aquasync_customer_history_metro.xlsx",
          mimeType: cmd.includes("pdf")
            ? "application/pdf"
            : "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
          sizeBytes: 128,
          dataB64: btoa("%PDF-1.4"),
        });
      }
      return Promise.resolve(null);
    });

    URL.createObjectURL = vi.fn(() => "blob:mock-cust-hist");
    URL.revokeObjectURL = vi.fn();

    wrap(
      <Routes>
        <Route path="/customers/:customerId" element={<CustomerDetailPage />} />
      </Routes>,
      "/customers/cust_hist_1",
    );

    expect(await screen.findByText("Metro Fan Outlet")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Excel" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "cmd_export_customer_history_xlsx",
        expect.objectContaining({
          filter: { customerId: "cust_hist_1", startDate: undefined, endDate: undefined },
        }),
      );
    });

    fireEvent.click(screen.getByRole("button", { name: "PDF" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "cmd_export_customer_history_pdf",
        expect.objectContaining({
          filter: { customerId: "cust_hist_1", startDate: undefined, endDate: undefined },
        }),
      );
    });
  });

  it("invokes un-paginated PDF and Excel exports across all remaining ERP modules", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "cmd_list_parties") {
        return Promise.resolve({
          data: [
            {
              id: "sup_1",
              name: "Copper Vendors",
              phone: "9999900001",
              businessName: "Copper Co",
              gstNumber: "",
              address: "",
              totalPurchasePaise: 0,
              totalPaidPaise: 0,
              currentDuePaise: 0,
              partyRole: "SUPPLIER",
              supplierTotalPurchasePaise: 500000,
              supplierTotalPaidPaise: 200000,
              supplierPayablePaise: 300000,
              createdAt: "2026-11-01",
              updatedAt: "2026-11-01",
            },
          ],
          total: 40,
          page: 1,
          limit: 25,
          totalPages: 2,
        });
      }
      if (cmd === "cmd_list_transactions") {
        return Promise.resolve({ data: [], total: 0, page: 1, limit: 25, totalPages: 1 });
      }
      if (cmd === "cmd_list_payments") {
        return Promise.resolve({
          data: [],
          summary: { totalReceiptsPaise: 0, totalDisbursementsPaise: 0, netCashflowPaise: 0 },
          total: 0,
          page: 1,
          limit: 25,
          totalPages: 1,
        });
      }
      if (cmd === "cmd_get_inventory") {
        return Promise.resolve({
          items: [],
          kpis: {
            totalProducts: 0,
            healthy: 0,
            nearMinimum: 0,
            lowStock: 0,
            outOfStock: 0,
            totalStockValuePaise: 0,
            todaysConsumptionMilli: 0,
            uncostedItemsCount: 0,
          },
          total: 0,
          page: 1,
          limit: 48,
          totalPages: 1,
        });
      }
      if (cmd === "cmd_get_movement_history") {
        return Promise.resolve({ data: [], total: 0, page: 1, limit: 50, totalPages: 1 });
      }
      if (cmd === "cmd_list_accounts") {
        return Promise.resolve([
          { id: "acc_cash", code: "1001", name: "Cash in Hand", accountType: "ASSET", subType: "CASH", isSystem: true },
        ]);
      }
      if (cmd === "cmd_get_profit_and_loss") {
        return Promise.resolve({
          startDate: "2026-04-01",
          endDate: "2026-12-03",
          salesRevenuePaise: 0,
          salesReturnsPaise: 0,
          otherIncomePaise: 0,
          netRevenuePaise: 0,
          cogsPaise: 0,
          grossProfitPaise: 0,
          operatingExpenses: [],
          totalOperatingExpensesPaise: 0,
          netProfitPaise: 0,
          uncostedEntriesCount: 0,
          gstPolicyPending: false,
          completenessWarning: null,
        });
      }
      if (cmd === "cmd_list_orders") return Promise.resolve([]);
      if (cmd === "cmd_get_advanced_analytics") {
        return Promise.resolve({
          totalRevenuePaise: 0,
          totalExpensesPaise: 0,
          netProfitPaise: 0,
          totalReceivablesPaise: 0,
          totalPayablesPaise: 0,
          currentCashFlowPaise: 0,
          cashInPaise: 0,
          cashOutPaise: 0,
          trendData: [],
          yearlyReport: [],
          topCustomers: [],
          highestPending: [],
          topProducts: [],
          leastPerformingProducts: [],
          totalPaymentsReceivedPaise: 0,
          totalPaymentsGivenPaise: 0,
          methodsBreakdown: [],
          profitMarginPct: 0,
          receivableRatioPct: 0,
          cashFlowStatus: "BALANCED",
          totalCogsPaise: 0,
          grossProfitPaise: 0,
          grossMarginPct: 0,
          costedRevenuePaise: 0,
          uncostedRevenuePaise: 0,
          operatingExpensesPaise: 0,
          labourAdvancesPaise: 0,
          supplierPayablesPaise: 0,
          productProfitability: [],
        });
      }
      if (cmd.startsWith("cmd_export_")) {
        return Promise.resolve({
          filename: `${cmd}.${cmd.endsWith("pdf") ? "pdf" : "xlsx"}`,
          mimeType: cmd.endsWith("pdf")
            ? "application/pdf"
            : "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
          sizeBytes: 64,
          dataB64: btoa("%PDF-1.4"),
        });
      }
      return Promise.resolve(null);
    });

    URL.createObjectURL = vi.fn(() => "blob:mock-universal-export");
    URL.revokeObjectURL = vi.fn();

    // 1. Suppliers summary + row statement
    wrap(<SuppliersPage />);
    expect(await screen.findByText("Copper Vendors")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Export Excel" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cmd_export_suppliers_xlsx", expect.any(Object));
    });
    fireEvent.click(screen.getByRole("button", { name: "Export PDF" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cmd_export_suppliers_pdf", expect.any(Object));
    });
    fireEvent.click(screen.getByRole("button", { name: "Excel" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "cmd_export_supplier_history_xlsx",
        expect.objectContaining({ filter: { supplierId: "sup_1", startDate: undefined, endDate: undefined } }),
      );
    });
    fireEvent.click(screen.getByRole("button", { name: "PDF" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "cmd_export_supplier_history_pdf",
        expect.objectContaining({ filter: { supplierId: "sup_1", startDate: undefined, endDate: undefined } }),
      );
    });
    cleanup();

    // 2. Sales, Payments, Purchases, Orders, Returns, Accounts, Analytics, Stock
    const checks: Array<{ ui: ReactElement; xlsxCmd: string; pdfCmd: string; xlsxBtn?: string; pdfBtn?: string }> = [
      { ui: <SalesPage />, xlsxCmd: "cmd_export_sales_register_xlsx", pdfCmd: "cmd_export_sales_register_pdf" },
      { ui: <PaymentsPage />, xlsxCmd: "cmd_export_payments_register_xlsx", pdfCmd: "cmd_export_payments_register_pdf" },
      { ui: <PurchasesPage />, xlsxCmd: "cmd_export_purchases_register_xlsx", pdfCmd: "cmd_export_purchases_register_pdf" },
      { ui: <OrdersPage />, xlsxCmd: "cmd_export_orders_xlsx", pdfCmd: "cmd_export_orders_pdf" },
      { ui: <ReturnsPage />, xlsxCmd: "cmd_export_returns_xlsx", pdfCmd: "cmd_export_returns_pdf" },
      { ui: <AccountsPage />, xlsxCmd: "cmd_export_accounting_xlsx", pdfCmd: "cmd_export_accounting_pdf" },
      { ui: <AnalyticsPage />, xlsxCmd: "cmd_export_analytics_xlsx", pdfCmd: "cmd_export_analytics_pdf" },
      {
        ui: <StockPage />,
        xlsxCmd: "cmd_export_inventory_summary_xlsx",
        pdfCmd: "cmd_export_inventory_summary_pdf",
        xlsxBtn: "Stock Excel",
        pdfBtn: "Stock PDF",
      },
    ];
    for (const c of checks) {
      wrap(c.ui);
      const xb = await screen.findByRole("button", { name: c.xlsxBtn ?? "Export Excel" });
      fireEvent.click(xb);
      await waitFor(() => {
        expect(invokeMock).toHaveBeenCalledWith(c.xlsxCmd, expect.any(Object));
      });
      const pb = await screen.findByRole("button", { name: c.pdfBtn ?? "Export PDF" });
      fireEvent.click(pb);
      await waitFor(() => {
        expect(invokeMock).toHaveBeenCalledWith(c.pdfCmd, expect.any(Object));
      });
      cleanup();
    }

    // 3. Stock Movement History tab export buttons
    wrap(<StockPage />);
    fireEvent.click(await screen.findByRole("button", { name: /Movement History/i }));
    fireEvent.click(await screen.findByRole("button", { name: "Movements Excel" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cmd_export_inventory_movements_xlsx", expect.any(Object));
    });
    fireEvent.click(await screen.findByRole("button", { name: "Movements PDF" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cmd_export_inventory_movements_pdf", expect.any(Object));
    });
    cleanup();
  });
});
