# PostgreSQL `pg_statio_sys_sequences` System Sequence I/O Statistics View

- **Batch**: `21513-b533` (`offset-producer-seat`, Track H, cells `H706-H708`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation -- The Cumulative Statistics System (`pg_statio_sys_sequences`), `https://www.postgresql.org/docs/current/monitoring-stats.html`

## 1. Overview and Scope

`pg_statio_sys_sequences` is a built-in PostgreSQL cumulative statistics view that reports block-level I/O statistics for sequence relations belonging to system schemas (`pg_catalog`, `information_schema`, and `pg_toast`). It is the system-schema filtered projection of `pg_statio_all_sequences`, complementing `pg_statio_user_sequences` (which covers application/user sequences).

In a stock PostgreSQL installation, core internal catalogs generate OIDs via the cluster-wide OID counter rather than SQL sequence objects, so `pg_statio_sys_sequences` typically returns zero rows unless an extension or administrative setup creates sequence objects inside a system schema. Monitoring it remains valuable in fleet-wide schema hygiene audits and complete `pg_statio_*` telemetry collectors.

## 2. View Schema and Column Semantics

| Column       | Type     | Semantics                                                                           |
| ------------ | -------- | ----------------------------------------------------------------------------------- |
| `relid`      | `oid`    | OID of the sequence relation (`pg_class.oid`, `relkind = 'S'`).                     |
| `schemaname` | `name`   | Schema containing the sequence (`pg_catalog`, `pg_toast`, or `information_schema`). |
| `relname`    | `name`   | Name of the sequence relation.                                                      |
| `blks_read`  | `bigint` | Number of disk blocks read (not found in `shared_buffers`) for this sequence.       |
| `blks_hit`   | `bigint` | Number of buffer hits in PostgreSQL `shared_buffers` for this sequence.             |

### Key Accounting Rules

1. **Single-Page Relation Structure**: Every PostgreSQL sequence is stored as a single 8 KiB heap-like relation page containing its current value, log counter, and `is_called` state. Under normal operation, any active sequence should exhibit a near-100% `blks_hit` ratio after its first read.
2. **WAL Batching (`SEQ_LOG_VALS`)**: Advancing a sequence (`nextval()`) touches the sequence buffer in `shared_buffers` (`blks_hit`), while PostgreSQL logs advances in batches (default 32 values) to reduce WAL overhead.
3. **Per-Database Reset Boundary**: Counters accumulate from database start or the most recent `pg_stat_reset()` / `pg_stat_reset_single_table_counters(relid)` call.

## 3. Diagnostic Queries

### 3.1 Audit Unexpected System-Schema Sequences and Cache Hit Ratios

```sql
SELECT
    relid,
    schemaname,
    relname,
    blks_read,
    blks_hit,
    CASE
        WHEN (blks_hit + blks_read) = 0 THEN 100.0
        ELSE round(100.0 * blks_hit / (blks_hit + blks_read), 2)
    END AS hit_ratio_pct
FROM pg_statio_sys_sequences
ORDER BY blks_read DESC, blks_hit DESC;
```

### 3.2 Unified Sequence I/O Accounting Check

To verify that user + system sequence views partition `pg_statio_all_sequences` cleanly:

```sql
SELECT
    (SELECT count(*) FROM pg_statio_all_sequences)  AS all_seqs,
    (SELECT count(*) FROM pg_statio_user_sequences) AS user_seqs,
    (SELECT count(*) FROM pg_statio_sys_sequences)  AS sys_seqs;
```

## 4. Operational Guidance

- **Unexpected Rows Signal Schema Misplacement**: Non-empty output in `pg_statio_sys_sequences` usually indicates an extension or DBA script created a sequence inside `pg_catalog` or `information_schema`. Audit `pg_depend` for owning extensions before migrating or dropping objects.
- **Persistent `blks_read` Growth**: Because a sequence occupies only a single 8 KiB page, repeated `blks_read` increments indicate severe `shared_buffers` thrashing across the instance rather than a sequence-specific bottleneck.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify PostgreSQL documentation URL (`https://www.postgresql.org/docs/current/monitoring-stats.html`), and confirm view columns match PostgreSQL catalog definitions.
