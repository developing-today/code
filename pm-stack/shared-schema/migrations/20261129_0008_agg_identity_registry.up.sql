-- #1744 Move 1, step 2 (identity registry): the aggregator's
-- session identity registry (deployed as identity-registry.json;
-- map row "registry.json") becomes the aggregator-owned
-- agg_identity_sessions table. Target: the shared PM database
-- (live copies in Turso since the 2026-11-18 recovery; this
-- PostgreSQL dialect is the contract the Turso bridge translates,
-- as with 20261105_0001, 20261116_0001, 20261122_0001,
-- 20261129_0001, 20261129_0002, 20261129_0003, 20261129_0004,
-- 20261129_0005, 20261129_0006 and 20261129_0007).
--
-- Additive and reversible: the table holds no rows until a later
-- execution slice wires a DB writer for the registry merge, and
-- the down migration refuses to drop a non-empty table. The
-- registry file remains the only live backend and the rollback
-- target; this slice is schema-only — it copies no rows and
-- switches no readers or writers.
--
-- The column contract mirrors the SessionRecord the load filter
-- validates in aggregator/src/registry.ts and the merge in
-- aggregator/src/sources/live.ts: identity is the pair (source,
-- id) the merge keys on, so that pair is the primary key. The
-- reader's gates become checks where the database can state
-- them: the source list is the RegistrySource type (the session
-- sources plus cron), provenance is the RegistryProvenance pair
-- and stays nullable because pre-migration records carry none,
-- and tokens_total is a finite non-negative number when present.
-- parent_id is a plain nullable column, deliberately not a
-- foreign key: the registry is loose v1 by design (registry.ts)
-- and a record's parent may never land in the registry itself.
-- Task refs ride as a text array under the seen-ids precedent
-- (20261116_0001); ref validity (parseRef) stays a validator
-- rule, as element shape is not a database check anywhere in
-- this schema. Records merge in place under their key and are
-- never deleted — the durable identity history outlives the
-- feed attention window (map) — so the grants are
-- select/insert/update with no delete.

CREATE TABLE public.agg_identity_sessions (
  source text NOT NULL CHECK (source IN ('opencode-sandbox', 'opencode-laptop', 'jules', 'claude-code', 'cron')),
  id text NOT NULL CHECK (btrim(id) <> ''),
  label text NOT NULL,
  agent_id text NOT NULL,
  agent_label text NOT NULL,
  provenance text CHECK (provenance IN ('verified', 'asserted-legacy')),
  parent_id text,
  started_at timestamptz,
  last_seen_at timestamptz,
  status text NOT NULL,
  model text,
  title text,
  directory text,
  tokens_total double precision CHECK (tokens_total IS NULL OR tokens_total >= 0),
  task_refs text[] NOT NULL DEFAULT '{}',
  PRIMARY KEY (source, id)
);

ALTER TABLE public.agg_identity_sessions ENABLE ROW LEVEL SECURITY;

GRANT SELECT, INSERT, UPDATE ON public.agg_identity_sessions TO service_role;

COMMENT ON TABLE public.agg_identity_sessions IS
  'Session identity registry (#1744 Move 1 step 2): one row per SessionRecord under its (source, id) identity, merged in place and never deleted; the registry file remains the live backend and rollback target until a later execution slice wires a DB writer.';
