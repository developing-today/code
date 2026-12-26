# Research Supplement: PostgreSQL `pg_replication_slots` & WAL Retention Lifecycle

- **Batch**: `21513-b139` (`code-producer-seat`)
- **Track / Cells**: Track H (`H181`-`H183`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes replication slot WAL-retention state transitions (`wal_status`), `max_slot_wal_keep_size` bounds, slot invalidation reasons, and standby slot-synchronization diagnostics from [PostgreSQL Documentation: 53.22. `pg_replication_slots`](https://www.postgresql.org/docs/current/view-pg-replication-slots.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `wal_status` State Machine & `safe_wal_size`

- **Four `wal_status` Values**:
  - `reserved`: WAL files claimed by the slot remain within `max_wal_size`.
  - `extended`: `max_wal_size` is exceeded, but required WAL files are still retained by the slot or `wal_keep_size`.
  - `unreserved`: The slot no longer retains all required WAL files and some are scheduled for removal at the next checkpoint (occurs only when `max_slot_wal_keep_size` is non-negative; can still recover back to `reserved` or `extended` if the consumer catches up before removal).
  - `lost`: Required WAL files have been removed and the slot is permanently unusable (must be dropped and the subscriber/replica recreated).
- **`safe_wal_size`**: Reports the number of bytes that can still be written to WAL before the slot risks entering `lost`. It is `NULL` when `max_slot_wal_keep_size = -1` (unbounded WAL retention) or once the slot is already `lost`.

### 2.2 Invalidation Reasons & Standby Slot Synchronization

- **`invalidation_reason`** (`NULL` if valid): Identifies why a physical or logical slot was invalidated:
  - `wal_removed`: required WAL was recycled/removed.
  - `rows_removed` (logical slots only): required catalog/heap rows were removed.
  - `wal_level_insufficient` (logical slots only): primary `effective_wal_level` is insufficient for logical decoding.
  - `idle_timeout`: slot remained inactive past `idle_replication_slot_timeout` (tracked via `inactive_since`, which is `NULL` while actively streaming).
- **Standby `slotsync_skip_reason`**: On standby servers syncing failover logical slots (`synced = true`), records why the last sync attempt was skipped (`wal_or_rows_removed`, `wal_not_flushed`, `no_consistent_snapshot`, or `slot_invalidated`).

## 3. Architecture & Operational Guardrails

| Hazard                                                            | Root Cause                                                                          | Guardrail                                                                                                                                 |
| ----------------------------------------------------------------- | ----------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| Primary disk exhaustion (`pg_wal` 100% full) from a dead consumer | Leaving `max_slot_wal_keep_size = -1` (unbounded) with an inactive replication slot | Set a finite `max_slot_wal_keep_size` and/or `idle_replication_slot_timeout` and alert on `active = false` and `wal_status != 'reserved'` |
| Delayed disk space reclamation after dropping an abandoned slot   | Expecting `pg_drop_replication_slot()` to free `pg_wal` immediately                 | Remember PostgreSQL recycles retained WAL segments at a subsequent checkpoint; trigger or wait for a checkpoint to reclaim disk space     |
| Silent failover-slot drift on standbys                            | Ignoring `slotsync_skip_reason` on synchronized standby logical slots               | Monitor `pg_replication_slots.slotsync_skip_reason IS NOT NULL` on every standby participating in logical-slot failover                   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [53.22. `pg_replication_slots` -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/view-pg-replication-slots.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Delayed disk space reclamation after dropping an abandoned slot | Expecting `pg_drop_replication_slot()` to free `pg_wal` immediately | Remember PostgreSQL recycles retained WAL segments at a subsequent checkpoint; trigger or wait for a checkpoint to reclaim disk space |
  | Silent failover-slot drift on standbys | Ignoring `slotsync_skip_reason` on synchronized standby logical slots | Monitor `pg_replication_slots.slotsync_skip_reason IS NOT NULL` on every standby participating in logical-slot failover |
