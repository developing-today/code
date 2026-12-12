-- #15538 (the #15482 split, retargeted to per-tenant D1 by the owner
-- ruling of 2026-11-26): the registry row records where a tenant's
-- event log lives.
--
-- The issue's rehome line: "at any moment a tenant's log is
-- DO-resident or D1-resident, and the registry row is where that fact
-- is read from." This migration adds that fact to `tenant_db`:
--
--   event_log            'do' while the log is in the tenant's Durable
--                        Object, 'd1' once a verified rehome has moved
--                        it into the tenant's D1 database. Every row
--                        written before this migration is DO-resident,
--                        so the column defaults to 'do'.
--   event_log_rehomed_at the time the flip to 'd1' was recorded. The
--                        DO's event tables are drained only after one
--                        retention interval from here, so a reader that
--                        still holds the old residency finds the events
--                        it expects until that interval has passed.
--
-- Both are identifiers and times, never content: the never-central
-- invariant (E design section 2.3) holds. This migration only adds.

ALTER TABLE tenant_db ADD COLUMN event_log TEXT NOT NULL DEFAULT 'do' CHECK (event_log IN ('do', 'd1'));
ALTER TABLE tenant_db ADD COLUMN event_log_rehomed_at TEXT;

UPDATE meta SET value = '4' WHERE name = 'schema_version';
