# Research Supplement: PostgreSQL `pg_stats_ext_exprs` System View

- **Batch / Track**: `21513-b461` / Track H (`H610-H612`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - PostgreSQL Documentation, Section 53.33 `pg_stats_ext_exprs`: https://www.postgresql.org/docs/current/view-pg-stats-ext-exprs.html
  - PostgreSQL Security Advisory (`CVE-2024-4317`): https://www.postgresql.org/support/security/CVE-2024-4317/

## 1. Purpose and Relationship to `pg_stats_ext`

While `pg_stats_ext` reports multivariate statistics (such as `n_distinct`, functional `dependencies`, and joint MCV lists), `pg_stats_ext_exprs` exposes single-expression statistics collected for each expression defined inside a `CREATE STATISTICS` object. It presents one row per expression in a readable format, complementing single-column `pg_stats` for expression predicates that lack dedicated expression indexes.

## 2. Schema and Column Groups

| Column(s)                                                                       | Type                               | Semantics                                                                                                                        |
| ------------------------------------------------------------------------------- | ---------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `schemaname`, `tablename`, `tableid`                                            | `name`, `name`, `oid`              | Schema, name, and OID of the table owning the statistics object.                                                                 |
| `statistics_schemaname`, `statistics_name`, `statistics_id`, `statistics_owner` | `name`, `name`, `oid`, `name`      | Identity and owner of the extended statistics object in `pg_statistic_ext`.                                                      |
| `expr`                                                                          | `text`                             | Deparsed expression included in the extended statistics object.                                                                  |
| `inherited`                                                                     | `bool`                             | `true` when statistics include child/partition hierarchy rows.                                                                   |
| `null_frac`, `avg_width`, `n_distinct`                                          | `float4`, `int4`, `float4`         | Null fraction, average byte width, and distinctness estimate (`> 0` count; `< 0` negative ratio `-distinct/rows`; `-1` unique).  |
| `most_common_vals`, `most_common_freqs`                                         | `anyarray`, `float4[]`             | Most common expression values and their row frequencies.                                                                         |
| `histogram_bounds`, `correlation`                                               | `anyarray`, `float4`               | Equi-depth histogram bounds (excluding MCVs) and physical-vs-logical ordering correlation (`-1` to `+1`, requires `<` operator). |
| `most_common_elems`, `most_common_elem_freqs`, `elem_count_histogram`           | `anyarray`, `float4[]`, `float4[]` | Array/container element frequency and distinct-element-count distributions (`NULL` for scalar types).                            |
| `range_length_histogram`, `range_empty_frac`, `range_bounds_histogram`          | `anyarray`, `float4`, `anyarray`   | Range-type length distribution (via `subtype_diff`), empty-range fraction, and bound histograms (`NULL` for non-range types).    |

## 3. Sizing and Security Hardening (`CVE-2024-4317`)

- **Array sizing**: Maximum array lengths are controlled per target via `ALTER TABLE SET STATISTICS` or globally via `default_statistics_target`.
- **Authorization boundary**: `CVE-2024-4317` (fixed in PostgreSQL 16.3, 15.7, 14.12, and later) closed missing authorization checks in `pg_stats_ext` and `pg_stats_ext_exprs` that previously allowed unprivileged database users to inspect MCVs and expression results from other users' tables. Existing clusters initialized before the fix require applying the documented catalog view update rather than binary upgrade alone.

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No SQL migrations, database code, or configuration files are modified.
