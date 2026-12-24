# PostgreSQL 19 `pg_stat_lock` Cumulative Statistics View Research Supplement

- **Batch**: `21513-b497` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H658-H660`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [PostgreSQL Documentation -- 27.2. The Cumulative Statistics System (`pg_stat_lock`)](https://www.postgresql.org/docs/current/monitoring-stats.html)

## 1. Overview & Purpose

Introduced in PostgreSQL 19 (backed by `pg_stat_get_lock()`), `pg_stat_lock` provides cluster-wide cumulative lock contention and fast-path overflow counters across all 12 PostgreSQL lock types (matching `pg_locks.locktype`, including `relation`, `transactionid`, `tuple`, `virtualxid`, `advisory`, and `extend`). Whereas `pg_locks` and `pg_stat_activity` only capture point-in-time snapshots, `pg_stat_lock` lets operators track lock-wait volume and fast-path pressure continuously over time.

## 2. Schema & Column Semantics

| Column              | Type               | Meaning                                                                                                |
| ------------------- | ------------------ | ------------------------------------------------------------------------------------------------------ |
| `locktype`          | `text`             | Lockable object class (same taxonomy as `pg_locks.locktype`)                                           |
| `waits`             | `bigint`           | Number of qualifying waits due to conflicting locks                                                    |
| `wait_time`         | `double precision` | Cumulative wait time in milliseconds for qualifying waits                                              |
| `fastpath_exceeded` | `bigint`           | Number of lock acquisitions that spilled out of per-backend fast-path slots into the shared lock table |
| `stats_reset`       | `timestamptz`      | Timestamp of the last counter reset                                                                    |

Counters are cluster-wide and reset via `SELECT pg_stat_reset_shared('lock');`.

## 3. Qualifying Wait Semantics & Fast-Path Tuning

- **`deadlock_timeout` threshold**: `waits` and `wait_time` increment **only** when a backend waits longer than `deadlock_timeout` (default `1s`) _and_ subsequently acquires the lock. Short waits below `deadlock_timeout`, `lock_timeout` cancellations, and aborted deadlocks are not counted.
- **Fast-path overflow (`fastpath_exceeded`)**: Queries touching many partitions or indexes in a single transaction can exhaust per-backend fast-path lock slots (which scale with `max_locks_per_transaction`, default 128 in PostgreSQL 19) and spill into the contended shared lock table. Rising `fastpath_exceeded` under `locktype = 'relation'` is a direct signal to raise `max_locks_per_transaction` or tighten partition pruning.

## 4. References

- PostgreSQL 19 Documentation, Chapter 27.2, The Cumulative Statistics System: https://www.postgresql.org/docs/current/monitoring-stats.html
- ClickHouse Blog, New system views in PostgreSQL 19: https://clickhouse.com/blog/postgres-19-new-system-views
