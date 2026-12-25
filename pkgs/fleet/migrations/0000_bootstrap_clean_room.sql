-- 0000_bootstrap_clean_room: base objects the rest of the chain assumes
-- but no numbered migration creates (#24473).
--
-- Two gaps made the migration chain non-replayable from an empty
-- database (found by lane 1552-N's clean-room verification of #24378):
--
--   1. agent.workers rows for the four production repo-workers.
--      0020_lane_identity inserts agent.lanes rows whose worker_id
--      FK references agent.workers; in production the fleet daemon
--      registers the workers, so no migration ever seeded them and a
--      fresh replay fails at 0020 with lanes_worker_id_fkey.
--   2. agent.repo_task_lane_ledger. Every claimant migration
--      (pm-stack/opencode-claimant 0021+) redefines functions against
--      this table, but it is created with the live DB, not by any
--      migration (the repo's own fixture says so:
--      pm-stack/opencode-claimant/test/migration-0027.schema.sql).
--
-- This file runs first (lexical order) and is fully idempotent, so
-- applying it to the live database is a no-op: the workers table DDL
-- below is migration-0001's verbatim, the seed is
-- on-conflict-do-nothing, and the ledger create is if-not-exists
-- with the column set the claimant migrations and the repo's test
-- fixtures use (plus launched_by, stamped by migration-0023's
-- bind/fail paths, and created_at).
--
-- Clean-room replay contract: apply pkgs/fleet/migrations/*.sql in
-- lexical order (this file first), then the claimant migrations;
-- no out-of-band seeding is required.

create schema if not exists agent;

create table if not exists agent.workers (
  id            text primary key,
  role          text not null,
  display_name  text,
  status        text not null default 'idle'
                check (status in ('idle','working','blocked','offline')),
  last_heartbeat_at timestamptz,
  created_at    timestamptz not null default now()
);

insert into agent.workers (id, role) values
  ('repo-worker-code', 'repo-worker'),
  ('repo-worker-opencode', 'repo-worker'),
  ('repo-worker-openchamber', 'repo-worker'),
  ('repo-worker-nix', 'repo-worker')
on conflict (id) do nothing;

create table if not exists agent.repo_task_lane_ledger (
  task_id          bigint primary key,
  queue            text,
  assigned_lane    text,
  executed_lane    text,
  exclusion_reason text,
  assigned_by      text,
  session_id       text,
  launched_by      text,
  created_at       timestamptz not null default now(),
  updated_at       timestamptz not null default now()
);
