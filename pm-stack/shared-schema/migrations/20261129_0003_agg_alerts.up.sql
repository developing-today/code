-- #1744 Move 1, step 2 (fourth store): the alert throat's ledger
-- becomes the aggregator-owned agg_incidents and
-- agg_notification_sends tables. Target: the shared PM database
-- (live copies in Turso since the 2026-11-18 recovery; this
-- PostgreSQL dialect is the contract the Turso bridge in
-- aggregator/src/turso-stores.ts translates, as with 20261105_0001,
-- 20261116_0001, 20261122_0001, 20261129_0001 and 20261129_0002).
--
-- Additive and reversible: the tables hold no rows until a later
-- execution slice wires the throat's writer at them, and the down
-- migration refuses to drop non-empty tables. The live Turso
-- alerts_* ledger (alerts.ts) remains the only live backend and
-- the rollback target; this slice is schema-only — it copies no
-- rows and switches no readers or writers.
--
-- Column contracts mirror the Incident and NotificationSendRow
-- records and the writes in aggregator/src/alerts.ts: typed
-- columns for every field, the severity and status vocabularies
-- as checks, the send-outcome vocabulary as a check, and the
-- throat's one cross-row invariant as a database index — at most
-- one non-closed incident per (source, incident_key), the dedupe
-- the intake relies on. Incident lifecycle timestamps are stamped
-- by the ack / close / delivered / escalated transitions and stay
-- nullable until their transition happens. Incidents are mutated
-- in place and never deleted (closing is a status), and sends are
-- append-only except the exactly-once ack stamp on acted_on_at,
-- so the grants are SELECT, INSERT, UPDATE for both tables.
--
-- The third alerts store, incident_events, gets no table here:
-- per the shared-schema map it lands on the existing
-- public.shared_events (kind carries the incident-event kind,
-- ref carries the incident id) when the execution slice wires
-- the writer; the #6103 contract already holds that shape.

CREATE TABLE public.agg_incidents (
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

-- Dedupe: one live (non-closed) incident per (source, incident_key);
-- a closed incident never blocks a fresh one for the same key.
CREATE UNIQUE INDEX agg_incidents_live_key_idx
  ON public.agg_incidents (source, incident_key)
  WHERE status <> 'closed';

-- The pending-delivery and pending-escalation scans read open
-- incidents in first_seen_at order.
CREATE INDEX agg_incidents_status_first_seen_idx
  ON public.agg_incidents (status, first_seen_at);

ALTER TABLE public.agg_incidents ENABLE ROW LEVEL SECURITY;

GRANT SELECT, INSERT, UPDATE ON public.agg_incidents TO service_role;

COMMENT ON TABLE public.agg_incidents IS
  'Alert-throat incidents (#1744 Move 1 step 2) as the aggregator-owned incident record; the Turso alerts_incidents ledger remains the live backend and rollback target until a later execution slice wires the throat writer.';

CREATE TABLE public.agg_notification_sends (
  id text PRIMARY KEY CHECK (btrim(id) <> ''),
  class text NOT NULL CHECK (btrim(class) <> ''),
  object_ref text NOT NULL CHECK (btrim(object_ref) <> ''),
  incident_id text REFERENCES public.agg_incidents(id) ON DELETE RESTRICT,
  outcome text NOT NULL CHECK (
    outcome IN ('sent', 'suppressed-quiet', 'suppressed-dedupe', 'gone', 'error')
  ),
  sent_at timestamptz NOT NULL,
  acted_on_at timestamptz
);

-- The ack transition and the incident page read sends per incident.
CREATE INDEX agg_notification_sends_incident_idx
  ON public.agg_notification_sends (incident_id)
  WHERE incident_id IS NOT NULL;

ALTER TABLE public.agg_notification_sends ENABLE ROW LEVEL SECURITY;

GRANT SELECT, INSERT, UPDATE ON public.agg_notification_sends TO service_role;

COMMENT ON TABLE public.agg_notification_sends IS
  'Alert-throat send ledger (#1744 Move 1 step 2): one row per send attempt, acted_on_at stamped by the exactly-once ack transition; the Turso alerts_notification_sends ledger remains the live backend and rollback target until a later execution slice wires the throat writer.';
