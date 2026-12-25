# Research Supplement: PostgreSQL `pg_stat_sys_indexes`

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track H (`H691-H693`)
- **Batch**: `21513-b522` (`code-producer-seat`)
- **Canonical Sources**:
  - PostgreSQL Documentation (The Cumulative Statistics System -- `pg_stat_all_indexes` / `pg_stat_sys_indexes`): https://www.postgresql.org/docs/current/monitoring-stats.html#MONITORING-PG-STAT-ALL-INDEXES-VIEW

## Overview

`pg_stat_sys_indexes` is a built-in PostgreSQL cumulative statistics view that exposes index access counters exclusively for **system catalog tables** (`pg_catalog` and `information_schema` relations, plus their TOAST tables). It shares the exact column schema of `pg_stat_all_indexes` and `pg_stat_user_indexes`, filtering `pg_stat_all_indexes` to system schemas so DBAs and automated observability collectors can isolate catalog lookup pressure from user-table index activity.

## Key Columns and Semantics

1. **Identifiers**: `relid` (table OID), `indexrelid` (index OID), `schemaname`, `relname`, `indexrelname`.
2. **Access Counters**:
   - `idx_scan`: Number of index scans initiated on the catalog index (for example, `pg_class_oid_index`, `pg_attribute_relid_attnum_index`, or `pg_statistic_relid_att_inh_index`).
   - `idx_tup_read`: Number of index entries returned by scans on that index.
   - `idx_tup_fetch`: Number of live table rows fetched by simple index scans using that index (excluding bitmap index scans and index-only scans that do not visit the heap).
3. **Recency (PostgreSQL 16+)**: `last_idx_scan` records the timestamp of the most recent scan on the catalog index, aiding diagnosis of bursty DDL or planner-metadata storms.

## Diagnostic Use Cases

- **Metadata Churn & Temp-Table Storms**: Rapidly climbing `idx_scan` counts on `pg_class_relname_nsp_index`, `pg_attribute_relid_attnum_index`, and `pg_depend_reference_index` indicate heavy temporary-table creation/deletion or frequent prepared-statement re-planning.
- **Catalog Bloat Triage**: Pairing `pg_stat_sys_indexes` (`idx_tup_read` vs. `idx_tup_fetch`) with `pg_stat_sys_tables` helps verify whether autovacuum is keeping system catalog indexes lean under high-DDL workloads.
