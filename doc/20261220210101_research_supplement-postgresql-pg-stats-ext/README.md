# Research Supplement: PostgreSQL `pg_stats_ext` System View

- **Batch / Track**: `21513-b459` / Track H (`H607-H609`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - PostgreSQL Documentation, Section 53.32 `pg_stats_ext`: https://www.postgresql.org/docs/current/view-pg-stats-ext.html
  - PostgreSQL Documentation, `pg_statistic_ext_data` Catalog: https://www.postgresql.org/docs/current/catalog-pg-statistic-ext-data.html

## 1. Purpose and Access Model

`pg_stats_ext` is a publicly readable PostgreSQL system view over the underlying `pg_statistic_ext_data` catalog joined with `pg_statistic_ext`. Unlike the raw catalog table, `pg_stats_ext` enforces an ownership filter so that non-superuser roles can inspect extended statistics only for tables they own, preventing disclosure of data distributions on inaccessible relations.

The view presents multivariate and extended statistics created via `CREATE STATISTICS` in a human-inspectable format suitable for query-plan diagnostics, selectivity debugging, and schema maintenance audits.

## 2. Schema and Key Columns

| Column                   | Type              | Semantics                                                                                                                                                                                 |
| ------------------------ | ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `schemaname`             | `name`            | Schema containing the target table.                                                                                                                                                       |
| `tablename`              | `name`            | Name of the table covered by the statistics object.                                                                                                                                       |
| `statistics_schemaname`  | `name`            | Schema containing the extended statistics object.                                                                                                                                         |
| `statistics_name`        | `name`            | Name of the extended statistics object.                                                                                                                                                   |
| `statistics_id`          | `oid`             | OID of the extended statistics object.                                                                                                                                                    |
| `statistics_owner`       | `name`            | Owner of the extended statistics object.                                                                                                                                                  |
| `attnames`               | `name[]`          | Names of table columns included in the statistics object.                                                                                                                                 |
| `exprs`                  | `text[]`          | Deparsed expressions included in the statistics object (when expression statistics are defined).                                                                                          |
| `kinds`                  | `char[]`          | Enabled extended statistics kinds (such as `d` for n-distinct, `f` for functional dependencies, `m` for MCV lists).                                                                       |
| `inherited`              | `bool`            | `true` if statistics include child/partition inheritance hierarchy rows; `false` for table-only statistics.                                                                               |
| `n_distinct`             | `pg_ndistinct`    | Estimated distinct counts for column combinations: positive values denote an absolute count estimate, negative values denote `-distinct / rows`, and `-1` indicates a unique combination. |
| `dependencies`           | `pg_dependencies` | Functional dependency degrees between subsets of columns in the statistics object.                                                                                                        |
| `most_common_vals`       | `text[]`          | Text representation of the most common value combinations (MCV list).                                                                                                                     |
| `most_common_val_nulls`  | `bool[]`          | Null-indicator flags corresponding to entries in `most_common_vals`.                                                                                                                      |
| `most_common_freqs`      | `float8[]`        | Observed joint frequencies for each entry in `most_common_vals`.                                                                                                                          |
| `most_common_base_freqs` | `float8[]`        | Baseline frequencies expected under an independence assumption for each MCV entry, enabling direct comparison with `most_common_freqs`.                                                   |

## 3. Sizing Controls and Planner Diagnostics

- **Target sizing**: Maximum array lengths for `most_common_vals` and related MCV arrays are governed by the statistics target configured via `ALTER STATISTICS ... SET STATISTICS` / `ALTER TABLE ... ALTER COLUMN ... SET STATISTICS` or the server-wide `default_statistics_target` parameter.
- **Correlation diagnostics**: Comparing `most_common_freqs` against `most_common_base_freqs` reveals the degree of skew caused by correlated columns; large divergences explain why single-column `pg_stats` estimates underestimate or overestimate multi-predicate selectivity.
- **Inheritance awareness**: Inspecting the `inherited` flag distinguishes partitioned-parent aggregate statistics from single-relation statistics during plan-regression investigations.

## 4. Specification & Verification Notes

- This supplement is additive and documentation-only (`doc/`).
- No runtime code, schemas, or build targets are modified.
- Cross-reference with `pg_stats` (single-column statistics) and `pg_stats_ext_exprs` (per-expression statistics) when specifying automated planner-observability checks.
