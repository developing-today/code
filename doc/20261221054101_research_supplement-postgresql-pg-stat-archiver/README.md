# Research Supplement: PostgreSQL `pg_stat_archiver`

- **Batch**: `21513-b477` (`offset-producer-seat`, Track H: `H631-H633`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - PostgreSQL Documentation, _The Cumulative Statistics System_ (`pg_stat_archiver`): https://www.postgresql.org/docs/current/monitoring-stats.html
  - pgPedia `pg_stat_archiver` reference: https://pgpedia.info/p/pg_stat_archiver.html

## Overview

`pg_stat_archiver` is a single-row, cluster-wide PostgreSQL cumulative statistics view (introduced in PostgreSQL 9.4) that reports the operational state and throughput of the Write-Ahead Log (WAL) archiver process configured via `archive_command` or an archive library.

## Schema and Metrics

The view exposes seven columns capturing archiving progress and failures:

1. `archived_count`: Total number of WAL files successfully archived since `stats_reset`.
2. `last_archived_wal`: Filename of the most recently archived WAL segment.
3. `last_archived_time`: Timestamp of the last successful WAL archive operation.
4. `failed_count`: Total number of failed WAL archiving attempts since `stats_reset`.
5. `last_failed_wal`: Filename of the WAL segment for the most recent failed archive attempt.
6. `last_failed_time`: Timestamp of the last failed WAL archive attempt.
7. `stats_reset`: Timestamp when the archiver statistics were last reset.

## Relevance to `developing-today/code`

- **PITR Health Alerting**: Comparing `last_failed_time` against `last_archived_time` and tracking the rate of `failed_count` detects broken object-store credentials or backup target outages before Point-in-Time Recovery windows lapse.
- **`pg_wal` Disk Exhaustion Triage**: When WAL segments accumulate in `pg_wal`, checking `pg_stat_archiver` alongside `pg_replication_slots` distinguishes a stalled archiver from inactive replication slots.
