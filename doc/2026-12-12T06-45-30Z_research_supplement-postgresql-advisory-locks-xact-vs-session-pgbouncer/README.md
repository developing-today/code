# Track H Supplement (H61-H63): PostgreSQL Advisory Locks -- Transaction vs. Session Scope & Pooler Safety

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Data Systems, Storage, Indexing & Query Engines) -- `H61`, `H62`, `H63`
- **Created**: 2026-12-12T06:45:30Z

## 1. Scope & Motivation

Applications frequently need lightweight mutual exclusion for background job
leadership, schema migrations, or per-tenant serialization without introducing an
external lock service or bloating tables with lock rows. PostgreSQL advisory
locks provide fast, in-memory application-defined locks visible in `pg_locks`,
but misusing session-level locks behind transaction poolers (such as PgBouncer)
or exhausting shared lock memory can deadlock an entire cluster.

## 2. Session-Level vs. Transaction-Level Advisory Locks (`H61`)

| Function Family                                                 | Scope & Release                                                                                           | Pooler Compatibility                           | Key Behavior                                                               |
| --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ---------------------------------------------- | -------------------------------------------------------------------------- |
| `pg_advisory_lock(key)` / `pg_try_advisory_lock(key)`           | **Session-level**: held until explicit `pg_advisory_unlock` or backend disconnect (even across rollbacks) | **Unsafe** under PgBouncer transaction pooling | Re-entrant within the same session (must unlock N times if locked N times) |
| `pg_advisory_xact_lock(key)` / `pg_try_advisory_xact_lock(key)` | **Transaction-level**: automatically released on `COMMIT` or `ROLLBACK`                                   | **Safe** under PgBouncer transaction pooling   | Cannot be unlocked early; zero risk of leaked locks after transaction end  |

Both families support exclusive and `*_shared` variants, and accept either one
64-bit `bigint` key or two 32-bit `(int, int)` namespace+id keys.

Primary references:

- PostgreSQL Explicit Locking & Advisory Locks: https://www.postgresql.org/docs/current/explicit-locking.html
- PostgreSQL `pg_locks` System View (`locktype = 'advisory'`): https://www.postgresql.org/docs/current/view-pg-locks.html

## 3. Shared-Memory Pool Limits & SQL Evaluation Pitfalls (`H62`)

- **Shared Lock Table Exhaustion**: Advisory locks share the same fixed shared-
  memory pool as regular relation/tuple locks, sized by
  `max_locks_per_transaction * (max_connections + max_prepared_transactions)`.
  Taking hundreds of thousands of concurrent advisory locks can exhaust this pool
  and prevent PostgreSQL from granting _any_ locks cluster-wide.
- **SQL Evaluation Order with `LIMIT` / `ORDER BY`**: Calling
  `SELECT pg_advisory_lock(id) FROM jobs WHERE ... ORDER BY ... LIMIT 1` can
  evaluate `pg_advisory_lock(id)` for _multiple_ candidate rows before `LIMIT`
  executes, silently leaking extra session locks. Always isolate the target row
  first (or use `FOR UPDATE SKIP LOCKED` for work queues).

## 4. Locking Guidelines for ID (`H63`)

1. **Default to `pg_try_advisory_xact_lock` Over Session Locks**: Guarantees
   automatic cleanup on commit/rollback and remains safe behind transaction
   connection poolers.
2. **Use Two-Argument `(namespace_int, entity_int)` Keys**: Partition lock key
   spaces with stable 32-bit subsystem constants so unrelated features never
   collide on raw integers.
3. **Never Use Advisory Locks as a High-Volume Row Queue**: Use
   `SELECT ... FOR UPDATE SKIP LOCKED` for job queues, reserving advisory locks
   for coarse-grained singleton leases or per-tenant serialization, and monitor
   `SELECT count(*) FROM pg_locks WHERE locktype = 'advisory'`.
