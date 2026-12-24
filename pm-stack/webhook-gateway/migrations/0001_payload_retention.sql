-- Apply once to the existing webhook-gateway D1 database before deploying
-- the Worker version that selects and updates payload_deleted_at.
ALTER TABLE deliveries ADD COLUMN payload_deleted_at TEXT;
CREATE INDEX IF NOT EXISTS idx_deliveries_retention
  ON deliveries(status, payload_deleted_at, delivered_at);
