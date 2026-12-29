# Research Supplement: PostgreSQL `EXPLAIN (ANALYZE, BUFFERS)` -- `shared`, `local` & `temp` Accounting

- **Batch**: `21513-b110` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H142`-`H144`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes buffer-level I/O diagnostics in PostgreSQL `EXPLAIN (ANALYZE, BUFFERS)` from [Explaining the Unexplainable -- Part 6: Buffers (depesz)](https://www.depesz.com/2021/06/20/explaining-the-unexplainable-part-6-buffers/) and [A Complete Guide to PostgreSQL `EXPLAIN` Options](https://www.cybrosys.com/research-and-development/postgres/a-complete-guide-on-how-to-use-every-postgresql-explain-option).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Buffer Classes: `shared`, `local`, and `temp`

`EXPLAIN (ANALYZE, BUFFERS)` reports page-level work (measured in 8 KiB PostgreSQL pages by default) across three distinct memory/storage classes:

- **`shared`** (`hit`, `read`, `dirtied`, `written`): Pages belonging to regular database objects shared across connections (tables, indexes, materialized views) cached in `shared_buffers`.
- **`local`** (`hit`, `read`, `dirtied`, `written`): Pages belonging to session-private temporary tables and temporary indexes.
- **`temp`** (`read`, `written`): Ephemeral spill files written to disk by sorts, hash joins, or CTE materializations when execution exceeds `work_mem` (hence `temp` has no `hit` or `dirtied` counters).

### 2.2 Counter Semantics & PostgreSQL 18 Default

- **`hit` vs `read`**: `hit` counts pages already resident in `shared_buffers` (or local buffers); `read` counts pages fetched from the OS page cache or physical disk into buffers.
- **Cumulative Per-Access Counting**: Counters reflect total page accesses rather than distinct pages -- scanning a 443-page table three times reports `1,329` `shared hit` pages.
- **Planning vs Execution Buffers**: `EXPLAIN (ANALYZE, BUFFERS)` reports planning-time buffer touches separately from execution-time buffer touches.
- **PostgreSQL 18 Ergonomics**: Starting in PostgreSQL 18, `BUFFERS` is automatically included whenever `EXPLAIN (ANALYZE)` is run (without requiring an explicit `BUFFERS` flag).

## 3. Architecture & Operational Guardrails

| Hazard                                                           | Root Cause                                                                                               | Guardrail                                                                                                     |
| ---------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| Warm-cache latency hides catastrophic I/O work                   | Benchmarking only wall-clock `Execution Time` on a hot cache masks millions of `shared hit` page touches | Optimize against total `shared hit + shared read` buffer counts alongside execution time                      |
| Silent disk spills during sorts or hash joins                    | `work_mem` is too small for the query's intermediate result set                                          | Inspect `Buffers: temp read=... written=...` and tune `work_mem` or add an index supporting ordered retrieval |
| Running `EXPLAIN (ANALYZE)` on mutating statements in production | `ANALYZE` actually executes the query (including `INSERT`/`UPDATE`/`DELETE`)                             | Wrap mutating `EXPLAIN (ANALYZE, BUFFERS)` diagnostics inside `BEGIN; ... ROLLBACK;`                          |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Explaining the Unexplainable -- Part 6: Buffers (depesz)](https://www.depesz.com/2021/06/20/explaining-the-unexplainable-part-6-buffers/)
- [A Complete Guide on How to Use Every PostgreSQL EXPLAIN Option -- Cybrosys](https://www.cybrosys.com/research-and-development/postgres/a-complete-guide-on-how-to-use-every-postgresql-explain-option)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Warm-cache latency hides catastrophic I/O work | Benchmarking only wall-clock `Execution Time` on a hot cache masks millions of `shared hit` page touches | Optimize against total `shared hit + shared read` buffer counts alongside execution time |
  | Silent disk spills during sorts or hash joins | `work_mem` is too small for the query's intermediate result set | Inspect `Buffers: temp read=... written=...` and tune `work_mem` or add an index supporting ordered retrieval |
  | Running `EXPLAIN (ANALYZE)` on mutating statements in production | `ANALYZE` actually executes the query (including `INSERT`/`UPDATE`/`DELETE`) | Wrap mutating `EXPLAIN (ANALYZE, BUFFERS)` diagnostics inside `BEGIN; ... ROLLBACK;` |
