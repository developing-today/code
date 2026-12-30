# PostgreSQL System Catalog: `pg_init_privs`

## Scope and Context

- **Batch / Track**: `21513-b573` / Track H (`H760-H762`)
- **Primary Reference**: [PostgreSQL Documentation: Section 52.28 pg_init_privs](https://www.postgresql.org/docs/current/catalog-pg-init-privs.html)

## Purpose

The `pg_init_privs` system catalog records the initial access privileges assigned to database objects when they were created by `initdb` or by `CREATE EXTENSION`. Retaining these baseline ACLs allows backup and inspection tools (such as `pg_dump`) to compare current object privileges against their initial state and emit only user-applied `GRANT`/`REVOKE` deltas.

## Catalog Columns (Table 52.28)

- `objoid` (`oid`): OID of the specific database object (references the OID column of the catalog named by `classoid`).
- `classoid` (`oid`): OID of the system catalog containing the object (references `pg_class.oid`).
- `objsubid` (`int4`): For a table column, the column number (`objoid` and `classoid` identify the parent table); `0` for all other object types.
- `privtype` (`char`): Code identifying the origin of the initial privileges:
  - `'i'`: Initial privileges set by `initdb` during cluster initialization.
  - `'e'`: Initial privileges set by `CREATE EXTENSION`.
- `initprivs` (`aclitem[]`): The initial access privilege array (formatted per PostgreSQL Section 5.9 ACL rules).

## Operational Guidance

- **Auditing Privilege Drift**: Join `pg_init_privs` against `pg_class` (via `classoid`) and target catalog ACL columns to detect custom `GRANT`/`REVOKE` changes applied on top of extension or system-catalog defaults.
- **Extension Upgrades**: Because `privtype = 'e'` tracks extension-seeded ACLs, avoid mutating `pg_init_privs` directly; manage permission adjustments through standard SQL `GRANT`/`REVOKE` statements so logical dumps remain reproducible.
