-- 20270102_0001_d1_polling_indexes.up.sql — covering indexes for the
-- fleet-platform D1 polling shapes measured in #36376
-- (2027-01-01/02 query analytics: ~3,363 rows/read query).
-- Applied live to D1 `fleet-platform`
-- (57d15925-b0b8-4466-a92c-c200a6af4c45) on 2027-01-02 via the
-- Cloudflare D1 API; idempotent, re-applying is a no-op.
-- The dominant shape (whole-table agg_usage_snapshots read,
-- 21,264 rows/query) is handled by the d1-gateway read cache
-- (pkgs/d1-gateway/worker/src/read-cache.js), not an index: it
-- returns every row by design.

-- Alerts delivery sweep: status+severity+undelivered, in
-- first-seen order (was ~1,843 rows/query).
CREATE INDEX IF NOT EXISTS alerts_incidents_status_sev_delivered
  ON alerts_incidents(status, severity, delivered_at, first_seen_at, id);

-- AI-inventory sheet cell expansion by import batch/sheet/row
-- (was a json_each scan, ~170k rows/query).
CREATE INDEX IF NOT EXISTS ainventory_sheet_rows_batch_sheet_row
  ON ainventory_sheet_rows(import_batch, sheet_name, row_index);

-- Latest orchestration run read (was ~528 rows/query).
CREATE INDEX IF NOT EXISTS orch_runs_generated
  ON orch_runs(generated_at DESC, run_id DESC);
