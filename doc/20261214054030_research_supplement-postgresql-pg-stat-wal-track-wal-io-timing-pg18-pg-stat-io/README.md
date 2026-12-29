# Research Supplement: PostgreSQL `pg_stat_wal`, `track_wal_io_timing` & PG18 `pg_stat_io` Migration

- **Batch**: `21513-b144` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H187`-`H189`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL cumulative WAL statistics -- specifically the single-row `pg_stat_wal` view, the `track_wal_io_timing` GUC, and the PostgreSQL 18 schema migration that moved WAL write/sync I/O telemetry into `pg_stat_io` -- from the official [PostgreSQL Cumulative Statistics System documentation](https://www.postgresql.org/docs/current/monitoring-stats.html) and [PostgreSQL 18.0 Release Notes](https://www.postgresql.org/docs/release/18.0/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `pg_stat_wal` Cluster View & `track_wal_io_timing`

- **Single-Row Cluster Telemetry**: `pg_stat_wal` always returns a single row summarizing cluster-wide WAL generation:
  - `wal_records` (`bigint`): total number of WAL records generated.
  - `wal_fpi` (`bigint`): total number of WAL full-page images (FPIs) generated.
  - `wal_bytes` (`numeric`): total volume of WAL generated in bytes.
  - `wal_buffers_full` (`bigint`): number of times WAL data had to be written to disk because WAL buffers became full.
  - `stats_reset` (`timestamp with time zone`): timestamp when these statistics were last reset.
- **`track_wal_io_timing` GUC**: Enables timing of WAL read, write, and fsync operations. It is normally configured globally in `postgresql.conf`, and can be toggled per session via `SET` only by superusers (preventing ordinary roles from hiding activity).

### 2.2 PostgreSQL 18 Breaking Migration to `pg_stat_io`

- **Columns Removed from `pg_stat_wal`**: PostgreSQL 18 removed `wal_write`, `wal_sync`, `wal_write_time`, and `wal_sync_time` from `pg_stat_wal`.
- **Unified WAL I/O in `pg_stat_io`**: `track_wal_io_timing` now controls WAL read/write/fsync timing reported in `pg_stat_io` (including WAL receiver activity) instead of `pg_stat_wal`.
- **Per-Backend Attribution**: PostgreSQL 18 introduced `pg_stat_get_backend_wal()` with the same WAL generation output fields as `pg_stat_wal` per backend PID (excluding single-instance system processes: checkpointer, background writer, startup process, and autovacuum launcher).

## 3. Architecture & Operational Guardrails

| Hazard                                                    | Root Cause                                                                                           | Guardrail                                                                                                        |
| --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Monitoring queries break after upgrading to PostgreSQL 18 | Exporters selecting `wal_write`, `wal_sync`, `wal_write_time`, or `wal_sync_time` from `pg_stat_wal` | Branch exporter SQL on `server_version_num >= 180000` and read WAL I/O counts/timings from `pg_stat_io` on PG18+ |
| High `wal_buffers_full` stalls write-heavy transactions   | Default `wal_buffers` sizing under bursty commit workloads forces synchronous flushes before commit  | Track `wal_buffers_full` delta per minute and increase `wal_buffers` when buffer-full flushes spike              |
| Unexplained WAL volume amplification (`wal_bytes`)        | Frequent checkpoints or low `max_wal_size` triggering excessive full-page writes                     | Correlate `wal_fpi` rate against `wal_bytes` and tune `checkpoint_timeout` / `max_wal_size` / `wal_compression`  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [27.2. The Cumulative Statistics System -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/monitoring-stats.html)
- [PostgreSQL 18.0 Release Notes -- PostgreSQL Documentation](https://www.postgresql.org/docs/release/18.0/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | High `wal_buffers_full` stalls write-heavy transactions | Default `wal_buffers` sizing under bursty commit workloads forces synchronous flushes before commit | Track `wal_buffers_full` delta per minute and increase `wal_buffers` when buffer-full flushes spike |
  | Unexplained WAL volume amplification (`wal_bytes`) | Frequent checkpoints or low `max_wal_size` triggering excessive full-page writes | Correlate `wal_fpi` rate against `wal_bytes` and tune `checkpoint_timeout` / `max_wal_size` / `wal_compression` |
