# Research Supplement: PostgreSQL -- `pg_stats` System View

- **Batch / Track / Cells**: `21513-b441` / Track H / `H583-H585`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - PostgreSQL Current Documentation, "53.31. `pg_stats`" (`https://www.postgresql.org/docs/current/view-pg-stats.html`)

## 1. Purpose and Access Model vs. `pg_statistic`

`pg_stats` provides a human-readable, permission-filtered view over the internal `pg_statistic` catalog populated by `ANALYZE`. While `pg_statistic` stores encoded slot arrays and is restricted to superusers (to prevent leaking column values from unreadable tables), `pg_stats` exposes only columns from tables the current user has permission to read, decoding each statistic into typed columns for query-planner debugging.

## 2. Core Planner Statistics Columns

| Column                                   | Type                    | Planner Semantics                                                                                                            |
| ---------------------------------------- | ----------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `schemaname`, `tablename`, `attname`     | `name`                  | Schema, table, and column identity (`tableid`, `attnum` also provided)                                                       |
| `inherited`                              | `bool`                  | `true` when statistics include child partitions/tables, not just the named table                                             |
| `null_frac`                              | `float4`                | Fraction of column entries that are `NULL`                                                                                   |
| `avg_width`                              | `int4`                  | Average stored byte width of column entries                                                                                  |
| `n_distinct`                             | `float4`                | Positive: estimated distinct count; negative: negative fraction of distinct values per row (e.g., `-1` means unique)         |
| `most_common_vals` / `most_common_freqs` | `anyarray` / `float4[]` | Most frequent values and their fractional occurrence frequencies                                                             |
| `histogram_bounds`                       | `anyarray`              | Equal-population bucket boundaries over values _not_ covered by `most_common_vals` (requires `<` operator)                   |
| `correlation`                            | `float4`                | Physical-vs-logical ordering correlation in `[-1, +1]`; values near `-1` or `+1` reduce estimated index-scan random I/O cost |

## 3. Array, Range, and Target Tuning

- **Array/Element Columns**: `most_common_elems`, `most_common_elem_freqs`, and `elem_count_histogram` describe non-null element distributions for array/composite-like types (null for scalar types).
- **Range Columns**: `range_length_histogram`, `range_empty_frac`, and `range_bounds_histogram` capture range-type selectivity (null for non-range types).
- **Resolution Control**: Maximum entries in MCV and histogram arrays are governed globally by `default_statistics_target` or per-column via `ALTER TABLE ... ALTER COLUMN ... SET STATISTICS`.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URL resolves, and run repository markdown/doc checks if configured.
