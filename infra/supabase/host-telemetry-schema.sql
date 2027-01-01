-- Host telemetry schema for Supabase Postgres (zero D1/R2 write-quota burn).
-- Apply against any Supabase Postgres database, then set:
--   TELEMETRY_SUPABASE_URL = https://<project-ref>.supabase.co
--   TELEMETRY_SUPABASE_SERVICE_KEY = <service_role or secret key>
-- on the fleet-hosted Cloudflare Worker.
--
-- Writes are designed for PostgREST HTTP (no TCP/Hyperdrive driver required):
--   Upsert latest:  POST /rest/v1/host_telemetry_latest?on_conflict=host_id
--                   Prefer: resolution=merge-duplicates
--   Append sample:  POST /rest/v1/host_telemetry_samples
--   Read latest:    GET  /rest/v1/host_telemetry_latest?host_id=eq.<id>
--   Read history:   GET  /rest/v1/host_telemetry_samples?host_id=eq.<id>&order=captured_at.desc&limit=N

CREATE TABLE IF NOT EXISTS public.host_telemetry_latest (
  host_id TEXT PRIMARY KEY,
  captured_at TIMESTAMPTZ NOT NULL,
  hostname TEXT NOT NULL,
  os TEXT,
  arch TEXT,
  cpu_util_pct DOUBLE PRECISION,
  ram_used_pct DOUBLE PRECISION,
  disk_used_pct DOUBLE PRECISION,
  snapshot JSONB NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS public.host_telemetry_samples (
  id BIGSERIAL PRIMARY KEY,
  host_id TEXT NOT NULL,
  captured_at TIMESTAMPTZ NOT NULL,
  hostname TEXT NOT NULL,
  os TEXT,
  arch TEXT,
  cpu_util_pct DOUBLE PRECISION,
  ram_used_pct DOUBLE PRECISION,
  disk_used_pct DOUBLE PRECISION,
  snapshot JSONB NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_host_telemetry_samples_host_time
  ON public.host_telemetry_samples (host_id, captured_at DESC);

CREATE INDEX IF NOT EXISTS idx_host_telemetry_samples_captured_at
  ON public.host_telemetry_samples (captured_at);

-- Retention helper: prune samples older than p_days (default 7 days).
-- Schedule via pg_cron or Supabase Edge Function daily.
CREATE OR REPLACE FUNCTION public.prune_host_telemetry_samples(p_days INTEGER DEFAULT 7)
RETURNS BIGINT
LANGUAGE plpgsql
SECURITY DEFINER
AS $$
DECLARE
  v_deleted BIGINT;
BEGIN
  DELETE FROM public.host_telemetry_samples
  WHERE captured_at < now() - make_interval(days => GREATEST(p_days, 1));
  GET DIAGNOSTICS v_deleted = ROW_COUNT;
  RETURN v_deleted;
END;
$$;
