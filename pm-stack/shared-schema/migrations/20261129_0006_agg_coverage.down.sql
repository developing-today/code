-- #1744 down migration for the agg_coverage_* tables. Refuses to
-- drop the tables while either still holds rows: a rollback must
-- export/replay the rows to coverage-snapshot.json first (the file
-- is the rollback target, and it must not silently lose the stored
-- baseline the week-over-week delta compares against).
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM public.agg_coverage_repos)
    OR EXISTS (SELECT 1 FROM public.agg_coverage_reports) THEN
    RAISE EXCEPTION 'refusing to drop non-empty agg_coverage_* tables; export rows to coverage-snapshot.json first';
  END IF;
END $$;

DROP TABLE public.agg_coverage_repos;
DROP TABLE public.agg_coverage_reports;
