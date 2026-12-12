-- fleet-conductor-hosted (#16851): this Worker's own additive table.
-- The coordinator-provisioned tables (conductor_driver et al.) are
-- NOT created or altered here; this migration adds only the
-- heartbeat/meta store the scaffold writes, so applying it can never
-- disturb the single-driver state the handover rule governs.
CREATE TABLE IF NOT EXISTS conductor_hosted_meta (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
