# Safety & Owner-Approval Security Model

1. **Human-in-the-Loop Enforcement:**
   - `agent_sessions` only grant `'read'` or `'propose'`.
   - `proposal_approvals` rows are minted **exclusively** by `auth::require_owner_approval_session`, which rejects all CLI/agent tokens and requires the owner's authenticated desktop session inside AquaSync UI.
   - Conversational confirmation ("yes, save it") is intent only and **cannot** trigger DB writes without a valid backend approval ID.
2. **Cryptographic Approval Binding:**
   Every `proposal_approvals` record binds:
   - `bound_content_sha256` (exact SHA-256 of ordered approved item payloads)
   - `bound_db_instance_id` (`app_metadata.db_instance_id` preventing cross-DB replay)
   - `bound_preconditions_json` (customer balances, `updated_at`, and inventory `version`s)
   - `expires_at` (batch TTL 24h default; approval TTL 1h)
   - `id` + `consumed_at` (single-use atomic claim; replay fails with `CONFLICT`)
   Editing any row immediately revokes unconsumed approvals (`revoked_at = now`).
3. **Prohibited Operations (`PROHIBITED_OPERATION`):**
   Hard deletes (`delete_*`), wipes/drops, raw SQL, shell calls, backup deletion/restore, settings/password mutation, and customer merges are rejected by the parser and logged as `PROHIBITED_OPERATION_BLOCKED` in `ai_audit_events`.
4. **Operating-System Privilege Boundary:**
   AquaSync enforces logical separation between agent sessions and owner approvals inside the app & CLI. A local Windows Administrator or user with direct OS access to `%LOCALAPPDATA%\com.aquasync.business\data\aquasync.db` has OS-level file permissions; keep Windows account passwords, BitLocker, and off-machine backups enabled.
5. **Cross-Machine Constraint:**
   If an external agent runs on macOS while production AquaSync runs on a separate Windows PC, the Mac agent cannot directly connect to the Windows SQLite DB. Interpret images locally, export a `batch.json` proposal, transfer it cleanly to the Windows PC, and run `aquasync-agent proposals create --file batch.json` locally on Windows before approving in Windows AquaSync UI.
