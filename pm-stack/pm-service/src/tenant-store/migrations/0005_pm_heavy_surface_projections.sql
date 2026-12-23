-- PM tenant store — heavy surface indexed projections (CF-7, #14947; #14107 M7).
--
-- The heavy PM surfaces (/sessions, /discuss/:ref, /conflicts) must never
-- port the laptop's unbounded scans to the edge (#14060). These tables are
-- rebuildable, indexed projections derived strictly from existing tenant-store
-- source tables:
--   - pm_sessions_projection  <- pm_item_metadata (provenance_session_id) LEFT JOIN pm_items
--   - pm_discuss_projection   <- pm_items + pm_links (outbound/inbound) + pm_reconcile_findings
--   - pm_conflicts_projection <- pm_reconcile_findings (strictly read-only per #1282)
--
-- pm_projection_watermarks records the last transactional rebuild timestamp and
-- row counts per projection so the read API can return an honest 503 before the
-- first rebuild (never fabricating empty healthy results) and expose freshness
-- on every 200 response.
--
-- Rebuild procedure (after bulk snapshot/metadata/finding imports, or to repair
-- a suspect projection): run rebuildHeavySurfaceProjections(db) (or individual
-- rebuildSessionsProjection / rebuildDiscussProjection /
-- rebuildConflictsProjection) in src/read-api/heavy-projections.ts.
--
-- The schema target is D1 (owner ruling on #14866, 2026-11-26); this DDL is
-- pure SQLite SQL with no triggers and applies unchanged to D1 and bun:sqlite.
--
-- Down-path (the migration runner is forward-only; recorded on #14947):
--   DROP INDEX pm_conflicts_projection_ref_idx;
--   DROP INDEX pm_conflicts_projection_status_idx;
--   DROP TABLE pm_conflicts_projection;
--   DROP INDEX pm_discuss_projection_ref_idx;
--   DROP TABLE pm_discuss_projection;
--   DROP INDEX pm_sessions_projection_session_idx;
--   DROP INDEX pm_sessions_projection_ref_idx;
--   DROP INDEX pm_sessions_projection_state_idx;
--   DROP TABLE pm_sessions_projection;
--   DROP TABLE pm_projection_watermarks;
--   DELETE FROM pm_schema_migrations WHERE version = 5;

CREATE TABLE pm_projection_watermarks (
  projection_name TEXT PRIMARY KEY CHECK (projection_name IN ('sessions', 'discuss', 'conflicts')),
  rebuilt_at TEXT NOT NULL,
  source_row_count INTEGER NOT NULL CHECK (source_row_count >= 0),
  projected_row_count INTEGER NOT NULL CHECK (projected_row_count >= 0)
);

CREATE TABLE pm_sessions_projection (
  session_id TEXT NOT NULL CHECK (trim(session_id) <> ''),
  ref TEXT NOT NULL CHECK (trim(ref) <> ''),
  board_id TEXT,
  title TEXT,
  state TEXT NOT NULL DEFAULT 'unknown',
  status TEXT,
  lane TEXT,
  queue_id TEXT,
  url TEXT,
  recorded_at TEXT NOT NULL,
  PRIMARY KEY (session_id, ref)
);

CREATE INDEX pm_sessions_projection_state_idx
  ON pm_sessions_projection (state, recorded_at DESC, session_id ASC, ref ASC);
CREATE INDEX pm_sessions_projection_ref_idx
  ON pm_sessions_projection (ref, recorded_at DESC, session_id ASC);
CREATE INDEX pm_sessions_projection_session_idx
  ON pm_sessions_projection (session_id, recorded_at DESC, ref ASC);

CREATE TABLE pm_discuss_projection (
  ref TEXT NOT NULL CHECK (trim(ref) <> ''),
  entry_id TEXT NOT NULL CHECK (trim(entry_id) <> ''),
  entry_kind TEXT NOT NULL CHECK (entry_kind IN ('item', 'link', 'finding')),
  direction TEXT CHECK (direction IS NULL OR direction IN ('self', 'outbound', 'inbound')),
  relation TEXT,
  related_ref TEXT,
  status TEXT,
  severity TEXT,
  summary TEXT NOT NULL,
  detail_json TEXT NOT NULL DEFAULT '{}',
  recorded_at TEXT NOT NULL,
  PRIMARY KEY (ref, entry_id)
);

CREATE INDEX pm_discuss_projection_ref_idx
  ON pm_discuss_projection (ref, recorded_at DESC, entry_kind ASC, entry_id ASC);

CREATE TABLE pm_conflicts_projection (
  finding_id TEXT PRIMARY KEY CHECK (trim(finding_id) <> ''),
  board_id TEXT,
  kind TEXT NOT NULL CHECK (trim(kind) <> ''),
  severity TEXT NOT NULL CHECK (severity IN ('info', 'warning', 'error')),
  status TEXT NOT NULL CHECK (status IN ('open', 'resolved')),
  subject_ref TEXT,
  summary TEXT NOT NULL,
  detail_json TEXT NOT NULL DEFAULT '{}',
  writer TEXT CHECK (writer IS NULL OR writer IN ('laptop', 'hosted')),
  epoch INTEGER CHECK (epoch IS NULL OR epoch >= 0),
  recorded_at TEXT NOT NULL,
  resolved_at TEXT
);

CREATE INDEX pm_conflicts_projection_status_idx
  ON pm_conflicts_projection (status, severity ASC, recorded_at DESC, finding_id ASC);
CREATE INDEX pm_conflicts_projection_ref_idx
  ON pm_conflicts_projection (subject_ref, status, recorded_at DESC, finding_id ASC);
