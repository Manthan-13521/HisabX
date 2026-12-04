/**
 * Typed Tauri invoke() wrappers and integer-precision currency/quantity helpers
 * for AquaSync Business Desktop V1.2.
 */
import { invoke } from "@tauri-apps/api/core";

let inMemoryToken: string | null = null;

export function setAuthToken(token: string | null) {
  inMemoryToken = token;
}

export function getAuthToken(): string {
  return inMemoryToken ?? "";
}

/** Parse structured AppError JSON payload serialized by Rust `ErrorPayload` if present */
export function parseIpcError(err: unknown): string {
  const raw = typeof err === "string" ? err : err instanceof Error ? err.message : String(err);
  try {
    const parsed = JSON.parse(raw);
    if (parsed && typeof parsed.message === "string") {
      return parsed.message;
    }
  } catch {
    // raw string
  }
  return raw;
}

async function authedInvoke<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  return invoke<T>(cmd, { token: getAuthToken(), ...args });
}

// ─── Types (aligned 1:1 with src-tauri/src/models.rs) ──────────────────────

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
}

export interface BusinessProfile {
  businessId: string;
  name: string;
  slug: string;
  phone: string;
  address: string;
  gstNumber: string;
  invoiceDescription: string;
  cgstBps: number;
  sgstBps: number;
  igstBps: number;
  bankName: string;
  bankBranch: string;
  bankAccount: string;
  bankIfsc: string;
  theme: "light" | "dark" | "system";
  autoBackupEnabled: boolean;
  backupDir: string;
  backupRetentionDays: number;
  lastAutoBackupAt?: string;
  // V1.2 fields
  inventoryValuationMethod?: "WEIGHTED_AVG" | "FIFO";
  allowNegativeStock?: boolean;
  gstRegistrationType?: "PENDING_CONFIRMATION" | "REGULAR_ITC" | "COMPOSITION" | "UNREGISTERED";
  gstPriceMode?: "PENDING_CONFIRMATION" | "EXCLUSIVE" | "INCLUSIVE";
  financialYearStartMonth?: number;
  invoiceNextSeq?: number;
  invoicePrefix?: string;
}

export interface CustomerActivitySummary {
  date: string;
  amountPaise: number;
  firstItemName?: string;
}

export interface CustomerRecord {
  id: string;
  name: string;
  phone: string;
  businessName: string;
  gstNumber: string;
  address: string;
  totalPurchasePaise: number;
  totalPaidPaise: number;
  currentDuePaise: number;
  partyRole?: "CUSTOMER" | "SUPPLIER" | "BOTH";
  supplierTotalPurchasePaise?: number;
  supplierTotalPaidPaise?: number;
  supplierPayablePaise?: number;
  createdAt: string;
  updatedAt: string;
  lastSale?: CustomerActivitySummary;
  lastPayment?: CustomerActivitySummary;
}

export interface CustomerFinancials {
  productSentPaise: number;
  productReceivedPaise: number;
  paymentReceivedPaise: number;
  paymentGivenPaise: number;
  currentBalancePaise: number;
  salesReturnPaise?: number;
  supplierPurchasePaise?: number;
  supplierPaidPaise?: number;
  supplierReturnPaise?: number;
  supplierPayablePaise?: number;
}

export interface CustomerDetailResponse {
  customer: CustomerRecord;
  financials: CustomerFinancials;
}

export interface CustomerListFilter {
  hasDue?: boolean;
  search?: string;
  startDate?: string;
  endDate?: string;
  selector?: boolean;
  page?: number;
  limit?: number;
}

export interface PaginatedResponse<T> {
  data: T[];
  total: number;
  page: number;
  limit: number;
  totalPages: number;
}

export interface TransactionItemDto {
  name: string;
  qtyMilli: number;
  pricePaise: number;
}

export interface TransactionItemLinkInfo {
  lineId: number;
  itemId?: string;
  name: string;
  qtyMilli: number;
  pricePaise: number;
  hsnCode: string;
  discountPaise: number;
  unitCostPaise?: number;
  cogsPaise?: number;
  returnedQtyMilli: number;
}

export interface TransactionRecord {
  id: string;
  customerId: string;
  customerName: string;
  txDate: string;
  category: "SALE" | "PAYMENT" | "PURCHASE" | "SALES_RETURN" | "PURCHASE_RETURN";
  transactionType:
    | "sent"
    | "received"
    | "paid"
    | "purchase_in"
    | "purchase_out"
    | "return_in"
    | "return_out";
  amountPaise: number;
  paidAmountPaise: number;
  transportationCostPaise: number;
  paymentMethod?: "cash" | "upi" | "bank";
  notes: string;
  receiptAttachmentId?: string;
  items: TransactionItemDto[];
  createdAt: string;
  docKind?: string;
  isReversed?: boolean;
  reversalOfTxId?: string;
  linkedSaleTxId?: string;
  subtotalPaise?: number;
  discountPaise?: number;
  outwardFreightPaise?: number;
  inwardFreightPaise?: number;
  totalCogsPaise?: number;
  grossProfitPaise?: number;
  costStatus?: "COSTED" | "PARTIAL_COST" | "MISSING_COST" | "LEGACY_UNTRACKED" | "NOT_APPLICABLE";
  itemLinks?: TransactionItemLinkInfo[];
}

export interface CreateSaleInput {
  customerId: string;
  saleType: "sent" | "received";
  items: TransactionItemDto[];
  transportationCostPaise: number;
  paidAmountPaise: number;
  date?: string;
  receiptAttachmentId?: string;
  idempotencyKey: string;
}

export interface SaleItemV2Input {
  itemId?: string;
  name: string;
  qtyMilli: number;
  pricePaise: number;
  discountPaise?: number;
  hsnCode?: string;
}

export interface PostSaleV2Input {
  customerId: string;
  saleType: "sent" | "received";
  items: SaleItemV2Input[];
  outwardFreightPaise: number;
  paidAmountPaise: number;
  paymentMethod?: "cash" | "upi" | "bank";
  date?: string;
  receiptAttachmentId?: string;
  idempotencyKey: string;
  notes?: string;
  docKind?: "SALE" | "FREE_SAMPLE" | "REPAIR_OUT" | "WARRANTY_SWAP";
}

export interface PurchaseItemInputDto {
  itemId: string;
  name: string;
  qtyMilli: number;
  unitCostPaise: number;
  discountPaise?: number;
  hsnCode?: string;
}

export interface CreatePurchaseInput {
  supplierId: string;
  items: PurchaseItemInputDto[];
  inwardFreightPaise: number;
  paidAmountPaise: number;
  paymentMethod?: "cash" | "upi" | "bank";
  date?: string;
  receiptAttachmentId?: string;
  idempotencyKey: string;
  notes?: string;
}

export interface CreateSalesReturnInput {
  originalTxId: string;
  returnItems: (SaleItemV2Input & { sourceLineId?: number })[];
  isDamaged: boolean;
  date?: string;
  notes?: string;
  idempotencyKey: string;
}

export interface CreatePurchaseReturnInput {
  supplierId: string;
  items: PurchaseItemInputDto[];
  originalPurchaseTxId?: string;
  date?: string;
  notes?: string;
  idempotencyKey: string;
}

export interface PaySupplierInput {
  supplierId: string;
  paymentMethod: "cash" | "upi" | "bank";
  amountPaise: number;
  date?: string;
  notes?: string;
  receiptAttachmentId?: string;
  idempotencyKey: string;
}

export interface ReverseTransactionInput {
  originalTxId: string;
  reason: string;
  date?: string;
  idempotencyKey: string;
}

export interface CreatePaymentInput {
  customerId: string;
  paymentType: "received" | "paid" | "sent";
  paymentMethod: "cash" | "upi" | "bank";
  amountPaise: number;
  date?: string;
  notes?: string;
  receiptAttachmentId?: string;
  idempotencyKey: string;
}

export interface TransactionFilter {
  customerId?: string;
  startDate?: string;
  endDate?: string;
  onlyPayments?: boolean;
  category?: string;
  page?: number;
  limit?: number;
}

export interface CustomerHistoryExportFilter {
  customerId: string;
  startDate?: string;
  endDate?: string;
}

export interface SupplierHistoryExportFilter {
  supplierId: string;
  startDate?: string;
  endDate?: string;
}

export interface InventoryExportFilter {
  search?: string;
  itemType?: string;
}

export interface InventoryMovementExportFilter {
  itemId?: string;
  startDate?: string;
  endDate?: string;
}

export interface AccountingExportInput {
  reportKind: "pnl" | "bs" | "tb" | "daybook" | "gl" | "cashflow" | "coa";
  startDate?: string;
  endDate?: string;
  accountId?: string;
  sourceType?: string;
  search?: string;
}

export interface OrdersExportFilter {
  status?: string;
  customerId?: string;
}

export interface ReturnsExportFilter {
  returnKind?: "SALES_RETURN" | "PURCHASE_RETURN" | "ALL";
  startDate?: string;
  endDate?: string;
}

