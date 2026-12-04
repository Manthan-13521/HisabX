# Developer & QA Testing Guide (V1.2)

## Automated Checks
```bash
# 1. Regenerate & verify machine-readable schema matches implementation
cd src-tauri && cargo run --bin aquasync-agent -- schema --json > ../.aquasync-ai/schemas/aquasync-agent-schema.json

# 2. Rust backend, V1.2 costing/engine, proposal approval security, adversarial injection & schema contract tests
cd src-tauri && cargo test

# 3. Frontend TypeScript & Vitest integration tests (including V1.2 modules, shortcuts & Approvals UI)
pnpm exec tsc --noEmit && pnpm test
```

## Building Windows V1.2 Installers (macOS cross-compile)
- Ensure `src-tauri/binaries/aquasync-agent-*` and `.aquasync-ai/` resource copy stay current without shipping benchmark fixtures (`aquasync_bench`) into end-user binaries.
- Never modify `/Users/manthanjaiswal/AquaSync`, `/Users/manthanjaiswal/AquaSync-Desktop-V1-Release`, or `/Users/manthanjaiswal/AquaSync-Desktop-V1.1-Release`.
- Maintain `>= 30 GiB` free storage on macOS `/System/Volumes/Data` (`df -h /System/Volumes/Data`).
