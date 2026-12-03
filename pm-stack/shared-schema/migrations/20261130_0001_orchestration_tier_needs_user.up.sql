-- #13507 slice A10: the orchestration tier rename, schema tier.
-- Widen orch_items.tier to accept 'needsUser' beside 'needsDrew'
-- (dual-accept window), and data-update stored rows to the new
-- value in the same pass. SQLite has no ALTER ... ADD CONSTRAINT,
-- and the Turso translator passes statements through, so the widen
-- is a table rebuild in both dialects: create the replacement with
-- the widened check, copy with the tier mapped, drop, rename,
-- recreate the indexes. orch_items has no inbound foreign keys
-- (its own keys point at orch_runs), so the rebuild is safe.
-- PostgreSQL-only dressing (RLS, grants) is re-applied after the
-- rename; the Turso translator drops those statements.

CREATE TABLE public.orch_items_new (
  id text PRIMARY KEY CHECK (btrim(id) <> ''),
  tier text NOT NULL CHECK (tier IN ('needsDrew', 'needsUser', 'needsOrchestrator')),
  kind text NOT NULL CHECK (btrim(kind) <> ''),
  title text NOT NULL,
  source text NOT NULL,
  state text CHECK (state IS NULL OR btrim(state) <> ''),
  reason text NOT NULL,
  ref text,
  since timestamptz NOT NULL,
  last_seen_at timestamptz NOT NULL,
  item jsonb NOT NULL CHECK (jsonb_typeof(item) = 'object'),
  first_seen_run_id text NOT NULL
    REFERENCES public.orch_runs (run_id) ON DELETE RESTRICT,
  last_seen_run_id text NOT NULL
    REFERENCES public.orch_runs (run_id) ON DELETE RESTRICT,
  CONSTRAINT orch_items_seen_order_check CHECK (last_seen_at >= since),
  CONSTRAINT orch_items_document_identity_check CHECK ((item ->> 'id' = id) IS TRUE)
);

INSERT INTO public.orch_items_new
  (id, tier, kind, title, source, state, reason, ref, since,
   last_seen_at, item, first_seen_run_id, last_seen_run_id)
SELECT id,
       CASE tier WHEN 'needsDrew' THEN 'needsUser' ELSE tier END,
       kind, title, source, state, reason, ref, since,
       last_seen_at, item, first_seen_run_id, last_seen_run_id
  FROM public.orch_items;

DROP TABLE public.orch_items;

ALTER TABLE public.orch_items_new RENAME TO orch_items;

CREATE INDEX orch_items_tier_state_idx
  ON public.orch_items (tier, state);

CREATE INDEX orch_items_last_seen_run_idx
  ON public.orch_items (last_seen_run_id);

ALTER TABLE public.orch_items ENABLE ROW LEVEL SECURITY;

GRANT SELECT, INSERT, UPDATE, DELETE ON public.orch_items TO service_role;
