# Research Supplement: PostgreSQL -- `pg_stat_checkpointer`, `pg_stat_bgwriter` & `pg_stat_io` Diagnostics

- **Batch**: `21513-b132` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H172`-`H174`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL's separation of checkpointer and background-writer cumulative statistics views (`pg_stat_checkpointer` and `pg_stat_bgwriter`) and their correlation with cluster-wide `pg_stat_io` from [PostgreSQL Documentation: Section 27.2 -- The Cumulative Statistics System](https://www.postgresql.org/docs/current/monitoring-stats.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Separating `pg_stat_checkpointer` from `pg_stat_bgwriter`

- **Dedicated Single-Row Views**: Modern PostgreSQL exposes two distinct single-row cluster-wide views: `pg_stat_checkpointer` (tracking solely the checkpointer process's checkpoint/restartpoint activity) and `pg_stat_bgwriter` (tracking solely the background writer process's dirty-buffer cleaning scans and buffer allocations).
- **Background Writer Saturation Signal (`maxwritten_clean`)**: In `pg_stat_bgwriter`, `maxwritten_clean` counts how many times the background writer stopped a cleaning scan early because it hit `bgwriter_lru_maxpages` (too many dirty buffers written in one round), while `buffers_alloc` counts total shared buffer allocations and `stats_reset` records the last counter reset timestamp.

### 2.2 Correlating with `pg_stat_io` & Progress Views

- **Per-Backend I/O Attribution (`pg_stat_io`)**: Rather than overloading `pg_stat_bgwriter` with backend-write counters, PostgreSQL's `pg_stat_io` view reports one row per `(backend_type, object, context)` tuple across the entire cluster -- allowing operators to distinguish dirty-buffer writes performed by `checkpointer`, `background writer`, `client backend`, and `autovacuum worker` processes.
- **Live Long-Running Operation Visibility**: Complementary progress views (`pg_stat_progress_vacuum`, `pg_stat_progress_create_index`, `pg_stat_progress_copy`, `pg_stat_progress_analyze`, `pg_stat_progress_basebackup`, `pg_stat_progress_cluster` / `pg_stat_progress_repack`) expose real-time phase counters alongside cumulative I/O counters.

## 3. Architecture & Operational Guardrails

| Hazard                                                        | Root Cause                                                                                                      | Guardrail                                                                                                                   |
| ------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Broken monitoring queries after PostgreSQL 17+ major upgrades | Querying legacy checkpoint columns from `pg_stat_bgwriter` instead of `pg_stat_checkpointer`                    | Update dashboards and exporters to read checkpoint metrics from `pg_stat_checkpointer` and backend writes from `pg_stat_io` |
| Client backends stalling on synchronous dirty-buffer eviction | Rapidly rising `pg_stat_bgwriter.maxwritten_clean` alongside high `client backend` write counts in `pg_stat_io` | Tune `bgwriter_lru_maxpages` / `bgwriter_lru_multiplier` and size `shared_buffers` + `max_wal_size` to smooth writeback     |
| Misreading cumulative deltas after a stats reset              | Computing rates without checking `stats_reset` monotonicity                                                     | Always pair rate calculations with `stats_reset` change detection                                                           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Section 27.2: The Cumulative Statistics System -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/monitoring-stats.html)
