# Research Supplement: PostgreSQL `CREATE STATISTICS` -- Multivariate `ndistinct`, `dependencies` & `mcv`

- **Batch**: `21513-b94` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H121`-`H123`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL extended multivariate statistics from [CREATE STATISTICS -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/sql-createstatistics.html) and [Section 69.2: Multivariate Statistics Examples -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/multivariate-statistics-examples.html). It explains why PostgreSQL's default column-independence assumption causes severe row-count misestimation on correlated columns and when to choose `ndistinct`, `dependencies`, or `mcv`.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Why Default Single-Column Stats Fail on Correlated Columns

By default, PostgreSQL `ANALYZE` collects per-column histograms and Most-Common Values (MCV) lists and assumes predicates on different columns are **statistically independent** (`P(a = 1 AND b = 1) = P(a = 1) * P(b = 1)`). When `a` and `b` are strongly correlated (for example, `zip_code` and `state`, or `tenant_id` and `region`), multiplying individual selectivities drastically underestimates row counts, causing the planner to pick catastrophic nested-loop joins or wrong indexes.

### 2.2 The Three Multivariate Statistics Kinds

`CREATE STATISTICS [name] [(kind, ...)] ON col1, col2, ... FROM table` defines extended statistics objects (omitting the kind list builds all supported kinds):

- **`ndistinct`**: Estimates the number of distinct combinations across column subsets, improving `GROUP BY a, b` and `COUNT(DISTINCT ...)` cardinality estimates (preventing undersized hash-aggregate memory estimates).
- **`dependencies`**: Captures functional dependencies (when the value of column `a` strongly determines column `b`), improving equality predicate selectivity estimates for `WHERE a = 1 AND b = 1` on correlated columns.
- **`mcv` (Most-Common Values List)**: Stores joint frequencies for the most common multi-column value tuples. Unlike `dependencies`, `mcv` handles both valid combinations (present in the table) and **impossible/absent** combinations (returning near-zero row estimates instead of falsely assuming correlation implies presence), and supports inequality/OR predicates over MCV entries.
- **Expression Statistics**: Including complex expressions or references to virtual generated columns in `CREATE STATISTICS` automatically builds univariate expression statistics without needing a dedicated expression index.

### 2.3 Lifecycle Requirement (`ANALYZE`)

`CREATE STATISTICS` only registers the statistics definition in the catalog -- it does **not** populate data immediately. You **MUST** run `ANALYZE <table>` (or wait for autovacuum/autoanalyze) before the query planner sees the new multivariate statistics.

## 3. Planner & Schema Guardrails

| Hazard                                                          | Root Cause                                                       | Guardrail                                                                                                           |
| --------------------------------------------------------------- | ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Plan unchanged immediately after `CREATE STATISTICS`            | `CREATE STATISTICS` does not compute stats on creation           | Always run `ANALYZE <table>` immediately after `CREATE STATISTICS` and verify with `EXPLAIN ANALYZE`                |
| Wrong `GROUP BY a, b` memory / hash-agg spills                  | Independent `ndistinct` product overestimates group count        | Create `CREATE STATISTICS ... (ndistinct) ON a, b FROM t`                                                           |
| Catastrophic nested loops on correlated `WHERE a = X AND b = Y` | Planner multiplies independent column selectivities              | Create `(dependencies, mcv)` statistics on correlated filter columns (prefer `mcv` when skewed/invalid pairs occur) |
| Bloated `ANALYZE` times across wide tables                      | Creating one giant statistics object over many unrelated columns | Scope each `CREATE STATISTICS` object narrowly to 2-4 genuinely correlated columns observed in slow plans           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [CREATE STATISTICS -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/sql-createstatistics.html)
- [Documentation: 69.2. Multivariate Statistics Examples -- PostgreSQL](https://www.postgresql.org/docs/current/multivariate-statistics-examples.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Plan unchanged immediately after `CREATE STATISTICS` | `CREATE STATISTICS` does not compute stats on creation | Always run `ANALYZE <table>` immediately after `CREATE STATISTICS` and verify with `EXPLAIN ANALYZE` |
  | Wrong `GROUP BY a, b` memory / hash-agg spills | Independent `ndistinct` product overestimates group count | Create `CREATE STATISTICS ... (ndistinct) ON a, b FROM t` |
  | Catastrophic nested loops on correlated `WHERE a = X AND b = Y` | Planner multiplies independent column selectivities | Create `(dependencies, mcv)` statistics on correlated filter columns (prefer `mcv` when skewed/invalid pairs occur) |
  | Bloated `ANALYZE` times across wide tables | Creating one giant statistics object over many unrelated columns | Scope each `CREATE STATISTICS` object narrowly to 2-4 genuinely correlated columns observed in slow plans |
