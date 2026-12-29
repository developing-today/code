# Research Supplement: PostgreSQL `pg_stat_activity` Wait Events & `idle_in_transaction_session_timeout`

- **Batch**: `21513-b108` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H139`-`H141`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes session-level wait-event observability in `pg_stat_activity` and idle-in-transaction session termination from the [PostgreSQL 9.6 Release Notes](https://www.postgresql.org/docs/9.6/release-9-6.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `wait_event_type` and `wait_event` Replacing Legacy `waiting`

PostgreSQL replaced the legacy boolean `pg_stat_activity.waiting` column with two structured diagnostic columns:

- **`wait_event_type`**: Classifies the wait category, expanding visibility beyond heavyweight locks to include lightweight locks (`LWLock`) and buffer pins (`BufferPin`) as well as heavyweight `Lock` waits.
- **`wait_event`**: Identifies the specific wait event or lock type the backend is currently blocked on, allowing operators to distinguish catalog/relation lock contention from internal buffer-pin or lightweight-lock contention without attaching a debugger.

### 2.2 Bounding Forgotten Open Transactions with `idle_in_transaction_session_timeout`

- **Failure Mode**: A client that begins a transaction (`BEGIN`) and then stalls (due to application bugs, GC pauses, or broken connection pools) remains in `idle in transaction` state, holding acquired locks and pinning the transaction horizon so `VACUUM` cannot reclaim dead tuples.
- **Configuration Guardrail**: Setting `idle_in_transaction_session_timeout` causes PostgreSQL to automatically terminate any session that stays idle inside an open transaction longer than the configured threshold, releasing held locks and unblocking vacuum cleanup.

## 3. Architecture & Operational Guardrails

| Hazard                                               | Root Cause                                                                       | Guardrail                                                                                                          |
| ---------------------------------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| Blindness to internal contention                     | Monitoring scripts check only legacy boolean `waiting` or heavyweight `pg_locks` | Sample `pg_stat_activity.wait_event_type` and `wait_event` to separate `Lock`, `LWLock`, and `BufferPin` stalls    |
| Table bloat and lock queues from leaked transactions | Client leaves a transaction open without issuing `COMMIT` or `ROLLBACK`          | Enforce a non-zero `idle_in_transaction_session_timeout` on OLTP roles and alert on `idle in transaction` duration |
| False attribution of stalls to CPU saturation        | Backends blocked on `LWLock` or `BufferPin` appear active in coarse state checks | Correlate `state = 'active'` with non-null `wait_event_type`/`wait_event` before scaling compute                   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [PostgreSQL 9.6 Release Notes -- PostgreSQL Documentation](https://www.postgresql.org/docs/9.6/release-9-6.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Blindness to internal contention | Monitoring scripts check only legacy boolean `waiting` or heavyweight `pg_locks` | Sample `pg_stat_activity.wait_event_type` and `wait_event` to separate `Lock`, `LWLock`, and `BufferPin` stalls |
  | Table bloat and lock queues from leaked transactions | Client leaves a transaction open without issuing `COMMIT` or `ROLLBACK` | Enforce a non-zero `idle_in_transaction_session_timeout` on OLTP roles and alert on `idle in transaction` duration |
  | False attribution of stalls to CPU saturation | Backends blocked on `LWLock` or `BufferPin` appear active in coarse state checks | Correlate `state = 'active'` with non-null `wait_event_type`/`wait_event` before scaling compute |
