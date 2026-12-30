# PostgreSQL `contrib/tsm_system_rows` and `contrib/tsm_system_time`

- **Batch**: `21513-b225` (`code-producer-seat`, Track H `H295`-`H297`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - PostgreSQL Documentation, _F.48. `tsm_system_rows` -- the `SYSTEM_ROWS` sampling method for `TABLESAMPLE`_ (`https://www.postgresql.org/docs/current/tsm-system-rows.html`)
  - PostgreSQL Documentation, _F.47. `tsm_system_time` -- the `SYSTEM_TIME` sampling method for `TABLESAMPLE`_ (`https://www.postgresql.org/docs/current/tsm-system-time.html`)

## 1. Purpose and Trusted Extension Status

PostgreSQL's built-in `TABLESAMPLE BERNOULLI(p)` and `TABLESAMPLE SYSTEM(p)` clauses take a percentage argument `p`, which makes it difficult to bound result cardinality or scan latency on tables whose size varies widely. Two core contrib modules fill that gap:

| Module            | Sampling Method   | Argument                                | Supports `REPEATABLE` | Trusted Extension |
| ----------------- | ----------------- | --------------------------------------- | --------------------- | ----------------- |
| `tsm_system_rows` | `SYSTEM_ROWS(n)`  | Integer max rows to read                | No                    | Yes               |
| `tsm_system_time` | `SYSTEM_TIME(ms)` | Float max milliseconds to spend reading | No                    | Yes               |

Both extensions are marked **trusted**, meaning non-superusers with `CREATE` privilege on the current database can install them via `CREATE EXTENSION`.

## 2. `SYSTEM_ROWS(n)` Behavior

```sql
CREATE EXTENSION tsm_system_rows;
SELECT * FROM my_table TABLESAMPLE SYSTEM_ROWS(100);
```

- Returns up to `n` visible rows by reading randomly chosen physical blocks until `n` rows have been collected (or all visible rows if the table contains fewer than `n` rows).
- Because it samples at the block level and stops once `n` rows are read, it avoids full-table scans while providing a hard upper bound on output row count.
- **No `REPEATABLE`**: Passing `REPEATABLE(...)` raises an error because block-to-row count depends on live tuple density and visibility.

## 3. `SYSTEM_TIME(ms)` Behavior

```sql
CREATE EXTENSION tsm_system_time;
SELECT * FROM my_table TABLESAMPLE SYSTEM_TIME(1000);
```

- Reads as large a block-level sample as PostgreSQL can scan within `ms` milliseconds (returning the entire table if the scan finishes before the time budget expires).
- Useful for interactive data-profiling dashboards or approximate sanity checks where strict wall-clock latency budgets matter more than exact row count.
- **No `REPEATABLE`**: Execution time depends on buffer-cache warmth and I/O contention, so deterministic replay is not supported.

## 4. Operational Caveats

- **Block clustering bias**: Both methods perform page-level (`SYSTEM`-style) reads, so physically clustered or append-ordered tables exhibit strong correlation among rows from the same heap page; do not treat the sample as a uniform i.i.d. draw for statistical inference.
- **Interaction with `WHERE`**: `TABLESAMPLE` is evaluated during the heap scan _before_ `WHERE` filters, so combining `SYSTEM_ROWS(100)` with a selective `WHERE` predicate can yield far fewer than 100 rows.
  - PostgreSQL Documentation, _F.48. `tsm_system_rows` -- the `SYSTEM_ROWS` sampling method for `TABLESAMPLE`_ (`https://www.postgresql.org/docs/current/tsm-system-rows.html`)
  - PostgreSQL Documentation, _F.47. `tsm_system_time` -- the `SYSTEM_TIME` sampling method for `TABLESAMPLE`_ (`https://www.postgresql.org/docs/current/tsm-system-time.html`)
    | Module | Sampling Method | Argument | Supports `REPEATABLE` | Trusted Extension |
    | --- | --- | --- | --- | --- |
    | `tsm_system_rows` | `SYSTEM_ROWS(n)` | Integer max rows to read | No | Yes |
    | `tsm_system_time` | `SYSTEM_TIME(ms)` | Float max milliseconds to spend reading | No | Yes |
- **Interaction with `WHERE`**: `TABLESAMPLE` is evaluated during the heap scan _before_ `WHERE` filters, so combining `SYSTEM_ROWS(100)` with a selective `WHERE` predicate can yield far fewer than 100 rows.
