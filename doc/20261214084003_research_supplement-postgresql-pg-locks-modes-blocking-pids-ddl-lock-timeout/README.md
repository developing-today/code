# Research Supplement: PostgreSQL `pg_locks`, Lock Modes & DDL Lock-Queue Starvation

- **Batch**: `21513-b150` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H196`-`H198`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement summarizes PostgreSQL's [`pg_locks` system view](https://www.postgresql.org/docs/current/view-pg-locks.html), the 8 table-level lock modes, regular vs. `fastpath` and predicate locks, accurate blocker diagnosis with `pg_blocking_pids()`, and migration guardrails against `AccessExclusiveLock` lock-queue starvation.

## 2. `pg_locks` Architecture and Snapshot Caveats (`H196`)

`pg_locks` exposes one row per active lockable object, requested lock mode, and backend process (`pid`):

- **Three internal sources**: `pg_locks` combines data from the **regular lock manager** (split into regular shared-memory lock table entries and per-backend `fastpath = true` weak relation locks) and the **predicate lock manager** (`SIReadLock` for `SERIALIZABLE` isolation).
- **Non-atomic snapshot**: Per the official [`pg_locks` documentation](https://www.postgresql.org/docs/current/view-pg-locks.html), querying `pg_locks` is not guaranteed to be completely consistent across all backends simultaneously because fast-path locks and regular locks are read sequentially without freezing the entire lock manager.
- **Use `pg_blocking_pids(pid)` instead of naive self-joins**: Identifying blockers by self-joining `pg_locks` on `(relation, granted)` misses lock-mode compatibility rules, lock-queue ordering, and parallel worker groups. PostgreSQL explicitly recommends `pg_blocking_pids(pid)` to identify the exact PIDs blocking a waiting backend.

## 3. Table-Level Lock Modes and DDL Queue Starvation (`H197`)

PostgreSQL defines 8 table-level lock modes (weakest to strongest):

1. `AccessShareLock` (`SELECT`) -- conflicts only with `AccessExclusiveLock`.
2. `RowShareLock` (`SELECT FOR UPDATE/SHARE`) -- conflicts with `ExclusiveLock` and `AccessExclusiveLock`.
3. `RowExclusiveLock` (`INSERT`/`UPDATE`/`DELETE`) -- conflicts with `ShareLock` and stronger.
4. `ShareUpdateExclusiveLock` (`VACUUM` non-full, `ANALYZE`, `CREATE INDEX CONCURRENTLY`, `ALTER TABLE VALIDATE`).
5. `ShareLock` (`CREATE INDEX` non-concurrent) -- blocks concurrent writes.
6. `ShareRowExclusiveLock` (`CREATE TRIGGER`, some `ALTER TABLE`).
7. `ExclusiveLock` (`REFRESH MATERIALIZED VIEW CONCURRENTLY` internal phases).
8. `AccessExclusiveLock` (`ALTER TABLE`, `DROP TABLE`, `TRUNCATE`, `VACUUM FULL`, `LOCK TABLE`) -- conflicts with **all** lock modes, including `SELECT`.

- **Lock-queue starvation hazard**: Even if an `ALTER TABLE` waiting for `AccessExclusiveLock` has not yet been granted (`granted = false`) because a long-running analytics `SELECT` holds `AccessShareLock`, **every subsequent `SELECT` and DML statement queues behind the waiting `AccessExclusiveLock`**, causing an immediate site-wide pileup until the long `SELECT` finishes or the DDL times out.

## 4. `lock_timeout` and Safe Migration Guardrails (`H198`)

- **Always bound DDL with `SET LOCAL lock_timeout`**: Setting `lock_timeout = '2s'` (with bounded retry + backoff in the migration runner) guarantees that a blocked `ALTER TABLE` aborts cleanly before starving incoming application queries.
- **Avoid `CREATE INDEX` without `CONCURRENTLY`** on live tables (prevents `ShareLock` write stalls).
- **Monitor `pg_stat_activity` + `pg_blocking_pids(pid)`**: Alert on sessions waiting in `wait_event_type = 'Lock'` and on `idle in transaction` sessions holding relation locks.

## 5. Actionable Engineering & Lint Takeaways

1. **Require explicit `lock_timeout` in PostgreSQL DDL migrations**: Flag unguarded `ALTER TABLE` / `DROP` / `TRUNCATE` migration scripts that omit `SET lock_timeout`.
2. **Use `pg_blocking_pids(pid)` in lock-diagnostics queries**: Replace brittle `pg_locks` self-joins in runbooks and monitoring exporters with `pg_blocking_pids(pid)`.
3. **Require `CREATE INDEX CONCURRENTLY` on production tables**: Flag non-concurrent `CREATE INDEX` statements in migration linters.

## 6. References

- [PostgreSQL Documentation: 53.14. pg_locks](https://www.postgresql.org/docs/current/view-pg-locks.html)
