<div align="center">
  <img src="src-tauri/icons/128x128@2x.png" alt="Hisab Logo" width="88" height="88" />
  <h1>Hisab</h1>
  <p><strong>Business Made Simple.</strong></p>

  <p>
    <a href="https://github.com/Manthan-13521/HisabX/releases/tag/v1.0.5">
      <img src="https://img.shields.io/badge/Version-v1.0.5--pilot-6366f1?style=flat-square" alt="Version v1.0.5" />
    </a>
    <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0ea5e9?style=flat-square" alt="Windows x64" />
    <img src="https://img.shields.io/badge/Storage-Offline--First%20SQLite-10b981?style=flat-square" alt="Offline-First" />
    <img src="https://img.shields.io/badge/Cloud-Google%20Drive%20%26%20Cloudflare%20R2-f59e0b?style=flat-square" alt="Cloud Backup" />
  </p>

  <p>
    <a href="https://github.com/Manthan-13521/HisabX/releases/download/v1.0.5/Hisab_1.0.5_x64-setup.exe">
      <img src="https://img.shields.io/badge/Download%20Hisab%20for%20Windows-7.13%20MiB%20(.exe)-2563eb?style=for-the-badge&logo=windows&logoColor=white" alt="Download Hisab for Windows" />
    </a>
  </p>
  <p>
    <sub>
      <strong>7.13 MiB</strong> · Controlled-Pilot Prerelease · Windows 10/11 (64-bit) Installer<br />
      No Git, Rust, Node.js, PowerShell, or coding tools required ·
      <a href="https://github.com/Manthan-13521/HisabX/releases/download/v1.0.5/Hisab_1.0.5_x64-setup.exe.sha256">SHA-256 Checksum</a> ·
      <a href="https://github.com/Manthan-13521/HisabX/releases/tag/v1.0.5">Release Notes</a>
    </sub>
  </p>
</div>

---

**Hisab** is a fast, lightweight, offline-first Windows accounting and business management desktop application built for shopkeepers, wholesalers, distributors, and small businesses. Every customer balance, supplier payable, invoice, receipt, and ledger entry works instantly offline on your computer, with optional encrypted backups to your own **Google Drive** or **Cloudflare R2** storage.

---

## Screenshots

<p align="center">
  <img src="docs/images/dashboard.png" alt="Hisab Dashboard" width="49%" />
  <img src="docs/images/customers.png" alt="Customers and Ledgers" width="49%" />
</p>
<p align="center">
  <img src="docs/images/analysis.png" alt="Business Financial Analysis" width="49%" />
  <img src="docs/images/cloud-backup.png" alt="Local and Cloud Backups" width="49%" />
</p>
<p align="center"><sub>Captured from synthetic QA business data. No real business records or credentials are shown.</sub></p>

---

## Everything Your Business Needs

- **Customers & Suppliers:** Track receivables, payables, opening balances, and complete party ledgers in one unified directory.
- **Sales, Purchases & Inventory Costs:** Record products sent and received with quantities, rates, discounts, optional item cost tracking, and product catalogue autocomplete.
- **Payments & Expenses:** Log `Cash`, `UPI`, and `Bank` payments, reversals, duplicate-payment protection, and business expenses.
- **GST & Non-GST Invoices:** Generate clean printable and exportable invoices directly from transactions or standalone billing.
- **Payroll & Attendance:** Maintain worker salaries, daily attendance registers, advances, and exact wage payments.
- **Financial Analysis:** Review Profit & Loss (accrual) vs. actual Cash Flow, Trial Balance integrity, receivables/payables, and expense breakdowns.
- **PDF & Excel Exports:** Native, formatted PDF statements and `.xlsx` spreadsheets generated locally without needing internet access.
- **Automatic Attachment Compression:** Photos of bills and receipts are automatically compressed (WebP) and deduplicated to save disk space while keeping PDFs intact.
- **Encrypted Cloud Backup (Google Drive & Cloudflare R2):** AES-256-GCM encrypted backups protected by your own portable recovery password. Automatic **once-daily** sync skips unchanged data, retries after offline failures, lets you toggle **Include Attachments in Cloud Backups** ON/OFF, displays live **Storage Usage** in Settings, and keeps the latest **2** verified backups per provider alongside **3** local recovery backups and **3** pre-restore snapshots.
- **Permanent Data Cleanup with Financial Protection:** Trim old settled historical records before a cutoff date while automatically consolidating opening balances and blocking unsafe deletions that would break accounting parity.
- **Disaster Recovery & New-Computer Migration:** Restore your entire business directly from Google Drive or Cloudflare R2 on a brand-new Windows PC with zero financial drift.
- **100% Offline-First:** All day-to-day billing, accounting, and reporting work smoothly without an internet connection.

---

