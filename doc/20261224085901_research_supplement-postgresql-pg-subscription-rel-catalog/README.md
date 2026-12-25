# PostgreSQL `pg_subscription_rel` System Catalog

- **Track / Cells**: Track H (`H823-H825`)
- **Batch**: `21513-b624`
- **Primary Sources**:
  - [PostgreSQL Documentation: `pg_subscription_rel`](https://www.postgresql.org/docs/current/catalog-pg-subscription-rel.html)
  - [PostgreSQL Documentation: System Catalogs Overview](https://www.postgresql.org/docs/current/catalogs-overview.html)

## Overview

The database-specific system catalog `pg_subscription_rel` records the logical replication state of every replicated table and sequence for each subscription. It forms a many-to-many mapping between `pg_subscription` entries and local relations (`pg_class`), populated when a user executes `CREATE SUBSCRIPTION`, `ALTER SUBSCRIPTION ... REFRESH PUBLICATION`, or `ALTER SUBSCRIPTION ... REFRESH SEQUENCES`.

## Schema and State Codes

| Column       | Type     | Role                                                                                                                    |
| ------------ | -------- | ----------------------------------------------------------------------------------------------------------------------- |
| `srsubid`    | `oid`    | Reference to the subscription in `pg_subscription.oid`.                                                                 |
| `srrelid`    | `oid`    | Reference to the replicated table or sequence in `pg_class.oid`.                                                        |
| `srsubstate` | `char`   | Current synchronization state code for the table or sequence.                                                           |
| `srsublsn`   | `pg_lsn` | Remote LSN for state coordination (or publisher sequence page LSN for sequences); null prior to synchronization states. |

### `srsubstate` Lifecycle Transitions

- **Tables**:
  - `i`: initialize (relation registered, initial copy not yet started).
  - `d`: data is being copied by a table sync worker.
  - `f`: finished table copy.
  - `s`: synchronized (caught up to a coordinated LSN with the main apply worker).
  - `r`: ready (normal continuous logical replication).
- **Sequences**:
  - `i`: initialize.
  - `r`: ready (where `srsublsn` stores the publisher sequence's page LSN as of the last synchronization to detect out-of-sync sequences rather than continuous WAL progress).

## Relevance to `developing-today/code`

Provides a concise operational reference for inspecting logical replication bootstrap progress, detecting stalled table sync workers (`d`/`f`/`s`), and monitoring sequence synchronization state in PostgreSQL deployments.
