# Research Supplement: PostgreSQL Hot Standby -- Replication Conflicts, `hot_standby_feedback` & Delay Tuning

- **Batch**: `21513-b126` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H163`-`H165`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Hot Standby query-cancellation mechanics, primary bloat trade-offs, and conflict telemetry from [PostgreSQL Documentation: 26.4. Hot Standby](https://www.postgresql.org/docs/current/hot-standby.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `hot_standby_feedback` vs Primary Bloat

- **Root Cause of Cleanup Conflicts**: On a Hot Standby replica, WAL replay applying primary `VACUUM` cleanup records can remove tuple versions still visible to an active read-only query's snapshot, forcing PostgreSQL to cancel the standby query unless delayed or prevented.
- **Feedback Mechanism**: Enabling `hot_standby_feedback` causes the standby to report its oldest active transaction horizon (`xmin`) back to the primary, preventing primary `VACUUM` from removing recently-dead rows needed by standby queries.
- **Primary Bloat Trade-Off**: Holding back dead-row cleanup on the primary can introduce table and index bloat during long-running replica queries. However, as PostgreSQL notes, the cleanup impact is no worse than running those same queries directly on the primary, while still offloading query CPU/IO to the standby.

### 2.2 `max_standby_streaming_delay`, `max_standby_archive_delay` & Telemetry

- **Disconnect & Reconnect Vulnerability**: If standbys connect and disconnect frequently, `hot_standby_feedback` is unavailable while disconnected. Increasing `max_standby_archive_delay` prevents rapid cancellations when replaying archived WAL segments during disconnects, and increasing `max_standby_streaming_delay` prevents rapid cancellations from newly-arrived streaming WAL entries right after reconnection -- at the cost of temporarily pausing WAL apply (increasing replication lag).
- **Observability**: Operators monitor exact cancellation counts and conflict categories (tablespace, lock, snapshot, bufferpin, deadlock) via the `pg_stat_database_conflicts` system view on the standby server.

## 3. Architecture & Operational Guardrails

| Hazard                                                                        | Root Cause                                                                                       | Guardrail                                                                                                                 |
| ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- |
| Primary table bloat spiral from abandoned reporting sessions on read replicas | Enabling `hot_standby_feedback = on` without bounding replica query/idle-in-transaction duration | Pair `hot_standby_feedback` with strict `statement_timeout` and `idle_in_transaction_session_timeout` on standbys         |
| Frequent `canceling statement due to conflict with recovery` errors           | Long analytical reads on replicas with default 30s `max_standby_streaming_delay` and no feedback | Monitor `pg_stat_database_conflicts`, isolate batch analytics to dedicated replicas, and tune delay parameters explicitly |
| Replication lag spikes masking failover RPO/RTO                               | Setting `max_standby_streaming_delay = -1` (infinite) on HA failover-candidate replicas          | Never use unlimited standby delay on HA promotion candidates; separate HA standbys from analytics standbys                |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [26.4. Hot Standby -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/hot-standby.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Primary table bloat spiral from abandoned reporting sessions on read replicas | Enabling `hot_standby_feedback = on` without bounding replica query/idle-in-transaction duration | Pair `hot_standby_feedback` with strict `statement_timeout` and `idle_in_transaction_session_timeout` on standbys |
  | Frequent `canceling statement due to conflict with recovery` errors | Long analytical reads on replicas with default 30s `max_standby_streaming_delay` and no feedback | Monitor `pg_stat_database_conflicts`, isolate batch analytics to dedicated replicas, and tune delay parameters explicitly |
  | Replication lag spikes masking failover RPO/RTO | Setting `max_standby_streaming_delay = -1` (infinite) on HA failover-candidate replicas | Never use unlimited standby delay on HA promotion candidates; separate HA standbys from analytics standbys |
