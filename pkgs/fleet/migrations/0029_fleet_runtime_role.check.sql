-- 0029_fleet_runtime_role.check.sql — verify the safe PostgREST role contract.
-- Oracle: the role is selectable by PostgREST but cannot log in, bypass RLS,
-- inherit other roles, or read Fleet tables before an explicit policy/grant.
do $$
declare
  app_role record;
begin
  select rolcanlogin, rolinherit, rolsuper, rolbypassrls
    into app_role
    from pg_roles
   where rolname = 'fleet_runtime';

  if not found then
    raise exception 'fleet_runtime role does not exist';
  end if;
  if app_role.rolcanlogin then
    raise exception 'fleet_runtime must not accept direct logins';
  end if;
  if app_role.rolinherit then
    raise exception 'fleet_runtime must not inherit other role privileges';
  end if;
  if app_role.rolsuper or app_role.rolbypassrls then
    raise exception 'fleet_runtime must not be a superuser or bypass RLS';
  end if;
  if not pg_has_role('authenticator', 'fleet_runtime', 'MEMBER') then
    raise exception 'authenticator cannot select the fleet_runtime API role';
  end if;
  if has_schema_privilege('fleet_runtime', 'agent', 'USAGE')
     or has_table_privilege('fleet_runtime', 'agent.tasks', 'SELECT') then
    raise exception 'fleet_runtime must remain default-denied until grants and policies are explicit';
  end if;

  raise notice 'OK: fleet_runtime is NOBYPASSRLS and default-denied';
end $$;
