-- AquaSync Business Desktop V1.1 — AI Proposal, Owner Approval, Audit History & Shortcuts Schema

CREATE TABLE IF NOT EXISTS app_metadata (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS agent_sessions (
    token_hash TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES auth_account(id) ON DELETE CASCADE,
    agent_source TEXT NOT NULL,
    scope TEXT NOT NULL CHECK (scope IN ('read', 'propose')),
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    last_seen_at TEXT NOT NULL,
    revoked_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_agent_sessions_expires ON agent_sessions(expires_at);

CREATE TABLE IF NOT EXISTS proposal_batches (
    id TEXT PRIMARY KEY,
    db_instance_id TEXT NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    agent_source TEXT NOT NULL DEFAULT 'cli',
    status TEXT NOT NULL CHECK (
        status IN (
            'PENDING_APPROVAL',
            'PARTIALLY_APPROVED',
            'APPROVED',
            'APPLIED',
            'REJECTED',
            'EXPIRED',
            'FAILED'
        )
    ),
    content_sha256 TEXT NOT NULL,
    preconditions_json TEXT NOT NULL,
    summary_json TEXT NOT NULL,
    source_document_json TEXT,
    idempotency_key TEXT UNIQUE,
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_proposal_batches_status_created
    ON proposal_batches(status, created_at DESC);

CREATE TABLE IF NOT EXISTS proposal_items (
    id TEXT PRIMARY KEY,
    batch_id TEXT NOT NULL REFERENCES proposal_batches(id) ON DELETE CASCADE,
    item_index INTEGER NOT NULL,
    operation_type TEXT NOT NULL CHECK (
        operation_type IN (
            'create_customer',
            'update_customer',
            'create_sale',
            'create_payment',
            'attach_receipt',
            'create_inventory_item',
            'update_inventory_item',
            'stock_in',
            'stock_out',
            'archive_inventory_item',
            'create_labour_staff',
            'update_labour_staff',
            'archive_labour_staff',
            'mark_attendance',
            'pay_labour',
            'update_advance',
            'create_vehicle',
            'compensating_reversal'
        )
    ),
    target_entity_type TEXT,
    target_entity_id TEXT,
    payload_json TEXT NOT NULL,
    uncertain_fields_json TEXT NOT NULL DEFAULT '[]',
    verified_by_owner INTEGER NOT NULL DEFAULT 0,
    row_status TEXT NOT NULL CHECK (
        row_status IN (
            'PENDING',
            'BLOCKED_VERIFICATION',
            'APPROVED',
            'REJECTED',
            'APPLIED',
            'FAILED',
            'SKIPPED'
        )
    ),
    warnings_json TEXT NOT NULL DEFAULT '[]',
    preview_json TEXT NOT NULL,
    row_sha256 TEXT NOT NULL,
    result_entity_id TEXT,
    result_json TEXT,
    error_message TEXT,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_proposal_items_batch_idx
    ON proposal_items(batch_id, item_index ASC);

CREATE TABLE IF NOT EXISTS proposal_approvals (
    id TEXT PRIMARY KEY,
    batch_id TEXT NOT NULL REFERENCES proposal_batches(id) ON DELETE CASCADE,
    approved_item_ids_json TEXT NOT NULL,
    bound_content_sha256 TEXT NOT NULL,
    bound_db_instance_id TEXT NOT NULL,
    bound_preconditions_json TEXT NOT NULL,
    approved_by_account_id TEXT NOT NULL REFERENCES auth_account(id),
    approved_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    consumed_at TEXT,
    revoked_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_proposal_approvals_batch
    ON proposal_approvals(batch_id, approved_at DESC);

CREATE TABLE IF NOT EXISTS ai_audit_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    batch_id TEXT,
    proposal_item_id TEXT,
    approval_id TEXT,
    agent_source TEXT NOT NULL DEFAULT 'system',
    event_type TEXT NOT NULL,
    operation_type TEXT,
    affected_entity_type TEXT,
    affected_entity_id TEXT,
    before_json TEXT,
    after_json TEXT,
    proposal_snapshot_sha256 TEXT,
    attachment_refs_json TEXT NOT NULL DEFAULT '[]',
    reversal_of_id TEXT,
    status TEXT NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    approved_at TEXT,
    executed_at TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ai_audit_created ON ai_audit_events(created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_ai_audit_batch ON ai_audit_events(batch_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_ai_audit_entity ON ai_audit_events(affected_entity_id, id DESC);

CREATE TABLE IF NOT EXISTS keyboard_shortcuts (
    action_id TEXT PRIMARY KEY,
    keys TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
