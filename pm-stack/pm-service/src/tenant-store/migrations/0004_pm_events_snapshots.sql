-- CF-5d (#14970): copied events pages, NOT a complete event ledger.
-- A later writer must record source health, coverage and page boundaries.
-- No writer or production cutover is introduced by this read-only slice.
CREATE TABLE pm_events_snapshots (
  snapshot_id TEXT PRIMARY KEY CHECK (trim(snapshot_id) <> ''),
  generated_at TEXT NOT NULL,
  source TEXT NOT NULL CHECK (trim(source) <> ''),
  events_json TEXT NOT NULL,
  recorded_at TEXT NOT NULL
);
CREATE INDEX pm_events_snapshots_latest_idx
  ON pm_events_snapshots (generated_at DESC, recorded_at DESC, snapshot_id DESC);
