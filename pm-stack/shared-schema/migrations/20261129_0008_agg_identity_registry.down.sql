-- #1744 down migration for the agg_identity_sessions table.
-- Refuses to drop the table while it still holds rows: a
-- rollback must export/replay the rows to the registry file
-- first (the file is the rollback target, and the registry's
-- durable identity history outlives the feed attention window —
-- it must not silently lose records no source still reports).
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM public.agg_identity_sessions) THEN
    RAISE EXCEPTION 'refusing to drop non-empty agg_identity_sessions table; export rows to the registry file first';
  END IF;
END $$;

DROP TABLE public.agg_identity_sessions;
