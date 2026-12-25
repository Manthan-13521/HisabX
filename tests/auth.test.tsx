import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { act, cleanup, render, screen, fireEvent, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

import { AuthProvider, useAuth } from "../src/lib/auth";
import { ipc, getAuthToken, setAuthToken } from "../src/lib/ipc";
import { SettingsPage } from "../src/pages/SettingsPage";
import { LoginPage } from "../src/pages/LoginPage";
import App from "../src/App";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  isTauri: () => true,
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

const sampleProfile = {
  businessId: "biz_primary",
  name: "Hisab Test Co.",
  slug: "hisab-test-co",
  phone: "9999999999",
  address: "India",
  gstNumber: "",
  invoiceDescription: "",
  invoiceTerms: "",
  cgstBps: 900,
  sgstBps: 900,
  igstBps: 0,
  gstRegistrationType: "regular",
  gstPriceMode: "exclusive",
  bankName: "",
  bankBranch: "",
  bankAccount: "",
  bankIfsc: "",
  currencySymbol: "₹",
  financialYearStartMonth: 4,
  invoicePrefix: "INV-",
  invoiceNextSeq: 1,
  logoAttachmentId: null,
  paymentMethods: ["cash", "bank", "upi", "cheque", "other"],
  reportFooterNote: "",
  showGstOnReports: true,
  theme: "dark" as const,
  autoBackupEnabled: true,
  backupDir: "",
  backupRetentionDays: 30,
  lastAutoBackupAt: null,
};

function Harness() {
  const { session, login } = useAuth();
  if (!session) {
    return (
      <div>
        <button type="button" onClick={() => void login("business", "1234")}>
          Trigger Login
        </button>
        <LoginPage />
      </div>
    );
  }
  return <SettingsPage />;
}

function renderWithAuth() {
  const qc = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={qc}>
      <AuthProvider>
        <MemoryRouter>
          <Harness />
        </MemoryRouter>
      </AuthProvider>
    </QueryClientProvider>,
  );
}

