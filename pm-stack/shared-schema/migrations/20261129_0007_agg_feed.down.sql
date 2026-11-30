-- #1744 down migration for the agg_feed_snapshots table. Refuses
-- to drop the table while it still holds rows: a rollback must
-- replay the newest snapshot's payload back to fleet-feed.json
-- first (the file is the rollback target, and it must not
-- silently lose the snapshot the aggregator is rendering).
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM public.agg_feed_snapshots) THEN
    RAISE EXCEPTION 'refusing to drop non-empty agg_feed_snapshots table; replay the newest snapshot payload to fleet-feed.json first';
  END IF;
END $$;

DROP TABLE public.agg_feed_snapshots;
