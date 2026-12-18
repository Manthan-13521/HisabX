-- A preview authorizes a particular committed revision of the accounting data.
-- Every accounting trigger updates this row in the same transaction as its source.
CREATE TABLE IF NOT EXISTS cleanup_data_revision (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    revision INTEGER NOT NULL CHECK (typeof(revision) = 'integer' AND revision >= 0)
);
INSERT OR IGNORE INTO cleanup_data_revision (id, revision) VALUES (1, 0);

-- A preview saved by an older build uses a whole-database hash.
DELETE FROM data_cleanup_previews;

CREATE TRIGGER IF NOT EXISTS cleanup_revision_business_policy
AFTER UPDATE OF entity_type, gst_registration_type ON business_profile
WHEN OLD.entity_type IS NOT NEW.entity_type OR OLD.gst_registration_type IS NOT NEW.gst_registration_type
BEGIN
    UPDATE cleanup_data_revision SET revision = revision + 1 WHERE id = 1;
END;


CREATE TRIGGER IF NOT EXISTS cleanup_revision_business_insert AFTER INSERT ON business_profile
BEGIN
    UPDATE cleanup_data_revision SET revision = revision + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS cleanup_revision_business_delete AFTER DELETE ON business_profile
BEGIN
    UPDATE cleanup_data_revision SET revision = revision + 1 WHERE id = 1;
END;
