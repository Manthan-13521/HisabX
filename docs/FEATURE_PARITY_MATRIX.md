# AquaSync Business Desktop V1 — Feature Parity Matrix

**Audited Source:** `/Users/manthanjaiswal/AquaSync` (Next.js 16.2.1 + React 19 + MongoDB/Mongoose)  
**Target Desktop Stack:** Tauri 2 + React + TypeScript + Vite + Rust + SQLite (bundled `rusqlite` / SQLite WAL)  
**Audit Date:** 2026-11-29  
**Scope:** Single-business offline Windows Desktop V1 (`Business Suite` only).

---

## 1. Scope & Exclusions

| Included (Business Suite V1) | Explicitly Excluded |
| --- | --- |
| Single-account offline login (`business` / `6250` provisioned at first run) | Swimming Pool module (`/pool/*`, `/api/pool/*`, `Pool*` models) |
| Business Command Center (Dashboard) | Hostel module (`/hostel/*`, `/api/hostel/*`, `Hostel*` models) |
| Customers list, search, date filters, "Has Dues" filter, exports | Kirana / Grocery module (`/kirana/*`, `/api/kirana/*`) |
| Customer Detail ledger, Sale/Payment modals, inline receipt attachments, exports | Gym / SaaS Subscriptions / Razorpay / Quotas / Trial Banners |
| Sales Ledger (Sent & Received, multi-item, transport, inline paidAmount) | Multi-tenancy / Superadmin / Registration / Forgot Password OTP |
| Financial Ledger / Payments (Cash & UPI, Received & Paid, receipt attachments) | Ads (`AdProvider`, `TopStripAd`, `NativeAdSlot`), FeedbackWidget |
| Workforce / Labour (Staff, Daily Attendance, Bulk Attendance, Wages, Advances, 3-mo Summary, Vehicle Management) | WhatsApp / Twilio / Nodemailer / AWS S3 / Cloudinary / Redis / QStash |
| Enterprise Inventory / Stock (Products, SKU, Status KPIs, Stock IN/OUT with optimistic concurrency & movement history) | OCR, face-api, mapbox-gl, AI features |
| Analytics / Business Intelligence (7d/30d/yearly trends, yearly bar chart, top customers, top products pie, payment methods, health indicators) | Cloud sync / online telemetry (Sentry, Vercel Analytics) |
| GST Tax Invoice Generator (Read-only business details, searchable customer & vehicle dropdowns, HSN, CGST/SGST/IGST, Indian number-to-words, A4 print & offline PDF) | Separate books / multi-user roles / dual passwords |
| Settings (Enterprise profile edit w/ GST validation, Theme toggle, Security/Password change, Backup & Restore, Integrity diagnostics) | — |

---

## 2. Complete Page, Action & API Parity Matrix

