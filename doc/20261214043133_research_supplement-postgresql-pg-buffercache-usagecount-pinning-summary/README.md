# Research Supplement: PostgreSQL `pg_buffercache` -- Shared Buffer Inspection, `usagecount` & Summary Functions

- **Batch**: `21513-b141` (`code-producer-seat`)
- **Track / Cells**: Track H (`H184`-`H186`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL's built-in `pg_buffercache` extension -- specifically its per-buffer inspection columns (`isdirty`, `usagecount`, `pinning_backends`), database-zero shared catalog representation, and lower-overhead summary functions (`pg_buffercache_summary()`, `pg_buffercache_usage_counts()`) -- from the official [PostgreSQL `pg_buffercache` documentation](https://www.postgresql.org/docs/current/pgbuffercache.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `pg_buffercache` View Semantics

- **One Row Per Shared Buffer**: The `pg_buffercache` view returns one row for every buffer slot in PostgreSQL's shared buffer pool (across all databases in the cluster). Unused buffers appear with `NULL` in all columns except `bufferid`.
- **Key Diagnostic Columns**:
  - `relfilenode`, `reltablespace`, `reldatabase`, `relforknumber`, `relblocknumber`: Identify the relation fork and block cached in each slot; **shared system catalogs** appear with `reldatabase = 0`.
  - `isdirty` (`boolean`): Indicates whether the cached page has been modified and awaits writeback/checkpoint.
  - `usagecount` (`smallint`): Exposes the buffer's **clock-sweep access count**, showing whether pages are hot (frequently re-referenced) or cold eviction candidates.
  - `pinning_backends` (`integer`): Reports how many active backends currently hold a pin on the buffer.

### 2.2 Lower-Overhead Summary Functions

- **`pg_buffercache_summary()`**: Returns a single-row aggregate (`buffers_used`, `buffers_unused`, `buffers_dirty`, `buffers_pinned`, `usagecount_avg`) without materializing millions of per-buffer rows, making it substantially cheaper than scanning the full `pg_buffercache` view for routine health checks.
- **`pg_buffercache_usage_counts()`**: Summarizes buffer distribution grouped by `usage_count` (`usage_count`, `buffers`, `dirty`, `pinned`) to diagnose working-set pressure and `shared_buffers` sizing without full per-block joins against `pg_class`.

## 3. Architecture & Operational Guardrails

| Hazard                                                                    | Root Cause                                                                                                      | Guardrail                                                                                                                                               |
| ------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Monitoring query overhead on large `shared_buffers` pools (e.g., 64+ GiB) | Polling `SELECT * FROM pg_buffercache` joined to `pg_class` on a tight scrape interval                          | Use `pg_buffercache_summary()` and `pg_buffercache_usage_counts()` for routine telemetry; reserve full `pg_buffercache` joins for ad-hoc investigations |
| Misattributing shared catalog buffers or cross-database pages             | Joining `pg_buffercache.relfilenode` to `pg_class` without filtering `reldatabase IN (0, current_database_oid)` | Always filter `reldatabase IN (0, (SELECT oid FROM pg_database WHERE datname = current_database()))` when joining `pg_buffercache` to `pg_class`        |
| Accidental production cache disruption                                    | Running superuser developer-testing eviction helpers (`pg_buffercache_evict`) outside isolated test instances   | Restrict `pg_buffercache` eviction helpers strictly to non-production benchmark environments                                                            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [F.25. `pg_buffercache` -- PostgreSQL Current Documentation](https://www.postgresql.org/docs/current/pgbuffercache.html)
