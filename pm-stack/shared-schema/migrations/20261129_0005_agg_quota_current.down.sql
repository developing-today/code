-- #1744 down migration for the agg_quota_current_* tables. Refuses
-- to drop the tables while either still holds rows: a rollback must
-- export/replay the rows to quota-current.json first (the file is
-- the rollback target, and it must not silently lose a fresher
-- measured state the DB is ahead of).
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM public.agg_quota_current_windows)
    OR EXISTS (SELECT 1 FROM public.agg_quota_current_entries) THEN
    RAISE EXCEPTION 'refusing to drop non-empty agg_quota_current_* tables; export rows to quota-current.json first';
  END IF;
END $$;

DROP TABLE public.agg_quota_current_windows;
DROP TABLE public.agg_quota_current_entries;
