-- Oracle for #24835: both lane tables have RLS enabled and no policies,
-- so PostgreSQL's default is deny for roles subject to RLS.
-- Run after 0028_agent_lane_rls.sql; this check is read-only.
begin;
do $$
declare
  table_name text;
begin
  foreach table_name in array array['lanes', 'repo_task_lane_ledger'] loop
    if not exists (
      select 1
        from pg_class c
        join pg_namespace n on n.oid = c.relnamespace
       where n.nspname = 'agent'
         and c.relname = table_name
         and c.relrowsecurity
    ) then
      raise exception 'agent.% must have row-level security enabled', table_name;
    end if;

    if exists (
      select 1
        from pg_class c
        join pg_namespace n on n.oid = c.relnamespace
       where n.nspname = 'agent'
         and c.relname = table_name
         and c.relforcerowsecurity
    ) then
      raise exception 'agent.% must not force RLS; preserve owner maintenance behavior', table_name;
    end if;

    if exists (
      select 1
        from pg_policies p
       where p.schemaname = 'agent'
         and p.tablename = table_name
    ) then
      raise exception 'agent.% must remain default-deny with no policies', table_name;
    end if;
  end loop;
end $$;
rollback;
