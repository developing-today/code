# Research Supplement: PostgreSQL `UNLOGGED` Tables -- `_init` Fork & Crash Recovery

- **Batch**: `21513-b117` (`code-producer-seat`)
- **Track / Cells**: Track H (`H151`-`H153`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL `CREATE UNLOGGED TABLE` write-ahead log (WAL) bypass behavior, initialization fork (`_init`) crash-recovery truncation mechanics, replication exclusions, and logged/unlogged conversion costs from [PostgreSQL Documentation: `CREATE TABLE`](https://www.postgresql.org/docs/current/sql-createtable.html) and the [PostgreSQL Wiki: Operations Cheat Sheet](https://wiki.postgresql.org/wiki/Operations_cheat_sheet).

## 2. Primary Specification & Grounded Mechanics

### 2.1 WAL Bypass, Persistence Across Clean Shutdowns & `_init` Fork Reset

- **No WAL Writes**: Data written to an `UNLOGGED` table is not recorded in the write-ahead log, making writes considerably faster than ordinary logged tables at the cost of crash safety.
- **Clean Shutdown vs. Crash / Archive Recovery**: Unlogged table contents persist across clean database shutdowns and restarts, but are automatically truncated after a crash, unclean shutdown, or archive recovery.
- **Initialization Fork (`_init`)**: Each unlogged relation maintains an initialization fork (`_init`) on disk (an empty 0-block fork for tables and an empty 1-block fork for indexes). During crash recovery, PostgreSQL erases the main and auxiliary forks of unlogged relations and copies the `_init` fork over the main fork, resetting the table and its indexes to a valid empty state.

### 2.2 Dependent Objects, Replication Exclusion & `SET LOGGED` Rewrites

- **Indexes & Owned Sequences**: Any indexes created on an unlogged table are automatically unlogged, and sequences owned by an unlogged table (for example via `SERIAL` or `IDENTITY` columns) are also created unlogged.
- **Partitioning & Replication Limits**: `UNLOGGED` is not supported for partitioned tables, and unlogged table contents are not replicated to standby servers via physical streaming replication or logical replication.
- **Toggling Durability (`ALTER TABLE ... SET LOGGED / SET UNLOGGED`)**: Converting an existing table between logged and unlogged requires a full table rewrite (taking an `ACCESS EXCLUSIVE` lock and writing the entire relation to WAL when transitioning to `LOGGED`).

## 3. Architecture & Operational Guardrails

| Hazard                                           | Root Cause                                                                                                     | Guardrail                                                                                                    |
| ------------------------------------------------ | -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| Silent data loss after host crash or failover    | Storing durable business state in `UNLOGGED` tables or relying on standby replicas to retain unlogged rows     | Restrict `UNLOGGED` tables to rebuildable caches, staging tables, or ephemeral session/scratch data          |
| Unexpected write-lock outage during `SET LOGGED` | Running `ALTER TABLE ... SET LOGGED` on a large active table without accounting for full rewrite and WAL spike | Schedule durability conversions during maintenance windows or migrate via dual-write / shadow table swap     |
| Standby query errors or empty reads              | Querying an unlogged table on a hot standby replica where the relation is empty/unaccessible                   | Route unlogged-table workloads strictly to the primary or replace with logged tables when replicas read them |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`CREATE TABLE` -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/sql-createtable.html)
- [Operations Cheat Sheet -- PostgreSQL Wiki](https://wiki.postgresql.org/wiki/Operations_cheat_sheet)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent data loss after host crash or failover | Storing durable business state in `UNLOGGED` tables or relying on standby replicas to retain unlogged rows | Restrict `UNLOGGED` tables to rebuildable caches, staging tables, or ephemeral session/scratch data |
  | Unexpected write-lock outage during `SET LOGGED` | Running `ALTER TABLE ... SET LOGGED` on a large active table without accounting for full rewrite and WAL spike | Schedule durability conversions during maintenance windows or migrate via dual-write / shadow table swap |
  | Standby query errors or empty reads | Querying an unlogged table on a hot standby replica where the relation is empty/unaccessible | Route unlogged-table workloads strictly to the primary or replace with logged tables when replicas read them |
