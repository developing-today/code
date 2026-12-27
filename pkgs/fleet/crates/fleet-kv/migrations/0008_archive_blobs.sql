-- fleet-kv central plane, migration 8: survival-archive blob references
-- (#13318, design §1 and §10).
--
-- Same loader rules as migration 1: every statement ends with a
-- semicolon at the end of a line, and no statement holds one elsewhere.

-- A checkpoint archives a value over the inline threshold, or a working
-- file, as a reference to a published blob ('blob'), not as 'unprotected'.
-- The reference columns are set exactly when the row is a 'blob' row, and
-- the insert takes the content id from the published kv_blobs row, so a
-- reference to bytes central never published fails the whole checkpoint.
-- SQLite cannot widen a CHECK in place: the table is rebuilt, keeping
-- every row.
CREATE TABLE kv_archive_v8 (
    owner_user_id TEXT NOT NULL,
    context_id TEXT NOT NULL,
    partition_id TEXT NOT NULL,
    namespace TEXT NOT NULL,
    key TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version >= 1),
    state TEXT NOT NULL CHECK (state IN ('live', 'tombstone', 'unprotected', 'blob')),
    value BLOB NOT NULL,
    host_incarnation TEXT NOT NULL,
    outbox_id INTEGER NOT NULL,
    archived_at_ms INTEGER NOT NULL,
    blob_scope_id TEXT,
    blob_registry_id TEXT,
    blob_jurisdiction TEXT,
    blob_tier TEXT,
    blob_content_id TEXT,
    blob_bytes_len INTEGER CHECK (blob_bytes_len >= 0),
    blob_locator TEXT,
    CHECK ((state = 'blob') = (blob_scope_id IS NOT NULL
        AND blob_registry_id IS NOT NULL
        AND blob_jurisdiction IS NOT NULL
        AND blob_tier IS NOT NULL
        AND blob_content_id IS NOT NULL
        AND blob_bytes_len IS NOT NULL
        AND blob_locator IS NOT NULL)),
    PRIMARY KEY (owner_user_id, context_id, partition_id, namespace, key)
) WITHOUT ROWID;

INSERT INTO kv_archive_v8 (
    owner_user_id, context_id, partition_id, namespace, key, version,
    state, value, host_incarnation, outbox_id, archived_at_ms)
SELECT owner_user_id, context_id, partition_id, namespace, key, version,
    state, value, host_incarnation, outbox_id, archived_at_ms
FROM kv_archive;

DROP TABLE kv_archive;

ALTER TABLE kv_archive_v8 RENAME TO kv_archive;

-- Archive references are GC roots until the checkpoint that holds them is
-- replaced: the GC statements look them up by partition and content id.
CREATE INDEX IF NOT EXISTS kv_archive_blob_roots
    ON kv_archive (blob_jurisdiction, blob_tier, blob_content_id)
    WHERE state = 'blob';
