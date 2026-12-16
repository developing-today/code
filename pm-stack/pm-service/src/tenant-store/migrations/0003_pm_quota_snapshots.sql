-- CF-5d quota read projection (issue #14970).
--
-- A snapshot is copied from the aggregator's quota view into the tenant
-- store by a later writer slice. The read API keeps the source timestamp
-- visible and returns 503 until the first snapshot lands; it never fills
-- a missing projection with zero usage.
CREATE TABLE pm_quota_snapshots (
  snapshot_id TEXT PRIMARY KEY CHECK (trim(snapshot_id) <> ''),
  generated_at TEXT NOT NULL,
  source TEXT NOT NULL CHECK (trim(source) <> ''),
  quota_json TEXT NOT NULL,
  recorded_at TEXT NOT NULL
);

CREATE INDEX pm_quota_snapshots_latest_idx
  ON pm_quota_snapshots (generated_at DESC, recorded_at DESC);
