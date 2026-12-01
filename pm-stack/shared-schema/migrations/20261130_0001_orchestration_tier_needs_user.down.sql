-- #13507 slice A10 rollback: map 'needsUser' rows back to
-- 'needsDrew' and rebuild orch_items with the original tier check.
-- Data-preserving (a rebuild, not a drop), so unlike the create
-- migrations' downs this one does not refuse non-empty tables:
-- every row survives, with its tier mapped back.

CREATE TABLE public.orch_items_old (
  id text PRIMARY KEY CHECK (btrim(id) <> ''),
  tier text NOT NULL CHECK (tier IN ('needsDrew', 'needsOrchestrator')),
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

INSERT INTO public.orch_items_old
  (id, tier, kind, title, source, state, reason, ref, since,
   last_seen_at, item, first_seen_run_id, last_seen_run_id)
SELECT id,
       CASE tier WHEN 'needsUser' THEN 'needsDrew' ELSE tier END,
       kind, title, source, state, reason, ref, since,
       last_seen_at, item, first_seen_run_id, last_seen_run_id
  FROM public.orch_items;

DROP TABLE public.orch_items;

ALTER TABLE public.orch_items_old RENAME TO orch_items;

CREATE INDEX orch_items_tier_state_idx
  ON public.orch_items (tier, state);

CREATE INDEX orch_items_last_seen_run_idx
  ON public.orch_items (last_seen_run_id);

ALTER TABLE public.orch_items ENABLE ROW LEVEL SECURITY;

GRANT SELECT, INSERT, UPDATE, DELETE ON public.orch_items TO service_role;
