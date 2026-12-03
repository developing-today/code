-- #1744 Move 2, P1 contract: the projector's shared side becomes
-- public.shared_items and public.shared_links. Target: the shared PM
-- database (live copies in Turso since the 2026-11-18 recovery; this
-- PostgreSQL dialect is the contract the Turso bridge translates, as
-- with 20261105_0001, 20261116_0001, 20261122_0001, 20261129_0001,
-- 20261129_0002 and 20261129_0003).
--
-- This slice also records the projector's P1 location decision the
-- plan and the shared-schema README left open: the shared entity
-- tables land here, in the shared database alongside shared_comments
-- and shared_events, because #3142's constraint puts shared entities
-- in the shared store and reserves the local libSQL file for what
-- already runs on it. The projector's operational tables
-- (pmp_deliveries, pmp_delivery_errors, pmp_sync_state,
-- pmp_push_events, pmp_hot_events, pmp_consumer_checkpoints) stay
-- pmp_-namespaced in the projector's own libSQL database (Move 2
-- step 4) and deliberately get no shared contract; the projection
-- tables' projector-local half (pmp_items / pmp_comments and the
-- pmp_v_* read views) likewise stays local — shared_items is the
-- common-field contract Move 2 step 2 dual-writes to, not a copy of
-- the projector's read model.
--
-- Additive and reversible: the tables hold no rows until the Move 2
-- execution slice (gated on Move 1 stability) wires the dual-write,
-- and the down migration refuses to drop a non-empty table. The
-- projector's projector.db (pm-stack/projector/schema.sql) remains
-- the only live backend and the rollback target; this slice is
-- schema-only — it copies no rows and switches no readers or
-- writers, and pmp_links remains the registry of record until the
-- execution slice promotes shared_links to canonical.
--
-- Column contracts mirror pmp_items and pmp_links in
-- pm-stack/projector/schema.sql field for field: the repo-qualified
-- ref ("owner/repo#N") is the join key everywhere, labels and
-- assignees keep the projector's JSON-array shape (the array shape
-- itself is the writer's contract, as the agg_views contract leaves
-- key validation at the application boundary), and the link
-- registry's (subject, ref, relation) triple is the primary key,
-- exactly the contract Move 2 step 3 names for the canonical
-- shared_links source. state_reason carries no value list: the
-- projector stores what the payload reports ('completed' |
-- 'not_planned' | null today) and a contract narrower than the
-- source would reject rows the execution slice must carry. Items
-- and links both mutate in place (projection refreshes, link note
-- edits) and rows leave only through the projector's own deletion
-- handling, so the grants follow that shape.

CREATE TABLE public.shared_items (
  ref text PRIMARY KEY CHECK (btrim(ref) <> ''),
  repo text NOT NULL CHECK (btrim(repo) <> ''),
  number integer NOT NULL CHECK (number > 0),
  kind text NOT NULL CHECK (kind IN ('issue', 'pr')),
  url text NOT NULL CHECK (btrim(url) <> ''),
  api_url text NOT NULL CHECK (btrim(api_url) <> ''),
  title text NOT NULL,
  state text NOT NULL CHECK (state IN ('open', 'closed')),
  state_reason text,
  draft boolean NOT NULL DEFAULT false,
  merged boolean NOT NULL DEFAULT false,
  author text,
  labels jsonb NOT NULL DEFAULT '[]'::jsonb,
  assignees jsonb NOT NULL DEFAULT '[]'::jsonb,
  created_at timestamptz NOT NULL,
  updated_at timestamptz NOT NULL,
  closed_at timestamptz,
  merged_at timestamptz,
  source_updated_at timestamptz NOT NULL,
  fetched_at timestamptz NOT NULL
);

-- The projector's own read indexes carry over: per-repo reads, the
-- open/closed split, and the issue/PR split.
CREATE INDEX shared_items_repo_idx ON public.shared_items (repo);
CREATE INDEX shared_items_state_idx ON public.shared_items (state);
CREATE INDEX shared_items_kind_idx ON public.shared_items (kind);

CREATE TABLE public.shared_links (
  subject text NOT NULL CHECK (btrim(subject) <> ''),
  ref text NOT NULL REFERENCES public.shared_items(ref) ON DELETE RESTRICT CHECK (btrim(ref) <> ''),
  relation text NOT NULL DEFAULT 'relates' CHECK (btrim(relation) <> ''),
  note text,
  created_by text,
  created_at timestamptz NOT NULL,
  PRIMARY KEY (subject, ref, relation)
);

-- Both directions of the registry are hot: every link for a subject
-- (the dashboard's per-item panel) and every subject for an item
-- (the projector's pmp_v_links_items join).
CREATE INDEX shared_links_subject_idx ON public.shared_links (subject);
CREATE INDEX shared_links_ref_idx ON public.shared_links (ref);

ALTER TABLE public.shared_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.shared_links ENABLE ROW LEVEL SECURITY;

GRANT SELECT, INSERT, UPDATE ON public.shared_items TO service_role;
GRANT SELECT, INSERT, UPDATE ON public.shared_links TO service_role;

COMMENT ON TABLE public.shared_items IS
  'GitHub items (issues and PRs) as the shared cross-service item record (#1744 Move 2): the common-field contract the projector dual-writes from pmp_items; projector.db remains the live backend and rollback target until the Move 2 execution slice lands.';
COMMENT ON TABLE public.shared_links IS
  'The link registry as the shared cross-service record (#1744 Move 2 step 3): (subject, ref, relation) rows promoted from pmp_links, which remains the registry of record until the Move 2 execution slice promotes this table to canonical.';
