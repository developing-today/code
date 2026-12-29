# Research Supplement: PostgreSQL Cumulative Statistics (`pg_stat_database` & `pg_stat_user_tables`)

- **Batch**: `21513-b137` (`code-producer-seat`)
- **Track / Cells**: Track H (`H178`-`H180`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes database-wide and per-table cumulative statistics views, standby conflict tracking, and in-transaction vs. committed counter semantics from [PostgreSQL Documentation: 27.2. The Cumulative Statistics System](https://www.postgresql.org/docs/current/monitoring-stats.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Database-Wide Views (`pg_stat_database` & `pg_stat_database_conflicts`)

- **`pg_stat_database`**: Reports one row per database covering transaction outcomes (`xact_commit`, `xact_rollback`), buffer/disk reads (`blks_read`, `blks_hit`), tuple throughput (`tup_returned`, `tup_fetched`, `tup_inserted`, `tup_updated`, `tup_deleted`), page-level data-integrity alerts (`checksum_failures`, `checksum_last_failure`), I/O timing (`blk_read_time`, `blk_write_time` when `track_io_timing = on`), and session-state durations (`session_time`, `active_time`, `idle_in_transaction_time`).
- **`pg_stat_database_conflicts`**: Reports one row per database tracking query cancellations on standby servers caused by recovery conflicts (e.g., lock, snapshot, tablespace, bufferpin, or deadlock conflicts).

### 2.2 Per-Table Views (`pg_stat_user_tables` vs. `pg_stat_xact_all_tables`)

- **`pg_stat_user_tables` / `pg_stat_all_tables`**: Track sequential vs. index scans, HOT updates (`n_tup_hot_upd`), new-page updates (`n_tup_newpage_upd`), autovacuum/autoanalyze counts and durations, and autovacuum trigger inputs (`n_live_tup`, `n_dead_tup`, `n_mod_since_analyze`, `n_ins_since_vacuum`).
- **Estimation & Recalculation Semantics**: `n_live_tup`, `n_dead_tup`, and `n_mod_since_analyze` are **estimates** incremented by `INSERT`/`UPDATE`/`DELETE` and recalculated by `VACUUM` and `ANALYZE`, so they can jump after maintenance even without new DML.
- **Uncommitted Visibility (`pg_stat_xact_all_tables`)**: Counters in `pg_stat_all_tables` / `pg_stat_user_tables` exclude uncommitted work from the current transaction. `pg_stat_xact_all_tables` exposes actions taken so far inside the **current** transaction (omitting live/dead tuple estimates and vacuum/analyze columns).

## 3. Architecture & Operational Guardrails

| Hazard                                         | Root Cause                                                                 | Guardrail                                                                                                                    |
| ---------------------------------------------- | -------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| Silent page corruption missed in monitoring    | Failing to alert on `pg_stat_database.checksum_failures > 0`               | Scrape `checksum_failures` and `checksum_last_failure` continuously on every primary and standby with data checksums enabled |
| Misreading `n_live_tup` as an exact `COUNT(*)` | Treating `pg_stat_user_tables` estimates as exact transactional row counts | Use `n_live_tup`/`n_dead_tup` strictly for bloat/autovacuum telemetry, never for billing or correctness invariants           |
| Zeroed I/O timing diagnostics                  | Assuming `blk_read_time`/`blk_write_time` are populated by default         | Enable `track_io_timing = on` (after benchmarking clock overhead) before relying on timing columns                           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [27.2. The Cumulative Statistics System -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/monitoring-stats.html)
