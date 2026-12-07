-- Hisab Schema v9 — Cloud Backup Attachment Toggle, Once-Daily Schedule & Latest Archive Metrics

ALTER TABLE cloud_backup_settings
    ADD COLUMN include_attachments INTEGER NOT NULL DEFAULT 1 CHECK (include_attachments IN (0, 1));

ALTER TABLE cloud_backup_settings
    ADD COLUMN latest_cloud_archive_size_bytes INTEGER NOT NULL DEFAULT 0;

ALTER TABLE cloud_backup_settings
    ADD COLUMN latest_cloud_archive_attachments_included INTEGER NOT NULL DEFAULT 1 CHECK (latest_cloud_archive_attachments_included IN (0, 1));

ALTER TABLE cloud_backup_settings
    ADD COLUMN last_cloud_backup_at TEXT;

ALTER TABLE cloud_backup_records
    ADD COLUMN attachments_included INTEGER NOT NULL DEFAULT 1 CHECK (attachments_included IN (0, 1));

-- Upgrade existing 6-hour default schedule cleanly to once-daily (24 hours)
UPDATE cloud_backup_settings
SET interval_hours = 24
WHERE id = 1;
