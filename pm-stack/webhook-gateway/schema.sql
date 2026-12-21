CREATE TABLE IF NOT EXISTS deliveries (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  sender        TEXT NOT NULL,
  repo          TEXT,
  event_type    TEXT NOT NULL,
  delivery_id   TEXT NOT NULL UNIQUE,
  received_at   TEXT NOT NULL,
  payload_key   TEXT NOT NULL,
  headers       TEXT,
  status        TEXT NOT NULL DEFAULT 'pending',
  attempts      INTEGER NOT NULL DEFAULT 0,
  last_error    TEXT,
  last_attempt_at TEXT,
  delivered_at  TEXT,
  payload_deleted_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_deliveries_status_received
  ON deliveries(status, received_at);
CREATE INDEX IF NOT EXISTS idx_deliveries_retention
  ON deliveries(status, payload_deleted_at, delivered_at);
