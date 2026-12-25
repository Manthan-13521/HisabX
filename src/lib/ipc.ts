/**
 * Typed Tauri invoke() wrappers and integer-precision currency/quantity helpers
 * for Hisab Desktop V1.0.3.
 */
import { Channel, invoke as tauriInvoke } from "@tauri-apps/api/core";
import { instrumentInvoke } from "./qaIpc";

const invoke = import.meta.env.VITE_HISAB_QA_TRACE === "1" ? instrumentInvoke(tauriInvoke) : tauriInvoke;

let inMemoryToken: string | null = null;
let unauthorizedHandler: (() => void) | null = null;
let currentDatasetEpoch = 0;
const MAX_PENDING_COALESCED_REQUESTS = 200;
const pendingReadOnlyRequests = new Map<string, Promise<unknown>>();

export function clearPendingIpcRequests() {
  currentDatasetEpoch += 1;
  pendingReadOnlyRequests.clear();
  for (const listener of sessionResetListeners) {
    listener();
  }
}

const sessionResetListeners = new Set<() => void>();
export function onIpcSessionReset(listener: () => void): () => void {
  sessionResetListeners.add(listener);
  return () => {
    sessionResetListeners.delete(listener);
  };
}

export function pendingIpcRequestCount(): number {
  return pendingReadOnlyRequests.size;
}

function canonicalSerialize(val: unknown): string {
  if (val === null || val === undefined) return "null";
  if (typeof val !== "object") return JSON.stringify(val);
  if (Array.isArray(val)) {
    return `[${val.map((v) => canonicalSerialize(v)).join(",")}]`;
  }
  const obj = val as Record<string, unknown>;
  const keys = Object.keys(obj)
    .filter((k) => obj[k] !== undefined)
    .sort();
  return `{${keys.map((k) => `${JSON.stringify(k)}:${canonicalSerialize(obj[k])}`).join(",")}}`;
}

export function setAuthToken(token: string | null) {
  if (token !== inMemoryToken) {
    clearPendingIpcRequests();
  }
  inMemoryToken = token;
}

export function getAuthToken(): string {
  return inMemoryToken ?? "";
}

export function setUnauthorizedHandler(handler: (() => void) | null) {
  unauthorizedHandler = handler;
}

export function isUnauthorizedError(err: unknown): boolean {
  const raw = typeof err === "string" ? err : err instanceof Error ? err.message : String(err);
  try {
    const parsed = JSON.parse(raw);
    if (parsed && parsed.code === "UNAUTHORIZED") {
      return true;
    }
  } catch {
    // plain text error
  }
  return raw.includes("Authentication required") || raw.includes("UNAUTHORIZED");
}

export function parseIpcError(err: unknown): string {
  const raw = typeof err === "string" ? err : err instanceof Error ? err.message : String(err);
  try {
    const parsed = JSON.parse(raw);
    if (parsed && typeof parsed.message === "string") {
      return parsed.message;
    }
  } catch {
    // plain text error
  }
  return raw;
}

async function authedInvoke<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  try {
    return await invoke<T>(cmd, { token: getAuthToken(), ...args });
  } catch (err) {
    if (inMemoryToken && isUnauthorizedError(err)) {
      clearPendingIpcRequests();
      unauthorizedHandler?.();
    }
    throw err;
  }
}

/**
 * Coalesces identical simultaneous read-only IPC calls within the same authenticated
 * session and dataset generation. Never used for mutations or exports.
 */
function authedReadInvoke<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  const token = getAuthToken();
  const key = `${currentDatasetEpoch}::${token}::${cmd}::${canonicalSerialize(args)}`;
  const existing = pendingReadOnlyRequests.get(key) as Promise<T> | undefined;
  if (existing) {
    return existing;
  }
  if (pendingReadOnlyRequests.size >= MAX_PENDING_COALESCED_REQUESTS) {
    return authedInvoke<T>(cmd, args);
  }
  const req = authedInvoke<T>(cmd, args).finally(() => {
    if (pendingReadOnlyRequests.get(key) === req) {
      pendingReadOnlyRequests.delete(key);
    }
  });
  pendingReadOnlyRequests.set(key, req);
  return req;
}

// ─── Types (aligned 1:1 with src-tauri/src/models.rs) ──────────────────────

export type PaymentMethod = "cash" | "bank" | "upi" | "cheque" | "other";

export interface AuthSessionInfo {
  token: string;
  username: string;
  mustChangePassword: boolean;
  expiresAt: string;
}

export interface AuthStatusResponse {
  authenticated: boolean;
  username?: string;
  mustChangePassword: boolean;
  dbIntegrityOk: boolean;
  dbIntegrityError?: string;
  startupWarnings: string[];
  canCloudRecoverOnLogin?: boolean;
}

export interface BusinessProfile {
  businessId: string;
  name: string;
  slug: string;
  phone: string;
  address: string;
  gstNumber: string;
  invoiceDescription: string;
  invoiceTerms: string;
  cgstBps: number;
  sgstBps: number;
  igstBps: number;
  gstRegistrationType: string;
  gstPriceMode: string;
  bankName: string;
  bankBranch: string;
  bankAccount: string;
  bankIfsc: string;
  currencySymbol: string;
  financialYearStartMonth: number;
  invoicePrefix: string;
  invoiceNextSeq: number;
  logoAttachmentId?: string | null;
  paymentMethods: string[];
  reportFooterNote: string;
  showGstOnReports: boolean;
  theme: "light" | "dark" | "system";
  autoBackupEnabled: boolean;
  autoBackupTime?: string;
  backupDir: string;
  backupRetentionDays: number;
  lastAutoBackupAt?: string | null;
}

export interface UpdateBusinessProfileInput {
  name?: string;
  phone?: string;
  address?: string;
  gstNumber?: string;
  invoiceDescription?: string;
  invoiceTerms?: string;
  cgstBps?: number;
  sgstBps?: number;
  igstBps?: number;
  gstRegistrationType?: string;
  gstPriceMode?: string;
  bankName?: string;
  bankBranch?: string;
  bankAccount?: string;
  bankIfsc?: string;
  currencySymbol?: string;
  financialYearStartMonth?: number;
  invoicePrefix?: string;
  invoiceNextSeq?: number;
  logoAttachmentId?: string | null;
  paymentMethods?: string[];
  reportFooterNote?: string;
  showGstOnReports?: boolean;
  theme?: "light" | "dark" | "system";
  autoBackupEnabled?: boolean;
  autoBackupTime?: string;
  backupDir?: string;
  backupRetentionDays?: number;
}

