-- 0029_force_rls.sql — make table owners subject to RLS on every table
-- managed by the fleet migration surface.
--
-- The deployed Postgres owner role must continue to bypass RLS for schema
-- migrations and owner-path maintenance. service_role remains the explicit
-- RLS-bypassing application/admin role (0005_grants.sql). Refuse to apply
-- FORCE if any target table is owned by a role that would lose access.

do $$
declare
  unsafe_owners text;
begin
  select string_agg(format('%I.%I (owner %I)', n.nspname, c.relname, owner.rolname), ', ')
    into unsafe_owners
  from (values
    ('agent', 'checkpoints'),
    ('agent', 'events'),
    ('agent', 'lanes'),
    ('agent', 'leases'),
    ('agent', 'repo_snapshots'),
    ('agent', 'repo_task_lane_ledger'),
    ('agent', 'tasks'),
    ('agent', 'token_expirations'),
    ('agent', 'watermarks'),
    ('agent', 'workers'),
    ('ainventory', 'benchmark_results'),
    ('ainventory', 'findings'),
    ('ainventory', 'ingest_batches'),
    ('ainventory', 'interpretation_runs'),
    ('ainventory', 'measurement_events'),
    ('ainventory', 'models'),
    ('ainventory', 'notes'),
    ('ainventory', 'price_events'),
    ('ainventory', 'provider_policies'),
    ('ainventory', 'sheet_rows'),
    ('ainventory', 'sources'),
    ('automation', 'events'),
    ('automation', 'ingest_batches'),
    ('automation', 'sheet_rows'),
    ('automation', 'sources'),
    ('ci', 'events'),
    ('engineering', 'events'),
    ('engineering', 'ingest_batches'),
    ('engineering', 'records'),
    ('engineering', 'sheet_rows'),
    ('engineering', 'sources'),
    ('finance', 'events'),
    ('finance', 'ingest_batches'),
    ('finance', 'sheet_rows'),
    ('finance', 'sources'),
    ('ideas', 'ideas'),
    ('ideas', 'sources'),
    ('research', 'events'),
    ('research', 'ingest_batches'),
    ('research', 'sheet_rows'),
    ('research', 'sources')
  ) as target(schema_name, table_name)
  join pg_namespace n on n.nspname = target.schema_name
  join pg_class c on c.relnamespace = n.oid and c.relname = target.table_name
  join pg_roles owner on owner.oid = c.relowner
  where not (owner.rolsuper or owner.rolbypassrls);

  if unsafe_owners is not null then
    raise exception '0029_force_rls would block table-owner access; provision BYPASSRLS for these owners before retrying: %', unsafe_owners;
  end if;
end
$$;

alter table agent.checkpoints force row level security;
alter table agent.events force row level security;
alter table agent.lanes force row level security;
alter table agent.leases force row level security;
alter table agent.repo_snapshots force row level security;
alter table agent.repo_task_lane_ledger force row level security;
alter table agent.tasks force row level security;
alter table agent.token_expirations force row level security;
alter table agent.watermarks force row level security;
alter table agent.workers force row level security;
alter table ainventory.benchmark_results force row level security;
alter table ainventory.findings force row level security;
alter table ainventory.ingest_batches force row level security;
alter table ainventory.interpretation_runs force row level security;
alter table ainventory.measurement_events force row level security;
alter table ainventory.models force row level security;
alter table ainventory.notes force row level security;
alter table ainventory.price_events force row level security;
alter table ainventory.provider_policies force row level security;
alter table ainventory.sheet_rows force row level security;
alter table ainventory.sources force row level security;
alter table automation.events force row level security;
alter table automation.ingest_batches force row level security;
alter table automation.sheet_rows force row level security;
alter table automation.sources force row level security;
alter table ci.events force row level security;
alter table engineering.events force row level security;
alter table engineering.ingest_batches force row level security;
alter table engineering.records force row level security;
alter table engineering.sheet_rows force row level security;
alter table engineering.sources force row level security;
alter table finance.events force row level security;
alter table finance.ingest_batches force row level security;
alter table finance.sheet_rows force row level security;
alter table finance.sources force row level security;
alter table ideas.ideas force row level security;
alter table ideas.sources force row level security;
alter table research.events force row level security;
alter table research.ingest_batches force row level security;
alter table research.sheet_rows force row level security;
alter table research.sources force row level security;
