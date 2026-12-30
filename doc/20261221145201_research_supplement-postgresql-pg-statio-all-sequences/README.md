# PostgreSQL `pg_statio_all_sequences` I/O Statistics View Research Supplement

- **Batch**: `21513-b495` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H655-H657`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [PostgreSQL Documentation -- 27.2. The Cumulative Statistics System (`pg_statio_all_sequences`)](https://www.postgresql.org/docs/current/monitoring-stats.html)

## 1. Purpose & Companion Views

`pg_statio_all_sequences` exposes one row per sequence object in the current database, reporting cumulative buffer-pool I/O counters for sequence relation pages. PostgreSQL provides two filtered variants with identical schemas:

- **`pg_statio_user_sequences`**: Restricted to user-defined sequences.
- **`pg_statio_sys_sequences`**: Restricted to system catalog sequences (presently empty because PostgreSQL defines no system sequences).

## 2. Schema & Column Semantics

| Column       | Type     | Meaning                                      |
| ------------ | -------- | -------------------------------------------- |
| `relid`      | `oid`    | OID of the sequence relation                 |
| `schemaname` | `name`   | Schema containing the sequence               |
| `relname`    | `name`   | Sequence name                                |
| `blks_read`  | `bigint` | Number of disk blocks read for this sequence |
| `blks_hit`   | `bigint` | Number of buffer-cache hits in this sequence |

Each PostgreSQL sequence is stored as a single-page relation whose header holds the current `last_value` and `is_called` state. Every `nextval()` call that cannot be satisfied from a session-local `CACHE` reads or updates that single sequence page through shared buffers (and emits WAL every `SEQ_LOG_VALS` = 32 increments to amortize crash-recovery logging).

## 3. Diagnostic & Operational Patterns

1. **Buffer hit ratio**: High-frequency sequences almost always stay pinned hot in `shared_buffers` (`blks_hit >> blks_read`). Non-trivial `blks_read` growth on an active sequence signals severe shared-buffer eviction pressure.
2. **Sequence cache tuning**: Rapidly incrementing `blks_hit` on a single sequence under high concurrency points to contention on the sequence buffer lock; raising `ALTER SEQUENCE ... CACHE <n>` lets each backend pre-allocate `<n>` values per buffer access.
3. **Counter resets**: Counters accumulate in the cumulative statistics system (in shared memory since PostgreSQL 15) and can be reset per-relation via `pg_stat_reset_single_table_counters(relid)` or database-wide via `pg_stat_reset()`.

## 4. References

- PostgreSQL Documentation, Chapter 27.2, The Cumulative Statistics System: https://www.postgresql.org/docs/current/monitoring-stats.html
- PostgreSQL Documentation, Chapter 27, Monitoring Database Activity: https://www.postgresql.org/docs/current/monitoring.html
