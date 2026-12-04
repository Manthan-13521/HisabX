# AquaSync V1.4 — Windows Authenticode Code Signing Guide

**Current Status:** All candidate installers and binaries (`arm64` and `x64`) are currently **`NotSigned`** (`NO-GO` for Controlled Pilot and External Distribution).

---

## 1. Target Files Requiring Authenticode Signing

Every executable distributed to business owners MUST be signed (inside the installer payload AND the outer NSIS setup executable itself):

1. Raw desktop & CLI executables **before** NSIS installer packaging:
   - `aquasync-business-desktop.exe` (`aarch64` and `x64`)
   - `aquasync-agent.exe` (`aquasync-agent-arm64.exe` and `aquasync-agent-x64.exe`)
2. Outer NSIS Setup Installers **after** bundling the signed inner executables:
   - `AquaSync Business_1.4.0_arm64-setup.exe`
   - `AquaSync Business_1.4.0_x64-setup.exe`

*(Note: Never sign only the outer setup `.exe`; SmartScreen and AppLocker/EDR inspect the installed `aquasync-business-desktop.exe` and `aquasync-agent.exe` independently after installation.)*

---

## 2. Certificate Requirements

- **Preferred:** Windows Authenticode **EV Code Signing** certificate (hardware token / Cloud HSM such as Azure Artifact Signing, DigiCert KeyLocker, or Sectigo/GlobalSign HSM) for immediate SmartScreen reputation uplift.
- **Minimum Acceptable for Pilot:** Trusted publicly rooted **OV Code Signing** certificate (with understanding that fresh OV builds may initially trigger Microsoft Defender SmartScreen warnings until sufficient install reputation accumulates).
- **Do NOT use:** Self-signed certificates for external business owners or pilots.

---

## 3. Signing & Verification Commands (Windows Build Host / CI)

Run on a Windows signing environment with Windows SDK `signtool.exe` (version `10.0.22621+`) and RFC-3161 SHA-256 timestamping:

```powershell
# 1. Sign inner executables prior to Tauri/NSIS bundling (or configure TAURI_SIGNING / before-packaging hook)
signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /a "aquasync-business-desktop.exe"
signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /a "aquasync-agent.exe"

# 2. Rebuild NSIS installer packaging the signed inner binaries, then sign the installer
signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /a "AquaSync Business_1.4.0_x64-setup.exe"
signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /a "AquaSync Business_1.4.0_arm64-setup.exe"

# 3. Verify embedded certificate chain + RFC-3161 timestamp
signtool verify /pa /all /v "AquaSync Business_1.4.0_x64-setup.exe"
signtool verify /pa /all /v "AquaSync Business_1.4.0_arm64-setup.exe"
signtool verify /pa /all /v "aquasync-agent-x64.exe"
signtool verify /pa /all /v "aquasync-agent-arm64.exe"

# 4. Confirm PowerShell Get-AuthenticodeSignature returns Status = Valid (not NotSigned)
Get-AuthenticodeSignature "AquaSync Business_1.4.0_x64-setup.exe" | Format-List Status, StatusMessage, SignerCertificate, TimeStamperCertificate
```

---

## 4. Release Checklist Update After Signing

1. Regenerate `SHA256SUMS.txt` over the final **signed** `x64` and `arm64` installers and CLI binaries.
2. Re-confirm PE security flags (`CFG`, `ASLR`, `NX`, `HIGH_ENTROPY`, `has_pdb=false`) remained intact post-signing.
3. Complete [NATIVE_X64_ACCEPTANCE_GUIDE.md](NATIVE_X64_ACCEPTANCE_GUIDE.md) using the signed `x64` setup package.
