-- #15538 (the #15482 split, retargeted to per-tenant D1 by the owner
-- ruling of 2026-11-26): the registry row records the tenant's D1
-- database.
--
-- The issue's provisioning line: "The `tenant_db` registry row records
-- `backend = d1` and the `database_id`." This migration adds that
-- column. A row whose backend is d1 carries its D1 database id here and
-- leaves turso_db_id / turso_db_url NULL; a row on an older backend
-- keeps its Turso columns and leaves database_id NULL. The Turso
-- columns stay (rows already written under them must still read), so
-- this migration only adds.
--
-- The never-central invariant (E design section 2.3) holds: a D1
-- database id is an identifier, not a credential. The Worker binding
-- is the credential boundary (#15538, "Credential story"), so no token,
-- connection string or password column exists for D1 tenants.
--
-- `backend` carries no CHECK constraint in the baseline (its comment
-- enumerates the vocabulary), so d1 needs no constraint change here;
-- TenantOpsDO's request route is where the vocabulary is enforced.

ALTER TABLE tenant_db ADD COLUMN database_id TEXT;

UPDATE meta SET value = '3' WHERE name = 'schema_version';
