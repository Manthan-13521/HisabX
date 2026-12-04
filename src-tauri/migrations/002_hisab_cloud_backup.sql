-- Hisab Schema v2 — Dual Cloud Backup & Disaster Recovery state & policy metadata

CREATE TABLE IF NOT EXISTS cloud_backup_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    auto_cloud_enabled INTEGER NOT NULL DEFAULT 1 CHECK (auto_cloud_enabled IN (0, 1)),
    interval_hours INTEGER NOT NULL DEFAULT 6 CHECK (interval_hours BETWEEN 1 AND 168),
    google_drive_enabled INTEGER NOT NULL DEFAULT 0 CHECK (google_drive_enabled IN (0, 1)),
    google_client_id TEXT NOT NULL DEFAULT '',
    google_account_email TEXT NOT NULL DEFAULT '',
    google_folder_id TEXT NOT NULL DEFAULT '',
    r2_enabled INTEGER NOT NULL DEFAULT 0 CHECK (r2_enabled IN (0, 1)),
    r2_account_id TEXT NOT NULL DEFAULT '',
    r2_bucket_name TEXT NOT NULL DEFAULT '',
    r2_endpoint_override TEXT NOT NULL DEFAULT '',
    google_endpoint_override TEXT NOT NULL DEFAULT '',
    recovery_key_configured INTEGER NOT NULL DEFAULT 0 CHECK (recovery_key_configured IN (0, 1)),
    recovery_key_kdf_salt TEXT NOT NULL DEFAULT '',
    recovery_key_check_hash TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS cloud_provider_state (
    provider TEXT PRIMARY KEY CHECK (provider IN ('google_drive', 'cloudflare_r2')),
    status TEXT NOT NULL DEFAULT 'DISABLED'
        CHECK (status IN ('IDLE', 'UPLOADING', 'VERIFYING', 'ROTATING', 'ERROR', 'AUTH_EXPIRED', 'DISABLED')),
    last_sync_at TEXT,
    last_success_at TEXT,
    next_scheduled_at TEXT,
    last_uploaded_fingerprint TEXT NOT NULL DEFAULT '',
    last_uploaded_backup_id TEXT NOT NULL DEFAULT '',
    active_backup_count INTEGER NOT NULL DEFAULT 0,
    total_bytes_used INTEGER NOT NULL DEFAULT 0,
    quota_total_bytes INTEGER,
    quota_used_bytes INTEGER,
    pending_upload INTEGER NOT NULL DEFAULT 0 CHECK (pending_upload IN (0, 1)),
    pending_reason TEXT NOT NULL DEFAULT '',
    last_error TEXT,
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS cloud_backup_records (
    id TEXT PRIMARY KEY,
    provider TEXT NOT NULL CHECK (provider IN ('google_drive', 'cloudflare_r2')),
    business_id TEXT NOT NULL,
    business_name TEXT NOT NULL DEFAULT '',
    backup_id TEXT NOT NULL,
    remote_id TEXT NOT NULL,
    remote_name TEXT NOT NULL,
    created_at TEXT NOT NULL,
    ciphertext_size_bytes INTEGER NOT NULL DEFAULT 0,
    plaintext_size_bytes INTEGER NOT NULL DEFAULT 0,
    ciphertext_sha256 TEXT NOT NULL,
    manifest_sha256 TEXT NOT NULL DEFAULT '',
    dataset_fingerprint TEXT NOT NULL DEFAULT '',
    verified INTEGER NOT NULL DEFAULT 1 CHECK (verified IN (0, 1)),
    synced_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_cloud_records_prov_date
    ON cloud_backup_records(provider, created_at DESC, backup_id DESC);
