# Research Supplement: PostgreSQL `TABLESAMPLE` (`BERNOULLI`, `SYSTEM` & `REPEATABLE`)

- **Batch**: `21513-b164` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H214`-`H216`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [PostgreSQL Documentation: `SELECT` (`TABLESAMPLE` Clause)](https://www.postgresql.org/docs/current/sql-select.html) and [Chapter 59: Writing a Table Sampling Method](https://www.postgresql.org/docs/current/tablesample-method.html), clarifying how PostgreSQL evaluates `TABLESAMPLE` relative to `WHERE` filters, how `REPEATABLE (seed)` governs determinism, and how built-in SQL-standard methods (`BERNOULLI`, `SYSTEM`) relate to custom `TsmRoutine` extensions.

## 2. Syntax & Pre-`WHERE` Evaluation Order (`H214`)

- **Clause placement**: `TABLESAMPLE sampling_method ( argument [, ...] ) [ REPEATABLE ( seed ) ]` attaches directly to a `table_name` in the `FROM` clause.
- **Sampling precedes `WHERE`**: PostgreSQL explicitly evaluates `TABLESAMPLE` _before_ applying `WHERE` filters or downstream `GROUP BY` / `HAVING` clauses. Consequently, `SELECT ... FROM t TABLESAMPLE SYSTEM (1) WHERE active = true` samples 1% of the table first and then filters out inactive rows, rather than returning 1% of active rows.

## 3. Built-In Methods & `REPEATABLE (seed)` Semantics (`H215`)

- **SQL-standard methods**: PostgreSQL ships both SQL-standard sampling methods (`BERNOULLI` and `SYSTEM`, implemented under `src/backend/access/tablesample`) and also supports remote sampling in `postgres_fdw` (`system`, `bernoulli`, and `random`).
- **`REPEATABLE (seed)`**: Supplying a numeric `seed` produces repeatable sample selection for the same seed (assuming the underlying table has not changed), while different seeds generally yield different samples. Omitting `REPEATABLE` selects a fresh random sample on each query using a system-generated seed.
- **Add-on caveat**: Not all add-on sampling methods accept `REPEATABLE`; methods that do not support repeatable seeding always generate a new sample per execution.

## 4. Extensible Table Sampling (`TsmRoutine`) (`H216`)

- **Custom C handlers**: Beyond `BERNOULLI` and `SYSTEM`, PostgreSQL supports custom table sampling methods defined via a `TsmRoutine` struct in C (exposing function pointers plus `parameterTypes`, an OID list describing accepted `TABLESAMPLE` arguments). These low-level support functions are not directly callable from SQL and integrate cleanly into the planner and executor.

## 5. Actionable Engineering & Query Design Takeaways

1. **Account for `TABLESAMPLE`-before-`WHERE` selectivity**: On sparse predicates, sampling before filtering can yield zero rows; widen the sample percentage or filter into a staged subset when unbiased stratified counts are required.
2. **Use `REPEATABLE (seed)` for reproducible QA and analytical debugging**: Pinning a seed keeps sample-based regression checks deterministic against static snapshots.
3. **Audit add-on sampling extensions for `REPEATABLE` support**: Verify extension docs before assuming deterministic replay on custom `TsmRoutine` methods.

## 6. References

- [PostgreSQL Documentation: `SELECT` (`TABLESAMPLE` Clause)](https://www.postgresql.org/docs/current/sql-select.html)
- [PostgreSQL Documentation: Chapter 59 -- Writing a Table Sampling Method](https://www.postgresql.org/docs/current/tablesample-method.html)
- [PostgreSQL Documentation: `postgres_fdw`](https://www.postgresql.org/docs/current/postgres-fdw.html)
- **Sampling precedes `WHERE`**: PostgreSQL explicitly evaluates `TABLESAMPLE` _before_ applying `WHERE` filters or downstream `GROUP BY` / `HAVING` clauses. Consequently, `SELECT ... FROM t TABLESAMPLE SYSTEM (1) WHERE active = true` samples 1% of the table first and then filters out inactive rows, rather than returning 1% of active rows.