describe("AuthProvider session sync & backup restore", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    setAuthToken(null);
  });

  afterEach(() => {
    cleanup();
    setAuthToken(null);
  });

  it.each([1, 10, 15])("counts down a %i minute lock and re-enables login", async (minutes) => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "cmd_login") {
        throw JSON.stringify({
          code: "ACCOUNT_LOCKED",
          lockedUntil: new Date(Date.now() + minutes * 60000).toISOString(),
          message: "Too many attempts. Please try again later.",
        });
      }
      return { authenticated: false, dbIntegrityOk: true, startupWarnings: [] };
    });
    renderWithAuth();
    const input = await screen.findByPlaceholderText("Enter password");
    const button = screen.getByRole("button", { name: /Unlock Hisab Vault/i });
    vi.useFakeTimers();
    try {
      fireEvent.change(input, { target: { value: "wrong" } });
      await act(async () => { fireEvent.click(button); });
      expect(screen.getByRole("timer")).toHaveTextContent(`Try again in ${minutes} min`);
      expect(button).toBeDisabled();
      expect(input).toHaveValue("");
      act(() => vi.advanceTimersByTime(minutes * 60000 - 1000));
      expect(screen.getByRole("timer")).toHaveTextContent("Try again in 1 sec");
      act(() => vi.advanceTimersByTime(1000));
      expect(screen.queryByRole("timer")).toBeNull();
      expect(button).toBeEnabled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("requires default PIN replacement before loading business routes", async () => {
    let signedIn = false;
    let rotated = false;
    invokeMock.mockImplementation((cmd: string, args: Record<string, unknown> = {}) => {
      switch (cmd) {
        case "cmd_auth_status":
          return Promise.resolve({ authenticated: signedIn, mustChangePassword: signedIn && !rotated, dbIntegrityOk: true, startupWarnings: [] });
        case "cmd_login":
          signedIn = true;
          return Promise.resolve({ token: "rotation-only", username: "business", mustChangePassword: true });
        case "cmd_change_password":
          expect(args).toEqual({ token: "rotation-only", currentPassword: "initial-test-pin", newPassword: "new-test-pin" });
          signedIn = false;
          rotated = true;
          return Promise.resolve();
        case "cmd_logout":
          return Promise.resolve();
        default:
          return Promise.reject(new Error(`Unexpected IPC during PIN replacement: ${cmd}`));
      }
    });

    render(<QueryClientProvider client={new QueryClient()}><App /></QueryClientProvider>);
    fireEvent.change(await screen.findByPlaceholderText("Enter password"), { target: { value: "initial-test-pin" } });
    fireEvent.click(screen.getByRole("button", { name: /Unlock Hisab Vault/i }));
    expect(await screen.findByRole("heading", { name: "Replace the temporary password" })).toBeInTheDocument();
    expect(invokeMock.mock.calls.map(([cmd]) => cmd)).not.toContain("cmd_get_business_profile");

    fireEvent.change(screen.getByLabelText("Current password"), { target: { value: "initial-test-pin" } });
    fireEvent.change(screen.getByLabelText("New PIN or password", { exact: true }), { target: { value: "new-test-pin" } });
    const confirmation = screen.getByLabelText("Confirm new PIN or password");
    fireEvent.change(confirmation, { target: { value: "different-test-pin" } });
    fireEvent.click(screen.getByRole("button", { name: "Save password" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("must match");
    expect(invokeMock.mock.calls.map(([cmd]) => cmd)).not.toContain("cmd_change_password");

    fireEvent.change(confirmation, { target: { value: "new-test-pin" } });
    fireEvent.click(screen.getByRole("button", { name: "Save password" }));
    expect(await screen.findByRole("button", { name: /Unlock Hisab Vault/i })).toBeInTheDocument();
    expect(getAuthToken()).toBe("");
  });

  it("clears stale session and returns to LoginPage after backup restore invalidates old DB sessions", async () => {
    let validToken: string | null = null;

    let fullDisk = true;
    invokeMock.mockImplementation((cmd: string, args: Record<string, unknown> = {}) => {
      switch (cmd) {
        case "cmd_login":
          validToken = "tok_live_1";
          return Promise.resolve({
            token: "tok_live_1",
            username: "business",
            mustChangePassword: false,
            expiresAt: "2099-01-01T00:00:00Z",
          });
        case "cmd_auth_status": {
          const tok = args.token as string | undefined;
          const ok = Boolean(validToken && tok === validToken);
          return Promise.resolve({
            authenticated: ok,
            username: ok ? "business" : undefined,
            mustChangePassword: false,
            dbIntegrityOk: true,
            startupWarnings: [],
          });
        }
        case "cmd_get_business_profile":
          return Promise.resolve(sampleProfile);
        case "cmd_list_product_catalog":
          return Promise.resolve([]);
        case "cmd_list_backups":
          if (args.token !== validToken) {
            return Promise.reject(JSON.stringify({ code: "UNAUTHORIZED", message: "Authentication required" }));
          }
          return Promise.resolve([
            {
              backupId: "hisab_backup_20261204T081807Z_daily",
              path: "C:\\Backups\\hisab_backup_20261204T081807Z_daily",
              createdAt: "2026-12-04T08:18:07Z",
              dbSizeBytes: 102400,
              attachmentCount: 0,
              manifestValid: true,
            },
            {
              backupId: "hisab_backup_20261203T081807Z_daily",
              path: "C:\\Backups\\hisab_backup_20261203T081807Z_daily",
              createdAt: "2026-12-03T08:18:07Z",
              dbSizeBytes: 102400,
              attachmentCount: 0,
              manifestValid: true,
            },
            {
              backupId: "hisab_backup_20261202T081807Z_daily",
              path: "C:\\Backups\\hisab_backup_20261202T081807Z_daily",
              createdAt: "2026-12-02T08:18:07Z",
              dbSizeBytes: 102400,
              attachmentCount: 0,
              manifestValid: true,
            },
            {
              backupId: "hisab_backup_20261201T081807Z_old",
              path: "C:\\Backups\\hisab_backup_20261201T081807Z_old",
              createdAt: "2026-12-01T08:18:07Z",
              dbSizeBytes: 102400,
              attachmentCount: 0,
              manifestValid: true,
            },
          ]);
        case "cmd_list_pre_restores":
          return Promise.resolve([
            {
              snapshotId: "pre_restore_20261204T084731Z_uuid1",
              path: "C:\\Backups\\pre_restore_20261204T084731Z_uuid1",
              createdAt: "2026-12-04T08:47:31Z",
              dbSizeBytes: 98304,
              hasObjects: true,
              valid: true,
            },
          ]);
        case "cmd_get_system_health_summary":
          return Promise.resolve({
            dataDir: "C:\\Users\\manth\\AppData\\Local\\com.hisab.business",
            backupsDir: "C:\\Users\\manth\\AppData\\Local\\com.hisab.business\\backups",
            dbPath: "C:\\Users\\manth\\AppData\\Local\\com.hisab.business\\data\\hisab.db",
            dbSizeBytes: 102400,
            walSizeBytes: 0,
            attachmentCount: 0,
            attachmentBytes: 0,
            quarantinedFiles: 0,
            localBackupCount: 1,
            localBackupBytes: 102400,
            availableDiskBytes: 80 * 1024 * 1024 * 1024,
            customerCount: 1,
            transactionCount: 1,
            invoiceCount: 0,
            expenseCount: 0,
            schemaVersion: 15,
            appVersion: "1.0.0",
            cloudProviders: [],
            lastIntegrityCheckAt: null,
            lastIntegrityOk: null,
            lastIntegrityMismatches: null,
            collectedMs: 1,
          });
        case "cmd_get_diagnostics":
          return Promise.resolve({
            appName: "Hisab",
            appVersion: "1.0.0",
            dbIntegrityOk: true,
            dataDir: "C:\\Users\\manth\\AppData\\Local\\com.hisab.business",
            backupsDir: "C:\\Users\\manth\\AppData\\Local\\com.hisab.business\\backups",
            dbPath: "C:\\Users\\manth\\AppData\\Local\\com.hisab.business\\data\\hisab.db",
            dbSizeBytes: 102400,
            walSizeBytes: 0,
            backupCount: 1,
            attachmentCount: 0,
            attachmentBytes: 0,
            missingAttachments: [],
            quarantinedFiles: 0,
            foreignKeyOk: true,
            customerBalanceMismatches: 0,
            schemaVersion: 1,
            sourceBaseline: "aquasync-350367573691f29294153e1e901bac2cdbf72ec9",
          });
        case "cmd_validate_and_restore_backup":
          expect(args.password).toBe("1234");
          expect(args.confirmText).toBe("RESTORE");
          if (fullDisk) return Promise.reject(new Error("Insufficient free disk space"));
          // Restoring an older backup replaces auth_sessions with older DB state
          validToken = null;
          return Promise.resolve("C:\\Backups\\pre_restore_1");
        default:
          return Promise.resolve(null);
      }
    });

    renderWithAuth();

    // Sign in first
    fireEvent.click(await screen.findByRole("button", { name: "Trigger Login" }));
    expect(await screen.findByDisplayValue("Hisab Test Co.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("tab", { name: /Local Backups/i }));
    expect(await screen.findByText("hisab_backup_20261204T081807Z_daily")).toBeInTheDocument();
    expect(screen.queryByText("hisab_backup_20261201T081807Z_old")).not.toBeInTheDocument();
    expect(screen.getByText("pre_restore_20261204T084731Z_uuid1")).toBeInTheDocument();
    expect(
      screen.getByText("C:\\Users\\manth\\AppData\\Local\\com.hisab.business\\backups"),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/Hisab keeps the latest 3 verified managed recovery points in total, including pre-restore snapshots/i),
    ).toBeInTheDocument();
    expect(getAuthToken()).toBe("tok_live_1");

    // Click Restore -> opens strict confirmation modal requiring PIN + typing RESTORE
    fireEvent.click(screen.getAllByRole("button", { name: /^Restore$/i })[0]);
    const confirmBtn = await screen.findByRole("button", { name: /Confirm Restore/i });
    expect(confirmBtn).toBeDisabled();

    fireEvent.change(screen.getByLabelText(/Enter Current PIN/i), {
      target: { value: "1234" },
    });
    expect(confirmBtn).toBeDisabled();

    fireEvent.change(screen.getByPlaceholderText("Type RESTORE"), {
      target: { value: "RESTORE" },
    });
    expect(confirmBtn).not.toBeDisabled();
    fireEvent.click(confirmBtn);
    expect(await screen.findByText(/Insufficient free disk space/i)).toBeInTheDocument();
    expect(screen.getByLabelText(/Enter Current PIN/i)).toHaveValue("");
    expect(screen.getByPlaceholderText("Type RESTORE")).toHaveValue("");
    expect(confirmBtn).toBeDisabled();
    fullDisk = false;
    fireEvent.change(screen.getByLabelText(/Enter Current PIN/i), { target: { value: "1234" } });
    fireEvent.change(screen.getByPlaceholderText("Type RESTORE"), { target: { value: "RESTORE" } });
    fireEvent.click(confirmBtn);

    await waitFor(() => {
      expect(screen.getByRole("button", { name: /Unlock Hisab Vault/i })).toBeInTheDocument();
    });
    expect(getAuthToken()).toBe("");
  });

  it("logs out cleanly if any authedInvoke fails with UNAUTHORIZED", async () => {
    let validToken: string | null = null;

    invokeMock.mockImplementation((cmd: string, args: Record<string, unknown> = {}) => {
      switch (cmd) {
        case "cmd_login":
          validToken = "tok_live_2";
          return Promise.resolve({
            token: "tok_live_2",
            username: "business",
            mustChangePassword: false,
            expiresAt: "2099-01-01T00:00:00Z",
          });
        case "cmd_auth_status": {
          const ok = Boolean(validToken && args.token === validToken);
          return Promise.resolve({
            authenticated: ok,
            username: ok ? "business" : undefined,
            mustChangePassword: false,
            dbIntegrityOk: true,
            startupWarnings: [],
          });
        }
        case "cmd_get_business_profile":
          return Promise.resolve(sampleProfile);
        case "cmd_list_product_catalog":
          return Promise.resolve([]);
        case "cmd_list_backups":
          return Promise.resolve([]);
        case "cmd_list_pre_restores":
          return Promise.resolve([]);
        case "cmd_get_system_health_summary":
          return Promise.resolve({
            dataDir: "/tmp/hisab",
            backupsDir: "/tmp/hisab/backups",
            dbPath: "/tmp/hisab/data/hisab.db",
            dbSizeBytes: 102400,
            walSizeBytes: 0,
            attachmentCount: 0,
            attachmentBytes: 0,
            quarantinedFiles: 0,
            localBackupCount: 0,
            localBackupBytes: 0,
            availableDiskBytes: 80 * 1024 * 1024 * 1024,
            customerCount: 0,
            transactionCount: 0,
            invoiceCount: 0,
            expenseCount: 0,
            schemaVersion: 15,
            appVersion: "1.0.0",
            cloudProviders: [],
            lastIntegrityCheckAt: null,
            lastIntegrityOk: null,
            lastIntegrityMismatches: null,
            collectedMs: 1,
          });
        case "cmd_get_diagnostics":
          return Promise.resolve({
            appName: "Hisab",
            appVersion: "1.0.0",
            dbIntegrityOk: true,
            dataDir: "/tmp/hisab",
            backupsDir: "/tmp/hisab/backups",
            dbPath: "/tmp/hisab/data/hisab.db",
            dbSizeBytes: 102400,
            walSizeBytes: 0,
            backupCount: 0,
            attachmentCount: 0,
            attachmentBytes: 0,
            missingAttachments: [],
            quarantinedFiles: 0,
            foreignKeyOk: true,
            customerBalanceMismatches: 0,
            schemaVersion: 1,
            sourceBaseline: "aquasync-350367573691f29294153e1e901bac2cdbf72ec9",
          });
        case "cmd_create_backup":
          validToken = null;
          return Promise.reject(
            JSON.stringify({ code: "UNAUTHORIZED", message: "Authentication required" }),
          );
        default:
          return Promise.resolve(null);
      }
    });

    renderWithAuth();
    fireEvent.click(await screen.findByRole("button", { name: "Trigger Login" }));
    fireEvent.click(await screen.findByRole("tab", { name: /Local Backups/i }));
    expect(await screen.findByRole("button", { name: /Create Backup Now/i })).toBeInTheDocument();

    await expect(ipc.createBackup(undefined, "manual")).rejects.toBeTruthy();

    await waitFor(() => {
      expect(screen.getByRole("button", { name: /Unlock Hisab Vault/i })).toBeInTheDocument();
    });
    expect(getAuthToken()).toBe("");
  });
});
