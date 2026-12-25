-- 0029_fleet_runtime_role.sql — establish a default-deny PostgREST runtime
-- role for the Fleet database (#24838). This first slice only registers the
-- role with PostgREST. It intentionally grants no schema/table privileges and
-- creates no policies; later slices must add explicit least-privilege access
-- together with the application connection cutover.
do $$
begin
  if not exists (select 1 from pg_roles where rolname = 'fleet_runtime') then
    create role fleet_runtime nologin noinherit nobypassrls;
  else
    alter role fleet_runtime nologin noinherit nobypassrls;
  end if;
end $$;

grant fleet_runtime to authenticator;
