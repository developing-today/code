-- #1744 down migration for the agg_alerts_* tables. Refuses to drop
-- the tables while any of them still holds rows: a rollback must
-- export/replay the rows to the live alerts store first (the live
-- store is the rollback target, and it must not silently lose
-- incidents, events or send records the DB is ahead of).
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM public.agg_alerts_notification_sends)
    OR EXISTS (SELECT 1 FROM public.agg_alerts_incident_events)
    OR EXISTS (SELECT 1 FROM public.agg_alerts_incidents) THEN
    RAISE EXCEPTION 'refusing to drop non-empty agg_alerts_* tables; export rows to the live alerts store first';
  END IF;
END $$;

DROP TABLE public.agg_alerts_notification_sends;
DROP TABLE public.agg_alerts_incident_events;
DROP TABLE public.agg_alerts_incidents;
