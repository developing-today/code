# Track H Supplement (H85-H87): PostgreSQL Logical Replication, wal_level & REPLICA IDENTITY

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Storage, Databases & Data Engines) -- `H85`, `H86`, `H87`
- **Created**: 2026-12-12T15:28:00Z

## 1. Scope & Motivation

PostgreSQL logical replication streams row-level change sets (`INSERT`,
`UPDATE`, `DELETE`, `TRUNCATE`) between databases via `CREATE PUBLICATION` and
`CREATE SUBSCRIPTION`, enabling zero-downtime major-version upgrades, selective
table replication, and CDC pipelines. Unlike physical streaming replication
(which replicates raw disk blocks byte-for-byte), logical decoding depends on
WAL verbosity (`wal_level`), per-table `REPLICA IDENTITY` settings, and
replication-slot lifecycle hygiene.

## 2. `wal_level` & Dynamic Logical Decoding Overhead (`H85`)

| `wal_level`             | Capabilities                                                                                                                                         | Operational Trade-Offs                                                                                                                                                                          |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`minimal`**           | Crash recovery only; skips row-level WAL for bulk ops (`CREATE TABLE`, `CLUSTER`, `REINDEX`, `TRUNCATE`, non-concurrent `REFRESH MATERIALIZED VIEW`) | Cannot support PITR, continuous archiving, or streaming standbys (`max_wal_senders` must be 0)                                                                                                  |
| **`replica`** (default) | WAL archiving, PITR, and physical read-only standbys                                                                                                 | In PostgreSQL 19+, creating the first logical replication slot can automatically raise the effective WAL level to `logical` (and revert to `replica` when the last slot is dropped/invalidated) |
| **`logical`**           | Adds logical decoding metadata on top of `replica` WAL                                                                                               | Increases WAL volume -- especially on tables configured with `REPLICA IDENTITY FULL` under heavy `UPDATE`/`DELETE` workloads                                                                    |

## 3. `REPLICA IDENTITY` & Row-Matching Requirements (`H86`)

To apply an `UPDATE` or `DELETE` on a subscriber, PostgreSQL must log enough
"old row" key columns in WAL to locate the target row:

- **`DEFAULT` (Primary Key)**: Logs primary-key column values on `UPDATE`/`DELETE`.
  Lowest WAL overhead; preferred for all replicated tables.
- **`USING INDEX <index_name>`**: Uses a specific `UNIQUE`, `NOT NULL`,
  non-partial, non-deferrable index when no primary key is declared.
- **`FULL`**: Logs the **entire** old row on every `UPDATE`/`DELETE`. Necessary
  only when a table lacks a primary key or unique index, or when downstream CDC
  consumers need full before-images -- but significantly inflates WAL volume
  and forces sequential/index lookups on subscribers.
- **`NOTHING`**: Records no old-row identity; `UPDATE`/`DELETE` statements on
  published tables will fail unless the publication omits those operations.

## 4. Operational Guardrails & Slot Hygiene (`H87`)

- **Bound Replication Slot WAL Retention**: An inactive or broken subscriber
  holds its logical replication slot open, preventing WAL recycling until the
  primary's disk fills. Always configure `max_slot_wal_keep_size` and alert on
  slot lag in `pg_replication_slots`.
- **Coordinate Schema (DDL) Changes**: Native logical replication does not
  automatically replicate DDL (`ALTER TABLE`); apply backward-compatible schema
  changes on subscribers _before_ publishers so incoming row streams do not
  halt the apply worker.
- **Avoid `REPLICA IDENTITY FULL` on Hot Wide Tables**: Add a surrogate primary
  key instead of enabling `REPLICA IDENTITY FULL` on write-heavy tables with
  wide text/JSONB columns.

## 5. Primary References

- PostgreSQL Documentation -- Section 19.5 Write Ahead Log (`wal_level`, `REPLICA IDENTITY FULL` WAL impact):
  https://www.postgresql.org/docs/current/runtime-config-wal.html
