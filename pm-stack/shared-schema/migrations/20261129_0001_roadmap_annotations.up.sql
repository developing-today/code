-- #1744 Move 1, step 2 (second store): roadmap annotations become the
-- aggregator-owned agg_roadmap_annotations table, with the store's
-- alias map as agg_roadmap_annotation_aliases. Target: the shared PM
-- database (live copies in Turso since the 2026-11-18 recovery; this
-- PostgreSQL dialect is the contract the Turso bridge in
-- aggregator/src/turso-stores.ts translates, as with 20261105_0001,
-- 20261116_0001 and 20261122_0001).
--
-- Additive and reversible: the tables hold no rows until a later
-- execution slice wires a DB writer for roadmap annotations, and the
-- down migration refuses to drop non-empty tables. The file store
-- (roadmap-annotations.json) remains the only live backend and the
-- rollback target; this slice is schema-only — it copies no rows and
-- switches no readers or writers.
--
-- Column contract mirrors the RoadmapAnnotation record and the
-- record validators in aggregator/src/roadmap-annotations.ts: typed
-- columns for every field, the author kept as the same jsonb object
-- contract as agg_actions / shared_comments, and the append-only
-- shape of the store (rows are never updated or deleted) reflected
-- in the grants. The annotation date is a real date column, so the
-- database itself rejects impossible calendar dates the way
-- validRoadmapDate does; the 20,000-character body cap mirrors the
-- validator's capUnits bound (the app caps UTF-16 units, the column
-- counts characters, so the column check never rejects a record the
-- validator accepted).

CREATE TABLE public.agg_roadmap_annotations (
  id text PRIMARY KEY CHECK (btrim(id) <> ''),
  stable_ref text NOT NULL CHECK (btrim(stable_ref) <> ''),
  kind text NOT NULL CHECK (kind IN ('decision', 'outcome', 'context')),
  annotation_date date NOT NULL,
  author jsonb NOT NULL CHECK (
    jsonb_typeof(author) = 'object'
    AND coalesce(author->>'kind' IN ('drew', 'muse', 'agent'), false)
    AND nullif(btrim(author->>'id'), '') IS NOT NULL
    AND nullif(btrim(author->>'label'), '') IS NOT NULL
  ),
  body text NOT NULL CHECK (btrim(body) <> '' AND length(body) <= 20000),
  created_at timestamptz NOT NULL
);

-- The hot reads are per-subject annotation lists in (date, created_at)
-- order (forObject / all in aggregator/src/roadmap-annotations.ts).
CREATE INDEX agg_roadmap_annotations_subject_idx
  ON public.agg_roadmap_annotations (stable_ref, annotation_date, created_at);

ALTER TABLE public.agg_roadmap_annotations ENABLE ROW LEVEL SECURITY;

-- Append-only: the store adds annotations and never updates or
-- deletes them (history is immutable; corrections are new rows).
GRANT SELECT, INSERT ON public.agg_roadmap_annotations TO service_role;

COMMENT ON TABLE public.agg_roadmap_annotations IS
  'Roadmap annotations (#1744 Move 1 step 2) as the aggregator-owned annotation record; roadmap-annotations.json remains the live file backend and rollback target until a later execution slice wires a DB writer.';

CREATE TABLE public.agg_roadmap_annotation_aliases (
  alias_ref text PRIMARY KEY CHECK (btrim(alias_ref) <> ''),
  stable_ref text NOT NULL CHECK (btrim(stable_ref) <> ''),
  CONSTRAINT agg_roadmap_annotation_aliases_self_check CHECK (alias_ref <> stable_ref)
);

ALTER TABLE public.agg_roadmap_annotation_aliases ENABLE ROW LEVEL SECURITY;

-- Aliases are only ever added (addAlias refuses remapping to a
-- different stable ref and refuses self-aliases); existing rows are
-- never updated or deleted through the store.
GRANT SELECT, INSERT ON public.agg_roadmap_annotation_aliases TO service_role;

COMMENT ON TABLE public.agg_roadmap_annotation_aliases IS
  'Roadmap annotation alias map (#1744 Move 1 step 2): a reshuffled source-row ref resolves to the canonical stable ref that owns the annotation history.';
