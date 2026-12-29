-- Post-apply oracle for 0029_force_rls.sql.
-- Every RLS-enabled table owned by the fleet migration surface must also
-- report relforcerowsecurity = true, and its table owner must still bypass.
do $$
declare
  failures text;
begin
  select string_agg(format('%I.%I (exists=%s, rls=%s, force=%s, owner_bypass=%s)',
      target.schema_name, target.table_name,
      c.oid is not null,
      coalesce(c.relrowsecurity, false),
      coalesce(c.relforcerowsecurity, false),
      coalesce(owner.rolsuper or owner.rolbypassrls, false)), ', ')
    into failures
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
  left join pg_namespace n on n.nspname = target.schema_name
  left join pg_class c on c.relnamespace = n.oid and c.relname = target.table_name
  left join pg_roles owner on owner.oid = c.relowner
  where c.oid is null
     or not c.relrowsecurity
     or not c.relforcerowsecurity
     or not (owner.rolsuper or owner.rolbypassrls);

  if failures is not null then
    raise exception '0029_force_rls check failed: %', failures;
  end if;
end
$$;

select '0029_force_rls passed: all 41 fleet-managed RLS tables are forced and their owners bypass RLS' as result;
