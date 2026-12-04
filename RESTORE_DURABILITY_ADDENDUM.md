# AquaSync V1.4 — Restore Atomicity & Durability Addendum (Phase 3)

**Test Target:** Installed Windows 11 ARM64 CFG Release Candidate (`aquasync-business-desktop.exe` + `aquasync-agent.exe`) on isolated disposable NTFS VHD (`R:\`, `restore_vol.vhdx`).  
**Genuine Data Safety:** Original install (`06757d1f...77360`) and `com.aquasync.business` LocalAppData were completely isolated from `R:\live`.

---

## 1. Post-Publication Disk Exhaustion & Interrupted Replay (`scratch/p3_post_pub_result.json`)

**Verdict:** **PASS** (`"passed": true`)

1. **Tight Volume Setup (`Fixture 1` baseline + `Fixture 2` `135,376,896` B external backup):** Created `R:\spacer.bin` leaving enough space for `.aquasync-restore-pending` publication (`manifest.json` + `aquasync.db`), but insufficient free space for `.aquasync-restore-install` copy during replay.
2. **Real Windows `ERROR_DISK_FULL (os error 112)`:** Triggered Restore via Settings UI. Desktop failed closed with error toast citing `os error 112` / disk full:
   - `.aquasync-restore-pending` remained preserved (`manifest.json` + `135,376,896` B staged DB).
   - Live database stayed identical bit-for-bit to `pre_restore_*` backup; attachments preserved intact.
   - CLI `aquasync-agent.exe --data-dir R:\live status --json` exited with code **`4`** (`PRECONDITION_FAILED`, recovery pending).
3. **Still-Full Restart Fail-Closed Check:** Restarted desktop while `R:` remained full. Application refused to open the workspace WebView (`cdpListeners: 0`), preserving both the pre-restore live DB and `.aquasync-restore-pending`; CLI remained blocked (`exitCode: 4`).
4. **Freeing Space + Mid-Replay Termination (`KILLED_DURING_REPLAY`):** Deleted ONLY `R:\spacer.bin` (`~199 MB` freed), launched desktop, waited for `.aquasync-restore-install\aquasync.db` staging to begin, and forcibly killed the process (`KILLED_DURING_REPLAY`).
   - Subsequent CLI status check remained blocked (`exitCode: 4`).
5. **Final Automatic Recovery Verification:** Relaunched desktop normally -> automatically completed restore replay to `Fixture 2` (`135,376,896` B DB, `schemaVersion: 9`), verified `balanceMismatches: 0`, Trial Balance (`Debits = Credits`) & Balance Sheet (`Balanced`), interactive close (`forced: 0`), and `walBytes: 0`.

---

## 2. Abrupt VM Virtual Power-Off Test (`scratch/p3_vm_poweroff_result.json`)

**Test Action:** Reset `R:\live` to `Fixture 1` + tight `spacer.bin`, published `.aquasync-restore-pending` via Settings UI, removed `R:\spacer.bin`, triggered desktop replay launch, and executed abrupt hypervisor power kill `utmctl stop "Windows 11 ARM" --kill`.

**Observed Results:**
- **Host Kill Timing:** Desktop completed copying/swapping `.aquasync-restore-pending` -> `aquasync.db` right before `utmctl stop "Windows 11 ARM" --kill` terminated the VM (`sawInstall: false, pendExists: false` at kill poll completion; `vmStatusAfterKill: "stopped"`).
- **Post-Boot Storage & CLI Integrity:** After rebooting the VM (`utmctl start "Windows 11 ARM"`) and remounting `R:`:
  - NTFS check: `fsutil dirty query R:` -> **`Volume - R: is NOT Dirty`**
  - Live database: `135,376,896` bytes (`Fixture 2` restored), `preRestoreCount: 1`, `pendingExists: false`, `installDirExists: false`, **`walBytes: 0`**.
  - CLI `aquasync-agent.exe --data-dir R:\live status --json`: **`exitCode: 0`**, `ok: true`, `schemaVersion: 9`, **`balanceMismatches: 0`**.
- **Interactive UI Re-verify Note:** Because Windows 11 ARM VM has `AutoAdminLogon: 0`, post-kill reboot paused at `LogonUI` (`signedInUser: ""`), so interactive GUI relaunch after `--kill` could not execute unattended (CLI & filesystem integrity were verified directly via SYSTEM QGA).

---

## 3. Explicit Hardware Power-Loss Caveat

`utmctl stop "Windows 11 ARM" --kill` validates hypervisor-level abrupt reset recovery on a virtualized NVMe/VHDX stack backed by macOS APFS. It **does not substitute for physical bare-metal power-loss testing** across commodity consumer laptop SSDs without power-loss protection (PLP) capacitors.
