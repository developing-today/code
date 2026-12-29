# PostgreSQL System Catalog: `pg_user_mapping` and `pg_user_mappings`

## Scope and Context

- **Batch / Track**: `21513-b571` / Track H (`H757-H759`)
- **System Catalog Reference**: [PostgreSQL Documentation: Section 52.65 pg_user_mapping](https://www.postgresql.org/docs/current/catalog-pg-user-mapping.html)
- **System View Reference**: [PostgreSQL Documentation: Section 53.38 pg_user_mappings](https://www.postgresql.org/docs/current/view-pg-user-mappings.html)

## Catalog Schema (`pg_user_mapping`)

`pg_user_mapping` stores mappings from local PostgreSQL roles to remote users on foreign servers used by Foreign Data Wrappers (FDWs):

- `oid` (`oid`): Row identifier.
- `umuser` (`oid`): OID of the local role being mapped (references `pg_authid.oid`), or `0` when the mapping applies to `PUBLIC`.
- `umserver` (`oid`): OID of the foreign server containing this mapping (references `pg_foreign_server.oid`).
- `umoptions` (`text[]`): User mapping-specific options stored as `"keyword=value"` strings (frequently containing remote authentication credentials such as passwords).

## Access Control and the `pg_user_mappings` View

Because `umoptions` often holds remote passwords, direct read access to the underlying `pg_user_mapping` catalog is restricted from normal users. Non-superusers and administrative queries should inspect the `pg_user_mappings` system view instead, which exposes:

- `umid` (`oid`), `srvid` (`oid`), `srvname` (`name`), `umuser` (`oid`), `usename` (`name`), and `umoptions` (`text[]`).

## `umoptions` Masking Rules

To prevent credential leakage across roles sharing a cluster, `pg_user_mappings` masks `umoptions` as `NULL` unless at least one of the following holds:

1. The current user is the mapped local user **and** either owns the foreign server or holds `USAGE` privilege on it.
2. The current user owns the foreign server **and** the mapping is for `PUBLIC` (`umuser = 0`).
3. The current user is a superuser.

## Operational Guidance

- Avoid granting broad superuser privileges solely to audit FDW mappings; query `pg_user_mappings` to verify role-to-server bindings without exposing secret `umoptions` values to unprivileged auditors.
- When migrating or backing up FDW configurations, account for `umuser = 0` (`PUBLIC`) mappings separately from named role OIDs so server-level defaults are preserved accurately.
