# AquaSync V1.4 — Windows Release-Mode Performance Acceptance Report (Phase 5)

**Test Script:** `scratch/p5_windows_perf.cjs` (`scratch/p5_windows_perf_result.json`, **`"passed": true`**)  
**Environment & Assumptions:**
- Virtualized Windows 11 ARM64 VM (4 vCPU, 6 GB RAM) running installed CFG-hardened Release binary `aquasync-business-desktop.exe`.
- IPC timings reflect full end-to-end round-trip cost inside the live WebView2 session (IPC serialization + Rust service + SQLite query/commit).
- **Important Caveat:** Measured on ARM64 VM virtual disk (VHDX/APFS host cache); not a substitute for native Intel/AMD x64 bare-metal SSD benchmarking.

---

## 1. Synthetic Dataset Scale Tiers

| Tier | Customers | Items | Sales | Payments | Stock Movements | Pre-Run DB Size | Post-Close DB Size | Balance Mismatches |
|---|---|---|---|---|---|---|---|---|
| **Normal** | `30` | `30` | `300` | `200` | `300` | `1,527,808` B (`1.46 MB`) | `1,601,536` B (`1.53 MB`) | `0` |
| **Medium** | `500` | `500` | `12,000` | `8,000` | `12,000` | `25,788,416` B (`24.59 MB`) | `25,866,240` B (`24.67 MB`) | `0` |
| **Large** | `2,500` | `2,500` | `90,000` | `60,000` | `90,000` | `194,969,600` B (`185.94 MB`) | `195,022,848` B (`185.99 MB`) | `0` |

---

## 2. Latency, Memory & WAL Results Across All Tiers (`p50` / `p95` / `max` in ms)

| Operation (Iterations) | Normal (`p50 / p95 / max`) | Medium (`p50 / p95 / max`) | Large (`p50 / p95 / max`) | Budgets (`N / M / L`) | Status |
|---|---|---|---|---|---|
| **Startup: Login Ready** | `5,047` ms | `5,018` ms | `5,270` ms | — | **PASS** |
| **Startup: Unlock -> Dashboard** | `316` ms | `325` ms | `999` ms | — | **PASS** |
| **Startup Total** | `5,363` ms | `5,343` ms | `6,269` ms | `12,000 / 15,000 / 20,000` ms | **PASS** |
| **UI Customer Detail Navigation** | `102` ms | `91` ms | `93` ms | Interactive UI check | **PASS** |
| **Customer Ledger Load (`n=10`)** | `3.6 / 10.5 / 10.5` | `5.7 / 19.7 / 19.7` | `2.9 / 5.9 / 5.9` | `800 / 1,500 / 3,000` ms | **PASS** |
| **Customer Tx List (`n=10`)** | `3.6 / 5.9 / 5.9` | `5.0 / 7.2 / 7.2` | `4.5 / 5.0 / 5.0` | Measured alongside ledger | **PASS** |
| **Product Search (`n=10`)** | `3.6 / 20.2 / 20.2` | `5.2 / 5.9 / 5.9` | `7.0 / 8.9 / 8.9` | `500 / 800 / 1,500` ms | **PASS** |
| **Sale Post (`n=10`)** | `7.3 / 11.8 / 11.8` | `5.8 / 8.8 / 8.8` | `5.6 / 9.3 / 9.3` | `800 / 1,200 / 2,000` ms | **PASS** |
| **Payment Post (`n=10`)** | `5.9 / 15.2 / 15.2` | `5.2 / 19.9 / 19.9` | `4.9 / 18.9 / 18.9` | `600 / 800 / 1,500` ms | **PASS** |
| **Cost Analysis (`n=8`)** | `5.6 / 23.6 / 23.6` | `19.9 / 24.2 / 24.2` | `128.1 / 150.4 / 150.4` | `1,000 / 2,500 / 6,000` ms | **PASS** |
| **Purchase Planning (`n=5`)** | `4.5 / 5.8 / 5.8` | `3.1 / 4.8 / 4.8` | `4.1 / 6.7 / 6.7` | `1,500 / 4,000 / 12,000` ms | **PASS** |
| **Invoice PDF (`n=5`)** | `5.3 / 7.9 / 7.9` | `3.2 / 4.4 / 4.4` | `3.3 / 4.6 / 4.6` | `1,500 / 2,000 / 3,000` ms | **PASS** |
| **Customer History PDF (`n=5`)** | `6.9 / 14.2 / 14.2` | `6.2 / 13.3 / 13.3` | `8.0 / 15.9 / 15.9` | `2,500 / 4,000 / 8,000` ms | **PASS** |
| **Customer History XLSX (`n=5`)** | `8.7 / 16.1 / 16.1` | `7.3 / 14.8 / 14.8` | `10.1 / 15.8 / 15.8` | `2,500 / 4,000 / 8,000` ms | **PASS** |
| **Backup Create (`n=3`)** | `45.7 / 53.0 / 53.0` | `1,015.3 / 1,041.7 / 1,041.7` | `9,614.5 / 9,681.5 / 9,681.5` | `2,500 / 5,000 / 25,000` ms | **PASS** |
| **Backup Validate & Restore (`n=1`)** | `184.4` | `3,301.5` | `31,862.4` | `4,000 / 8,000 / 35,000` ms | **PASS** |

---

## 3. WAL Growth, Checkpointing & Memory Footprint

| Tier | WAL Peak Bytes | WAL After Close | Forced Kills (`CloseMainWindow`) | Peak Desktop RAM (`WS / Priv`) | Peak WebView2 RAM (`WS / Priv`) | Peak Total RAM (`WS / Priv`) |
|---|---|---|---|---|---|---|
| **Normal** | `4,144,752` B (`~4.0 MB`) | **`0` B** | `0` | `42.42 / 8.62` MB | `755.90 / 285.91` MB | `798.32 / 294.53` MB |
| **Medium** | `4,181,832` B (`~4.0 MB`) | **`0` B** | `0` | `68.51 / 34.90` MB | `756.95 / 288.29` MB | `825.45 / 323.20` MB |
| **Large** | `4,223,032` B (`~4.0 MB`) | **`0` B** | `0` | `111.71 / 78.09` MB | `754.56 / 276.50` MB | `866.27 / 354.59` MB |

**Conclusion:** Autocheckpointing keeps WAL bounded near `~4 MB` under write bursts, `checkpoint_wal_truncate()` cleanly zeroes `-wal` (`0` bytes) on graceful exit across all three database scales, and `customerHistoryPdf`/`customerHistoryXlsx` execute under `16 ms` at `186 MB` scale.
