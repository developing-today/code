# Track H Supplement (H82-H84): PostgreSQL LISTEN / NOTIFY Asynchronous Notifications

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Storage, Databases & Data Engines) -- `H82`, `H83`, `H84`
- **Created**: 2026-12-12T14:32:00Z

## 1. Scope & Motivation

PostgreSQL provides built-in pub/sub signaling via `LISTEN`, `UNLISTEN`, and
`NOTIFY` (plus the dynamic SQL function `pg_notify(channel, payload)`). When
used as a lightweight wake-up or cache-invalidation signal alongside durable
table state, `LISTEN`/`NOTIFY` eliminates tight polling loops without requiring
an external message broker. However, its transactional commit semantics,
in-memory/SLRU queue bounds, and ephemeral delivery guarantees make it unsafe as
a standalone durable job queue.

## 2. Transactional Semantics & Delivery Guarantees (`H82`)

| Behavior                               | PostgreSQL Specification                                                                                                                                          | Operational Consequence                                                                                                    |
| -------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| **Commit-Bound Delivery**              | Both `LISTEN` and `NOTIFY` take effect only at transaction commit; rolled-back transactions emit no notifications and leave listener registrations unchanged      | Listeners never observe uncommitted row writes triggered alongside `NOTIFY` in the same transaction                        |
| **Deduplication Within a Transaction** | Identical `(channel, payload)` notifications sent multiple times in the same transaction are collapsed into a single delivery                                     | Safe to emit wake-up signals from row-level triggers without flooding listeners on bulk updates                            |
| **Two-Phase Commit Incompatibility**   | A transaction that executes `LISTEN` or `NOTIFY` cannot be prepared for two-phase commit (`PREPARE TRANSACTION`)                                                  | Avoid combining `LISTEN`/`NOTIFY` with XA/2PC transaction managers                                                         |
| **Startup Race Condition**             | A newly committed `LISTEN` receives notifications committed after an instant during its commit step, slightly later than the snapshot visible to that transaction | Always register `LISTEN` first, then run an initial catch-up query against durable tables so no state transition is missed |
| **Session-Scoped & Ephemeral**         | Registrations clear automatically when the session ends; missed notifications while disconnected are not persisted                                                | Never store the only copy of an event in a `NOTIFY` payload; treat it as a wake-up hint backed by durable rows             |

## 3. Payload Limits, Queue Capacity & Connection Poolers (`H83`)

- **Payload Size Bound**: In the default PostgreSQL configuration, the payload
  string must be shorter than **8000 bytes**. Keep payloads compact (e.g., an ID
  or table/key hint) and fetch full records from durable tables.
- **Async Notification Queue Limit**: PostgreSQL buffers pending notifications
  in a shared async queue (up to 8 GB in the standard configuration). If slow or
  idle-in-transaction listeners fail to drain notifications and the queue fills,
  subsequent transactions calling `NOTIFY` **fail at commit**.
- **`pg_notify(text, text)`**: Prefer `SELECT pg_notify($1, $2)` over string
  interpolation into `NOTIFY channel, 'payload'` when channel names or payloads
  are dynamic, preventing SQL injection and identifier-quoting bugs.
- **Connection Pooling Constraint**: `LISTEN` binds to a specific backend
  session. Transaction-mode poolers (such as PgBouncer in `transaction` mode)
  cannot reliably maintain `LISTEN` state across pooled transactions; route
  listeners over dedicated session-mode or direct connections.

## 4. Recommended Pattern: Wake-Up Signal + Durable Table (`H84`)

1. Producer writes durable work or state-change row(s) and calls
   `pg_notify('work_ready', row_id::text)` in the **same transaction**.
2. Consumer opens a dedicated session connection, executes `LISTEN work_ready`,
   and immediately runs a catch-up `SELECT ... FOR UPDATE SKIP LOCKED` pass.
3. Consumer blocks on socket readability (`PQnotifies` / async driver notify
   stream) with a periodic fallback timer (e.g., 30-60s) to recover cleanly from
   reconnects or missed signals.
4. Monitor `pg_notification_queue_usage()` and alert well before queue
   saturation to prevent `NOTIFY` commit failures.

## 5. Primary References

- PostgreSQL Documentation -- `NOTIFY` (`pg_notify`, payload limit, queue bounds, 2PC):
  https://www.postgresql.org/docs/current/sql-notify.html
- PostgreSQL Documentation -- `LISTEN` (`UNLISTEN`, `PQnotifies`, commit race condition):
  https://www.postgresql.org/docs/current/sql-listen.html
  | Behavior | PostgreSQL Specification | Operational Consequence |
  | --- | --- | --- |
  | **Commit-Bound Delivery** | Both `LISTEN` and `NOTIFY` take effect only at transaction commit; rolled-back transactions emit no notifications and leave listener registrations unchanged | Listeners never observe uncommitted row writes triggered alongside `NOTIFY` in the same transaction |
  | **Deduplication Within a Transaction** | Identical `(channel, payload)` notifications sent multiple times in the same transaction are collapsed into a single delivery | Safe to emit wake-up signals from row-level triggers without flooding listeners on bulk updates |
  | **Two-Phase Commit Incompatibility** | A transaction that executes `LISTEN` or `NOTIFY` cannot be prepared for two-phase commit (`PREPARE TRANSACTION`) | Avoid combining `LISTEN`/`NOTIFY` with XA/2PC transaction managers |
  | **Startup Race Condition** | A newly committed `LISTEN` receives notifications committed after an instant during its commit step, slightly later than the snapshot visible to that transaction | Always register `LISTEN` first, then run an initial catch-up query against durable tables so no state transition is missed |
  | **Session-Scoped & Ephemeral** | Registrations clear automatically when the session ends; missed notifications while disconnected are not persisted | Never store the only copy of an event in a `NOTIFY` payload; treat it as a wake-up hint backed by durable rows |
