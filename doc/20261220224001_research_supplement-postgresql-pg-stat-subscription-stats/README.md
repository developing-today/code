# Research Supplement: PostgreSQL `pg_stat_subscription_stats` System View

- **Batch / Track**: `21513-b463` / Track H (`H613-H615`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - PostgreSQL Documentation, Section 27.2 The Cumulative Statistics System (`pg_stat_subscription_stats`): https://www.postgresql.org/docs/current/monitoring-stats.html
  - PostgreSQL 19 Release Notes (`E.1`): https://www.postgresql.org/docs/current/release-19.html

## 1. Purpose in Logical Replication Observability

`pg_stat_subscription_stats` is a PostgreSQL cumulative statistics view reporting one row per logical replication subscription on a subscriber node. It tracks cumulative counts of apply errors, initial table-synchronization errors, and replication conflicts, complementing live worker state in `pg_stat_subscription` and subscription definitions in `pg_subscription`.

## 2. Key Columns and Conflict Counters

| Column              | Semantics                                                                                                                                                                                          |
| ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `subid`             | OID of the logical replication subscription (`pg_subscription.oid`).                                                                                                                               |
| `subname`           | Name of the subscription.                                                                                                                                                                          |
| `apply_error_count` | Cumulative number of errors encountered while applying replicated transactions.                                                                                                                    |
| `sync_error_count`  | Cumulative number of errors encountered during initial table synchronization workers.                                                                                                              |
| `update_deleted`    | Added in PostgreSQL 19: count of rows where an incoming replicated `UPDATE` was ignored because the target row was concurrently deleted (requires `retain_dead_tuples` enabled on the subscriber). |
| `stats_reset`       | Timestamp at which the subscription's cumulative error/conflict counters were last reset.                                                                                                          |

## 3. Operational Remediation Workflow

- **Automated halt on error (`disable_on_error`)**: When a subscription has `subdisableonerr = true` and encounters a conflict (such as a unique-constraint violation during remote `INSERT`), PostgreSQL increments `apply_error_count`, logs the failing transaction and LSN, and disables the subscription (`subenabled = false`) to prevent infinite retry loops.
- **Advancing past a poison transaction**: Operators inspect `pg_stat_subscription_stats` alongside server logs, resolve or skip the conflicting LSN (for example via `pg_replication_origin_advance`), and re-enable the subscription (`ALTER SUBSCRIPTION ... ENABLE`).
- **Alerting integration**: Monitoring templates (such as Zabbix and Prometheus PostgreSQL exporters) poll `pg_stat_subscription_stats` deltas to detect stalled or conflict-prone logical replicas early.

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No SQL migrations, database code, or configuration files are modified.
