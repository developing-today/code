-- Apply FORCE RLS to the original PostgreSQL external-comms table.
-- Keep the migration/owner path viable: a table owner that is neither a
-- superuser nor BYPASSRLS would lose access as soon as FORCE takes effect.
DO $force_external_comms_rls$
DECLARE
  table_owner text;
  rls_enabled boolean;
  owner_can_bypass boolean;
BEGIN
  SELECT owner.rolname, c.relrowsecurity,
         owner.rolsuper OR owner.rolbypassrls
    INTO table_owner, rls_enabled, owner_can_bypass
  FROM pg_class c
  JOIN pg_namespace n ON n.oid = c.relnamespace
  JOIN pg_roles owner ON owner.oid = c.relowner
  WHERE n.nspname = 'agent'
    AND c.relname = 'external_comms'
    AND c.relkind IN ('r', 'p');

  IF NOT FOUND THEN
    RAISE EXCEPTION 'migration-0003 requires existing table agent.external_comms';
  END IF;
  IF NOT rls_enabled THEN
    RAISE EXCEPTION 'migration-0003 requires RLS enabled on agent.external_comms';
  END IF;
  IF NOT owner_can_bypass THEN
    RAISE EXCEPTION
      'migration-0003 would block table-owner access: agent.external_comms owner % is neither superuser nor BYPASSRLS',
      table_owner;
  END IF;
END
$force_external_comms_rls$;

ALTER TABLE agent.external_comms FORCE ROW LEVEL SECURITY;
