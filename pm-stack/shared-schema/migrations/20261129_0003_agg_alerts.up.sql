-- #1744 Move 1, step 2 (fourth store group): the alerts incident
-- ledger becomes the aggregator-owned agg_alerts_* tables. Target:
-- the shared PM database (live copies in Turso since the 2026-11-18
-- recovery; this PostgreSQL dialect is the contract the Turso bridge
-- in aggregator/src/turso-stores.ts translates, as with 20261105_0001,
-- 20261116_0001, 20261122_0001, 20261129_0001 and 20261129_0002).
--
-- Additive and reversible: the tables hold no rows until a later
-- execution slice wires a DB writer for alerts, and the down
-- migration refuses to drop a non-empty table. The live alerts.*
-- store (aggregator/src/alerts.ts, reached through the Turso bridge)
-- remains the only live backend and the rollback target; this slice
-- is schema-only — it copies no rows and switches no readers or
-- writers.
--
-- Column contracts mirror the Incident, IncidentEvent and
-- NotificationSendRow records and the store's own SQL in
-- aggregator/src/alerts.ts: typed columns for every field, the
-- event detail kept as one jsonb object, and the store's dedupe
-- invariant as a database index — at most one non-closed incident
-- per (source, incident_key), which is exactly the ON CONFLICT
-- target the intake insert names. Incidents mutate in place (ack,
-- close, occurrence bumps) but are never deleted, and incident
-- events and notification sends are append-only ledgers whose only
-- update is the sends' acted-on stamp, so the grants follow that
-- shape. The push-subscription registry is deliberately not part of
-- this contract: it holds Web Push key material (p256dh / auth
-- secrets) that never belongs in the shared schema.
--
-- The event id keeps the live store's numeric sequence shape; the
-- assignment mechanism (identity/sequence default) is the writer
-- slice's concern — this contract pins the type and the key, as the
-- filters contract for agg_views pins the object shape and leaves
-- key validation at the application boundary.

CREATE TABLE public.agg_alerts_incidents (
  id text PRIMARY KEY CHECK (btrim(id) <> ''),
  source text NOT NULL CHECK (btrim(source) <> ''),
  incident_key text NOT NULL CHECK (btrim(incident_key) <> ''),
  severity text NOT NULL CHECK (severity IN ('critical', 'warning', 'info')),
  title text NOT NULL CHECK (btrim(title) <> ''),
  body text,
  status text NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'acked', 'closed')),
  first_seen_at timestamptz NOT NULL DEFAULT now(),
  last_seen_at timestamptz NOT NULL DEFAULT now(),
  delivered_at timestamptz,
  escalated_at timestamptz,
  acked_at timestamptz,
  closed_at timestamptz,
  occurrences integer NOT NULL DEFAULT 1 CHECK (occurrences >= 1)
);

-- Intake dedupe (alerts.ts openIncident): a fresh insert opens the
-- incident; a conflict on the still-open row bumps occurrences
-- instead. Closed incidents do not block a reopened key.
CREATE UNIQUE INDEX agg_alerts_incidents_open_key_idx
  ON public.agg_alerts_incidents (source, incident_key)
  WHERE status <> 'closed';

-- Pending-delivery scans read the still-open set in first-seen order.
CREATE INDEX agg_alerts_incidents_status_seen_idx
  ON public.agg_alerts_incidents (status, first_seen_at);

CREATE TABLE public.agg_alerts_incident_events (
  id integer PRIMARY KEY,
  incident_id text NOT NULL REFERENCES public.agg_alerts_incidents(id) ON DELETE RESTRICT,
  at timestamptz NOT NULL DEFAULT now(),
  kind text NOT NULL CHECK (kind IN ('opened', 'duplicate_suppressed', 'delivered', 'escalated', 'acked', 'closed', 'reopened')),
  detail jsonb CHECK (detail IS NULL OR jsonb_typeof(detail) = 'object')
);

-- The mirror/cursor reads walk one incident's events in id order.
CREATE INDEX agg_alerts_incident_events_incident_idx
  ON public.agg_alerts_incident_events (incident_id, id);

CREATE TABLE public.agg_alerts_notification_sends (
  id integer PRIMARY KEY,
  class text NOT NULL CHECK (btrim(class) <> ''),
  object_ref text NOT NULL CHECK (btrim(object_ref) <> ''),
  incident_id text REFERENCES public.agg_alerts_incidents(id) ON DELETE RESTRICT,
  outcome text NOT NULL CHECK (btrim(outcome) <> ''),
  sent_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT now(),
  acted_on_at timestamptz
);

ALTER TABLE public.agg_alerts_incidents ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.agg_alerts_incident_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.agg_alerts_notification_sends ENABLE ROW LEVEL SECURITY;

GRANT SELECT, INSERT, UPDATE ON public.agg_alerts_incidents TO service_role;
GRANT SELECT, INSERT ON public.agg_alerts_incident_events TO service_role;
GRANT SELECT, INSERT, UPDATE ON public.agg_alerts_notification_sends TO service_role;

COMMENT ON TABLE public.agg_alerts_incidents IS
  'Alert incidents (#1744 Move 1 step 2) as the aggregator-owned incident record; the live alerts store remains the live backend and rollback target until a later execution slice wires a DB writer.';
COMMENT ON TABLE public.agg_alerts_incident_events IS
  'Append-only incident lifecycle events (#1744 Move 1 step 2): opened, duplicate_suppressed, delivered, escalated, acked, closed, reopened.';
COMMENT ON TABLE public.agg_alerts_notification_sends IS
  'Append-only notification send ledger (#1744 Move 1 step 2): one row per send attempt; acted_on_at is stamped by the exactly-once ack transition.';