## Simple Installation Instructions

No programming tools or technical setup are required:

1. **Click [Download Hisab for Windows](https://github.com/Manthan-13521/HisabX/releases/download/v1.0.5/Hisab_1.0.5_x64-setup.exe)** above.
2. **Open the downloaded installer** (`Hisab_1.0.5_x64-setup.exe`).
3. Click **Install**. On a new PC, setup uses your Windows account, adds desktop and Start menu shortcuts and opens Hisab automatically.

If you already have Hisab, back up your data and close the app before upgrading. Setup may ask how to update the existing installation. Windows security checks and WebView2 setup may appear separately.

**Keep the pre-upgrade backup.** Versions 1.0.4 and 1.0.5 use schema 24. Versions before 1.0.4 cannot open that database.

### Optional daily entry with an AI assistant

Go to **Business Settings → Security → Install AI skill** on first use or after updating. This refreshes unchanged 1.0.4 copies and preserves your edits. Restart Codex, Claude Code or Antigravity under the same Windows account. For an assistant on another device, give it [SKILL.md](skills/hisab-daily-entry/SKILL.md) separately. The skill contains instructions only. You control screen access and which sheets you share. Use **Remove skill** in the same panel before uninstalling Hisab if you want to remove the instructions.

Provide a dated sheet with customer names and preferably five-digit IDs. With a matching ID, minor name variations are fine. Without an ID, only a unique exact name qualifies. Automatic mode uses cash for a blank payment method. Review mode shows proposed cash and customer matches for approval before saving. Unclear or duplicate rows should pause the batch. Check saved transactions in **Entry → Today**. Review is recommended for the first sheet.

### System Requirements & Controlled-Pilot Notice

- **Supported OS:** Windows 10 or Windows 11 (64-bit / x64). Edge WebView2 Runtime is built into modern Windows.
- **Installer Checksum (SHA-256):** Always verify against [Hisab_1.0.5_x64-setup.exe.sha256](https://github.com/Manthan-13521/HisabX/releases/download/v1.0.5/Hisab_1.0.5_x64-setup.exe.sha256) on the `v1.0.5` release (`b8f02e65fe5aaffb777450a925cee6ab915af5ad9874e51dd9295ee9658c4750`).
- **Unsigned Installer Warning:** This `v1.0.5` installer is currently unsigned (Authenticode code signing is an external release step). Windows SmartScreen may show *"Windows protected your PC"*. Verify the file SHA-256 matches the checksum above, then click **More info -> Run anyway**.
- **Controlled-Pilot Prerelease Status:** Earlier builds were exercised under Windows 11 ARM x64 emulation. Windows acceptance of 1.0.5, live assistant operation and Authenticode signing remain pending.

---

## Backup & Recovery Instructions

### 1. Set Your Portable Recovery Password
In **Business Settings -> Cloud Backup**:
1. Enter an 8+ character **Portable Cloud Recovery Password** and click **Save Key**.
2. **Write down or store a copy offline** (for example, in a password manager or locked safe). Your cloud backups are encrypted with AES-256-GCM using this key—without it, cloud backups cannot be decrypted on a new computer.

### 2. Connect Google Drive
1. Under **Google Drive**, enter your Google Desktop OAuth Client ID (and Client Secret if required; see [Cloud Backup Setup](docs/CLOUD_BACKUP_SETUP.md)).
2. Click **Sign in with Google Drive** and approve access in your browser. Hisab uses the restricted `drive.file` scope and can only access its own dedicated backup folder.

### 3. Connect Cloudflare R2
1. Under **Cloudflare R2**, enter your **Cloudflare Account ID**, private **Bucket Name**, **R2 Access Key ID**, and **R2 Secret Access Key** (*Object Read & Write* scoped to your backup bucket).
2. Click **Test & Connect R2**.

### 4. Automatic & Manual Backups
- **Manual:** Click **Back Up Now** at any time to encrypt, upload, and verify checksums immediately.
- **Automatic:** By default, Hisab runs **once daily** when business data or backup settings have changed (catching up automatically on next open if closed at the scheduled time, with no duplicate same-day auto-backups). Failed uploads while offline are queued and retried independently once connectivity returns. Each cloud provider retains strictly the latest **2** verified backups.
- **Include Attachments in Cloud Backups:** Enabled by default (**ON**) so your database, committed attachments, PDFs, and thumbnails are backed up. You can toggle it **OFF** in **Business Settings -> Backup Settings** to upload compact **DB-only** cloud backups while preserving all local files and full local backups. Turning it back **ON** later automatically includes all accumulated attachments in the next backup.
- **Live Storage Usage:** View measured local SQLite DB, deduplicated attachment, thumbnail, total active data (with vs. without attachments), latest encrypted cloud archive size, Google Drive usage, Cloudflare R2 usage, and last successful backup timestamp directly under **Business Settings**.

### 5. Restore Data on a New Computer
1. Install and open **Hisab** on the new Windows PC.
2. On the login screen, click **Recover Business from Cloud Backup**.
3. Choose **Google Drive** (sign in) or **Cloudflare R2** (enter Account ID, Private Bucket Name, Access Key ID, Secret Access Key), then click **Discover Cloud Backups**.
4. Select the backup generation you want to restore, enter your **Portable Cloud Recovery Password**, type **`RESTORE`**, and click **Restore from Cloud**.
5. Sign in with your business PIN once recovery finishes.

### 6. Resume Automatic Backups After Recovery
- Your cloud recovery password stays in your previous computer's Windows Credential Manager and is not copied automatically to a new PC.
- Right after recovering onto a new PC, Hisab shows **`Required`** next to *Portable Cloud Recovery Password*. Open **Business Settings -> Cloud Backup**, re-enter your recovery password, and click **Save Key** (plus **Test & Connect R2** if using R2) so the badge turns **`Configured`** and automatic daily backups resume.

### 7. Safely Updating Hisab
- Download the newer `Hisab_*_x64-setup.exe` release and run it directly without deleting your business folder (`%LOCALAPPDATA%\com.hisab.business`).
- Your SQLite database, receipt attachments, and Windows Credential Manager secrets remain preserved across upgrades, and Hisab retains automatic local safety backups before applying changes.

### Important Storage Ceiling & Attachment Mode Options
- Compressed cloud archives are capped at **1 GiB** per archive for transfer and reliability safety.
- Because images and PDFs do not shrink much further, heavy daily attachment usage (e.g., 300 records/day with 100% attachments) can reach the 1 GiB cloud archive limit in **1.46–3.19 months** (vs. **14.50–31.65 months** at 10% attachment density).
- Heavy-attachment businesses can switch **Include Attachments in Cloud Backups** **OFF** in **Business Settings** for compact **DB-only** cloud backups (preserving all accounting records, balances, local attachment files, and full local backups) and/or run periodic historical cleanup for older settled years.

---

## Verified Testing Results & Current Limitations

| Area | Verification Summary |
| --- | --- |
| Automated Regression | **91** Rust integration/unit tests passed sequentially (`12` opt-in long-stress/live suites) · **26** Vitest frontend tests passed · TypeScript `--noEmit` clean |
| Scale & 10-Year Durability | 10-year adaptive campaign passed (**2,790,000** cumulative created, **1,589,736** cleanly deleted, **1,135,977** remaining operational records, **1,000** unique images, `₹0.00` financial drift, `2.10 GiB` compacted DB, `809.5 MB` final encrypted archive) |
| Live Google Drive & Cloudflare R2 | Independently verified 10-year multi-generation rotation (`2` active retained, **3.18 GB / 10 GB** combined across Drive + R2), streaming resumable/chunked large-archive transfers (`8 MiB` Drive / `5 MiB` R2), offline failure queuing & retry, simultaneous dual-provider isolation, permanent cutoff cleanup sync, and stale/corrupted archive restore protection; once-daily scheduler, `Include Attachments in Cloud Backups` toggle, and live Storage Usage verified via Rust integration + Windows x64 smoke suite |
| Fresh-Profile Disaster Recovery | Fresh Windows profiles recovered `v1` (login screen) and `v2` (in-app) from both Google Drive and Cloudflare R2 with **0 paise drift** across all **38** SQLite tables, verified attachment SHA-256 fingerprints, post-recovery transactions, and subsequent `v3` backups |
| Remaining Limitations | Bare-metal Intel/AMD Windows PC smoke test pending (ARM VM x64 emulation verified) · Installer Authenticode signing pending · Read-Only R2 token connects during bucket listing and fails safely at upload |

---

## Documentation & Reports

- [Developer Build & Test Guide](docs/DEVELOPER_GUIDE.md) — source setup, prerequisites, Cargo/Vitest commands, and project structure
- [Cloud Backup Setup Guide](docs/CLOUD_BACKUP_SETUP.md) — creating a Google OAuth Desktop client or scoped Cloudflare R2 bucket
- [Architecture Overview](docs/ARCHITECTURE.md) & [Database Schema](docs/DATABASE_SCHEMA.md)
- [Accounting Logic Audit Report](docs/reports/ACCOUNTING_AUDIT_REPORT.md) — independent double-entry, accrual P&L vs. cash flow, and GST audit
- [Smart Data Management & Cloud DR Report](docs/reports/SMART_DATA_MANAGEMENT_REPORT.md) — full live Google Drive, Cloudflare R2, dual-provider, and recovery audit logs
- [Verification & Release Report](docs/VERIFICATION_AND_RELEASE_REPORT.md)
