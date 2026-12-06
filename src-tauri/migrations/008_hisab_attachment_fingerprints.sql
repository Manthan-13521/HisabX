-- A stored object can represent more than one original upload.
CREATE TABLE IF NOT EXISTS attachment_upload_fingerprints (
    original_sha256 TEXT NOT NULL,
    attachment_id TEXT NOT NULL REFERENCES attachments(id) ON DELETE CASCADE,
    PRIMARY KEY (original_sha256, attachment_id)
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS idx_attachment_upload_fingerprints_attachment
    ON attachment_upload_fingerprints(attachment_id);

INSERT OR IGNORE INTO attachment_upload_fingerprints (original_sha256, attachment_id)
    SELECT sha256, id FROM attachments;