export interface PaymentSummaryStats {
  totalReceiptsPaise: number;
  totalDisbursementsPaise: number;
  netCashflowPaise: number;
}

export interface PaymentsPageResponse {
  data: TransactionRecord[];
  summary: PaymentSummaryStats;
  total: number;
  page: number;
  limit: number;
  totalPages: number;
}

export interface DashboardStatsResponse {
  dailySalesPaise: number;
  monthlySalesPaise: number;
  yearlySalesPaise: number;
  totalReceivablesPaise: number;
  lowStockAlertCount: number;
  recentSales: TransactionRecord[];
  recentPayments: TransactionRecord[];
  totalCogsPaise?: number;
  grossProfitPaise?: number;
  totalStockValuePaise?: number;
  totalSupplierPayablesPaise?: number;
  monthlyExpensesPaise?: number;
  uncostedSalesCount?: number;
}

export interface TrendPoint {
  date: string;
  revenuePaise: number;
  expensesPaise: number;
  profitPaise: number;
}

export interface YearlyMonthPoint {
  month: string;
  revenuePaise: number;
  profitPaise: number;
  growthPct: number;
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

export interface CustomerInsightPoint {
  id: string;
  name: string;
  totalPurchasePaise: number;
  currentDuePaise: number;
}

export interface AdvancedAnalyticsResponse {
  totalRevenuePaise: number;
  totalExpensesPaise: number;
  netProfitPaise: number;
  totalReceivablesPaise: number;
  totalPayablesPaise: number;
  currentCashFlowPaise: number;
  cashInPaise: number;
  cashOutPaise: number;
  trendData: TrendPoint[];
  yearlyReport: YearlyMonthPoint[];
  topCustomers: CustomerInsightPoint[];
  highestPending: CustomerInsightPoint[];
  topProducts: ProductStatPoint[];
  leastPerformingProducts: ProductStatPoint[];
  totalPaymentsReceivedPaise: number;
  totalPaymentsGivenPaise: number;
  methodsBreakdown: MethodBreakdownPoint[];
  profitMarginPct: number;
  receivableRatioPct: number;
  cashFlowStatus: string;
  totalCogsPaise?: number;
  grossProfitPaise?: number;
  grossMarginPct?: number;
  costedRevenuePaise?: number;
  uncostedRevenuePaise?: number;
  operatingExpensesPaise?: number;
  labourAdvancesPaise?: number;
  supplierPayablesPaise?: number;
  productProfitability?: ProductProfitabilityRow[];
}

export interface ProductProfitabilityRow {
  itemId?: string | null;
  name: string;
  soldQtyMilli: number;
  revenuePaise: number;
  cogsPaise: number;
  grossProfitPaise: number;
  grossMarginBps: number;
  uncostedLines: number;
  defaultSellPricePaise: number;
  currentAvgCostPaise: number;
}

export interface InventoryItemRecord {
  id: string;
  name: string;
  sku: string;
  category: string;
  unit: string;
  currentStockMilli: number;
  reservedStockMilli: number;
  availableStockMilli: number;
  minimumStockMilli: number;
  version: number;
  updatedAt: string;
  itemType?: string;
  hsnCode?: string;
  defaultGstBps?: number;
  defaultSellPricePaise?: number;
  avgCostPaise?: number;
  totalStockValuePaise?: number;
}

export interface InventoryKpis {
  totalProducts: number;
  healthy: number;
  nearMinimum: number;
  lowStock: number;
  outOfStock: number;
  todaysConsumptionMilli: number;
  totalStockValuePaise?: number;
  uncostedItemsCount?: number;
}

export interface InventoryPageResponse {
  items: InventoryItemRecord[];
  kpis: InventoryKpis;
  total: number;
  page: number;
  limit: number;
  totalPages: number;
}

export interface InventoryMovementRecord {
  id: string;
  txnCode: string;
  itemId: string;
  itemName: string;
  action: "STOCK_IN" | "STOCK_OUT";
  reason: string;
  quantityMilli: number;
  previousStockMilli: number;
  newStockMilli: number;
  notes: string;
  createdAt: string;
  txDate?: string;
  unitCostPaise?: number;
  valueDeltaPaise?: number;
  stockValueAfterPaise?: number;
  linkedTransactionId?: string;
}

export interface ExpenseRecord {
  id: string;
  expenseDate: string;
  expenseDateEpochMs: number;
  category: string;
  description: string;
  amountPaise: number;
  paymentMethod: string;
  vendorName: string;
  receiptAttachmentId?: string;
  notes: string;
  createdAt: string;
  updatedAt: string;
}

export interface ExpenseListResponse {
  expenses: ExpenseRecord[];
  totalCount: number;
  totalAmountPaise: number;
}

export interface LabourStaffView {
  id: string;
  name: string;
  role: string;
  salaryPaise: number;
  phone: string;
  todayStatus?: string;
  monthPresentDays: number;
  monthHalfDays: number;
  monthEarnedPaise: number;
  lifetimeEarnedPaise: number;
  totalPaidPaise: number;
  duePaise: number;
  advancePaise: number;
  monthAdvancePaise: number;
  statusLabel: string;
}

export interface LabourAdvanceEntryRecord {
  id: string;
  staffId: string;
  staffName: string;
  entryDate: string;
  yearMonth: string;
  amountPaise: number;
  paymentMethod: string;
  notes: string;
  createdAt: string;
}

export interface LabourPageSummary {
  totalStaff: number;
  presentToday: number;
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
  paidPaise: number;
  status: string;
  dueAmountPaise: number;
  advanceAmountPaise: number;
}

export interface LabourThreeMonthSummaryResponse {
  labourId: string;
  name: string;
  salaryPerDayPaise: number;
  months: LabourMonthSummary[];
}

export interface VehicleRecord {
  id: string;
  ownerName: string;
  vehicleNumber: string;
  createdAt: string;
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
  desc: string;
  hsn: string;
  qtyMilli: number;
  ratePaise: number;
}

export interface GenerateInvoiceInput {
  invoiceNumber: string;
  invoiceDate: string;
  dcNumber: string;
  orderNumber: string;
  vehicleNumber: string;
  waybillNumber: string;
  customerId?: string;
  customerName: string;
  customerBusinessName: string;
  customerAddr1: string;
  customerAddr2: string;
  customerGst: string;
  bdesc: string;
  cgstBps: number;
  sgstBps: number;
  igstBps: number;
  bankName: string;
  bankBranch: string;
  bankAccount: string;
  bankIfsc: string;
  products: InvoiceProductLine[];
}

export interface GenerateLinkedInvoiceInput {
  invoiceNumber?: string;
  saleTransactionId: string;
  dcNumber: string;
  orderNumber: string;
  vehicleNumber: string;
  waybillNumber: string;
  cgstBps: number;
  sgstBps: number;
  igstBps: number;
}

export interface InvoiceRecord {
  id: string;
  invoiceNumber: string;
  invoiceDate: string;
  customerId?: string;
  customerName: string;
  subtotalPaise: number;
  cgstPaise: number;
  sgstPaise: number;
  igstPaise: number;
  grandTotalPaise: number;
  createdAt: string;
  saleTransactionId?: string;
  stockHandledBySale?: boolean;
}

export interface ExportResult {
  filename: string;
  mimeType: string;
  sizeBytes: number;
  dataB64: string;
}

export interface BackupEntry {
  backupId: string;
  path: string;
  createdAt: string;
  dbSizeBytes: number;
  attachmentCount: number;
  manifestValid: boolean;
}

export interface DiagnosticsResponse {
  dataDir: string;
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
}

// ─── IPC Client ────────────────────────────────────────────────────────────

export const ipc = {
  // Auth
  healthCheck: () => invoke<string>("cmd_health_check"),
  login: (username: string, password: string) =>
    invoke<AuthSessionInfo>("cmd_login", { username, password }),
  logout: (token: string) => invoke<void>("cmd_logout", { token }),
  authStatus: (token?: string) =>
    invoke<AuthStatusResponse>("cmd_auth_status", { token: token ?? getAuthToken() }),
  changePassword: (currentPassword: string, newPassword: string) =>
    authedInvoke<void>("cmd_change_password", { currentPassword, newPassword }),

  // Business
  getBusinessProfile: () => authedInvoke<BusinessProfile>("cmd_get_business_profile"),
  updateBusinessProfile: (input: Partial<BusinessProfile>) =>
    authedInvoke<BusinessProfile>("cmd_update_business_profile", { input }),

  // Customers & Parties (V1.2 Suppliers/Dual-Role)
  listCustomers: (filter: CustomerListFilter) =>
    authedInvoke<PaginatedResponse<CustomerRecord>>("cmd_list_customers", { filter }),
  listParties: (filter: CustomerListFilter, roleFilter?: "CUSTOMER" | "SUPPLIER" | "BOTH") =>
    authedInvoke<PaginatedResponse<CustomerRecord>>("cmd_list_parties", { filter, roleFilter }),
  createCustomer: (input: {
    name: string;
    phone?: string;
    businessName?: string;
    gstNumber?: string;
    address?: string;
  }) => authedInvoke<CustomerRecord>("cmd_create_customer", { input }),
  createParty: (input: {
    name: string;
    phone?: string;
    businessName?: string;
    gstNumber?: string;
    address?: string;
    partyRole?: "CUSTOMER" | "SUPPLIER" | "BOTH";
  }) => authedInvoke<CustomerRecord>("cmd_create_party", { input }),
  updateCustomer: (input: {
    id: string;
    name: string;
    phone?: string;
    businessName?: string;
    gstNumber?: string;
    address?: string;
  }) => authedInvoke<CustomerRecord>("cmd_update_customer", { input }),
  updatePartyRole: (id: string, partyRole: "CUSTOMER" | "SUPPLIER" | "BOTH") =>
    authedInvoke<CustomerRecord>("cmd_update_party_role", { input: { id, partyRole } }),
  getCustomerDetail: (customerId: string) =>
    authedInvoke<CustomerDetailResponse>("cmd_get_customer_detail", { customerId }),

  // Ledger & V1.2 Connected Transaction Engine
  createSale: (input: CreateSaleInput) =>
    authedInvoke<TransactionRecord>("cmd_create_sale", { input }),
  postSaleV2: (input: PostSaleV2Input) =>
    authedInvoke<TransactionRecord>("cmd_post_sale_v2", { input }),
  postPurchase: (input: CreatePurchaseInput) =>
    authedInvoke<TransactionRecord>("cmd_post_purchase", { input }),
  postSalesReturn: (input: CreateSalesReturnInput) =>
    authedInvoke<TransactionRecord>("cmd_post_sales_return", { input }),
  postPurchaseReturn: (input: CreatePurchaseReturnInput) =>
    authedInvoke<TransactionRecord>("cmd_post_purchase_return", { input }),
  paySupplier: (input: PaySupplierInput) =>
    authedInvoke<TransactionRecord>("cmd_pay_supplier", { input }),
  reverseTransaction: (input: ReverseTransactionInput) =>
    authedInvoke<TransactionRecord>("cmd_reverse_transaction", { input }),
  createPayment: (input: CreatePaymentInput) =>
    authedInvoke<TransactionRecord>("cmd_create_payment", { input }),
  listTransactions: (filter: TransactionFilter) =>
    authedInvoke<PaginatedResponse<TransactionRecord>>("cmd_list_transactions", { filter }),
  listPayments: (customerId?: string, page?: number, limit?: number) =>
    authedInvoke<PaymentsPageResponse>("cmd_list_payments", { customerId, page, limit }),
  attachReceipt: (txId: string, attachmentId: string) =>
    authedInvoke<TransactionRecord>("cmd_attach_receipt", { txId, attachmentId }),

  // V1.2 Expenses
  createExpense: (input: {
    expenseDate: string;
    category: string;
    description: string;
    amountPaise: number;
    paymentMethod: string;
    vendorName?: string;
    notes?: string;
  }) => authedInvoke<ExpenseRecord>("cmd_create_expense", input),
  listExpenses: (params?: {
    category?: string;
    startDate?: string;
    endDate?: string;
    page?: number;
    limit?: number;
  }) => authedInvoke<ExpenseListResponse>("cmd_list_expenses", params ?? {}),
  deleteExpense: (id: string) => authedInvoke<void>("cmd_delete_expense", { id }),

  // Inventory
  getInventory: (search?: string, page?: number, limit?: number) =>
    authedInvoke<InventoryPageResponse>("cmd_get_inventory", { search, page, limit }),
  createInventoryItem: (input: {
    name: string;
    sku: string;
    category?: string;
    unit: string;
    minimumStockMilli: number;
  }) => authedInvoke<InventoryItemRecord>("cmd_create_inventory_item", { input }),
  createInventoryItemV2: (input: {
    name: string;
    sku: string;
    category?: string;
    unit: string;
    minimumStockMilli: number;
    itemType?: string;
    hsnCode?: string;
    defaultGstBps?: number;
    defaultSellPricePaise?: number;
    openingStockMilli?: number;
    openingUnitCostPaise?: number;
  }) => authedInvoke<InventoryItemRecord>("cmd_create_inventory_item_v2", { input }),
  updateInventoryItem: (input: {
    id: string;
    name?: string;
    category?: string;
    unit?: string;
    minimumStockMilli?: number;
  }) => authedInvoke<InventoryItemRecord>("cmd_update_inventory_item", { input }),
  updateInventoryItemV2: (input: {
    id: string;
    name?: string;
    category?: string;
    unit?: string;
    minimumStockMilli?: number;
    itemType?: string;
    hsnCode?: string;
    defaultGstBps?: number;
    defaultSellPricePaise?: number;
  }) => authedInvoke<InventoryItemRecord>("cmd_update_inventory_item_v2", { input }),
  assignLegacyOpeningCost: (input: { itemId: string; unitCostPaise: number; date?: string }) =>
    authedInvoke<InventoryItemRecord>("cmd_assign_legacy_opening_cost", { input }),
  stockIn: (input: {
    itemId: string;
    quantityMilli: number;
    reason: string;
    notes?: string;
    expectedVersion?: number;
  }) => authedInvoke<InventoryItemRecord>("cmd_stock_in", { input }),
  stockInV2: (input: {
    itemId: string;
    quantityMilli: number;
    unitCostPaise?: number;
    reason: string;
    notes?: string;
    date?: string;
    expectedVersion?: number;
  }) => authedInvoke<InventoryItemRecord>("cmd_stock_in_v2", { input }),
  stockOut: (input: {
    itemId: string;
    quantityMilli: number;
    reason: string;
    notes?: string;
    expectedVersion?: number;
  }) => authedInvoke<InventoryItemRecord>("cmd_stock_out", { input }),
  stockOutV2: (input: {
    itemId: string;
    quantityMilli: number;
    reason: string;
    notes?: string;
    date?: string;
    expectedVersion?: number;
  }) => authedInvoke<InventoryItemRecord>("cmd_stock_out_v2", { input }),
  getMovementHistory: (itemId?: string, page?: number, limit?: number) =>
    authedInvoke<PaginatedResponse<InventoryMovementRecord>>("cmd_get_movement_history", {
      itemId,
      page,
      limit,
    }),
  archiveInventoryItem: (itemId: string) =>
    authedInvoke<void>("cmd_archive_inventory_item", { itemId }),

  // Labour & Vehicles
  getLabourList: (params: {
    search?: string;
    date?: string;
    month?: string;
    page?: number;
    limit?: number;
  }) => authedInvoke<LabourListResponse>("cmd_get_labour_list", params),
  getLabourSummary: (labourId: string) =>
    authedInvoke<LabourThreeMonthSummaryResponse>("cmd_get_labour_summary", { labourId }),
  markAttendance: (input: {
    date: string;
    records: { labourId: string; status: string }[];
  }) => authedInvoke<void>("cmd_mark_attendance", { input }),
  createLabourStaff: (input: {
    name: string;
    role: string;
    salaryPaise: number;
    phone?: string;
  }) => authedInvoke<string>("cmd_create_labour_staff", { input }),
  updateLabourStaff: (input: {
    id: string;
    name?: string;
    role?: string;
    salaryPaise?: number;
    phone?: string;
  }) => authedInvoke<void>("cmd_update_labour_staff", { input }),
  archiveLabourStaff: (labourId: string) =>
    authedInvoke<void>("cmd_archive_labour_staff", { labourId }),
  payLabour: (input: {
    labourId: string;
    amountPaise: number;
    notes?: string;
    paidAt?: string;
  }) => authedInvoke<void>("cmd_pay_labour", { input }),
  updateAdvance: (input: { labourId: string; month: string; amountPaise: number }) =>
    authedInvoke<void>("cmd_update_advance", { input }),
  addLabourAdvanceEntry: (input: {
    labourId: string;
    amountPaise: number;
    entryDate?: string;
    paymentMethod?: string;
    notes?: string;
  }) => authedInvoke<LabourAdvanceEntryRecord>("cmd_add_labour_advance_entry", { input }),
  listLabourAdvanceEntries: (labourId?: string, yearMonth?: string) =>
    authedInvoke<LabourAdvanceEntryRecord[]>("cmd_list_labour_advance_entries", {
      labourId,
      yearMonth,
    }),
  listVehicles: () => authedInvoke<VehicleRecord[]>("cmd_list_vehicles"),
  createVehicle: (input: { ownerName: string; vehicleNumber: string }) =>
    authedInvoke<VehicleRecord>("cmd_create_vehicle", { input }),
  deleteVehicle: (vehicleId: string) =>
    authedInvoke<void>("cmd_delete_vehicle", { vehicleId }),

  // Analytics
  getDashboardStats: () => authedInvoke<DashboardStatsResponse>("cmd_get_dashboard_stats"),
  getAdvancedAnalytics: (timeframe?: string) =>
    authedInvoke<AdvancedAnalyticsResponse>("cmd_get_advanced_analytics", { timeframe }),

  // Attachments
  storeAttachmentBase64: (filename: string, base64Data: string) =>
    authedInvoke<AttachmentInfo>("cmd_store_attachment_base64", { filename, base64Data }),
  getAttachmentPreview: (attachmentId: string, preferThumbnail?: boolean) =>
    authedInvoke<AttachmentPreviewResponse>("cmd_get_attachment_preview", {
      attachmentId,
      preferThumbnail,
    }),
  resolveAttachmentPath: (attachmentId: string) =>
    authedInvoke<string>("cmd_resolve_attachment_path", { attachmentId }),

  // Backup & Diagnostics
  createBackup: (customDir?: string, label?: string) =>
    authedInvoke<BackupEntry>("cmd_create_backup", { customDir, label }),
  listBackups: (customDir?: string) =>
    authedInvoke<BackupEntry[]>("cmd_list_backups", { customDir }),
  restoreBackup: (backupPath: string) =>
    invoke<string>("cmd_validate_and_restore_backup", {
      token: getAuthToken() || undefined,
      backupPath,
    }),
  getDiagnostics: () => authedInvoke<DiagnosticsResponse>("cmd_get_diagnostics"),

  // Exports & Invoices
  generateInvoicePdf: (input: GenerateInvoiceInput) =>
    authedInvoke<[ExportResult, InvoiceRecord]>("cmd_generate_invoice_pdf", { input }),
  generateLinkedInvoicePdf: (input: GenerateLinkedInvoiceInput) =>
    authedInvoke<[ExportResult, InvoiceRecord]>("cmd_generate_linked_invoice_pdf", { input }),
  getNextInvoiceNumber: () => authedInvoke<string>("cmd_get_next_invoice_number"),
  listInvoices: (limit?: number) => authedInvoke<InvoiceRecord[]>("cmd_list_invoices", { limit }),
  exportCustomersXlsx: (filter: CustomerListFilter) =>
    authedInvoke<ExportResult>("cmd_export_customers_xlsx", { filter }),
  exportCustomersPdf: (filter: CustomerListFilter) =>
    authedInvoke<ExportResult>("cmd_export_customers_pdf", { filter }),
  exportTransactionsXlsx: (filter: TransactionFilter) =>
    authedInvoke<ExportResult>("cmd_export_transactions_xlsx", { filter }),
  exportTransactionsPdf: (filter: TransactionFilter) =>
    authedInvoke<ExportResult>("cmd_export_transactions_pdf", { filter }),
  exportCustomerHistoryXlsx: (filter: CustomerHistoryExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_customer_history_xlsx", { filter }),
  exportCustomerHistoryPdf: (filter: CustomerHistoryExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_customer_history_pdf", { filter }),
  exportSuppliersXlsx: (filter: CustomerListFilter) =>
    authedInvoke<ExportResult>("cmd_export_suppliers_xlsx", { filter }),
  exportSuppliersPdf: (filter: CustomerListFilter) =>
    authedInvoke<ExportResult>("cmd_export_suppliers_pdf", { filter }),
  exportSupplierHistoryXlsx: (filter: SupplierHistoryExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_supplier_history_xlsx", { filter }),
  exportSupplierHistoryPdf: (filter: SupplierHistoryExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_supplier_history_pdf", { filter }),
  exportSalesRegisterXlsx: (filter: TransactionFilter) =>
    authedInvoke<ExportResult>("cmd_export_sales_register_xlsx", { filter }),
  exportSalesRegisterPdf: (filter: TransactionFilter) =>
    authedInvoke<ExportResult>("cmd_export_sales_register_pdf", { filter }),
  exportPurchasesRegisterXlsx: (filter: TransactionFilter) =>
    authedInvoke<ExportResult>("cmd_export_purchases_register_xlsx", { filter }),
  exportPurchasesRegisterPdf: (filter: TransactionFilter) =>
    authedInvoke<ExportResult>("cmd_export_purchases_register_pdf", { filter }),
  exportPaymentsRegisterXlsx: (filter: TransactionFilter) =>
    authedInvoke<ExportResult>("cmd_export_payments_register_xlsx", { filter }),
  exportPaymentsRegisterPdf: (filter: TransactionFilter) =>
    authedInvoke<ExportResult>("cmd_export_payments_register_pdf", { filter }),
  exportInventorySummaryXlsx: (filter: InventoryExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_inventory_summary_xlsx", { filter }),
  exportInventorySummaryPdf: (filter: InventoryExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_inventory_summary_pdf", { filter }),
  exportInventoryMovementsXlsx: (filter: InventoryMovementExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_inventory_movements_xlsx", { filter }),
  exportInventoryMovementsPdf: (filter: InventoryMovementExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_inventory_movements_pdf", { filter }),
  exportAccountingXlsx: (input: AccountingExportInput) =>
    authedInvoke<ExportResult>("cmd_export_accounting_xlsx", { input }),
  exportAccountingPdf: (input: AccountingExportInput) =>
    authedInvoke<ExportResult>("cmd_export_accounting_pdf", { input }),
  exportOrdersXlsx: (filter: OrdersExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_orders_xlsx", { filter }),
  exportOrdersPdf: (filter: OrdersExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_orders_pdf", { filter }),
  exportReturnsXlsx: (filter: ReturnsExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_returns_xlsx", { filter }),
  exportReturnsPdf: (filter: ReturnsExportFilter) =>
    authedInvoke<ExportResult>("cmd_export_returns_pdf", { filter }),
  exportAnalyticsXlsx: (timeframe: string) =>
    authedInvoke<ExportResult>("cmd_export_analytics_xlsx", { timeframe }),
  exportAnalyticsPdf: (timeframe: string) =>
    authedInvoke<ExportResult>("cmd_export_analytics_pdf", { timeframe }),
  exportFullJson: () => authedInvoke<ExportResult>("cmd_export_full_json"),

  // V1.1 / V1.2 Proposals, Owner Approvals, Audit, Agent Sessions & Shortcuts
  listProposalBatches: (params?: { status?: string; page?: number; limit?: number }) =>
    authedInvoke<PaginatedResponse<ProposalBatchSummary>>("cmd_list_proposal_batches", params ?? {}),
  getProposalBatch: (batchId: string) =>
    authedInvoke<ProposalBatchDetail>("cmd_get_proposal_batch", { batchId }),
  verifyOrEditProposalItem: (input: {
    batchId: string;
    itemId: string;
    updatedOperation?: Record<string, unknown>;
    markVerified: boolean;
  }) => authedInvoke<ProposalBatchDetail>("cmd_verify_or_edit_proposal_item", input),
  approveProposalBatch: (batchId: string, itemIds?: string[]) =>
    authedInvoke<ProposalApprovalRecord>("cmd_approve_proposal_batch", { batchId, itemIds }),
  applyProposalBatch: (batchId: string, approvalId?: string) =>
    authedInvoke<ProposalReceipt>("cmd_apply_proposal_batch", { batchId, approvalId }),
  approveAndApplyProposalBatch: (batchId: string, itemIds?: string[]) =>
    authedInvoke<ProposalReceipt>("cmd_approve_and_apply_proposal_batch", { batchId, itemIds }),
  rejectProposal: (batchId: string, itemId?: string, reason?: string) =>
    authedInvoke<ProposalBatchDetail>("cmd_reject_proposal", { batchId, itemId, reason }),
  listAiAuditEvents: (params?: { batchId?: string; page?: number; limit?: number }) =>
    authedInvoke<PaginatedResponse<AiAuditEventRecord>>("cmd_list_ai_audit_events", params ?? {}),
  listAgentSessions: () => authedInvoke<AgentSessionView[]>("cmd_list_agent_sessions"),
  revokeAllAgentSessions: () => authedInvoke<number>("cmd_revoke_all_agent_sessions"),
  getShortcuts: () => authedInvoke<ShortcutBinding[]>("cmd_get_shortcuts"),
  saveShortcuts: (updates: { actionId: string; keys: string }[]) =>
    authedInvoke<ShortcutBinding[]>("cmd_save_shortcuts", { updates }),
  resetShortcuts: () => authedInvoke<ShortcutBinding[]>("cmd_reset_shortcuts"),
  getDbInstanceInfo: () => authedInvoke<DbInstanceInfo>("cmd_get_db_instance_info"),

  // V1.3 Double-Entry Accounting
  listAccounts: () => authedInvoke<AccountRecord[]>("cmd_list_accounts"),
  createAccount: (input: CreateAccountInput) =>
    authedInvoke<AccountRecord>("cmd_create_account", { input }),
  postManualJournal: (input: ManualJournalInput) =>
    authedInvoke<string>("cmd_post_manual_journal", { input }),
  getDayBook: (filter: DayBookFilter) =>
    authedInvoke<DayBookResponse>("cmd_get_day_book", { filter }),
  getGeneralLedger: (accountId: string, startDate?: string, endDate?: string) =>
    authedInvoke<GeneralLedgerResponse>("cmd_get_general_ledger", { accountId, startDate, endDate }),
  getTrialBalance: (asOfDate?: string) =>
    authedInvoke<TrialBalanceResponse>("cmd_get_trial_balance", { asOfDate }),
  getProfitAndLoss: (startDate?: string, endDate?: string) =>
    authedInvoke<ProfitAndLossStatement>("cmd_get_profit_and_loss", { startDate, endDate }),
  getBalanceSheet: (asOfDate?: string) =>
    authedInvoke<BalanceSheetStatement>("cmd_get_balance_sheet", { asOfDate }),
  getCashFlowStatement: (startDate?: string, endDate?: string) =>
    authedInvoke<CashFlowStatement>("cmd_get_cash_flow_statement", { startDate, endDate }),

  // V1.3 Manufacturing
  createBom: (input: CreateBomInput) => authedInvoke<BomRecord>("cmd_create_bom", { input }),
  updateBom: (input: UpdateBomInput) => authedInvoke<BomRecord>("cmd_update_bom", { input }),
  archiveBom: (bomId: string) => authedInvoke<void>("cmd_archive_bom", { bomId }),
  listBoms: (includeInactive?: boolean) =>
    authedInvoke<BomRecord[]>("cmd_list_boms", { includeInactive }),
  getBomDetail: (bomId: string) => authedInvoke<BomRecord>("cmd_get_bom_detail", { bomId }),
  checkBomAvailability: (bomId: string, plannedQtyMilli: number) =>
    authedInvoke<BomAvailabilityCheck>("cmd_check_bom_availability", { bomId, plannedQtyMilli }),
  createProductionBatch: (input: CreateProductionBatchInput) =>
    authedInvoke<ProductionBatchRecord>("cmd_create_production_batch", { input }),
  completeProductionBatch: (input: CompleteProductionBatchInput) =>
    authedInvoke<ProductionBatchRecord>("cmd_complete_production_batch", { input }),
  reverseProductionBatch: (batchId: string, reason: string) =>
    authedInvoke<ProductionBatchRecord>("cmd_reverse_production_batch", { batchId, reason }),
  listProductionBatches: (statusFilter?: string, limit?: number) =>
    authedInvoke<ProductionBatchRecord[]>("cmd_list_production_batches", { statusFilter, limit }),
  getProductionBatchDetail: (batchId: string) =>
    authedInvoke<ProductionBatchRecord>("cmd_get_production_batch_detail", { batchId }),

  // V1.3 Product Price History & Stock Context
  getProductPriceContext: (customerId: string | null | undefined, itemId: string) =>
    authedInvoke<ProductPriceContext>("cmd_get_product_price_context", {
      customerId: customerId || undefined,
      itemId,
    }),

  // V1.3 Orders & Delivery
  createOrder: (input: CreateOrderInput) => authedInvoke<OrderRecord>("cmd_create_order", { input }),
  dispatchOrder: (input: DispatchOrderInput) =>
    authedInvoke<OrderRecord>("cmd_dispatch_order", { input }),
  confirmOrderDelivery: (orderId: string) =>
    authedInvoke<OrderRecord>("cmd_confirm_order_delivery", { orderId }),
  cancelOrder: (input: CancelOrderInput) => authedInvoke<OrderRecord>("cmd_cancel_order", { input }),
  listOrders: (statusFilter?: string, customerId?: string, limit?: number) =>
    authedInvoke<OrderRecord[]>("cmd_list_orders", { statusFilter, customerId, limit }),
  getOrderDetail: (orderId: string) => authedInvoke<OrderRecord>("cmd_get_order_detail", { orderId }),

  // V1.3 Physical Stock Verification
  createStockVerification: (input: CreateStockVerificationInput) =>
    authedInvoke<StockVerificationRecord>("cmd_create_stock_verification", { input }),
  applyStockVerification: (verificationId: string, authorizedByOwner: boolean) =>
    authedInvoke<StockVerificationRecord>("cmd_apply_stock_verification", {
      verificationId,
      authorizedByOwner,
    }),
  rejectStockVerification: (verificationId: string) =>
    authedInvoke<StockVerificationRecord>("cmd_reject_stock_verification", { verificationId }),
  listStockVerifications: (limit?: number) =>
    authedInvoke<StockVerificationRecord[]>("cmd_list_stock_verifications", { limit }),
  getStockVerificationDetail: (verificationId: string) =>
    authedInvoke<StockVerificationRecord>("cmd_get_stock_verification_detail", { verificationId }),

  // V1.3 Business Health Auditing Engine
  getHealthRules: () => authedInvoke<HealthRulesConfig>("cmd_get_health_rules"),
  updateHealthRules: (input: UpdateHealthRulesInput) =>
    authedInvoke<HealthRulesConfig>("cmd_update_health_rules", { input }),
  runBusinessHealthScan: () =>
    authedInvoke<BusinessHealthScanResult>("cmd_run_business_health_scan"),
  runQuickHealthPulse: () => authedInvoke<QuickHealthPulse>("cmd_run_quick_health_pulse"),
  listHealthIssues: (statusFilter?: string) =>
    authedInvoke<BusinessHealthIssue[]>("cmd_list_health_issues", { statusFilter }),
  updateHealthIssueStatus: (issueId: string, status: string) =>
    authedInvoke<BusinessHealthIssue>("cmd_update_health_issue_status", { issueId, status }),

  // V1.4 Cost Analysis, Profit Simulator & Purchase/Production Planning
  getProductCostAnalysis: (itemId: string, startDate?: string, endDate?: string) =>
    authedInvoke<ProductCostAnalysisResponse>("cmd_get_product_cost_analysis", {
      itemId,
      startDate,
      endDate,
    }),
  simulateProductProfit: (input: ProfitSimulationInput) =>
    authedInvoke<ProfitSimulationResult>("cmd_simulate_product_profit", { input }),
  generatePurchaseAndProductionPlan: (input?: GeneratePlanInput) =>
    authedInvoke<PlanningResult>("cmd_generate_purchase_and_production_plan", { input }),
  checkPlanStaleness: (fingerprint: string) =>
    authedInvoke<PlanStalenessCheck>("cmd_check_plan_staleness", { fingerprint }),
  createIncomingSupply: (input: CreateIncomingSupplyInput) =>
    authedInvoke<IncomingSupplyRecord>("cmd_create_incoming_supply", { input }),
  listIncomingSupplies: (includeClosed?: boolean) =>
    authedInvoke<IncomingSupplyRecord[]>("cmd_list_incoming_supplies", { includeClosed }),
  updateIncomingSupplyStatus: (id: string, status: string, receivedQtyMilli?: number) =>
    authedInvoke<IncomingSupplyRecord>("cmd_update_incoming_supply_status", {
      id,
      status,
      receivedQtyMilli,
    }),
  createPurchaseDraftFromPlan: (input: CreatePurchaseDraftInput) =>
    authedInvoke<PurchaseDraftRecord>("cmd_create_purchase_draft_from_plan", { input }),
  listPurchaseDrafts: () => authedInvoke<PurchaseDraftRecord[]>("cmd_list_purchase_drafts"),
  cancelPurchaseDraft: (draftId: string) =>
    authedInvoke<PurchaseDraftRecord>("cmd_cancel_purchase_draft", { draftId }),
  createProductionPlanDraft: (input: CreateProductionPlanDraftInput) =>
    authedInvoke<ProductionBatchRecord>("cmd_create_production_plan_draft", { input }),
  exportPurchasePlanXlsx: (input?: GeneratePlanInput) =>
    authedInvoke<ExportResult>("cmd_export_purchase_plan_xlsx", { input }),
  exportPurchasePlanPdf: (input?: GeneratePlanInput) =>
    authedInvoke<ExportResult>("cmd_export_purchase_plan_pdf", { input }),
} as const;

// ─── V1.1 Types ────────────────────────────────────────────────────────────

export interface UncertainField {
  field: string;
  extractedText: string;
  alternatives: string[];
  reason: string;
}

export interface SourceDocumentMeta {
  sourcePath?: string;
  documentType?: string;
  extractedText?: string;
  sha256?: string;
  notes?: string;
}

export interface ProposalItemRecord {
  id: string;
  batchId: string;
  itemIndex: number;
  operationType: string;
  targetEntityType?: string;
  targetEntityId?: string;
  payloadJson: Record<string, unknown>;
  uncertainFields: UncertainField[];
  verifiedByOwner: boolean;
  rowStatus: "PENDING" | "BLOCKED_VERIFICATION" | "APPROVED" | "REJECTED" | "APPLIED" | "FAILED" | "SKIPPED";
  warnings: string[];
  preview: Record<string, unknown>;
  rowSha256: string;
  resultEntityId?: string;
  resultJson?: Record<string, unknown>;
  errorMessage?: string;
  updatedAt: string;
}

export interface ProposalApprovalRecord {
  id: string;
  batchId: string;
  approvedItemIds: string[];
  boundContentSha256: string;
  boundDbInstanceId: string;
  approvedByAccountId: string;
  approvedAt: string;
  expiresAt: string;
  consumedAt?: string;
  revokedAt?: string;
}

export interface ProposalBatchDetail {
  id: string;
  dbInstanceId: string;
  title: string;
  agentSource: string;
  status: string;
  contentSha256: string;
  preconditions: Record<string, unknown>;
  summary: Record<string, unknown>;
  sourceDocument?: SourceDocumentMeta;
  idempotencyKey?: string;
  expiresAt: string;
  createdAt: string;
  updatedAt: string;
  items: ProposalItemRecord[];
  approvals: ProposalApprovalRecord[];
}

export interface ProposalBatchSummary {
  id: string;
  dbInstanceId: string;
  title: string;
  agentSource: string;
  status: string;
  contentSha256: string;
  itemCount: number;
  pendingVerificationCount: number;
  approvedCount: number;
  appliedCount: number;
  summary: Record<string, unknown>;
  expiresAt: string;
  createdAt: string;
  updatedAt: string;
}

export interface ProposalReceipt {
  batchId: string;
  approvalId: string;
  dbInstanceId: string;
  executedAt: string;
  appliedItemIds: string[];
  createdEntityIds: string[];
  balanceMismatches: number;
  status: string;
  items: ProposalItemRecord[];
}

export interface AiAuditEventRecord {
  id: number;
  batchId?: string;
  proposalItemId?: string;
  approvalId?: string;
  agentSource: string;
  eventType: string;
  operationType?: string;
  affectedEntityType?: string;
  affectedEntityId?: string;
  beforeJson?: Record<string, unknown>;
  afterJson?: Record<string, unknown>;
  proposalSnapshotSha256?: string;
  attachmentRefs: Record<string, unknown>[];
  reversalOfId?: string;
  status: string;
  reason: string;
  approvedAt?: string;
  executedAt?: string;
  createdAt: string;
}

export interface AgentSessionView {
  tokenPrefix: string;
  agentSource: string;
  scope: string;
  createdAt: string;
  expiresAt: string;
  lastSeenAt: string;
}

export interface ShortcutBinding {
  actionId: string;
  label: string;
  category: string;
  keys: string;
  defaultKeys: string;
}

export interface DbInstanceInfo {
  dbInstanceId: string;
  appVersion: string;
}

// ─── V1.3 Types ────────────────────────────────────────────────────────────

export interface AccountRecord {
  id: string;
  code: string;
  name: string;
  accountType: string;
  subType: string;
  isSystem: boolean;
  isActive: boolean;
  debitTotalPaise: number;
  creditTotalPaise: number;
  balancePaise: number;
}

export interface CreateAccountInput {
  code: string;
  name: string;
  accountType: string;
  subType?: string;
}

export interface ManualJournalLineInput {
  accountId: string;
  partyId?: string;
  debitPaise: number;
  creditPaise: number;
}

export interface ManualJournalInput {
  entryDate?: string;
  narration: string;
  lines: ManualJournalLineInput[];
  idempotencyKey: string;
}

export interface JournalLineView {
  id: string;
  accountId: string;
  accountCode: string;
  accountName: string;
  accountType: string;
  partyId?: string;
  partyName?: string;
  debitPaise: number;
  creditPaise: number;
}

export interface JournalEntryView {
  id: string;
  entryNo: number;
  entryDate: string;
  sourceType: string;
  sourceId?: string;
  narration: string;
  isReversed: boolean;
  isCompleteCost: boolean;
  totalPaise: number;
  lines: JournalLineView[];
  createdAt: string;
}

export interface DayBookFilter {
  startDate?: string;
  endDate?: string;
  sourceType?: string;
  search?: string;
  page?: number;
  limit?: number;
}

export interface DayBookResponse {
  data: JournalEntryView[];
  total: number;
  page: number;
  limit: number;
  totalPages: number;
}

export interface GeneralLedgerLine {
  entryId: string;
  entryNo: number;
  entryDate: string;
  sourceType: string;
  sourceId?: string | null;
  partyName?: string | null;
  narration: string;
  debitPaise: number;
  creditPaise: number;
  runningBalancePaise: number;
}

export interface GeneralLedgerResponse {
  account: AccountRecord;
  openingBalancePaise: number;
  closingBalancePaise: number;
  lines: GeneralLedgerLine[];
}

export interface TrialBalanceRow {
  accountId: string;
  code: string;
  name: string;
  accountType: string;
  debitPaise: number;
  creditPaise: number;
}

export interface TrialBalanceResponse {
  asOfDate: string;
  rows: TrialBalanceRow[];
  totalDebitsPaise: number;
  totalCreditsPaise: number;
  isBalanced: boolean;
  differencePaise: number;
}

export interface ProfitAndLossLine {
  accountId: string;
  name: string;
  amountPaise: number;
}

export interface ProfitAndLossStatement {
  startDate: string;
  endDate: string;
  salesRevenuePaise: number;
  salesReturnsPaise: number;
  otherIncomePaise: number;
  netRevenuePaise: number;
  cogsPaise: number;
  grossProfitPaise: number;
  operatingExpenses: ProfitAndLossLine[];
  totalOperatingExpensesPaise: number;
  netProfitPaise: number;
  uncostedEntriesCount: number;
  gstPolicyPending: boolean;
  completenessWarning?: string;
}

export interface BalanceSheetSectionRow {
  accountId: string;
  name: string;
  amountPaise: number;
}

export interface BalanceSheetStatement {
  asOfDate: string;
  assets: BalanceSheetSectionRow[];
  totalAssetsPaise: number;
  liabilities: BalanceSheetSectionRow[];
  totalLiabilitiesPaise: number;
  equity: BalanceSheetSectionRow[];
  currentNetProfitPaise: number;
  totalEquityAndProfitPaise: number;
  isBalanced: boolean;
  differencePaise: number;
  completenessWarning?: string;
}

export interface CashFlowStatement {
  startDate: string;
  endDate: string;
  cashInflowsPaise: number;
  cashOutflowsPaise: number;
  netCashFlowPaise: number;
  cashInHandPaise: number;
  bankAndUpiPaise: number;
  totalCashAndBankPaise: number;
  breakdown: ProfitAndLossLine[];
}

export interface BomItemInput {
  materialItemId: string;
  qtyPerBatchMilli: number;
  defaultScrapPctBps?: number;
  notes?: string;
}

export interface CreateBomInput {
  finishedItemId: string;
  name: string;
  outputQtyMilli: number;
  standardLabourPaise?: number;
  standardOverheadPaise?: number;
  notes?: string;
  items: BomItemInput[];
}

export interface UpdateBomInput {
  id: string;
  name: string;
  outputQtyMilli: number;
  standardLabourPaise: number;
  standardOverheadPaise: number;
  notes?: string;
  items: BomItemInput[];
}

export interface BomItemView {
  id: string;
  bomId: string;
  materialItemId: string;
  materialName: string;
  materialSku: string;
  materialUnit: string;
  qtyPerBatchMilli: number;
  defaultScrapPctBps: number;
  currentAvgCostPaise: number;
  physicalStockMilli: number;
  reservedStockMilli: number;
  availableStockMilli: number;
  notes: string;
}

export interface BomRecord {
  id: string;
  finishedItemId: string;
  finishedItemName: string;
  finishedItemSku: string;
  finishedItemUnit: string;
  name: string;
  outputQtyMilli: number;
  standardLabourPaise: number;
  standardOverheadPaise: number;
  notes: string;
  isActive: boolean;
  estimatedMaterialCostPaise: number;
  estimatedUnitCostPaise: number;
  items: BomItemView[];
  createdAt: string;
  updatedAt: string;
}

export interface BomMaterialAvailabilityRow {
  materialItemId: string;
  materialName: string;
  materialSku: string;
  materialUnit: string;
  requiredQtyMilli: number;
  physicalStockMilli: number;
  reservedStockMilli: number;
  availableStockMilli: number;
  shortageMilli: number;
  avgCostPaise: number;
  estimatedCostPaise: number;
}

export interface BomAvailabilityCheck {
  bomId: string;
  plannedQtyMilli: number;
  allMaterialsAvailable: boolean;
  estimatedMaterialCostPaise: number;
  estimatedLabourPaise: number;
  estimatedOverheadPaise: number;
  estimatedTotalCostPaise: number;
  estimatedUnitCostPaise: number;
  materials: BomMaterialAvailabilityRow[];
}

export interface ProductionConsumptionInput {
  materialItemId: string;
  plannedQtyMilli: number;
  actualQtyMilli: number;
  wastageQtyMilli?: number;
}

export interface CreateProductionBatchInput {
  bomId?: string;
  finishedItemId: string;
  batchDate?: string;
  mode?: "DRAFT" | "START_WIP" | "PRODUCE_NOW";
  plannedQtyMilli: number;
  goodQtyMilli?: number;
  wastageQtyMilli?: number;
  damagedQtyMilli?: number;
  scrapQtyMilli?: number;
  scrapRecoveryPaise?: number;
  labourCostPaise?: number;
  overheadCostPaise?: number;
  labourSource?: "ABSORBED_INTERNAL" | "CASH_PAID_DIRECT" | "ACCRUED_LABOUR";
  consumptions: ProductionConsumptionInput[];
  notes?: string;
  idempotencyKey: string;
}

export interface CompleteProductionBatchInput {
  batchId: string;
  goodQtyMilli: number;
  wastageQtyMilli?: number;
  damagedQtyMilli?: number;
  scrapQtyMilli?: number;
  scrapRecoveryPaise?: number;
  labourCostPaise?: number;
  overheadCostPaise?: number;
  labourSource?: "ABSORBED_INTERNAL" | "CASH_PAID_DIRECT" | "ACCRUED_LABOUR";
  completionDate?: string;
  notes?: string;
}

export interface ProductionConsumptionRecord {
  id: string;
  batchId: string;
  materialItemId: string;
  materialName: string;
  materialSku: string;
  materialUnit: string;
  plannedQtyMilli: number;
  actualQtyMilli: number;
  wastageQtyMilli: number;
  unitCostPaise: number;
  totalCostPaise: number;
}

export interface ProductionBatchRecord {
  id: string;
  batchNo: string;
  bomId?: string;
  finishedItemId: string;
  finishedItemName: string;
  finishedItemSku: string;
  finishedItemUnit: string;
  batchDate: string;
  status: string;
  plannedQtyMilli: number;
  goodQtyMilli: number;
  wastageQtyMilli: number;
  damagedQtyMilli: number;
  scrapQtyMilli: number;
  scrapRecoveryPaise: number;
  estimatedMaterialCostPaise: number;
  actualMaterialCostPaise: number;
  labourCostPaise: number;
  overheadCostPaise: number;
  totalActualCostPaise: number;
  unitFinishedCostPaise: number;
  labourSource: string;
  isReversed: boolean;
  notes: string;
  consumptions: ProductionConsumptionRecord[];
  createdAt: string;
  updatedAt: string;
}

export interface ProductPriceContext {
  itemId: string;
  itemName: string;
  sku: string;
  unit: string;
  hsnCode: string;
  defaultGstBps: number;
  defaultSellPricePaise: number;
  avgCostPaise: number;
  physicalStockMilli: number;
  reservedStockMilli: number;
  availableStockMilli: number;
  lastCustomerPricePaise?: number;
  lastCustomerSaleDate?: string;
  lastCustomerTxId?: string;
}

export interface OrderItemInput {
  itemId?: string;
  name: string;
  orderedQtyMilli: number;
  agreedPricePaise: number;
  hsnCode?: string;
}

export interface CreateOrderInput {
  customerId: string;
  orderDate?: string;
  expectedDeliveryDate?: string;
  reserveStock: boolean;
  advancePaidPaise?: number;
  advancePaymentMethod?: string;
  items: OrderItemInput[];
  notes?: string;
  idempotencyKey: string;
}

export interface DispatchOrderItemInput {
  orderItemId: string;
  dispatchQtyMilli: number;
}

export interface DispatchOrderInput {
  orderId: string;
  dispatchDate?: string;
  outwardFreightPaise?: number;
  paidOnDispatchPaise?: number;
  paymentMethod?: string;
  items: DispatchOrderItemInput[];
  notes?: string;
  idempotencyKey: string;
}

export interface CancelOrderInput {
  orderId: string;
  reason?: string;
  refundAdvanceMethod?: string;
}

export interface OrderItemRecord {
  id: string;
  orderId: string;
  itemId?: string;
  name: string;
  orderedQtyMilli: number;
  dispatchedQtyMilli: number;
  remainingQtyMilli: number;
  reservedQtyMilli: number;
  agreedPricePaise: number;
  hsnCode: string;
}

export interface OrderDispatchRecord {
  id: string;
  orderId: string;
  dispatchDate: string;
  saleTransactionId?: string;
  outwardFreightPaise: number;
  deliveryStatus: string;
  deliveredAt?: string;
  notes: string;
  createdAt: string;
}

export interface OrderRecord {
  id: string;
  orderNo: string;
  customerId: string;
  customerName: string;
  orderDate: string;
  expectedDeliveryDate: string;
  status: string;
  reserveStock: boolean;
  totalAmountPaise: number;
  advancePaidPaise: number;
  advancePaymentMethod?: string;
  dispatchedAmountPaise: number;
  notes: string;
  items: OrderItemRecord[];
  dispatches: OrderDispatchRecord[];
  createdAt: string;
  updatedAt: string;
}

export interface StockVerificationItemInput {
  itemId: string;
  systemQtyAtCountMilli: number;
  systemVersionAtCount: number;
  countedQtyMilli: number;
  reason: string;
  notes?: string;
}

export interface CreateStockVerificationInput {
  verificationDate?: string;
  applyNow: boolean;
  authorizedByOwner: boolean;
  notes?: string;
  items: StockVerificationItemInput[];
  idempotencyKey: string;
}

export interface StockVerificationItemView {
  id: string;
  verificationId: string;
  itemId: string;
  itemName: string;
  itemSku: string;
  itemUnit: string;
  systemQtyAtCountMilli: number;
  systemVersionAtCount: number;
  countedQtyMilli: number;
  diffQtyMilli: number;
  unitCostPaise: number;
  varianceValuePaise: number;
  reason: string;
  notes: string;
}

export interface StockVerificationRecord {
  id: string;
  verificationNo: string;
  verificationDate: string;
  status: string;
  totalVariancePaise: number;
  authorizedByOwner: boolean;
  notes: string;
  items: StockVerificationItemView[];
  createdAt: string;
  appliedAt?: string;
}

export interface HealthRulesConfig {
  unusualExpenseMultiplierBps: number;
  unusualExpenseAbsPaise: number;
  lowMarginThresholdBps: number;
  duplicateWindowDays: number;
  scanOnStartup: boolean;
  updatedAt: string;
}

export interface UpdateHealthRulesInput {
  unusualExpenseMultiplierBps: number;
  unusualExpenseAbsPaise: number;
  lowMarginThresholdBps: number;
  duplicateWindowDays: number;
  scanOnStartup: boolean;
}

export interface BusinessHealthIssue {
  id: string;
  scanId: string;
  ruleCode: string;
  severity: "CRITICAL" | "WARNING" | "INFO";
  title: string;
  whatHappened: string;
  whyItMatters: string;
  howToResolve: string;
  entityType: string;
  entityId: string;
  navRoute: string;
  status: "OPEN" | "ACKNOWLEDGED" | "RESOLVED";
  detectedAt: string;
  resolvedAt?: string;
}

// ─── V1.4 Cost Analysis & Purchase/Production Planning Types ───────────────

export interface ComponentCostBreakdownRow {
  materialItemId: string;
  materialName: string;
  sku: string;
  unit: string;
  qtyPerUnitMilli: number;
  scrapPctBps: number;
  effectiveQtyPerUnitMilli: number;
  currentUnitCostPaise: number;
  estimatedCostPerUnitPaise: number;
  shareBps: number;
  costSource: string;
  missingCost: boolean;
}

export interface PurchasePriceHistoryPoint {
  materialItemId: string;
  materialName: string;
  unit: string;
  txDate: string;
  qtyMilli: number;
  unitCostPaise: number;
  reason: string;
  notes: string;
}

export interface BatchCostHistoryPoint {
  batchId: string;
  batchNo: string;
  batchDate: string;
  bomRevisionId?: string | null;
  plannedQtyMilli: number;
  goodQtyMilli: number;
  wastageQtyMilli: number;
  damagedQtyMilli: number;
  estimatedMaterialCostPaise: number;
  actualMaterialCostPaise: number;
  labourCostPaise: number;
  overheadCostPaise: number;
  scrapRecoveryPaise: number;
  totalActualCostPaise: number;
  unitActualCostPaise: number;
  unitEstimatedCostPaise: number;
  variancePaise: number;
}

export interface CostChangeDriver {
  driverType: string;
  itemId?: string | null;
  label: string;
  previousCostPaise: number;
  currentCostPaise: number;
  deltaPaise: number;
  priceEffectPaise: number;
  consumptionEffectPaise: number;
  explanation: string;
}

export interface SellingPriceHistoryPoint {
  txId: string;
  txDate: string;
  customerId: string;
  customerName: string;
  qtyMilli: number;
  sellPricePaise: number;
  discountPaise: number;
  cogsPaise?: number | null;
  grossProfitPaise?: number | null;
  costStatus: string;
}

export interface ProductCostAnalysisResponse {
  itemId: string;
  itemName: string;
  sku: string;
  unit: string;
  itemType: string;
  valuationMethod: string;
  hasBom: boolean;
  bomId?: string | null;
  bomName?: string | null;
  defaultSellPricePaise: number;
  currentStockMilli: number;
  currentAvgCostPaise: number;
  latestEstimatedCostPaise: number;
  estimatedMaterialCostPaise: number;
  estimatedLabourCostPaise: number;
  estimatedOverheadCostPaise: number;
  previousManufacturingCostPaise?: number | null;
  latestActualManufacturingCostPaise?: number | null;
  weightedAvgHistoricalCostPaise?: number | null;
  costChangePaise: number;
  costChangeBps: number;
  comparisonLabel: string;
  costChangeSummary: string;
  hasMissingCosts: boolean;
  missingCostComponents: string[];
  totalSoldQtyMilli: number;
  totalSalesRevenuePaise: number;
  totalAccountingCogsPaise: number;
  actualGrossProfitPaise: number;
  actualGrossMarginBps: number;
  uncostedSalesLines: number;
  estimatedUnitProfitPaise: number;
  estimatedMarginBps: number;
  components: ComponentCostBreakdownRow[];
  costDrivers: CostChangeDriver[];
  batchHistory: BatchCostHistoryPoint[];
  materialPriceHistory: PurchasePriceHistoryPoint[];
  sellingHistory: SellingPriceHistoryPoint[];
}

export interface ProfitSimulationInput {
  estimatedUnitCostPaise: number;
  proposedSellPricePaise: number;
  expectedQtyMilli: number;
  desiredMarginBps?: number;
  desiredProfitPaise?: number;
}

export interface ProfitSimulationResult {
  isEstimate: boolean;
  estimatedUnitCostPaise: number;
  proposedSellPricePaise: number;
  expectedQtyMilli: number;
  unitProfitPaise: number;
  totalRevenuePaise: number;
  totalCostPaise: number;
  totalGrossProfitPaise: number;
  grossMarginBps: number;
  requiredSellPriceForMarginPaise?: number | null;
  requiredSellPriceForProfitPaise?: number | null;
}

export interface GeneratePlanInput {
  customerId?: string;
  productId?: string;
  includeMinStock?: boolean;
  additionalProduction?: Array<{ finishedItemId: string; qtyMilli: number }>;
}

export interface ProductionRequirementRow {
  itemId: string;
  itemName: string;
  sku: string;
  unit: string;
  pendingOrderQtyMilli: number;
  physicalStockMilli: number;
  reservedStockMilli: number;
  reservedForOpenOrdersMilli: number;
  availableStockMilli: number;
  minStockMilli: number;
  plannedOrWipQtyMilli: number;
  simulatedQtyMilli: number;
  netProductionRequiredMilli: number;
  hasBom: boolean;
  bomId?: string | null;
  hasCircularBom: boolean;
  earliestDueDate: string;
  feasibilityStatus: string;
  notes: string;
}

export interface PurchaseSuggestionRow {
  itemId: string;
  itemName: string;
  sku: string;
  unit: string;
  requiredQtyMilli: number;
  expectedWastageMilli: number;
  physicalStockMilli: number;
  reservedStockMilli: number;
  availableStockMilli: number;
  incomingQtyMilli: number;
  minStockMilli: number;
  shortageQtyMilli: number;
  suggestedPurchaseQtyMilli: number;
  latestPurchasePricePaise: number;
  estimatedPurchaseCostPaise: number;
  missingCost: boolean;
  preferredSupplierId?: string | null;
  preferredSupplierName: string;
  urgency: string;
  requiredDate: string;
  earliestIncomingDate: string;
  reason: string;
  contributingProducts: string[];
}

export interface PlanningResult {
  generatedAt: string;
  stateFingerprint: string;
  includeMinStock: boolean;
  totalPendingOrdersCount: number;
  totalEstimatedPurchaseBudgetPaise: number;
  missingCostItemsCount: number;
  warnings: string[];
  productionRequirements: ProductionRequirementRow[];
  purchaseSuggestions: PurchaseSuggestionRow[];
}

export interface PlanStalenessCheck {
  isStale: boolean;
  currentFingerprint: string;
  reasons: string[];
}

export interface CreateIncomingSupplyInput {
  referenceNo?: string;
  supplierId?: string;
  itemId: string;
  orderedQtyMilli: number;
  expectedUnitCostPaise?: number;
  expectedDate?: string;
  leadTimeDays?: number;
  notes?: string;
  idempotencyKey: string;
}

export interface IncomingSupplyRecord {
  id: string;
  referenceNo: string;
  supplierId?: string | null;
  supplierName: string;
  itemId: string;
  itemName: string;
  unit: string;
  orderedQtyMilli: number;
  receivedQtyMilli: number;
  remainingQtyMilli: number;
  expectedUnitCostPaise: number;
  expectedDate: string;
  leadTimeDays: number;
  status: string;
  notes: string;
  createdAt: string;
}

export interface CreatePurchaseDraftInput {
  supplierId?: string;
  planFingerprint?: string;
  notes?: string;
  idempotencyKey: string;
  items: Array<{
    itemId: string;
    suggestedQtyMilli: number;
    estimatedUnitCostPaise?: number;
    reason?: string;
    requiredDate?: string;
  }>;
}

export interface PurchaseDraftItemRecord {
  id: string;
  itemId: string;
  itemName: string;
  suggestedQtyMilli: number;
  estimatedUnitCostPaise: number;
  estimatedTotalPaise: number;
  reason: string;
  requiredDate: string;
}

export interface PurchaseDraftRecord {
  id: string;
  draftNo: string;
  supplierId?: string | null;
  supplierName: string;
  planFingerprint: string;
  status: string;
  totalEstimatedPaise: number;
  notes: string;
  createdAt: string;
  items: PurchaseDraftItemRecord[];
}

export interface CreateProductionPlanDraftInput {
  bomId: string;
  plannedQtyMilli: number;
  batchDate?: string;
  notes?: string;
  idempotencyKey: string;
}

export interface BusinessHealthScanResult {
  scanId: string;
  scannedAt: string;
  healthScore: number;
  criticalCount: number;
  warningCount: number;
  infoCount: number;
  openCount: number;
  issues: BusinessHealthIssue[];
}

export interface QuickHealthPulse {
  criticalCount: number;
  warningCount: number;
  infoCount: number;
  balanceMismatches: number;
  unbalancedJournals: number;
  gstPolicyPending: boolean;
}

// ─── Precision Formatting & Parsing Helpers ────────────────────────────────

/** Format paise as Indian rupee string: ₹1,23,456.78 */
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

/** Parse rupee string or number into integer paise (exact decimal half-up at 2 decimals) */
export function rupeesToPaise(val: string | number): number {
  return parseScaledDecimal(val, 2);
}

export function paiseToRupeesInput(paise: number): string {
  return (paise / 100).toFixed(2).replace(/\.00$/, "");
}

/**
 * Compute async Rate autofill without clobbering user edits or an active focused Rate field.
 */
export function resolveAsyncAutofillPrice(opts: {
  currentPrice: string;
  initialAutoPrice: string;
  resolvedPricePaise: number;
  priceEdited?: boolean;
  priceRowTag?: string;
  allowAutofill?: boolean;
  formatPaise?: (paise: number) => string;
}): string {
  const {
    currentPrice,
    initialAutoPrice,
    resolvedPricePaise,
    priceEdited = false,
    priceRowTag,
    allowAutofill = true,
    formatPaise = (p) => (p / 100).toFixed(2),
  } = opts;
  const isFocused =
    Boolean(priceRowTag) &&
    typeof document !== "undefined" &&
    document.activeElement instanceof HTMLElement &&
    document.activeElement.dataset.priceRow === priceRowTag;
  if (!allowAutofill || resolvedPricePaise <= 0 || priceEdited || isFocused) {
    return currentPrice;
  }
  if (currentPrice !== "" && currentPrice !== initialAutoPrice) {
    return currentPrice;
  }
  return formatPaise(resolvedPricePaise);
}

/** Parse unit quantity string into milli-units (1.5 -> 1500, exact decimal half-up at 3 decimals) */
export function parseQtyMilli(val: string | number): number {
  return parseScaledDecimal(val, 3);
}

/** Format milli-units dropping trailing zeros (1500 -> "1.5") */
export function formatMilli(milli: number): string {
  const val = milli / 1000;
  if (Number.isInteger(val)) return String(val);
  return val.toFixed(3).replace(/\.?0+$/, "");
}

/** Exact integer line subtotal in paise (mirrors Rust calc_line_amount_paise) */
export function calcLineAmountPaise(qtyMilli: number, pricePaise: number): number {
  if (qtyMilli <= 0 || pricePaise <= 0) return 0;
  return Math.floor((qtyMilli * pricePaise + 500) / 1000);
}

/** Exact tax calculation in paise (mirrors Rust calc_tax_paise) */
export function calcTaxPaise(subtotalPaise: number, rateBps: number): number {
  if (subtotalPaise <= 0 || rateBps <= 0) return 0;
  return Math.floor((subtotalPaise * rateBps + 5000) / 10000);
}

/** Indian Number-to-Words converter matching Rust `number_to_words_indian` */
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
      return r > 0 ? `${ones[Math.floor(num / 100)]} HUNDRED AND ${convert(r)}` : `${ones[Math.floor(num / 100)]} HUNDRED`;
    }
    if (num < 100_000) {
      const r = num % 1000;
      return r > 0 ? `${convert(Math.floor(num / 1000))} THOUSAND ${convert(r)}` : `${convert(Math.floor(num / 1000))} THOUSAND`;
    }
    if (num < 10_000_000) {
      const r = num % 100_000;
      return r > 0 ? `${convert(Math.floor(num / 100_000))} LAKH ${convert(r)}` : `${convert(Math.floor(num / 100_000))} LAKH`;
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

export function downloadExportResult(result: ExportResult) {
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
