# PostgreSQL System Catalog: pg_foreign_data_wrapper

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b564` (`offset-producer-seat`)
- **Cells**: `H748`, `H749`, `H750`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

The PostgreSQL system catalog **`pg_foreign_data_wrapper`** stores foreign-data wrapper (FDW) definitions. A foreign-data wrapper is the SQL/MED mechanism through which PostgreSQL accesses external data residing on foreign servers (managed via `CREATE FOREIGN DATA WRAPPER`, `ALTER FOREIGN DATA WRAPPER`, and `DROP FOREIGN DATA WRAPPER`).

## Key Catalog Columns

Per the PostgreSQL current documentation for `pg_foreign_data_wrapper`:

- **`oid`** (`oid`): Row identifier for the foreign-data wrapper definition.
- **`fdwname`** (`name`): Name of the foreign-data wrapper.
- **`fdwowner`** (`oid`, references `pg_authid.oid`): Owner of the foreign-data wrapper.
- **`fdwhandler`** (`oid`, references `pg_proc.oid`): References the handler function responsible for supplying execution routines for the foreign-data wrapper (`0` if no handler is provided).
- **`fdwvalidator`** (`oid`, references `pg_proc.oid`): References the validator function responsible for checking the validity of options supplied to the foreign-data wrapper, foreign servers, and user mappings using this wrapper (`0` if no validator is provided).
- **`fdwconnection`** (`oid`, references `pg_proc.oid`): References the connection function responsible for creating a connection string for a logical replication subscription when the subscription uses a server based on this foreign-data wrapper (`0` if this wrapper does not support subscription connections).
- **`fdwacl`** (`aclitem[]`): Access privileges granted on the foreign-data wrapper.
- **`fdwoptions`** (`text[]`): Foreign-data wrapper-specific options stored as `keyword=value` strings.

## Operational & Introspection Notes

- **Zero-OID Semantics**: Handler, validator, and connection function OID columns store `0` when omitted, allowing metadata-only or non-subscription-capable wrappers without requiring stub `pg_proc` entries.
- **Logical Replication Integration**: The `fdwconnection` column connects SQL/MED server definitions with logical replication subscriptions, enabling centralized connection management via foreign servers rather than duplicating connection strings in `CREATE SUBSCRIPTION`.
- **Privilege & Dependency Relationships**: `fdwacl` governs `USAGE` privileges required to create foreign servers against the wrapper, while `fdwhandler`, `fdwvalidator`, and `fdwconnection` create catalog dependencies on `pg_proc`.

## Primary Sources

- [PostgreSQL Documentation (Current): pg_foreign_data_wrapper](https://www.postgresql.org/docs/current/catalog-pg-foreign-data-wrapper.html)
