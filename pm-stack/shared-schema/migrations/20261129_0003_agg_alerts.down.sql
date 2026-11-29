-- #1744 down migration for the alerts contract. Refuses to drop
-- either table while it still holds rows: a rollback must
-- export/replay the rows to the Turso alerts_* ledger first (the
-- live ledger is the rollback target, and it must not silently
-- lose incidents or sends the DB is ahead of). Tables drop in
-- reverse dependency order (sends reference incidents).
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM public.agg_notification_sends) THEN
    RAISE EXCEPTION 'refusing to drop non-empty agg_notification_sends; export rows to the Turso alerts_notification_sends ledger first';
  END IF;
  IF EXISTS (SELECT 1 FROM public.agg_incidents) THEN
    RAISE EXCEPTION 'refusing to drop non-empty agg_incidents; export rows to the Turso alerts_incidents ledger first';
  END IF;
END $$;

DROP TABLE public.agg_notification_sends;
DROP TABLE public.agg_incidents;
