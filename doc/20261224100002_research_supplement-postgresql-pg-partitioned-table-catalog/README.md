# PostgreSQL `pg_partitioned_table` System Catalog

- **Track / Cells**: Track H (`H826-H828`)
- **Batch**: `21513-b626`
- **Primary Sources**:
  - [PostgreSQL Documentation: `pg_partitioned_table`](https://www.postgresql.org/docs/current/catalog-pg-partitioned-table.html)
  - [PostgreSQL Source: `src/include/catalog/pg_partitioned_table.h`](https://doxygen.postgresql.org/pg__partitioned__table_8h.html)

## Overview

The database-specific system catalog `pg_partitioned_table` (OID `3350`, indexed uniquely by `partrelid` via `PARTRELID` syscache) stores declarative partitioning metadata for every partitioned table in `pg_class`.

## Schema Columns

| Column          | Type           | Description                                                                                                                             |
| --------------- | -------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `partrelid`     | `oid`          | Primary-key reference to the partitioned table in `pg_class.oid`.                                                                       |
| `partstrat`     | `char`         | Partitioning strategy: `h` (hash), `l` (list), or `r` (range).                                                                          |
| `partnatts`     | `int2`         | Number of columns/expressions in the partition key.                                                                                     |
| `partdefid`     | `oid`          | `pg_class.oid` of the default partition, or `0` if none exists.                                                                         |
| `partattrs`     | `int2vector`   | Array of `partnatts` column `attnum` values (`pg_attribute.attnum`); `0` marks an expression key rather than a simple column reference. |
| `partclass`     | `oidvector`    | Operator class OID (`pg_opclass.oid`) for each partition key element.                                                                   |
| `partcollation` | `oidvector`    | Collation OID (`pg_collation.oid`) for each key element, or `0` if non-collatable.                                                      |
| `partexprs`     | `pg_node_tree` | `nodeToString()` expression trees for every `0` entry in `partattrs`; `NULL` when all keys are simple columns.                          |

## Relevance to `developing-today/code`

Provides a concise catalog schema reference for introspecting declarative partition strategies, default-partition presence, expression-based partition keys, and operator-class bindings in PostgreSQL schema tools.
