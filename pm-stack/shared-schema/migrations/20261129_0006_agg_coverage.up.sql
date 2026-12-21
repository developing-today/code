-- #1744 Move 1, step 3 (second refreshable cache): the coverage
-- snapshot file (coverage-snapshot.json) becomes the
-- aggregator-owned agg_coverage_* tables. Target: the shared PM
-- database (live copies in Turso since the 2026-11-18 recovery;
-- this PostgreSQL dialect is the contract the Turso bridge
-- translates, as with 20261105_0001, 20261116_0001, 20261122_0001,
-- 20261129_0001, 20261129_0002, 20261129_0003, 20261129_0004 and
-- 20261129_0005).
--
-- Additive and reversible: the tables hold no rows until a later
-- execution slice wires a DB writer for the coverage store, and
-- the down migration refuses to drop a non-empty table.
-- coverage-snapshot.json remains the only live backend and the
-- rollback target; this slice is schema-only — it copies no rows
-- and switches no readers or writers.
--
-- Column contracts mirror the CoverageSnapshotFile and
-- RepoCoverage records in aggregator/src/coverage.ts: the file's
-- three report slots (baseline, current, weekly) become one row
-- per slot, the fixed rotation anchor (anchorAt) rides on each
-- report row as the file stamps it, and each report's per-repo
-- census rows carry the counts exactly as the collector emits
-- them — a non-negative integer, or null when that count's query
-- failed ("unavailable, not zero", #3992), which the checks state
-- directly. The week-over-week rotation itself (weekly promotes
-- to baseline, never the refreshed current) is writer semantics
-- over these rows, not a schema invariant. Reports and their repo
-- rows mutate in place under their keys, so the grants follow
-- that shape, as with the other cache contracts.

CREATE TABLE public.agg_coverage_reports (
  slot text PRIMARY KEY CHECK (slot IN ('baseline', 'current', 'weekly')),
  generated_at timestamptz NOT NULL,
  anchor_at timestamptz
);

CREATE TABLE public.agg_coverage_repos (
  slot text NOT NULL REFERENCES public.agg_coverage_reports(slot) ON DELETE RESTRICT,
  repo text NOT NULL CHECK (btrim(repo) <> ''),
  open_issues integer CHECK (open_issues IS NULL OR open_issues >= 0),
  gate_now integer CHECK (gate_now IS NULL OR gate_now >= 0),
  gate_next integer CHECK (gate_next IS NULL OR gate_next >= 0),
  stale_open_issues integer CHECK (stale_open_issues IS NULL OR stale_open_issues >= 0),
  stale_issues_collected_at timestamptz,
  stale_issues_error text,
  pool_items integer CHECK (pool_items IS NULL OR pool_items >= 0),
  pool_unset_status integer CHECK (pool_unset_status IS NULL OR pool_unset_status >= 0),
  pool_unset_area integer CHECK (pool_unset_area IS NULL OR pool_unset_area >= 0),
  PRIMARY KEY (slot, repo)
);

ALTER TABLE public.agg_coverage_reports ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.agg_coverage_repos ENABLE ROW LEVEL SECURITY;

GRANT SELECT, INSERT, UPDATE ON public.agg_coverage_reports TO service_role;
GRANT SELECT, INSERT, UPDATE ON public.agg_coverage_repos TO service_role;

COMMENT ON TABLE public.agg_coverage_reports IS
  'Coverage snapshot reports (#1744 Move 1 step 3): one row per file slot (baseline, current, weekly) with the fixed rotation anchor; coverage-snapshot.json remains the live backend and rollback target until a later execution slice wires a DB writer.';
COMMENT ON TABLE public.agg_coverage_repos IS
  'Per-repo coverage census rows (#1744 Move 1 step 3): counts are non-negative or null — null means the count''s query failed (unavailable, not zero).';
