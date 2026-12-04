# Hisab Desktop — Automatic Dual Cloud Backup & Disaster Recovery Setup

Hisab encrypts every cloud backup locally using **AES-256-GCM + Argon2id** (`HISABENC` `.hisab.enc` archive) before uploading independently to **Google Drive** (keeping the latest **2**) and **Cloudflare R2** (keeping the latest **2**), while preserving **3** local backups and **3** local pre-restore snapshots.

## 1. Set Your Portable Cloud Recovery Password

1. Open **Business Settings → Cloud Backup & Recovery**.
2. Set a strong **Portable Cloud Recovery Password** (at least 8 characters).
3. **Store a copy offline** (printed sheet, password manager, or sealed safe). This password is **not** tied to your laptop — you will use it to decrypt backups on a brand-new computer.

---

## 2. Connecting Google Drive (`drive.file` scope)

No Google OAuth client secrets are embedded in the Hisab source code or installer.

1. In [Google Cloud Console](https://console.cloud.google.com/):
   - Create/select a project and enable the **Google Drive API**.
   - Configure the **OAuth consent screen** (External or Internal) and add scope:
     - `https://www.googleapis.com/auth/drive.file` (minimum scope: allows Hisab to access only files it created inside `"Hisab Business Backups"`).
   - Under **APIs & Services → Credentials → Create Credentials → OAuth client ID**, choose **Desktop app**.
   - Copy the **Client ID** (and **Client Secret** if Google shows one for Desktop apps).
2. In **Hisab Desktop → Business Settings → Cloud Backup & Recovery → Google Drive**:
   - Paste your **Desktop OAuth Client ID** (and optional Client Secret).
   - Click **Connect Google Drive** to complete browser PKCE OAuth sign-in.
   - Tokens are saved securely in **macOS Keychain** / **Windows Credential Manager**.

> **Persistent automatic backups note:** If your Google Cloud OAuth app is in **Testing** publishing status, Google expires refresh tokens after 7 days. Set your consent screen publishing status appropriately for continuous 6-hour automatic backups without weekly re-auth.

---

## 3. Connecting Cloudflare R2 (Private S3-Compatible Bucket)

1. In the **Cloudflare Dashboard → R2 Object Storage**:
   - Click **Create bucket**, give it a name (for example `hisab-business-backups`), and keep public access disabled (**Private**).
   - Open **Manage R2 API Tokens → Create API token**:
     - Grant **Object Read & Write** permissions scoped **only** to that specific bucket.
   - Copy:
     - **Cloudflare Account ID**
     - **Bucket Name**
     - **Access Key ID**
     - **Secret Access Key**
2. In **Hisab Desktop → Business Settings → Cloud Backup & Recovery → Cloudflare R2**:
   - Enter those four values and click **Test & Connect R2**.
   - Keys are stored in OS Credential Storage and objects are isolated under prefix:
     `hisab/businesses/<business_id>/backups/<backup_id>.hisab.enc`

> **Free-tier notice:** Cloudflare R2 currently offers a free allowance (10 GB/month storage, 1M Class A, 10M Class B requests), though Cloudflare provider charges apply if usage exceeds free allowances.

---

## 4. Disaster Recovery on a Brand-New Computer

1. Install **Hisab Desktop** on the new computer and launch it.
2. On the **Sign-In screen**, click **Recover Business from Cloud Backup** (or open **Business Settings → Cloud Backup & Recovery → Restore from Cloud**).
3. Choose **Google Drive** or **Cloudflare R2** and connect using your account/bucket credentials.
4. Click **Discover Cloud Backups**, select the backup snapshot, enter your **Portable Cloud Recovery Password**, type **`RESTORE`**, and confirm.
5. Sign in with your business PIN once recovery finishes.

---

## 5. Offline & Power-Off Behaviour

- Daily business accounting, sales, payments, expenses, payroll, invoices, PDF/Excel reports, and local backups work **100% offline**.
- Scheduled 6-hour cloud backups run while Hisab Desktop is running on your computer; backups **cannot** run while the computer is powered off. Any missed/offline uploads are queued persistently and automatically retried when connectivity returns or on next launch.
