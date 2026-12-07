-- #1744 Move 1, step 3 (first refreshable cache): the quota
-- gatherer's quota-current.json becomes the aggregator-owned
-- agg_quota_current_* tables. Target: the shared PM database (live
-- copies in Turso since the 2026-11-18 recovery; this PostgreSQL
-- dialect is the contract the Turso bridge translates, as with
-- 20261105_0001, 20261116_0001, 20261122_0001, 20261129_0001,
-- 20261129_0002, 20261129_0003 and 20261129_0004).
--
-- Additive and reversible: the tables hold no rows until a later
-- execution slice wires a DB writer for the gatherer, and the down
-- migration refuses to drop a non-empty table. quota-current.json
-- remains the only live backend and the rollback target; this slice
-- is schema-only — it copies no rows and switches no readers or
-- writers.
--
-- Column contracts mirror the QuotaCurrentEntry and window records
-- the reader validates in aggregator/src/quota-current.ts: one
-- entry per (service_id, provider_id) — several entries can share a
-- service, one per credential — carrying the file's generated_at
-- snapshot stamp, and one window row per named window under its
-- entry. The reader's ingest gates become checks where the database
-- can state them: the entry and window state lists, and the
-- non-negative window value the reader refuses at ingest (#15162).
-- The freshness precedence itself (fresh ok wins, stale/error
-- surfaces as state, never as zeros) is reader semantics over
-- measured_at, not a schema invariant. Snapshot replacement
-- mechanics are the execution slice's concern; entries and windows
-- mutate in place under their keys, so the grants follow that
-- shape, as with the other cache contracts.

CREATE TABLE public.agg_quota_current_entries (
  service_id text NOT NULL CHECK (btrim(service_id) <> ''),
  provider_id text NOT NULL CHECK (btrim(provider_id) <> ''),
  provider_name text NOT NULL,
  state text NOT NULL CHECK (state IN ('ok', 'error', 'lapsed', 'unconfigured')),
  measured_at timestamptz NOT NULL,
  source text NOT NULL,
  credential_watch boolean NOT NULL DEFAULT false,
  error text,
  credential_expires_at timestamptz,
  credential_source text CHECK (credential_source IN ('claude-code', 'opencode', 'environment')),
  generated_at timestamptz NOT NULL,
  PRIMARY KEY (service_id, provider_id)
);

CREATE TABLE public.agg_quota_current_windows (
  service_id text NOT NULL,
  provider_id text NOT NULL,
  name text NOT NULL CHECK (btrim(name) <> ''),
  value double precision CHECK (value IS NULL OR value >= 0),
  pct_of_limit double precision,
  value_label text,
  window_seconds double precision CHECK (window_seconds IS NULL OR window_seconds >= 0),
  resets_at timestamptz,
  measured_at timestamptz NOT NULL,
  source text NOT NULL,
  state text NOT NULL CHECK (state IN ('ok', 'error', 'lapsed')),
  PRIMARY KEY (service_id, provider_id, name),
  FOREIGN KEY (service_id, provider_id)
    REFERENCES public.agg_quota_current_entries (service_id, provider_id)
    ON DELETE RESTRICT
);

ALTER TABLE public.agg_quota_current_entries ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.agg_quota_current_windows ENABLE ROW LEVEL SECURITY;

GRANT SELECT, INSERT, UPDATE ON public.agg_quota_current_entries TO service_role;
GRANT SELECT, INSERT, UPDATE ON public.agg_quota_current_windows TO service_role;

COMMENT ON TABLE public.agg_quota_current_entries IS
  'Latest measured quota state per (service, provider) (#1744 Move 1 step 3), mirroring quota-current.json entries; the file remains the live backend and rollback target until a later execution slice wires a DB writer.';
COMMENT ON TABLE public.agg_quota_current_windows IS
  'Per-entry quota windows (#1744 Move 1 step 3): named usage windows with the reader''s ingest gates as checks (state list, non-negative value).';
