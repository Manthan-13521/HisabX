# AquaSync V1.4 — Native Intel/AMD x64 Hardware Acceptance Guide

**Current Gate Status:** **NO-GO for Controlled Pilot & External Distribution** until executed on **physical Intel/AMD x64 Windows hardware** (Windows 10/11 64-bit).

---

## 1. Prior Emulation Smoke Test (Non-Waiver Summary)

`scratch/p6_x64_smoke.cjs` (`scratch/p6_x64_smoke_result.json`) verified the hardened x64 build under **Windows 11 ARM64 x64 emulation (Prism/WoW64)**:
- Launched installed `aquasync-business-desktop.exe` (`x86_64`, `0xc160`, CFG enabled, `has_pdb=false`), unlocked vault (`6250`), verified `aquasync-agent-x64.exe schema --json` (`schemaVersion: 9`) and `status --json` (`balanceMismatches: 0`).
- Created party & inventory item, posted sale (`400,000` paise), downloaded Customer Complete-History Excel (`8,810` B, ZIP magic `504b030414`) & PDF (`4,867` B, `%PDF-`), exited cleanly (`forced: 0`, `walBytesAfterClose: 0`, `postBalanceMismatches: 0`).
- **Explicit Limitation:** Windows ARM64 emulation **does NOT validate** native Intel/AMD x64 CPU instructions, real WebView2 Evergreen x64 runtime installation on clean machines, third-party Windows Defender/AV heuristics, GPU/WebView rendering quirks, or physical NVMe/SATA SSD flush behavior.

---

## 2. Mandatory Native Intel/AMD x64 Hardware Checklist

Run these steps on at least one physical **Intel or AMD x64** Windows 10 (22H2) or Windows 11 laptop using the **signed** `AquaSync Business_1.4.0_x64-setup.exe` and `aquasync-agent-x64.exe`:

1. **Installer & Signature Verification:**
   - Verify Authenticode signature before execution (`signtool verify /pa "AquaSync Business_1.4.0_x64-setup.exe"`).
   - Install onto a clean machine (standard user + admin prompts) and confirm `C:\Users\<user>\AppData\Local\AquaSync Business\` binary hashes and PE CFG flags (`dumpbin /headers /loadconfig`).
2. **Cold Launch & WebView2 Bootstrap:**
   - Confirm Edge WebView2 Runtime initializes without blank/white-screen GPU glitches; test both light/dark or standard DPI (`100%`, `125%`, `150%`) display scaling.
3. **Core ERP & Customer Export Smoke:**
   - Initialize password change, create a customer, inventory item, sale, payment, return, and open `#/customers/<id>`.
   - Click **Excel** and **PDF** exports (Lifetime & Custom Date Range); open exported files in Microsoft Excel and Edge/Acrobat to confirm clean opening/closing balances, dates, and pagination.
   - Generate GST Tax Invoice PDF on `#/invoice` and print/save.
4. **AI CLI & Owner Approval Flow:**
   - Authenticate `aquasync-agent-x64.exe auth login --scope propose`, submit a batch with an attached PNG receipt, inspect/approve in `#/approvals`, verify `APPLIED` state & receipt attachment opening.
5. **Restore Atomicity & Dirty Reboot Check:**
   - Create an external backup on another folder/drive, restore via `#/settings`, and verify Trial Balance & Balance Sheet balance with zero balance mismatches (`aquasync-agent-x64.exe status --json`).
   - Run a graceful close check (`aquasync.db-wal` truncated to `0` bytes).
   - *(Optional/Physical)* Test sudden AC/battery removal recovery on the disposable test device to evaluate hardware SSD flush durability before multi-customer rollout.
6. **Clean Uninstall Check:**
   - Run the Windows Apps & Features uninstaller and verify application binaries are removed cleanly while accounting data backup/preservation warnings behave as documented.
