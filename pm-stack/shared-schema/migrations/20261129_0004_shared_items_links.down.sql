-- #1744 down migration for the shared_items / shared_links tables.
-- Refuses to drop the tables while either still holds rows: a
-- rollback must export/replay the rows to the projector's
-- projector.db first (the projector store is the rollback target,
-- and it must not silently lose items or registry links the DB is
-- ahead of — pmp_links is the stack's one non-rebuildable registry).
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM public.shared_links)
    OR EXISTS (SELECT 1 FROM public.shared_items) THEN
    RAISE EXCEPTION 'refusing to drop non-empty shared_items/shared_links tables; export rows to the projector store first';
  END IF;
END $$;

DROP TABLE public.shared_links;
DROP TABLE public.shared_items;
