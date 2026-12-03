-- #1744 Move 1, step 3 (third refreshable cache): the fleet-feed
-- collector's fleet-feed.json becomes the aggregator-owned
-- agg_feed_snapshots table. Target: the shared PM database (live
-- copies in Turso since the 2026-11-18 recovery; this PostgreSQL
-- dialect is the contract the Turso bridge translates, as with
-- 20261105_0001, 20261116_0001, 20261122_0001, 20261129_0001,
-- 20261129_0002, 20261129_0003, 20261129_0004, 20261129_0005 and
-- 20261129_0006).
--
-- Additive and reversible: the table holds no rows until a later
-- execution slice wires a DB writer for the collector, and the
-- down migration refuses to drop a non-empty table.
-- fleet-feed.json remains the only live backend and the rollback
-- target; this slice is schema-only — it copies no rows and
-- switches no readers or writers.
--
-- The column contract mirrors the FleetFeed document the reader
-- validates in aggregator/src/feed.ts: the collector assembles
-- one whole document per collection and publishes it atomically,
-- and the freshness reconciler names a snapshot by the pair
-- (generatedAt, sha256 of the file) (aggregator/src/
-- freshness-reconcile.ts), so the table holds one row per
-- published snapshot under that identity — generated_at is the
-- key, hash is the file's sha256 carrying the hash shape the
-- event contract already states, version is the document's
-- literal version (1), and payload is the document exactly as
-- written. The document's
-- sections stay projections of their own stores (several already
-- carry their own contracts — quota-current, the identity
-- registry's source records, charges); typing them here would
-- double-book those contracts, so they ride in the payload as
-- the file carries them. A published snapshot is immutable (its
-- hash covers its bytes) and history is pruned by deletion, so
-- the grants are select/insert/delete with no update, unlike
-- the in-place cache contracts.

CREATE TABLE public.agg_feed_snapshots (
  generated_at timestamptz PRIMARY KEY,
  version integer NOT NULL CHECK (version = 1),
  hash text NOT NULL CHECK (hash ~ '^[0-9a-f]{64}$'),
  payload jsonb NOT NULL CHECK (jsonb_typeof(payload) = 'object'),
  stored_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE public.agg_feed_snapshots ENABLE ROW LEVEL SECURITY;

GRANT SELECT, INSERT, DELETE ON public.agg_feed_snapshots TO service_role;

COMMENT ON TABLE public.agg_feed_snapshots IS
  'Fleet feed snapshots (#1744 Move 1 step 3): one row per published fleet-feed.json document under its (generated_at, hash) identity, hash being the sha256 of the file; the file remains the live backend and rollback target until a later execution slice wires a DB writer.';