export interface ProductCatalogItem {
  id: string;
  name: string;
  unit: string;
  defaultSellPricePaise: number;
  defaultDirectCostPaise?: number | null;
  hsnCode: string;
  defaultGstBps: number;
  isActive: boolean;
  lastUsedAt?: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface UpsertProductCatalogInput {
  id?: string;
  name: string;
  unit?: string;
  defaultSellPricePaise?: number;
  defaultDirectCostPaise?: number | null;
  hsnCode?: string;
  defaultGstBps?: number;
  isActive?: boolean;
}

export interface CustomerActivitySummary {
  date: string;
  amountPaise: number;
  firstItemName?: string;
}

export interface CustomerRecord {
  city?: string;
  customerCode?: string | null;
  id: string;
  name: string;
  phone: string;
  businessName: string;
  gstNumber: string;
  address: string;
  notes: string;
  openingBalancePaise: number;
  totalPurchasePaise: number;
  totalPaidPaise: number;
  currentDuePaise: number;
  createdAt: string;
  updatedAt: string;
  revision: number;
  lastSale?: CustomerActivitySummary;
  lastPayment?: CustomerActivitySummary;
}

export interface CustomerFinancials {
  productSentPaise: number;
  productReceivedPaise: number;
  paymentReceivedPaise: number;
  paymentGivenPaise: number;
  openingBalancePaise: number;
  adjustmentsNetPaise: number;
  currentBalancePaise: number;
}

export interface CustomerDetailResponse {
  customer: CustomerRecord;
  financials: CustomerFinancials;
}

export interface CreateCustomerInput {
  city?: string;
  name: string;
  phone?: string;
  businessName?: string;
  gstNumber?: string;
  address?: string;
  notes?: string;
  openingBalancePaise?: number;
  openingDate?: string;
}

export interface UpdateCustomerInput {
  city?: string;
  id: string;
  expectedRevision: number;
  name: string;
  phone?: string;
  businessName?: string;
  gstNumber?: string;
  address?: string;
  notes?: string;
}

export interface CustomerListFilter {
  hasDue?: boolean;
  balanceType?: "RECEIVABLE" | "PAYABLE" | "SETTLED";
  search?: string;
  startDate?: string;
  endDate?: string;
  selector?: boolean;
  page?: number;
  limit?: number;
}

export interface LedgerPageCursor {
  epochMs: number;
  createdAt: string;
  id: string;
}

export interface PaginatedResponse<T> {
  data: T[];
  total: number;
  page: number;
  limit: number;
  totalPages: number;
  nextCursor?: LedgerPageCursor | null;
  prevCursor?: LedgerPageCursor | null;
}

export interface TransactionItemDto {
  productId?: string | null;
  name: string;
  unit: string;
  qtyMilli: number;
  pricePaise: number;
  discountPaise: number;
  taxBps: number;
  hsnCode: string;
  directCostPaise?: number | null;
}

export interface TransactionRecord {
  id: string;
  customerId: string;
  customerName: string;
  txDate: string;
  category: "SALE" | "PAYMENT" | "OPENING" | "ADJUSTMENT" | "REVERSAL";
  transactionType: "sent" | "received" | "paid";
  docKind: string;
  receivedKind?: "PURCHASE" | "SALES_RETURN" | "OTHER" | null;
  amountPaise: number;
  paidAmountPaise: number;
  transportationCostPaise: number;
  discountPaise: number;
  cgstPaise: number;
  sgstPaise: number;
  igstPaise: number;
  subtotalPaise: number;
  paymentMethod?: PaymentMethod | null;
  referenceNo: string;
  notes: string;
  receiptAttachmentId?: string | null;
  isReversed: boolean;
  reversalOfTxId?: string | null;
  totalDirectCostPaise: number;
  grossProfitPaise: number;
  costStatus: string;
  linkedInvoiceNumber?: string | null;
  items: TransactionItemDto[];
  createdAt: string;
  revision: number;
}

export interface SaleItemInput {
  productId?: string | null;
  name: string;
  unit?: string;
  qtyMilli: number;
  pricePaise: number;
  discountPaise?: number;
  taxBps?: number;
  hsnCode?: string;
  directCostPaise?: number | null;
}

export interface PostSaleInput {
  customerId: string;
  saleType: "sent" | "received" | "sales_return" | "received_other";
  items: SaleItemInput[];
  transportationCostPaise?: number;
  billDiscountPaise?: number;
  cgstPaise?: number;
  sgstPaise?: number;
  igstPaise?: number;
  paidAmountPaise?: number;
  paymentMethod?: PaymentMethod;
  referenceNo?: string;
  date?: string;
  receiptAttachmentId?: string;
  idempotencyKey: string;
  notes?: string;
}

export interface CreateAdjustmentInput {
  customerId: string;
  direction: "receivable" | "payable";
  amountPaise: number;
  date?: string;
  notes: string;
  receiptAttachmentId?: string;
  idempotencyKey: string;
}

export interface ReverseTransactionInput {
  originalTxId: string;
  reason: string;
  date?: string;
  idempotencyKey: string;
}

export interface EngineResult {
  txId: string;
  isNew: boolean;
  totalPaise: number;
  totalDirectCostPaise: number;
  grossProfitPaise: number;
}

export interface CreatePaymentInput {
  customerId: string;
  paymentType: "received" | "paid";
  paymentMethod: PaymentMethod;
  amountPaise: number;
  referenceNo?: string;
  date?: string;
  notes?: string;
  receiptAttachmentId?: string;
  idempotencyKey: string;
  allowDuplicate?: boolean;
}

export interface UpdateSaleInput {
  txId: string;
  expectedRevision: number;
  customerId: string;
  saleType: "sent" | "received" | "sales_return" | "received_other";
  items: SaleItemInput[];
  transportationCostPaise?: number;
  billDiscountPaise?: number;
  cgstPaise?: number;
  sgstPaise?: number;
  igstPaise?: number;
  referenceNo?: string;
  date?: string;
  receiptAttachmentId?: string;
  notes?: string;
}

export interface UpdatePaymentInput {
  txId: string;
  expectedRevision: number;
  customerId: string;
  paymentType: "received" | "paid";
  paymentMethod: PaymentMethod;
  amountPaise: number;
  referenceNo?: string;
  date?: string;
  notes?: string;
  receiptAttachmentId?: string;
  allowDuplicate?: boolean;
}

export interface EntryActivityFilter {
  mode?: "day" | "week";
  dateIst?: string;
  sortDir?: "desc" | "asc";
  page?: number;
  limit?: number;
  cursorSeq?: number;
}

export type EntryActivityItem = TransactionRecord & {
  entrySeq: number;
  entryDateIst: string;
  enteredAt: string;
  canEdit: boolean;
  editDisabledReason?: string | null;
};

export interface EntryDayTab {
  dateIst: string;
  label: string;
  weekday: string;
  count: number;
}

export interface EntryActivitySummary {
  productSentPaise: number;
  paymentReceivedPaise: number;
  productReceivedPaise: number;
  paymentGivenPaise: number;
  totalEntries: number;
}

export interface EntryActivityResponse {
  mode: "day" | "week";
  selectedDateIst: string;
  windowStartIst: string;
  windowEndIst: string;
  availableDays: EntryDayTab[];
  summary: EntryActivitySummary;
  data: EntryActivityItem[];
  total: number;
  page: number;
  limit: number;
  totalPages: number;
  nextCursorSeq?: number | null;
  hasMore: boolean;
  queryElapsedUs: number;
}

export interface TransactionFilter {
  customerId?: string;
  productId?: string;
  productName?: string;
  startDate?: string;
  endDate?: string;
  onlyPayments?: boolean;
  category?: string;
  transactionType?: string;
  paymentMethod?: string;
  search?: string;
  sortBy?: "date" | "amount" | "type";
  sortDir?: "asc" | "desc";
  includeReversed?: boolean;
  page?: number;
  limit?: number;
  cursorEpochMs?: number;
  cursorCreatedAt?: string;
  cursorId?: string;
  cursorDir?: "next" | "prev";
}

export interface PaymentSummaryStats {
  totalReceiptsPaise: number;
  totalDisbursementsPaise: number;
  netCashflowPaise: number;
}

export interface PaymentSummaryStats {
  totalReceiptsPaise: number;
  totalDisbursementsPaise: number;
  netCashflowPaise: number;
  historicalReceiptsPaise?: number;
  historicalDisbursementsPaise?: number;
}

export interface PaymentsPageResponse {
  data: TransactionRecord[];
  summary: PaymentSummaryStats;
  total: number;
  page: number;
  limit: number;
  totalPages: number;
  nextCursor?: LedgerPageCursor | null;
  prevCursor?: LedgerPageCursor | null;
}

export interface SalesRegisterResponse {
  data: TransactionRecord[];
  sentTotalPaise: number;
  receivedTotalPaise: number;
  sentCount: number;
  receivedCount: number;
  historicalSentTotalPaise?: number;
  historicalReceivedTotalPaise?: number;
  historicalSentCount?: number;
  historicalReceivedCount?: number;
  total: number;
  page: number;
  limit: number;
  totalPages: number;
  nextCursor?: LedgerPageCursor | null;
  prevCursor?: LedgerPageCursor | null;
}

export interface ExpenseCategoryRecord {
  id: string;
  name: string;
  glAccountId: string;
  isSystem: boolean;
  isActive: boolean;
}

export interface ExpenseRecord {
  id: string;
  expenseDate: string;
  expenseDateEpochMs: number;
  categoryId?: string | null;
  category: string;
  description: string;
  amountPaise: number;
  paymentMethod: PaymentMethod;
  isPaid: boolean;
  paidDate?: string | null;
  vendorName: string;
  receiptAttachmentId?: string | null;
  notes: string;
  isReversed: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface CreateExpenseInput {
  expenseDate?: string;
  category: string;
  description: string;
  amountPaise: number;
  paymentMethod: PaymentMethod;
  isPaid?: boolean;
  vendorName?: string;
  receiptAttachmentId?: string;
  notes?: string;
  idempotencyKey?: string;
}

export interface ExpenseFilter {
  startDate?: string;
  endDate?: string;
  category?: string;
  paymentMethod?: string;
  isPaid?: boolean;
  search?: string;
  page?: number;
  limit?: number;
}

export interface ExpenseListResponse {
  expenses: ExpenseRecord[];
  totalCount: number;
  totalAmountPaise: number;
  paidAmountPaise: number;
  unpaidAmountPaise: number;
  historicalCount?: number;
  historicalTotalAmountPaise?: number;
  historicalPaidAmountPaise?: number;
}

export interface LabourStaffView {
  id: string;
  name: string;
  role: string;
  phone: string;
  wageType: "DAILY" | "MONTHLY";
  salaryPaise: number;
  notes: string;
  todayStatus?: "present" | "absent" | "half_day" | null;
  monthPresentDays: number;
  monthHalfDays: number;
  monthEarnedPaise: number;
  monthOvertimePaise: number;
  monthBonusPaise: number;
  monthDeductionPaise: number;
  lifetimeEarnedPaise: number;
  totalPaidPaise: number;
  duePaise: number;
  advancePaise: number;
  monthAdvancePaise: number;
  statusLabel: string;
}

export interface LabourPageSummary {
  totalStaff: number;
  presentToday: number;
  totalPayrollExpensePaise: number;
  totalPaidPaise: number;
  totalAdvancePaise: number;
  totalDuePaise: number;
}

export interface LabourListResponse {
  staff: LabourStaffView[];
  summary: LabourPageSummary;
  total: number;
  page: number;
  limit: number;
  totalPages: number;
}

export interface LabourMonthSummary {
  month: string;
  year: number;
  presentDays: number;
  halfDays: number;
  earnedPaise: number;
  overtimePaise: number;
  bonusPaise: number;
  deductionPaise: number;
  paidPaise: number;
  status: string;
  dueAmountPaise: number;
  advanceAmountPaise: number;
}

export interface LabourThreeMonthSummaryResponse {
  labourId: string;
  name: string;
  wageType: "DAILY" | "MONTHLY";
  salaryPaise: number;
  months: LabourMonthSummary[];
}

export interface LabourPaymentRecord {
  id: string;
  labourId: string;
  staffName: string;
  month: string;
  baseEarnedPaise: number;
  overtimePaise: number;
  bonusPaise: number;
  deductionPaise: number;
  advanceDeductedPaise: number;
  settledWagesPaise: number;
  excessToAdvancePaise: number;
  netPaidPaise: number;
  paymentMethod: PaymentMethod;
  paymentDate: string;
  notes: string;
  isReversed: boolean;
  reversedAt?: string | null;
  reversalReason: string;
  createdAt: string;
}

export interface LabourAdvanceEntryRecord {
  id: string;
  staffId: string;
  staffName: string;
  entryDate: string;
  yearMonth: string;
  amountPaise: number;
  paymentMethod: PaymentMethod;
  notes: string;
  isReversed: boolean;
  reversedAt?: string | null;
  reversalReason: string;
  createdAt: string;
}

export type AttendanceStatus = "present" | "absent" | "half_day" | "unmarked";

export interface PayrollMonthTab {
  month: string;
  year: number;
  monthNum: number;
  label: string;
  shortLabel: string;
  daysInMonth: number;
  isCurrent: boolean;
}

export interface PayrollDashboardSummary {
  totalActiveWorkers: number;
  presentToday: number;
  halfDayToday: number;
  absentToday: number;
  unmarkedToday: number;
  currentMonthEarnedPaise: number;
  selectedMonthEarnedPaise: number;
  totalOutstandingWagesPaise: number;
  totalWorkerAdvancesPaise: number;
  totalPaidSelectedMonthPaise: number;
  totalLifetimePaidPaise: number;
  retentionCutoffMonth: string;
  lastRetentionAt?: string | null;
  retentionWarning?: string | null;
}

export interface PayrollDayCell {
  day: number;
  date: string;
  status: AttendanceStatus;
  rateSnapshotPaise: number;
  earnedPaise: number;
  overtimePaise: number;
  editable: boolean;
}

export interface PayrollRegisterWorkerRow {
  id: string;
  name: string;
  role: string;
  phone: string;
  wageType: "DAILY" | "MONTHLY";
  currentDailyRatePaise: number;
  notes: string;
  todayStatus: AttendanceStatus;
  days: PayrollDayCell[];
  presentDays: number;
  halfDays: number;
  absentDays: number;
  unmarkedDays: number;
  payableDaysX2: number;
  monthEarnedPaise: number;
  previousBalanceNetPaise: number;
  monthPaymentsCashPaise: number;
  monthAdvancesGivenPaise: number;
  advanceAppliedPaise: number;
  lifetimeEarnedPaise: number;
  lifetimePaidPaise: number;
  lifetimeAdvancesGivenPaise: number;
  availableAdvancePaise: number;
  outstandingWagesPaise: number;
  statusLabel: string;
}

export interface PayrollRegisterResponse {
  activeMonths: PayrollMonthTab[];
  selectedMonth: string;
  daysInMonth: number;
  todayDate: string;
  todayDay?: number | null;
  summary: PayrollDashboardSummary;
  workers: PayrollRegisterWorkerRow[];
}

export interface LabourWageHistoryRecord {
  id: string;
  labourId: string;
  effectiveFrom: string;
  wageType: "DAILY" | "MONTHLY";
  dailyRatePaise: number;
  notes: string;
  createdAt: string;
}

export interface LabourMonthlySummaryRecord {
  id: string;
  labourId: string;
  yearMonth: string;
  presentDays: number;
  halfDays: number;
  absentDays: number;
  unmarkedDays: number;
  earnedWagesPaise: number;
  overtimePaise: number;
  isFinalized: boolean;
  finalizedAt?: string | null;
  retentionPurgedAt?: string | null;
}

export interface WorkerAttendanceDayDetail {
  date: string;
  status: AttendanceStatus;
  rateSnapshotPaise: number;
  earnedPaise: number;
  overtimePaise: number;
}

export interface WorkerAttendanceMonthDetail {
  month: string;
  label: string;
  presentDays: number;
  halfDays: number;
  absentDays: number;
  unmarkedDays: number;
  earnedPaise: number;
  overtimePaise: number;
  records: WorkerAttendanceDayDetail[];
}

export interface WorkerPayrollDetailResponse {
  id: string;
  name: string;
  role: string;
  phone: string;
  wageType: "DAILY" | "MONTHLY";
  currentDailyRatePaise: number;
  notes: string;
  isActive: boolean;
  lifetimeEarnedPaise: number;
  totalCashPaidPaise: number;
  totalAdvancesGivenPaise: number;
  totalAdvanceAppliedPaise: number;
  outstandingWagesPaise: number;
  availableAdvancePaise: number;
  statusLabel: string;
  wageHistory: LabourWageHistoryRecord[];
  recentAttendanceMonths: WorkerAttendanceMonthDetail[];
  monthlySummaries: LabourMonthlySummaryRecord[];
  payments: LabourPaymentRecord[];
  advances: LabourAdvanceEntryRecord[];
}

export interface DateAttendanceRecord {
  labourId: string;
  name: string;
  role: string;
  wageType: "DAILY" | "MONTHLY";
  effectiveDailyRatePaise: number;
  status: AttendanceStatus;
  overtimePaise: number;
}

export interface DateRangeFilter {
  startDate?: string;
  endDate?: string;
}

export interface DashboardStatsResponse {
  totalSalesSentPaise: number;
  totalProductsReceivedPaise: number;
  paymentsReceivedPaise: number;
  paymentsGivenPaise: number;
  totalReceivablesPaise: number;
  totalPayablesPaise: number;
  businessExpensesPaise: number;
  payrollExpensesPaise: number;
  netCashMovementPaise: number;
  recentTransactions: TransactionRecord[];
}

export interface TrendPoint {
  date: string;
  salesPaise: number;
  expensesPaise: number;
  netProfitPaise: number;
}

export type SalesTrendGranularity = "daily" | "weekly" | "monthly" | "yearly";

export interface SalesTrendBucket {
  key: string;
  label: string;
  rangeLabel: string;
  grossSalesPaise: number;
  salesReturnsPaise: number;
  netSalesPaise: number;
  salesCount: number;
  returnsCount: number;
}

export interface SalesTrendsResponse {
  granularity: SalesTrendGranularity;
  periodLabel: string;
  startDate: string;
  endDate: string;
  financialYearStartMonth: number;
  totalNetSalesPaise: number;
  totalGrossSalesPaise: number;
  totalReturnsPaise: number;
  totalSalesCount: number;
  totalReturnsCount: number;
  queryDurationUs: number;
  buckets: SalesTrendBucket[];
}

export interface ProductStatPoint {
  name: string;
  totalRevenuePaise: number;
  totalSoldMilli: number;
}

export interface MethodBreakdownPoint {
  method: string;
  totalPaise: number;
}

export interface CustomerBalancePoint {
  id: string;
  name: string;
  businessName: string;
  phone: string;
  productSentPaise: number;
  productReceivedPaise: number;
  paymentReceivedPaise: number;
  paymentGivenPaise: number;
  currentBalancePaise: number;
}

export interface ProfitAndLossReport {
  grossSalesPaise?: number;
  salesReturnsPaise?: number;
  salesRevenuePaise: number;
  freightRecoveredPaise: number;
  adjustmentsIncomePaise: number;
  netRevenuePaise: number;
  recordedDirectCostPaise: number;
  grossProfitPaise: number;
  grossMarginPct: number;
  hasCompleteCostData: boolean;
  costedLinesCount: number;
  uncostedLinesCount: number;
  operatingExpensesPaise: number;
  payrollExpensesPaise: number;
  netProfitPaise: number;
  profitMarginPct: number;
  expenseBreakdown: [string, number][];
}

export interface CashFlowReport {
  customerPaymentsReceivedPaise: number;
  saleInlinePaymentsReceivedPaise: number;
  totalCashInPaise: number;
  customerPaymentsGivenPaise: number;
  receivedGoodsInlinePaidPaise: number;
  expensePaymentsPaise: number;
  payrollPaymentsPaise: number;
  payrollAdvancesPaise: number;
  totalCashOutPaise: number;
  netCashFlowPaise: number;
  methodsBreakdown: MethodBreakdownPoint[];
}

export interface AnalysisResponse {
  startDate?: string | null;
  endDate?: string | null;
  profitAndLoss: ProfitAndLossReport;
  cashFlow: CashFlowReport;
  totalReceivablesPaise: number;
  totalPayablesPaise: number;
  netOutstandingPaise: number;
  customerBalances: CustomerBalancePoint[];
  productsReceivedTotalPaise: number;
  trendData: TrendPoint[];
  topProducts: ProductStatPoint[];
  expenseSummary: ExpenseListResponse;
  payrollSummary: LabourPageSummary;
}

export interface TrialBalanceRow {
  accountId: string;
  code: string;
  name: string;
  accountType: string;
  debitPaise: number;
  creditPaise: number;
  netDebitPaise: number;
  netCreditPaise: number;
}

export interface TrialBalanceResponse {
  rows: TrialBalanceRow[];
  totalDebitPaise: number;
  totalCreditPaise: number;
  isBalanced: boolean;
}

export interface AttachmentInfo {
  id: string;
  sha256: string;
  originalFilename: string;
  mimeType: string;
  sizeBytes: number;
  hasThumbnail: boolean;
  status: string;
  fileExists: boolean;
  createdAt: string;
}

export interface AttachmentPreviewResponse {
  info: AttachmentInfo;
  dataUrl: string;
  isThumbnail: boolean;
}

export interface InvoiceProductLine {
  productId?: string | null;
  desc: string;
  unit: string;
  hsn: string;
  qtyMilli: number;
  ratePaise: number;
  discountPaise?: number;
  lineNetPaise?: number;
}

export interface GenerateInvoiceInput {
  invoiceNumber: string;
  invoiceDate: string;
  isGstInvoice: boolean;
  customerId?: string | null;
  customerName: string;
  customerBusinessName: string;
  customerAddr1: string;
  customerAddr2: string;
  customerGst: string;
  bdesc: string;
  cgstBps: number;
  sgstBps: number;
  igstBps: number;
  discountPaise?: number;
  transportationCostPaise?: number;
  paidAmountPaise?: number;
  paymentMethod?: PaymentMethod;
  notes?: string;
  terms?: string;
  bankName: string;
  bankBranch: string;
  bankAccount: string;
  bankIfsc: string;
  products: InvoiceProductLine[];
}

export interface GenerateLinkedInvoiceInput {
  invoiceNumber?: string;
  saleTransactionId: string;
  isGstInvoice: boolean;
  cgstBps: number;
  sgstBps: number;
  igstBps: number;
  notes?: string;
  terms?: string;
}

export interface InvoiceRecord {
  id: string;
  invoiceNumber: string;
  invoiceDate: string;
  isGstInvoice: boolean;
  customerId?: string | null;
  customerName: string;
  linkedSaleTxId?: string | null;
  subtotalPaise: number;
  discountPaise: number;
  transportationCostPaise: number;
  cgstPaise: number;
  sgstPaise: number;
  igstPaise: number;
  grandTotalPaise: number;
  paidAmountPaise: number;
  paymentMethod?: PaymentMethod | null;
  createdAt: string;
}

export interface CustomerHistoryExportFilter {
  customerId: string;
  startDate?: string;
  endDate?: string;
  productId?: string;
  productName?: string;
  transactionType?: string;
  paymentMethod?: string;
  onlyPayments?: boolean;
}

export interface AnalysisExportInput {
  section: "overview" | "pnl" | "cashflow" | "balances" | "expenses" | "payroll" | "sales";
  startDate?: string;
  endDate?: string;
}

export interface ExportResult {
  filename: string;
  mimeType: string;
  sizeBytes: number;
  dataB64: string;
  nativeDownload?: SaveDownloadResult;
}

export interface DownloadEntry {
  id: string;
  filename: string;
  filePath: string;
  mimeType: string;
  sizeBytes: number;
  downloadedAt: string;
  exists: boolean;
}

export interface SaveDownloadResult {
  entry: DownloadEntry;
  entries: DownloadEntry[];
}

export interface BackupEntry {
  backupId: string;
  path: string;
  createdAt: string;
  dbSizeBytes: number;
  attachmentCount: number;
  manifestValid: boolean;
}

export interface PreRestoreEntry {
  snapshotId: string;
  path: string;
  createdAt: string;
  dbSizeBytes: number;
  hasObjects: boolean;
  valid: boolean;
}

export type CloudProviderKind = "google_drive" | "cloudflare_r2";

export interface CloudRemoteBackup {
  provider: CloudProviderKind | string;
  remoteId: string;
  remoteName: string;
  businessId: string;
  businessName: string;
  backupId: string;
  createdAt: string;
  ciphertextSizeBytes: number;
  plaintextSizeBytes: number;
  ciphertextSha256: string;
  manifestSha256: string;
  datasetFingerprint: string;
  verified: boolean;
  attachmentsIncluded?: boolean;
}

export interface CloudProviderStatusView {
  provider: CloudProviderKind | string;
  enabled: boolean;
  connected: boolean;
  accountLabel: string;
  status: string;
  lastSyncAt?: string | null;
  lastSuccessAt?: string | null;
  nextScheduledAt?: string | null;
  activeBackupCount: number;
  retentionLimit: number;
  totalBytesUsed: number;
  quotaTotalBytes?: number | null;
  quotaUsedBytes?: number | null;
  estimatedRotationPeakBytes: number;
  quotaWarning?: string | null;
  pendingUpload: boolean;
  pendingReason: string;
  lastError?: string | null;
  consecutiveFailures: number;
  backups: CloudRemoteBackup[];
}

export interface CloudBackupOverview {
  autoCloudEnabled: boolean;
  includeAttachments: boolean;
  intervalHours: number;
  scheduleCadenceLabel: string;
  recoveryKeyConfigured: boolean;
  currentDataFingerprint: string;
  dataChangedSinceLastCloud: boolean;
  outdatedWarning?: string | null;
  googleClientId: string;
  googleEndpointOverride: string;
  r2AccountId: string;
  r2BucketName: string;
  r2EndpointOverride: string;
  latestCloudArchiveSizeBytes?: number | null;
  latestCloudArchiveAttachmentsIncluded?: boolean | null;
  lastSuccessfulBackupAt?: string | null;
  googleDrive: CloudProviderStatusView;
  cloudflareR2: CloudProviderStatusView;
}

export interface CloudStorageUsageView {
  databaseBytes: number;
  attachmentsBytes: number;
  thumbnailsBytes: number;
  totalWithAttachmentsBytes: number;
  totalWithoutAttachmentsBytes: number;
  latestCompressedBackupBytes?: number | null;
  latestBackupAttachmentsIncluded?: boolean | null;
  googleDriveUsageBytes: number;
  googleDriveBackupCount: number;
  googleDriveConnected: boolean;
  cloudflareR2UsageBytes: number;
  cloudflareR2BackupCount: number;
  cloudflareR2Connected: boolean;
  lastSuccessfulBackupAt?: string | null;
  refreshedFromRemote: boolean;
  measuredAt: string;
}

export interface UpdateCloudSettingsInput {
  autoCloudEnabled?: boolean;
  includeAttachments?: boolean;
  intervalHours?: number;
  googleClientId?: string;
  googleClientSecret?: string;
  googleEndpointOverride?: string;
}

export interface SaveR2ConfigInput {
  accountId: string;
  bucketName: string;
  accessKeyId: string;
  secretAccessKey: string;
  endpointOverride?: string;
  enabled?: boolean;
}

export interface ProviderSyncOutcome {
  provider: string;
  success: boolean;
  rotatedDeletedCount: number;
  activeCount: number;
  totalBytesUsed: number;
  error?: string | null;
}

export interface CloudSyncRunResult {
  skippedUnchanged: boolean;
  backupId?: string | null;
  googleResult?: ProviderSyncOutcome | null;
  r2Result?: ProviderSyncOutcome | null;
}

export interface DiagnosticsResponse {
  dataDir: string;
  backupsDir: string;
  dbPath: string;
  dbSizeBytes: number;
  walSizeBytes: number;
  attachmentCount: number;
  attachmentBytes: number;
  missingAttachments: string[];
  quarantinedFiles: number;
  dbIntegrityOk: boolean;
  foreignKeyOk: boolean;
  customerBalanceMismatches: number;
  schemaVersion: number;
  appVersion: string;
  sourceBaseline: string;
}

export interface CloudProviderCachedStatus {
  provider: string;
  status: string;
  lastBackupAt?: string | null;
  lastError?: string | null;
  isCached: boolean;
}

export interface SystemHealthSummary {
  dataDir: string;
  backupsDir: string;
  dbPath: string;
  dbSizeBytes: number;
  walSizeBytes: number;
  attachmentCount: number;
  attachmentBytes: number;
  quarantinedFiles: number;
  localBackupCount: number;
  localBackupBytes: number;
  availableDiskBytes?: number | null;
  customerCount: number;
  transactionCount: number;
  invoiceCount: number;
  expenseCount: number;
  schemaVersion: number;
  appVersion: string;
  cloudProviders: CloudProviderCachedStatus[];
  lastIntegrityCheckAt?: string | null;
  lastIntegrityOk?: boolean | null;
  lastIntegrityMismatches?: number | null;
  collectedMs: number;
}

export interface SystemIntegrityReport {
  checkedAt: string;
  dbIntegrityOk: boolean;
  foreignKeyOk: boolean;
  customerBalanceMismatches: number;
  missingAttachments: string[];
  quarantinedFiles: number;
  healthy: boolean;
  elapsedMs: number;
}

export interface ShortcutBinding {
  actionId: string;
  label: string;
  category: string;
  keys: string;
  defaultKeys: string;
}

// ─── Typed IPC API ──────────────────────────────────────────────────────────

export const ipc = {
  // Auth
  healthCheck: () => invoke<string>("cmd_health_check"),
  login: (username: string, password: string) =>
    invoke<AuthSessionInfo>("cmd_login", { username, password }),
  logout: (token: string) => {
    clearPendingIpcRequests();
    return invoke<void>("cmd_logout", { token });
  },
  authStatus: (token?: string) =>
    invoke<AuthStatusResponse>("cmd_auth_status", { token: token ?? getAuthToken() }),
  changePassword: (currentPassword: string, newPassword: string) =>
    authedInvoke<void>("cmd_change_password", { currentPassword, newPassword }),

  // Business Profile & Product Catalog
  setDailySkill: (enable: boolean) => authedInvoke<string[]>("cmd_daily_skill", { enable }),
  getBusinessProfile: () => authedReadInvoke<BusinessProfile>("cmd_get_business_profile"),
  updateBusinessProfile: (input: UpdateBusinessProfileInput) =>
    authedInvoke<BusinessProfile>("cmd_update_business_profile", { input }),
  listProductCatalog: (search?: string, includeInactive = false) =>
    authedReadInvoke<ProductCatalogItem[]>("cmd_list_product_catalog", { search, includeInactive }),
  upsertProductCatalog: (input: UpsertProductCatalogInput) =>
    authedInvoke<ProductCatalogItem>("cmd_upsert_product_catalog", { input }),

  // Customers
  listCustomers: (filter: CustomerListFilter = {}, replacePrevious = false) =>
    authedReadInvoke<PaginatedResponse<CustomerRecord>>("cmd_list_customers", { filter, replacePrevious }),
  createCustomer: ({ city, ...input }: CreateCustomerInput) =>
    authedInvoke<CustomerRecord>("cmd_create_customer", { input, city }),
  updateCustomer: ({ city, ...input }: UpdateCustomerInput) =>
    authedInvoke<CustomerRecord>("cmd_update_customer", { input, city }),
  getCustomerDetail: (customerId: string) =>
    authedReadInvoke<CustomerDetailResponse>("cmd_get_customer_detail", { customerId }),

  getCustomerWorkspace: (customerId: string) =>
    authedReadInvoke<{ detail: CustomerDetailResponse; ledger: PaginatedResponse<TransactionRecord> }>(
      "cmd_get_customer_workspace",
      { customerId },
    ),

  // Sales, Adjustments, Reversals & Payments
  postSale: (input: PostSaleInput) => authedInvoke<TransactionRecord>("cmd_post_sale", { input }),
  updateSale: (input: UpdateSaleInput) => authedInvoke<TransactionRecord>("cmd_update_sale", { input }),
  createAdjustment: (input: CreateAdjustmentInput) =>
    authedInvoke<TransactionRecord>("cmd_create_adjustment", { input }),
  reverseTransaction: (input: ReverseTransactionInput) =>
    authedInvoke<EngineResult>("cmd_reverse_transaction", { input }),
  createPayment: (input: CreatePaymentInput) =>
    authedInvoke<TransactionRecord>("cmd_create_payment", { input }),
  updatePayment: (input: UpdatePaymentInput) =>
    authedInvoke<TransactionRecord>("cmd_update_payment", { input }),
  getEntryActivity: (filter: EntryActivityFilter = {}) =>
    authedReadInvoke<EntryActivityResponse>("cmd_get_entry_activity", { filter }),
  listTransactions: (filter: TransactionFilter = {}, replacePrevious = false) =>
    authedReadInvoke<PaginatedResponse<TransactionRecord>>("cmd_list_transactions", { filter, replacePrevious }),
  listSalesRegister: (filter: TransactionFilter = {}, replacePrevious = false) =>
    authedReadInvoke<SalesRegisterResponse>("cmd_list_sales_register", { filter, replacePrevious }),
  listPayments: (filter: TransactionFilter = {}, replacePrevious = false) =>
    authedReadInvoke<PaymentsPageResponse>("cmd_list_payments", { filter, replacePrevious }),
  attachReceipt: (txId: string, attachmentId: string) =>
    authedInvoke<TransactionRecord>("cmd_attach_receipt", { txId, attachmentId }),

  // Expenses
  listExpenseCategories: () =>
    authedReadInvoke<ExpenseCategoryRecord[]>("cmd_list_expense_categories"),
  createExpenseCategory: (name: string) =>
    authedInvoke<ExpenseCategoryRecord>("cmd_create_expense_category", { input: { name } }),
  createExpense: (input: CreateExpenseInput) =>
    authedInvoke<ExpenseRecord>("cmd_create_expense", { input }),
  markExpensePaid: (expenseId: string, paymentMethod?: PaymentMethod, paidDate?: string) =>
    authedInvoke<ExpenseRecord>("cmd_mark_expense_paid", { expenseId, paymentMethod, paidDate }),
  listExpenses: (filter: ExpenseFilter = {}) =>
    authedReadInvoke<ExpenseListResponse>("cmd_list_expenses", { filter }),
  reverseExpense: (expenseId: string, reason?: string) =>
    authedInvoke<void>("cmd_reverse_expense", { expenseId, reason }),

  // Payroll
  getLabourList: (params: {
    search?: string;
    date?: string;
    month?: string;
    page?: number;
    limit?: number;
  } = {}) => authedInvoke<LabourListResponse>("cmd_get_labour_list", params),
  getLabourSummary: (labourId: string) =>
    authedInvoke<LabourThreeMonthSummaryResponse>("cmd_get_labour_summary", { labourId }),
  markAttendance: (input: {
    date: string;
    records: { labourId: string; status: string; overtimePaise?: number }[];
  }) => authedInvoke<number>("cmd_mark_attendance", { input }),
  createLabourStaff: (input: {
    name: string;
    role?: string;
    phone?: string;
    wageType?: "DAILY" | "MONTHLY";
    salaryPaise: number;
    notes?: string;
  }) => authedInvoke<string>("cmd_create_labour_staff", { input }),
  updateLabourStaff: (input: {
    id: string;
    name?: string;
    role?: string;
    phone?: string;
    wageType?: "DAILY" | "MONTHLY";
    salaryPaise?: number;
    notes?: string;
  }) => authedInvoke<void>("cmd_update_labour_staff", { input }),
  archiveLabourStaff: (labourId: string) =>
    authedInvoke<void>("cmd_archive_labour_staff", { labourId }),
  payLabour: (input: {
    labourId: string;
    month?: string;
    amountPaise: number;
    overtimePaise?: number;
    bonusPaise?: number;
    deductionPaise?: number;
    advanceDeductedPaise?: number;
    paymentMethod?: PaymentMethod;
    paymentDate?: string;
    notes?: string;
    idempotencyKey?: string;
  }) => authedInvoke<LabourPaymentRecord>("cmd_pay_labour", { input }),
  listLabourPayments: (labourId?: string, month?: string) =>
    authedInvoke<LabourPaymentRecord[]>("cmd_list_labour_payments", { labourId, month }),
  addLabourAdvanceEntry: (input: {
    labourId: string;
    amountPaise: number;
    entryDate?: string;
    paymentMethod?: PaymentMethod;
    notes?: string;
    idempotencyKey?: string;
  }) => authedInvoke<LabourAdvanceEntryRecord>("cmd_add_labour_advance_entry", { input }),
  listLabourAdvanceEntries: (labourId?: string) =>
    authedInvoke<LabourAdvanceEntryRecord[]>("cmd_list_labour_advance_entries", { labourId }),
  getPayrollRegister: (params: { month?: string; search?: string } = {}) =>
    authedInvoke<PayrollRegisterResponse>("cmd_get_payroll_register", params),
  getAttendanceForDate: (date: string) =>
    authedInvoke<DateAttendanceRecord[]>("cmd_get_attendance_for_date", { date }),
  setWorkerWageRate: (input: {
    labourId: string;
    dailyRatePaise: number;
    wageType?: "DAILY" | "MONTHLY";
    effectiveFrom?: string;
    notes?: string;
  }) => authedInvoke<void>("cmd_set_worker_wage_rate", { input }),
  getWorkerPayrollDetail: (labourId: string) =>
    authedInvoke<WorkerPayrollDetailResponse>("cmd_get_worker_payroll_detail", { labourId }),
  reverseLabourPayment: (paymentId: string, reason?: string) =>
    authedInvoke<void>("cmd_reverse_labour_payment", { paymentId, reason }),
  reverseLabourAdvance: (advanceId: string, reason?: string) =>
    authedInvoke<void>("cmd_reverse_labour_advance", { advanceId, reason }),

  // Dashboard & Analysis
  getDashboardStats: (filter: DateRangeFilter = {}) =>
    authedReadInvoke<DashboardStatsResponse>("cmd_get_dashboard_stats", { filter }),
  getAnalysisSection: (filter: DateRangeFilter, section: string) =>
    authedReadInvoke<AnalysisResponse>("cmd_analysis_section", { filter, section }),
  getAnalysis: (filter: DateRangeFilter = {}) =>
    authedReadInvoke<AnalysisResponse>("cmd_get_analysis", { filter }),
  getAnalysisOverview: (filter: DateRangeFilter = {}) =>
    authedReadInvoke<Pick<AnalysisResponse, "profitAndLoss" | "totalReceivablesPaise" | "totalPayablesPaise"> & { netCashFlowPaise: number }>(
      "cmd_get_analysis_overview", { filter },
    ),
  getSalesTrends: (granularity: SalesTrendGranularity) =>
    authedReadInvoke<SalesTrendsResponse>("cmd_get_sales_trends", { granularity }),
  getTrialBalance: (asOfDate?: string) =>
    authedReadInvoke<TrialBalanceResponse>("cmd_get_trial_balance", { asOfDate }),

  // Attachments
  storeAttachmentBase64: (filename: string, base64Data: string, keepOriginal = false) =>
    authedInvoke<AttachmentInfo>("cmd_store_attachment_base64", { filename, base64Data, keepOriginal }),
  getAttachmentPreview: (attachmentId: string, preferThumbnail = false) =>
    authedReadInvoke<AttachmentPreviewResponse>("cmd_get_attachment_preview", {
      attachmentId,
      preferThumbnail,
    }),
  resolveAttachmentPath: (attachmentId: string) =>
    authedReadInvoke<string>("cmd_resolve_attachment_path", { attachmentId }),

  // Backups, Diagnostics & Shortcuts
  createBackup: (customDir?: string, label?: string) =>
    authedInvoke<BackupEntry>("cmd_create_backup", { customDir, label }),
  listBackups: (customDir?: string) =>
    authedReadInvoke<BackupEntry[]>("cmd_list_backups", { customDir }),
  listPreRestores: () => authedReadInvoke<PreRestoreEntry[]>("cmd_list_pre_restores"),
  restoreBackup: async (
    backupPath: string,
    options?: { password?: string; confirmText?: string; allowPreCleanupRestore?: boolean },
  ) => {
    clearPendingIpcRequests();
    return invoke<string>("cmd_validate_and_restore_backup", {
      token: getAuthToken() || null,
      backupPath,
      password: options?.password ?? null,
      confirmText: options?.confirmText ?? null,
      allowPreCleanupRestore: options?.allowPreCleanupRestore ?? null,
    });
  },

  // Customer & Worker Ledger Cleanup + Automatic Maintenance
  getCustomerDataStatus: (customerId: string) =>
    authedInvoke<CustomerDataStatus>("cmd_get_customer_data_status", { customerId }),
  toggleCustomerLegalHold: (customerId: string, legalHold: boolean, reason?: string) =>
    authedInvoke<void>("cmd_toggle_customer_legal_hold", {
      customerId,
      legalHold,
      reason,
    }),
  previewDataCleanup: (request: CleanupPreviewRequest) =>
    authedInvoke<CleanupPreviewResult>("cmd_preview_data_cleanup", { request }),
  executeDataCleanup: (request: CleanupExecuteRequest, onProgress?: (stage: string) => void) =>
    authedInvoke<CleanupExecuteResult>("cmd_execute_data_cleanup", {
      request,
      ...(onProgress ? { progress: new Channel(onProgress) } : {}),
    }),
  getMaintenanceStatus: () =>
    authedInvoke<MaintenanceStatusView>("cmd_get_maintenance_status"),
  retryMaintenance: () =>
    authedInvoke<MaintenanceStatusView>("cmd_retry_maintenance"),
  getWorkerDataStatus: (labourId: string) =>
    authedInvoke<WorkerDataStatus>("cmd_get_worker_data_status", { labourId }),
  toggleWorkerLegalHold: (labourId: string, legalHold: boolean, reason?: string) =>
    authedInvoke<void>("cmd_toggle_worker_legal_hold", {
      labourId,
      legalHold,
      reason,
    }),
  checkAttachmentDuplicates: (dataB64: string) =>
    authedInvoke<AttachmentDuplicateHit[]>("cmd_check_attachment_duplicates", { dataB64 }),
  checkDuplicatePayment: (params: {
    customerId: string;
    amountPaise: number;
    txDate: string;
    referenceNo?: string;
    attachmentId?: string;
    excludeTxId?: string;
  }) => authedInvoke<DuplicatePaymentCheckResult>("cmd_check_duplicate_payment", params),

  // Dual Cloud Backup & Disaster Recovery
  getCloudOverview: () => authedInvoke<CloudBackupOverview>("cmd_get_cloud_overview"),
  getCloudStorageUsage: (refreshRemote = false) =>
    authedInvoke<CloudStorageUsageView>("cmd_get_cloud_storage_usage", { refreshRemote }),
  updateCloudSettings: (input: UpdateCloudSettingsInput) =>
    authedInvoke<CloudBackupOverview>("cmd_update_cloud_settings", { input }),
  setCloudRecoveryPassword: (password: string) =>
    authedInvoke<CloudBackupOverview>("cmd_set_cloud_recovery_password", { password }),
  verifyCloudRecoveryPassword: (password: string) =>
    authedInvoke<boolean>("cmd_verify_cloud_recovery_password", { password }),
  connectGoogleDrive: (clientId: string, clientSecret?: string, endpointOverride?: string) =>
    authedInvoke<CloudBackupOverview>("cmd_connect_google_drive", {
      clientId,
      clientSecret,
      endpointOverride,
    }),
  disconnectGoogleDrive: () => authedInvoke<CloudBackupOverview>("cmd_disconnect_google_drive"),
  saveAndTestR2: (input: SaveR2ConfigInput) =>
    authedInvoke<CloudBackupOverview>("cmd_save_and_test_r2", { input }),
  disconnectR2: () => authedInvoke<CloudBackupOverview>("cmd_disconnect_r2"),
  runCloudBackupNow: (providers?: CloudProviderKind[]) =>
    authedInvoke<CloudSyncRunResult>("cmd_run_cloud_backup_now", { providers }),
  discoverCloudBackups: (
    provider: CloudProviderKind,
    r2Override?: SaveR2ConfigInput,
    allBusinesses = false,
  ) =>
    authedInvoke<CloudRemoteBackup[]>("cmd_discover_cloud_backups", {
      provider,
      r2Override,
      allBusinesses,
    }),
  restoreFromCloud: (
    provider: CloudProviderKind,
    backup: CloudRemoteBackup,
    recoveryPassword: string,
    pin: string,
    confirmText: string,
    r2Override?: SaveR2ConfigInput,
  ) =>
    authedInvoke<string>("cmd_restore_from_cloud", {
      provider,
      backup,
      recoveryPassword,
      pin,
      confirmText,
      r2Override,
    }),
  loginConnectGoogleDrive: (clientId: string, clientSecret?: string, endpointOverride?: string) =>
    invoke<{ email: string }>("cmd_login_connect_google_drive", {
      clientId,
      clientSecret,
      endpointOverride,
    }),
  loginDiscoverCloudBackups: (
    provider: CloudProviderKind,
    options?: {
      googleClientId?: string;
      googleEndpointOverride?: string;
      r2Config?: SaveR2ConfigInput;
    },
  ) =>
    invoke<CloudRemoteBackup[]>("cmd_login_discover_cloud_backups", {
      provider,
      googleClientId: options?.googleClientId,
      googleEndpointOverride: options?.googleEndpointOverride,
      r2Config: options?.r2Config,
    }),
  loginRestoreFromCloud: (
    provider: CloudProviderKind,
    backup: CloudRemoteBackup,
    recoveryPassword: string,
    confirmText: string,
    options?: {
      googleClientId?: string;
      googleEndpointOverride?: string;
      r2Config?: SaveR2ConfigInput;
    },
  ) =>
    invoke<string>("cmd_login_restore_from_cloud", {
      provider,
      backup,
      recoveryPassword,
      confirmText,
      googleClientId: options?.googleClientId,
      googleEndpointOverride: options?.googleEndpointOverride,
      r2Config: options?.r2Config,
    }),
  getDiagnostics: () => authedReadInvoke<DiagnosticsResponse>("cmd_get_diagnostics"),
  getSystemHealthSummary: () =>
    authedReadInvoke<SystemHealthSummary>("cmd_get_system_health_summary"),
  runSystemIntegrityCheck: () =>
    authedInvoke<SystemIntegrityReport>("cmd_run_system_integrity_check"),
  getShortcuts: () => authedReadInvoke<ShortcutBinding[]>("cmd_get_shortcuts"),
  saveShortcuts: (updates: { actionId: string; keys: string }[]) =>
    authedInvoke<ShortcutBinding[]>("cmd_save_shortcuts", { updates }),
  resetShortcuts: () => authedInvoke<ShortcutBinding[]>("cmd_reset_shortcuts"),
  getDbInstanceInfo: () =>
    authedReadInvoke<{ dbInstanceId: string; appVersion: string; appName: string }>(
      "cmd_get_db_instance_info"
    ),

  // Invoices & Exports
  getNextInvoiceNumber: () => authedInvoke<string>("cmd_get_next_invoice_number"),
  generateInvoicePdf: (input: GenerateInvoiceInput) =>
    authedInvoke<[ExportResult, InvoiceRecord]>("cmd_generate_invoice_pdf", { input }),
  invoiceSale: (saleId: string) =>
    authedReadInvoke<TransactionRecord>("cmd_invoice_sale", { saleId }),
  generateLinkedInvoicePdf: (input: GenerateLinkedInvoiceInput, expectedRevision: number, expectedTotal: number) =>
    authedInvoke<[ExportResult, InvoiceRecord]>("cmd_generate_linked_invoice_pdf", { input, expectedRevision, expectedTotal }),
  listInvoices: (limit = 50) => authedReadInvoke<InvoiceRecord[]>("cmd_list_invoices", { limit }),
  listInvoicesPaginated: (page = 1, limit = 50) =>
    authedReadInvoke<PaginatedResponse<InvoiceRecord>>("cmd_list_invoices_paginated", {
      page,
      limit,
    }),
  getInvoicePdf: (invoiceId: string) =>
    authedInvoke<ExportResult>("cmd_get_invoice_pdf", { invoiceId }),
  exportFullJson: () => authedInvoke<ExportResult>("cmd_export_full_json"),
  exportCustomersXlsx: (filter: CustomerListFilter = {}) =>
    authedInvoke<ExportResult>("cmd_export_customers_xlsx", { filter }),
  exportCustomersPdf: (filter: CustomerListFilter = {}) =>
    authedInvoke<ExportResult>("cmd_export_customers_pdf", { filter }),
  exportTransactionsXlsx: (filter: TransactionFilter = {}) =>
    authedInvoke<ExportResult>("cmd_export_transactions_xlsx", { filter }),
  exportTransactionsPdf: (filter: TransactionFilter = {}) =>
    authedInvoke<ExportResult>("cmd_export_transactions_pdf", { filter }),
  exportCustomerHistoryDownload: async (filter: CustomerHistoryExportFilter, kind: "pdf" | "xlsx"): Promise<ExportResult> => {
    if (!isTauriDesktopRuntime()) {
      return authedInvoke<ExportResult>(`cmd_export_customer_history_${kind}`, { filter });
    }
    const nativeDownload = await authedInvoke<SaveDownloadResult>("cmd_export_customer_history_download", { filter, kind });
    const { filename, mimeType, sizeBytes } = nativeDownload.entry;
    return { filename, mimeType, sizeBytes, dataB64: "", nativeDownload };
  },
  exportCustomerHistoryXlsx: (filter: CustomerHistoryExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_customer_history_xlsx", { filter }),
  exportCustomerHistoryPdf: (filter: CustomerHistoryExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_customer_history_pdf", { filter }),
  exportSalesRegisterXlsx: (filter: TransactionFilter = {}) =>
    authedInvoke<ExportResult>("cmd_export_sales_register_xlsx", { filter }),
  exportSalesRegisterPdf: (filter: TransactionFilter = {}) =>
    authedInvoke<ExportResult>("cmd_export_sales_register_pdf", { filter }),
  exportPaymentsRegisterXlsx: (filter: TransactionFilter = {}) =>
    authedInvoke<ExportResult>("cmd_export_payments_register_xlsx", { filter }),
  exportPaymentsRegisterPdf: (filter: TransactionFilter = {}) =>
    authedInvoke<ExportResult>("cmd_export_payments_register_pdf", { filter }),
  exportExpensesRegisterXlsx: (filter: ExpenseFilter = {}) =>
    authedInvoke<ExportResult>("cmd_export_expenses_register_xlsx", { filter }),
  exportExpensesRegisterPdf: (filter: ExpenseFilter = {}) =>
    authedInvoke<ExportResult>("cmd_export_expenses_register_pdf", { filter }),
  exportPayrollRegisterXlsx: (month?: string) =>
    authedInvoke<ExportResult>("cmd_export_payroll_register_xlsx", { month }),
  exportPayrollRegisterPdf: (month?: string) =>
    authedInvoke<ExportResult>("cmd_export_payroll_register_pdf", { month }),
  exportWorkerStatementXlsx: (labourId: string) =>
    authedInvoke<ExportResult>("cmd_export_worker_statement_xlsx", { labourId }),
  exportWorkerStatementPdf: (labourId: string) =>
    authedInvoke<ExportResult>("cmd_export_worker_statement_pdf", { labourId }),
  exportAnalysisXlsx: (input: AnalysisExportInput) =>
    authedInvoke<ExportResult>("cmd_export_analysis_xlsx", { input }),
  exportAnalysisPdf: (input: AnalysisExportInput) =>
    authedInvoke<ExportResult>("cmd_export_analysis_pdf", { input }),

  // Downloads Manager
  saveAndRegisterDownload: (input: { filename: string; mimeType: string; dataB64: string }) =>
    authedInvoke<SaveDownloadResult>("cmd_save_and_register_download", input),
  listRecentDownloads: () =>
    authedReadInvoke<DownloadEntry[]>("cmd_list_recent_downloads"),
  clearDownloadHistory: () =>
    authedInvoke<void>("cmd_clear_download_history"),
  openDownloadedFile: (id: string) =>
    authedInvoke<void>("cmd_open_downloaded_file", { id }),
  showDownloadedFileInFolder: (id: string) =>
    authedInvoke<void>("cmd_show_downloaded_file_in_folder", { id }),
  openDownloadsFolder: () =>
    authedInvoke<void>("cmd_open_downloads_folder"),
  copyDownloadedFileToClipboard: (id: string) =>
    authedInvoke<void>("cmd_copy_downloaded_file_to_clipboard", { id }),
};

// ─── Precision Formatting & Parsing Helpers ────────────────────────────────

export function formatRupees(paise: number, showZeroDecimals = true): string {
  const safe = Number.isFinite(paise) ? Math.round(paise) : 0;
  const abs = Math.abs(safe);
  const sign = safe < 0 ? "-" : "";
  const rupees = Math.floor(abs / 100);
  const p = abs % 100;
  const rupeesStr = rupees.toLocaleString("en-IN");
  if (!showZeroDecimals && p === 0) return `${sign}₹${rupeesStr}`;
  return `${sign}₹${rupeesStr}.${String(p).padStart(2, "0")}`;
}

function parseScaledDecimal(val: string | number, decimals: number): number {
  const raw =
    typeof val === "number"
      ? Number.isFinite(val)
        ? val.toFixed(decimals + 2)
        : ""
      : String(val).trim();
  if (!raw || raw.startsWith("-")) return 0;
  const cleaned = raw.replace(/,/g, "");
  if (!/^\d*(?:\.\d*)?$/.test(cleaned) || cleaned === ".") return 0;
  const [intPartRaw, fracRaw = ""] = cleaned.split(".");
  const intPart = intPartRaw ? parseInt(intPartRaw, 10) : 0;
  const padded = fracRaw.padEnd(decimals + 1, "0");
  const fracDigits = padded.slice(0, decimals);
  const roundUp = padded[decimals] >= "5" ? 1 : 0;
  const scale = 10 ** decimals;
  const fracVal = fracDigits ? parseInt(fracDigits, 10) : 0;
  const total = intPart * scale + fracVal + roundUp;
  return Number.isSafeInteger(total) && total >= 0 ? total : 0;
}

export function rupeesToPaise(val: string | number): number {
  return parseScaledDecimal(val, 2);
}

export function signedRupeesToPaise(val: string | number): number {
  const str = String(val).trim();
  if (!str) return 0;
  const neg = str.startsWith("-");
  const mag = rupeesToPaise(neg ? str.slice(1) : str);
  return neg ? -mag : mag;
}

export function paiseToRupeesInput(paise: number): string {
  return (paise / 100).toFixed(2).replace(/\.00$/, "");
}

export function parseQtyMilli(val: string | number): number {
  return parseScaledDecimal(val, 3);
}

export function formatMilli(milli: number): string {
  const val = milli / 1000;
  if (Number.isInteger(val)) return String(val);
  return val.toFixed(3).replace(/\.?0+$/, "");
}

function roundPaiseProduct(value: number, multiplier: number, divisor: number): number {
  const half = divisor / 2;
  const adjusted = value * multiplier + half;
  if (!Number.isSafeInteger(adjusted) && Number.isSafeInteger(value) && Number.isSafeInteger(multiplier)) {
    return Number((BigInt(value) * BigInt(multiplier) + BigInt(half)) / BigInt(divisor));
  }
  return Math.floor(adjusted / divisor);
}

export function calcLineAmountPaise(qtyMilli: number, pricePaise: number): number {
  if (qtyMilli <= 0 || pricePaise <= 0) return 0;
  return roundPaiseProduct(qtyMilli, pricePaise, 1000);
}

export function calcTaxPaise(subtotalPaise: number, rateBps: number): number {
  if (subtotalPaise <= 0 || rateBps <= 0) return 0;
  return roundPaiseProduct(subtotalPaise, rateBps, 10000);
}

export function numberToWordsIndian(paiseTotal: number): string {
  if (!Number.isFinite(paiseTotal) || paiseTotal <= 0) return "ZERO RUPEES ONLY";
  const rounded = Math.round(paiseTotal);
  const rupees = Math.floor(rounded / 100);
  const paise = rounded % 100;

  const ones = [
    "", "ONE", "TWO", "THREE", "FOUR", "FIVE", "SIX", "SEVEN", "EIGHT", "NINE", "TEN",
    "ELEVEN", "TWELVE", "THIRTEEN", "FOURTEEN", "FIFTEEN", "SIXTEEN", "SEVENTEEN",
    "EIGHTEEN", "NINETEEN",
  ];
  const tens = ["", "", "TWENTY", "THIRTY", "FORTY", "FIFTY", "SIXTY", "SEVENTY", "EIGHTY", "NINETY"];

  const convert = (num: number): string => {
    if (num === 0) return "";
    if (num < 20) return ones[num];
    if (num < 100) {
      const r = num % 10;
      return r > 0 ? `${tens[Math.floor(num / 10)]} ${ones[r]}` : tens[Math.floor(num / 10)];
    }
    if (num < 1000) {
      const r = num % 100;
      return r > 0
        ? `${ones[Math.floor(num / 100)]} HUNDRED AND ${convert(r)}`
        : `${ones[Math.floor(num / 100)]} HUNDRED`;
    }
    if (num < 100_000) {
      const r = num % 1000;
      return r > 0
        ? `${convert(Math.floor(num / 1000))} THOUSAND ${convert(r)}`
        : `${convert(Math.floor(num / 1000))} THOUSAND`;
    }
    if (num < 10_000_000) {
      const r = num % 100_000;
      return r > 0
        ? `${convert(Math.floor(num / 100_000))} LAKH ${convert(r)}`
        : `${convert(Math.floor(num / 100_000))} LAKH`;
    }
    const r = num % 10_000_000;
    return r > 0
      ? `${convert(Math.floor(num / 10_000_000))} CRORE ${convert(r)}`
      : `${convert(Math.floor(num / 10_000_000))} CRORE`;
  };

  let out = rupees > 0 ? `${convert(rupees)} RUPEES` : "ZERO RUPEES";
  if (paise > 0) out += ` AND ${convert(paise)} PAISE`;
  return `${out} ONLY`;
}

export function generateIdempotencyKey(): string {
  return `idemp_${Date.now()}_${Math.random().toString(36).slice(2, 10)}`;
}

export function isTauriDesktopRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

type ExportSaveHandler = (result: ExportResult) => Promise<DownloadEntry | null>;
let customExportSaveHandler: ExportSaveHandler | null = null;

export function registerExportSaveHandler(handler: ExportSaveHandler | null) {
  customExportSaveHandler = handler;
}

export function triggerBrowserBlobDownload(result: ExportResult) {
  const bytes = Uint8Array.from(atob(result.dataB64), (c) => c.charCodeAt(0));
  const blob = new Blob([bytes], { type: result.mimeType });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = result.filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export async function downloadExportResult(result: ExportResult): Promise<DownloadEntry | null> {
  if (customExportSaveHandler) {
    return customExportSaveHandler(result);
  }
  triggerBrowserBlobDownload(result);
  return null;
}

export async function fileToBase64(file: File): Promise<string> {
  const buffer = await file.arrayBuffer();
  const bytes = new Uint8Array(buffer);
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

export function todayIST(): string {
  return new Date().toLocaleDateString("sv-SE", { timeZone: "Asia/Kolkata" });
}

export function currentMonthIST(): string {
  return todayIST().slice(0, 7);
}

function isValidCalendarDate(year: number, month: number, day: number): boolean {
  if (year < 1900 || year > 2100 || month < 1 || month > 12 || day < 1 || day > 31) {
    return false;
  }
  const dt = new Date(Date.UTC(year, month - 1, day));
  return (
    dt.getUTCFullYear() === year &&
    dt.getUTCMonth() === month - 1 &&
    dt.getUTCDate() === day
  );
}

export function formatDateDDMMYYYY(value?: string | null): string {
  const raw = (value ?? "").trim();
  if (!raw) return "";
  const isoMatch = raw.match(/^(\d{4})-(\d{2})-(\d{2})(?:$|T|\s)/);
  if (isoMatch) {
    return `${isoMatch[3]}-${isoMatch[2]}-${isoMatch[1]}`;
  }
  const dmyMatch = raw.match(/^(\d{2})[-/](\d{2})[-/](\d{4})$/);
  if (dmyMatch) {
    return `${dmyMatch[1]}-${dmyMatch[2]}-${dmyMatch[3]}`;
  }
  return raw;
}

export function formatDateTimeDDMMYYYY(value?: string | null): string {
  const raw = (value ?? "").trim();
  if (!raw) return "";
  const datePart = formatDateDDMMYYYY(raw);
  const timeMatch = raw.match(/[T\s](\d{2}:\d{2})/);
  return timeMatch ? `${datePart} ${timeMatch[1]}` : datePart;
}

export function formatTime12hIST(value?: string | null): string {
  const raw = (value ?? "").trim();
  if (!raw) return "";
  const parsed = new Date(raw);
  if (!Number.isNaN(parsed.getTime())) {
    const formatted = new Intl.DateTimeFormat("en-IN", {
      timeZone: "Asia/Kolkata",
      hour: "2-digit",
      minute: "2-digit",
      hour12: true,
    }).format(parsed);
    return formatted.toUpperCase();
  }
  const timeMatch = raw.match(/[T\s](\d{2}):(\d{2})/);
  if (!timeMatch) return "";
  const h24 = Number(timeMatch[1]);
  const mins = timeMatch[2];
  const suffix = h24 >= 12 ? "PM" : "AM";
  const h12 = h24 % 12 === 0 ? 12 : h24 % 12;
  return `${String(h12).padStart(2, "0")}:${mins} ${suffix}`;
}

export function parseDateToISO(input: string): string | null {
  const raw = input.trim();
  if (!raw) return null;
  const isoMatch = raw.match(/^(\d{4})-(\d{1,2})-(\d{1,2})$/);
  if (isoMatch) {
    const y = Number(isoMatch[1]);
    const m = Number(isoMatch[2]);
    const d = Number(isoMatch[3]);
    if (!isValidCalendarDate(y, m, d)) return null;
    return `${String(y).padStart(4, "0")}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}`;
  }
  const dmyMatch = raw.match(/^(\d{1,2})[-/](\d{1,2})[-/](\d{4})$/);
  if (dmyMatch) {
    const d = Number(dmyMatch[1]);
    const m = Number(dmyMatch[2]);
    const y = Number(dmyMatch[3]);
    if (!isValidCalendarDate(y, m, d)) return null;
    return `${String(y).padStart(4, "0")}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}`;
  }
  return null;
}

export interface CustomerDataStatus {
  customerId: string;
  customerName: string;
  currentDuePaise: number;
  legalHold: boolean;
  legalHoldReason: string;
  activeTxCount: number;
  oldestTxDate?: string | null;
  newestTxDate?: string | null;
  protectedGstTxCount: number;
  canFreshZeroReset: boolean;
  canPermanentDelete: boolean;
  blockers: string[];
}

export interface CleanupPreviewRequest {
  operation: string;
  customerId?: string;
  cutoffDate?: string;
  periodKey?: string;
  periodLabel?: string;
  startDate?: string;
  endDate?: string;
  notes?: string;
}

export interface CleanupPreviewResult {
  previewId: string;
  snapshotHash: string;
  expiresAt: string;
  operation: string;
  scopeLabel: string;
  canExecute: boolean;
  blockers: string[];
  warnings: string[];
  targetCustomerName?: string | null;
  beforeBalancePaise: number;
  afterBalancePaise: number;
  transactionsToDelete: number;
  transactionItemsToDelete: number;
  expensesToDelete: number;
  attachmentsToUnreference: number;
  partiesToDelete: number;
  protectedTxSkipped: number;
  statutoryRecordsToArchive: number;
  summaryAmountPaise: number;
  estimatedDbBytesReclaimable: number;
  estimatedAttachmentBytesReclaimable: number;
  reportImpactNote: string;
}

export interface CleanupExecuteRequest {
  previewId: string;
  pin: string;
  confirmationPhrase: string;
  acknowledgeBackupCopies: boolean;
}

export interface CleanupExecuteResult {
  housekeepingWarning?: string | null;
  auditId: string;
  operation: string;
  cleanupGeneration: number;
  deletedTransactions: number;
  deletedExpenses: number;
  deletedParties: number;
  protectedRecordsRetained: number;
  archivedStatutoryRecords: number;
  attachmentsQueuedForDeletion: number;
  attachmentsFilesRemoved: number;
  bytesReclaimed: number;
  beforeBalancePaise: number;
  afterBalancePaise: number;
  integrityVerified: boolean;
  trialBalanceOk: boolean;
  balanceMismatches: number;
}

export interface MaintenanceStatusView {
  phase:
    | "IDLE"
    | "CLEANING_ATTACHMENTS"
    | "OPTIMIZING_DATA"
    | "UPDATING_BACKUPS"
    | "RETRY_PENDING"
    | "VERIFYING"
    | "BACKUP_CLEANUP_PENDING"
    | "COMPLETED";
  statusLabel: string;
  targetCleanupGeneration: number;
  pendingAttachments: boolean;
  pendingOptimize: boolean;
  pendingLocalBackup: boolean;
  pendingCloudBackup: boolean;
  cloudCleanupPending: boolean;
  lastError?: string | null;
  startedAt?: string | null;
  updatedAt: string;
  completedAt?: string | null;
}

export function formatCompactINR(paise: number): string {
  if (!Number.isFinite(paise) || paise === 0) return "₹0";
  const sign = paise < 0 ? "-" : "";
  const absRupees = Math.abs(paise) / 100;
  const trimDec = (n: number, digits: number) =>
    n.toFixed(digits).replace(/\.?0+$/, "");

  if (absRupees >= 10_000_000) {
    return `${sign}₹${trimDec(absRupees / 10_000_000, 2)}Cr`;
  }
  if (absRupees >= 100_000) {
    return `${sign}₹${trimDec(absRupees / 100_000, 2)}L`;
  }
  if (absRupees >= 1_000) {
    return `${sign}₹${trimDec(absRupees / 1_000, 1)}K`;
  }
  const whole = Math.abs(paise) % 100 === 0;
  return `${sign}₹${whole ? Math.round(absRupees).toString() : absRupees.toFixed(2)}`;
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let idx = 0;
  let val = bytes;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  return `${val < 10 && idx > 0 ? val.toFixed(1) : Math.round(val)} ${units[idx]}`;
}

export interface WorkerDataStatus {
  labourId: string;
  workerName: string;
  wageType: string;
  outstandingWagesPaise: number;
  availableAdvancePaise: number;
  legalHold: boolean;
  legalHoldReason: string;
  paymentCount: number;
  advanceCount: number;
  attendanceCount: number;
  canPermanentDelete: boolean;
  blockers: string[];
}

export interface AttachmentDuplicateHit {
  attachmentId: string;
  originalFilename: string;
  matchKind: string;
  hammingDistance: number;
  createdAt: string;
}

export interface DuplicatePaymentCandidate {
  txId: string;
  customerId: string;
  customerName: string;
  txDate: string;
  amountPaise: number;
  paymentMethod?: string | null;
  referenceNo: string;
  matchReason: string;
}

export interface DuplicatePaymentCheckResult {
  hasPotentialDuplicate: boolean;
  hasExactUtrMatch: boolean;
  historicalFingerprintMatch: boolean;
  candidates: DuplicatePaymentCandidate[];
}
