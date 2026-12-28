# Research Supplement: PostgreSQL `pg_walinspect` -- SQL-Level WAL Record & Block Forensics

- **Batch**: `21513-b180` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H235`-`H237`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [PostgreSQL Documentation: F.39. `pg_walinspect`](https://www.postgresql.org/docs/current/pgwalinspect.html), [PostgreSQL 16 Release Notes](https://www.postgresql.org/docs/16/release-16.html), and [`contrib/pg_walinspect/pg_walinspect.c`](https://doxygen.postgresql.org/pg__walinspect_8c.html), covering SQL-level Write-Ahead Log inspection, block attribution, WAL volume statistics, and version/privilege boundaries.

## 2. Core Inspection Functions & LSN Semantics (`H235`)

- **SQL interface to WAL**: `pg_walinspect` provides `pg_waldump`-like inspection over SQL against the server's current timeline ID:
  - `pg_get_wal_record_info(in_lsn pg_lsn)`: returns metadata for the valid WAL record at or after `in_lsn` (raising an error if no next valid record exists).
  - `pg_get_wal_records_info(start_lsn pg_lsn, end_lsn pg_lsn)`: returns one row per valid WAL record between `start_lsn` and `end_lsn`.
  - `pg_get_wal_block_info(...)`: returns one row per block reference (including `reltablespace`, `reldatabase`, `relfilenode`, `block_data_len`, and `block_fpi_len`); records with zero block references (such as `COMMIT`) emit no rows. Pair with `pg_filenode_relation(reltablespace, relfilenode)` to map modified blocks back to table/index names.
- **Post-record LSN nuance**: Functions like `pg_logical_emit_message` return the LSN _after_ the inserted record; passing that LSN as `in_lsn` or `start_lsn` inspects the _next_ record instead.

## 3. WAL Volume Aggregation & PostgreSQL 16 API Changes (`H236`)

- **`pg_get_wal_stats(start_lsn, end_lsn, per_record boolean DEFAULT false)`**: Aggregates WAL record counts and sizes by `resource_manager` (default) or per `record_type` (`per_record => true`), ideal for isolating full-page-image (FPI) or B-tree split spikes during incident forensics.
- **PostgreSQL 16 cleanup**: PostgreSQL 16 removed the redundant `pg_get_wal_records_info_till_end_of_wal()` and `pg_get_wal_stats_till_end_of_wal()` functions; callers on PG 16+ pass a high `end_lsn` (such as `'FFFFFFFF/FFFFFFFF'` or the server's current LSN) directly to `pg_get_wal_records_info()` and `pg_get_wal_stats()`.

## 4. Privileges & Operational Guardrails (`H237`)

- **Default access control**: Execution is restricted by default to superusers and members of the `pg_read_server_files` predefined role (superusers may explicitly `GRANT EXECUTE` to diagnostic roles).
- **Avoid materializing block payloads unnecessarily**: When only record headers or FPI counts are needed, avoid fetching full block data bytes to keep queries fast on high-throughput primaries or standbys.

## 5. Actionable Engineering Takeaways

1. **Use `pg_get_wal_stats(start_lsn, end_lsn, true)` first during WAL spikes**: Pinpoints whether WAL growth comes from `Heap` FPIs, `Btree` splits, or logical decoding messages before scanning individual records.
2. **Join `pg_get_wal_block_info` with `pg_filenode_relation` to find hot relations**: Maps raw `relfilenode` numbers directly to offending tables and indexes.
3. **Target the unified PG 16+ signatures (`pg_get_wal_records_info` / `pg_get_wal_stats`)**: Avoids broken runbooks referencing the removed `*_till_end_of_wal()` functions.

## 6. References

- [PostgreSQL Documentation: F.39. `pg_walinspect` -- Low-Level WAL Inspection](https://www.postgresql.org/docs/current/pgwalinspect.html)
- [PostgreSQL 16 Release Notes (Section E.17)](https://www.postgresql.org/docs/16/release-16.html)
- [PostgreSQL Doxygen: `contrib/pg_walinspect/pg_walinspect.c`](https://doxygen.postgresql.org/pg__walinspect_8c.html)
- **Post-record LSN nuance**: Functions like `pg_logical_emit_message` return the LSN _after_ the inserted record; passing that LSN as `in_lsn` or `start_lsn` inspects the _next_ record instead.
