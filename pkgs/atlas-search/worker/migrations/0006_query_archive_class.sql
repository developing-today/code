-- The query-archive retention class (#9099 design record, slice G3;
-- #18609). Applied after 0005_retention_modes_and_reports.sql.
--
-- `query-archive` joins the envelope tables as a fifth class, holding
-- the search_history family: one index row per archived served answer
-- (design §4.2). It has no time window — archived answers are kept,
-- with compaction (§4.5) — so its window floor is 0, the code's
-- no-window value, and its keep-newest floor is 1. It starts in
-- dry-run like every class (the mode column's default), and no row
-- narrows an existing default: the four original classes keep their
-- exact floors.
--
-- SQLite cannot widen a CHECK in place, so both tables are rebuilt
-- under the same shape with the class added, rows copied across.

CREATE TABLE atlas_retention_classes_v6 (
  class              TEXT    PRIMARY KEY CHECK (class IN ('hot-short', 'recommendation', 'search-history', 'snapshot-audit', 'query-archive')),
  window_ms          INTEGER NOT NULL CHECK (window_ms >= CASE class
                       WHEN 'hot-short' THEN 86400000
                       WHEN 'recommendation' THEN 2592000000
                       WHEN 'search-history' THEN 7776000000
                       WHEN 'snapshot-audit' THEN 31536000000
                       WHEN 'query-archive' THEN 0
                     END),
  keep_newest        INTEGER NOT NULL CHECK (keep_newest >= CASE class
                       WHEN 'hot-short' THEN 2
                       WHEN 'recommendation' THEN 10
                       WHEN 'search-history' THEN 20
                       WHEN 'snapshot-audit' THEN 50
                       WHEN 'query-archive' THEN 1
                     END),
  allows_query_text  INTEGER NOT NULL DEFAULT 0 CHECK (allows_query_text IN (0, 1)),
  enabled            INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
  updated_at_ms      INTEGER NOT NULL,
  mode               TEXT    NOT NULL DEFAULT 'dry-run' CHECK (mode IN ('dry-run', 'live-cold')),
  promoted_from      TEXT
);
INSERT INTO atlas_retention_classes_v6 (class, window_ms, keep_newest, allows_query_text, enabled, updated_at_ms, mode, promoted_from)
  SELECT class, window_ms, keep_newest, allows_query_text, enabled, updated_at_ms, mode, promoted_from FROM atlas_retention_classes;

CREATE TABLE atlas_retained_objects_v6 (
  object_id    TEXT    NOT NULL CHECK (length(object_id) > 0),
  version      INTEGER NOT NULL CHECK (version >= 1),
  family       TEXT    NOT NULL CHECK (family IN ('recommendation', 'search_history', 'hot_snapshot')),
  class        TEXT    NOT NULL REFERENCES atlas_retention_classes (class),
  captured_at  TEXT    NOT NULL,
  inputs_ref   TEXT    NOT NULL CHECK (length(inputs_ref) > 0),
  payload      TEXT    NOT NULL,
  written_at_ms INTEGER NOT NULL,
  retired_at_ms INTEGER,
  PRIMARY KEY (object_id, version),
  -- Each family has its own class; snapshot-audit holds any family and
  -- query-archive holds search_history beside search-history (§4.2).
  CHECK (class = 'snapshot-audit'
    OR (class = 'hot-short' AND family = 'hot_snapshot')
    OR (class = 'recommendation' AND family = 'recommendation')
    OR (class = 'search-history' AND family = 'search_history')
    OR (class = 'query-archive' AND family = 'search_history'))
);
INSERT INTO atlas_retained_objects_v6 (object_id, version, family, class, captured_at, inputs_ref, payload, written_at_ms, retired_at_ms)
  SELECT object_id, version, family, class, captured_at, inputs_ref, payload, written_at_ms, retired_at_ms FROM atlas_retained_objects;

DROP TABLE atlas_retained_objects;
DROP TABLE atlas_retention_classes;
ALTER TABLE atlas_retention_classes_v6 RENAME TO atlas_retention_classes;
ALTER TABLE atlas_retained_objects_v6 RENAME TO atlas_retained_objects;
CREATE INDEX atlas_retained_objects_class ON atlas_retained_objects (class, captured_at);
CREATE INDEX atlas_retained_objects_live ON atlas_retained_objects (object_id, retired_at_ms);