| # | Area | Original Web Implementation | Desktop Implementation Plan | Automated / Windows Test Target |
| --- | --- | --- | --- | --- |
| 1 | **Authentication & Session** | NextAuth credentials (`lib/auth.ts`, `resolveUser`, `requireBusinessId`) | Offline single-account auth (`business`), first-run provisioned Argon2id hash (`6250`), rate limiting & lockout, secure Rust session token, logout, password change, weak-password advisory banner | Unit + Integration + Windows E2E |
| 2 | **App Shell & Navigation** | `admin/layout.tsx`, `BusinessSidebar.tsx`, `BusinessTopbar.tsx`, `MobileDrawer.tsx`, `ThemeToggle.tsx`, `CalculatorWidget.tsx` | React Router / Shell with collapsible sidebar (9 nav items: Dashboard, Customers, Sales, Payments, Labour, Stock, Analytics, Invoice, Settings), topbar w/ Calculator widget, Light/Dark/System theme persistence | Vitest + Windows UI E2E |
| 3 | **Dashboard** | `admin/dashboard/page.tsx`, `GET /api/business/analytics`, `analyticsService.ts` | 4 KPI cards (Today's Gross, Monthly Revenue, Total Receivables, Yearly Performance), Recent Sales table (with View Ledger link), Recent Payments list, Live Low-Stock Alert card (replaces hardcoded "4 items" web bug) with Review Stock link | Rust financial tests + UI tests |
| 4 | **Customers List** | `admin/customers/page.tsx`, `GET/POST /api/business/customers`, `lib/businessCustomerFilter.ts` | Paginated/virtualized customer table (25/page or virtual scroll), debounced prefix search (name, phone, businessName), `All Profiles` / `Has Dues` tabs, `DateRangePickerPopover` (Last 30/90/180d, This FY, All Time, Custom), Add Customer modal, Export PDF & Excel (`.xlsx`), Details link | Unit + 25k load test + Export verification |
| 5 | **Customer Detail & Ledger** | `admin/customers/[customerId]/page.tsx`, `GET/PATCH /api/business/customers/[customerId]`, `GET/PATCH /api/business/transactions`, `GET /api/business/transactions/export` | 5 Metric cards (`Product Sent`, `Product Received`, `Payment Received`, `Payment Given`, `Current Balance`), Editable Business Details card, Account Ledger table (multi-item rowSpan, inline sale payments highlighted, receipt preview/attach), `DateRangePickerPopover` w/ `Only Payments` toggle, Add Sale modal, Add Payment modal, Download PDF & Excel statement | Financial reconciliation + Attachment tests + Export parity |
| 6 | **Sales Ledger** | `admin/sales/page.tsx`, `GET/POST /api/business/sales` | Sales table (Date, Customer, Items count, Type Sent/Received, Total Amount, Paid Amt, Balance, Details link/modal), New Sale Entry modal (multi-item add/remove, qty, price, transport cost, inline paidAmount, date, receipt attachment, idempotency key) | Unit + Transaction atomicity + 1M load test |
| 7 | **Payments / Cashflow Ledger** | `admin/payments/page.tsx`, `GET/POST /api/business/payments`, `lib/shared/cashflow.ts` | Cashflow summary cards (`Total Receipts`, `Total Disbursements` via canonical `classifyCashflow`), Payments table (includes standalone `PAYMENT` and `SALE` with `paidAmount > 0`), Record Payment modal (Cash/UPI, Receive/Give, date, notes, receipt attachment), post-creation receipt attach | Cashflow reconciliation + Attachment durability |
| 8 | **Labour & Vehicles** | `admin/labour/page.tsx`, `components/admin/labour/*`, `/api/business/labour/*`, `/api/business/attendance`, `/api/business/vehicles` | 5 Summary cards (`Total Staff`, `Present Today`, `Total Paid`, `Total Advance`, `Total Due`), Search + Bulk select & `Mark Attendance` present, Expandable `LabourRow` (Mark Present/Absent, Advance modal, Pay wage input, lazy-loaded 3-month summary), Hire Staff modal, Vehicle Management collapsible section (Add/Delete vehicle w/ normalized plate deduplication). Full history retained (removes web 90-day auto-delete bug). | Unit + 250k labour load test + Payroll reconciliation |
| 9 | **Inventory / Stock** | `admin/stock/page.tsx`, `StockClientView.tsx`, `stock/actions.ts`, `lib/stockHelper.ts`, `/api/business/stock` | 4 KPI cards (`Total Products`, `Healthy`, `Low Stock`, `Out Of Stock`) + Today's Consumption, Search by name/SKU/category, Product cards with `IN`/`OUT` modals (with StockReason selector & notes), `+ Add Product` modal, Movement History drawer/tab, optimistic concurrency (`version`), non-negative stock check | Unit + Concurrency + 50k items / 1M movements test |
| 10 | **Analytics (BI)** | `admin/analytics/page.tsx`, `GET /api/business/analytics/advanced`, `services/analyticsService.ts` | Timeframe switcher (`7d`, `30d`, `yearly`), 6 Metric cards (Revenue, Expenses, Net Profit, Receivables, Payables, Cash Flow w/ In & Out), Revenue & Profit AreaChart, Yearly Performance BarChart, Customer Insights (Top 5 Revenue, Highest Pending), Product Analytics PieChart, Payment Analytics (Received, Given, Methods breakdown), Business Health bars (Profit Margin, Receivable Ratio, Cash Flow Status) | Financial parity + Load test (<500ms target) |
| 11 | **GST Tax Invoice** | `admin/invoice/page.tsx` | Business Details (read-only from Settings DB + editable subtitle `bdesc`), Searchable Customer dropdown (auto-fill name, business, split address, GST), Invoice metadata (Invoice No., Date, DC No., Order No., Searchable Vehicle dropdown, Way Bill No.), Dynamic Product table (`#`, Description, HSN, Qty, Rate, Amount), Tax Rates (CGST %, SGST %, IGST %), Bank Details (persisted in local DB), A4 Preview + Print + Offline PDF save | Unit + Tax/Words calculation + Windows Print/PDF test |
| 12 | **Settings, Backups & Security** | `admin/settings/page.tsx`, `GET/PUT /api/business/info`, `lib/services/businessProfileService.ts` | Enterprise Overview (view/edit Name, Phone, GST w/ 15-char Indian GST regex, Address; locked Slug), Display Theme (`light`/`dark`/`system`), Account Security (Change Password), Data Management (Manual Backup, Auto Daily Backup config, External Drive destination, Manifest verification & Restore w/ temp validation, JSON/Excel full export), Database Integrity & Storage diagnostics | Backup/Restore + Failure Injection + Windows Restart |
| 13 | **Attachments & Receipts** | `POST /api/business/upload`, `PATCH /api/business/transactions` | Managed local attachment store outside install dir (`%LOCALAPPDATA%/AquaSyncBusiness/attachments/`), SHA-256 content-addressed / safe filenames, magic-byte + MIME validation (PNG, JPEG, WebP, GIF, PDF, max 5MB configurable), thumbnail generation, crash-safe staging, orphan/missing reconciliation, built-in modal viewer & safe OS open | Durability + Crash recovery + Windows test |

---

## 3. Identified Web Defects to Fix in Desktop V1

1. **`analytics/advanced` `paymentsGiven` omission**: `getRevenueForDateRange` only matched `transactionType = 'paid'`, missing `'sent'` if present on `PAYMENT` rows. Desktop SQLite queries will match `transactionType IN ('paid', 'sent')` consistently with `classifyCashflow`.
2. **`FileReader` `finally` race in `payments/page.tsx` & `customers/[customerId]/page.tsx`**: Web UI reset `uploadingTxnId` before `reader.onload` finished. Desktop uses direct file bytes / Tauri file dialog or properly awaited `arrayBuffer()`.
3. **Dashboard hardcoded `"4 items"` inventory alert & dead buttons**: Desktop queries actual low-stock + out-of-stock count from SQLite and wires `View Ledger` and `Review Stock` navigation.
4. **90-day destructive cleanup in `attendance` & `labour/payments`**: Removed in Desktop so historical payroll and attendance records are never silently purged.
5. **Currency float precision**: Web used IEEE-754 floats with `normalizeMoney`. Desktop represents all monetary values in integer **paise** (`i64`) in Rust and SQLite, and fixed-precision `i64` milli-units (scale 1000) for quantities and basis points (`i64`) for tax rates.
6. **Customer & Transactions Exports**: Web capped at 10,000 rows in memory. Desktop uses streaming/chunked CSV/XLSX/PDF generation without loading entire massive tables into RAM.

---

## 4. Audit Verification & Parity Fixes Completed (Pre-Codex Handoff)

All desktop pages (`Login`, `Dashboard`, `Customers`, `CustomerDetail`, `Sales`, `Payments`, `Labour`, `Stock`, `Analytics`, `Invoice`, `Settings`) were re-audited line-by-line against `/Users/manthanjaiswal/AquaSync` and updated:

1. **Customers List PDF Export (`src-tauri/src/services/exports.rs`, `src/pages/CustomersPage.tsx`):** Implemented `cmd_export_customers_pdf` generating multi-page PDF directory + aggregate balance totals alongside Excel export, with 250 ms search debounce and `startDate > endDate` validation guard.
2. **Customer Detail Ledger Pagination (`src/pages/CustomerDetailPage.tsx`):** Added Prev/Next ledger pagination (`page`, `totalPages`, `total`) so all customer transactions beyond page 1 remain accessible alongside date/`Only Payments` filters and PDF/Excel statements.
3. **25k+ Customer Dropdown Scalability (`src/components/CustomerSearchSelect.tsx`):** Replaced truncated 1,000-row `<select>` lists on Sales, Payments, and Invoice pages with a debounced prefix-search selector (`cmd_list_customers`, `limit: 50`).
4. **Sales & Payments Ledger Completeness (`src/pages/SalesPage.tsx`, `src/pages/PaymentsPage.tsx`):** Added Sale Detail inspection modal (items breakdown, transport cost, inline settlement, balance, receipt viewer link), canonical `Inline Sale Disbursement` cashflow badge on Payments, and Prev/Next pagination on Payments.
5. **Labour & Stock Full CRUD (`src/pages/LabourPage.tsx`, `src/pages/StockPage.tsx`):** Added Edit Staff modal (`cmd_update_labour_staff`), Archive Staff action (`cmd_archive_labour_staff`), Role presets + `"Other"` custom role, Edit Product modal (`cmd_update_inventory_item`), 4-tier stock health badges (`Healthy`, `Near Minimum`, `Low Stock`, `Out Of Stock`), unit `<datalist>` presets, and pagination on Stock products & movement history.
6. **Analytics, Invoice A4 Print & Settings Full JSON Export (`src/pages/AnalyticsPage.tsx`, `src/pages/InvoicePage.tsx`, `src/pages/SettingsPage.tsx`, `src/index.css`):** Exposed `leastPerformingProducts`, added toggleable `#a4-invoice` A4 HTML print preview with `@media print` isolation + GST tax summary + bank details + Indian number-to-words, and added `cmd_export_full_json` button in Settings.

> **Status Note:** Source code parity and automated backend/UI suites are verified on macOS; interactive Windows 11 VM execution remains pending Codex/manual QA (blocked from this terminal by macOS `OSStatus error -1743`).
