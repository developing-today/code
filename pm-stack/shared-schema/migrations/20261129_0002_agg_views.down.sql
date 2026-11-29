-- #1744 down migration for agg_views. Refuses to drop the table
-- while it still holds rows: a rollback must export/replay the rows
-- to the views.json file store first (the file backend is the
-- rollback target, and it must not silently lose views the DB is
-- ahead of).
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM public.agg_views) THEN
    RAISE EXCEPTION 'refusing to drop non-empty agg_views; export rows to the views.json file store first';
  END IF;
END $$;

DROP TABLE public.agg_views;
