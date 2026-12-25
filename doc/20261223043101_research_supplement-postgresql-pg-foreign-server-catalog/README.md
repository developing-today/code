# PostgreSQL System Catalog: pg_foreign_server

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b567` (`code-producer-seat`)
- **Cells**: `H751`, `H752`, `H753`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

The PostgreSQL system catalog **`pg_foreign_server`** stores foreign server definitions created under SQL/MED (`CREATE SERVER`, `ALTER SERVER`, `DROP SERVER`). A foreign server describes an external data source (such as a remote database or external service) accessed through a registered foreign-data wrapper in `pg_foreign_data_wrapper`.

## Key Catalog Columns

Per the current PostgreSQL documentation for `pg_foreign_server`:

- **`oid`** (`oid`): Row identifier for the foreign server definition.
- **`srvname`** (`name`): Name of the foreign server.
- **`srvowner`** (`oid`, references `pg_authid.oid`): Owner of the foreign server.
- **`srvfdw`** (`oid`, references `pg_foreign_data_wrapper.oid`): OID of the foreign-data wrapper backing this foreign server.
- **`srvtype`** (`text`): Optional server type string supplied at creation time.
- **`srvversion`** (`text`): Optional server version string supplied at creation time.
- **`srvacl`** (`aclitem[]`): Access privileges (`GRANT`/`REVOKE USAGE`) controlling which roles may create foreign tables or user mappings against this server.
- **`srvoptions`** (`text[]`): Foreign-server-specific options stored as `keyword=value` strings (validated by the wrapper's `fdwvalidator` function if present).

## Information Schema View & Operational Notes

- **`information_schema.foreign_servers`**: Exposes foreign servers defined in the current database that are accessible to the current user (as owner or via granted privileges), mapping `srvname`, `srvtype`, `srvversion`, and `srvowner` to SQL-standard identifier columns (`foreign_server_name`, `foreign_data_wrapper_name`, `foreign_server_type`, `foreign_server_version`, `authorization_identifier`).
- **Security Hygiene**: Because `srvoptions` is readable in system catalogs by roles with access to the server metadata, credentials such as passwords belong in per-role `pg_user_mapping` (`CREATE USER MAPPING`) rather than in `srvoptions`.

## Primary Sources

- [PostgreSQL Documentation (Current): pg_foreign_server](https://www.postgresql.org/docs/current/catalog-pg-foreign-server.html)
- [PostgreSQL Documentation (Current): information_schema.foreign_servers](https://www.postgresql.org/docs/current/infoschema-foreign-servers.html)
