# Research Supplement: PostgreSQL -- `pg_stat_database_conflicts`

- **Track / Slice**: Track H (`H634-H636`)
- **Batch**: `21513-b479` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _Section 27.2: The Cumulative Statistics System (`pg_stat_database_conflicts`)_, `https://www.postgresql.org/docs/current/monitoring-stats.html` (supplemented by pgPedia `https://pgpedia.info/p/pg_stat_database_conflicts.html`)

## 1. Purpose and Scope

Introduced in PostgreSQL 9.1, `pg_stat_database_conflicts` exposes one row per database tracking cumulative counts of queries canceled because of **conflicts with WAL recovery on hot-standby servers**. Counters are populated only on standby instances (primary servers record zeros); each increment is also rolled up into the aggregate `conflicts` column of `pg_stat_database`.

## 2. Conflict Counter Columns

| Column                     | Conflict Cause on Standby                                                                                                          | Primary Operational Driver                                                        |
| -------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| `confl_tablespace`         | Dropped tablespace still referenced by a standby query (e.g., temp files or tables).                                               | `DROP TABLESPACE` on primary.                                                     |
| `confl_lock`               | Standby query held a relation lock longer than the configured standby delay while WAL replayed a conflicting AccessExclusive lock. | DDL (`DROP TABLE`, `ALTER TABLE`, `TRUNCATE`) on primary.                         |
| `confl_snapshot`           | WAL replay removed tuple versions still visible to an active standby snapshot.                                                     | `VACUUM` / HOT pruning on primary combined with long-running standby queries.     |
| `confl_bufferpin`          | Standby backend held a buffer pin blocking WAL replay cleanup.                                                                     | Long sequential/index scans holding page pins during vacuum cleanup replay.       |
| `confl_deadlock`           | Deadlock detected between a standby query and the startup recovery process.                                                        | Cross-lock dependency between replay and standby readers.                         |
| `confl_active_logicalslot` | Logical replication slot on standby invalidated or conflicted with recovery.                                                       | Upstream row-removal / catalog horizon advancing past standby logical slot needs. |

## 3. Operational Tuning Trade-Offs

- **Standby Delay vs. Replication Lag**: `max_standby_streaming_delay` (default `30s`) bounds how long WAL replay waits before terminating conflicting standby queries (`FATAL: terminating connection due to conflict with recovery`). Short delays keep failover standbys near-zero lag; long or `-1` delays favor BI/reporting queries at the cost of unbounded replay lag.
- **Pre-Cancellation Diagnostics**: Enabling `log_recovery_conflict_waits` (PostgreSQL 14+, off by default) logs when replay waits longer than `deadlock_timeout` for a conflict, surfacing contention before queries are terminated.

## 4. Specification-Generation Relevance

1. **Explicit Failure Taxonomy**: Splitting recovery cancellations into orthogonal reason counters (`confl_lock` vs. `confl_snapshot` vs. `confl_bufferpin`) lets automated runbooks separate DDL contention from vacuum-horizon pressure.
2. **Role-Specific Observability**: Separating HA failover replicas from long-query reporting replicas avoids contradictory SLOs between replay freshness and query completion.
