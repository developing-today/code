-- #1744 Move 1, step 2 (third store): saved dashboard views become
-- the aggregator-owned agg_views table. Target: the shared PM
-- database (live copies in Turso since the 2026-11-18 recovery; this
-- PostgreSQL dialect is the contract the Turso bridge in
-- aggregator/src/turso-stores.ts translates, as with 20261105_0001,
-- 20261116_0001, 20261122_0001 and 20261129_0001).
--
-- Additive and reversible: the table holds no rows until a later
-- execution slice wires a DB writer for views, and the down
-- migration refuses to drop a non-empty table. The file store
-- (views.json) remains the only live backend and the rollback
-- target; this slice is schema-only — it copies no rows and
-- switches no readers or writers.
--
-- Column contract mirrors the SavedView record and the validators
-- in aggregator/src/views.ts: typed columns for every field, the
-- filters kept as one jsonb object (the known-key / value-shape
-- validation stays at the application boundary, as verb-specific
-- payload validation does for agg_actions), and the store's two
-- cross-row invariants as database indexes — view names are unique
-- per owner in trimmed case-insensitive form, and an owner has at
-- most one default view. Unlike the append-only annotation store,
-- views are mutated in place (rename, set-default) and deleted
-- (delete-view), so the grants include UPDATE and DELETE.

CREATE TABLE public.agg_views (
  id text PRIMARY KEY CHECK (btrim(id) <> ''),
  name text NOT NULL CHECK (btrim(name) <> '' AND length(name) <= 120),
  owner text NOT NULL CHECK (btrim(owner) <> ''),
  filters jsonb NOT NULL CHECK (
    jsonb_typeof(filters) = 'object'
    AND filters <> '{}'::jsonb
  ),
  is_default boolean NOT NULL DEFAULT false,
  created_at timestamptz NOT NULL,
  updated_at timestamptz NOT NULL
);

-- Names are stored pre-trimmed by the app validators, so lower(name)
-- is the store's normalized comparison form (normalizedViewName in
-- aggregator/src/views.ts).
CREATE UNIQUE INDEX agg_views_owner_name_idx
  ON public.agg_views (owner, lower(name));

-- At most one default view per owner (setDefault clears the previous
-- default in the same mutation).
CREATE UNIQUE INDEX agg_views_owner_default_idx
  ON public.agg_views (owner)
  WHERE is_default;

ALTER TABLE public.agg_views ENABLE ROW LEVEL SECURITY;

GRANT SELECT, INSERT, UPDATE, DELETE ON public.agg_views TO service_role;

COMMENT ON TABLE public.agg_views IS
  'Saved dashboard views (#1744 Move 1 step 2) as the aggregator-owned view record; views.json remains the live file backend and rollback target until a later execution slice wires a DB writer.';
