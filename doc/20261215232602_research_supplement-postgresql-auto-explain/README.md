# PostgreSQL `contrib/auto_explain`: Automated Slow-Query Plan Logging

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track H (`H298`-`H300`)
- **Batch**: `21513-b227` (`code-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Loading Model

`auto_explain` automatically writes execution plans of slow SQL statements to the PostgreSQL server log without requiring manual `EXPLAIN` runs. Unlike SQL-object extensions, `auto_explain` defines no SQL functions and is **not** installed via `CREATE EXTENSION`:

- **Cluster-wide**: Add `auto_explain` to `shared_preload_libraries` (requires restart) or `session_preload_libraries` (applies to new connections without restart).
- **Single-session diagnostics**: Run `LOAD 'auto_explain';` as a superuser, then set `auto_explain.*` GUCs in the session. All `auto_explain.*` parameters are superuser-only (`SUSET`).

## 2. Core Configuration Parameters

| Parameter                               | Default         | Semantics and Dependencies                                                                                                                            |
| --------------------------------------- | --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `auto_explain.log_min_duration`         | `-1` (disabled) | Minimum execution time (ms) to log a plan; `0` logs every statement.                                                                                  |
| `auto_explain.log_analyze`              | `off`           | Logs `EXPLAIN ANALYZE` actual row counts and runtime stats instead of planner estimates only.                                                         |
| `auto_explain.log_timing`               | `on`            | Records per-node wall-clock timing; active only when `log_analyze = on`. Turning `off` cuts instrumentation overhead while keeping actual row counts. |
| `auto_explain.log_buffers`              | `off`           | Includes shared/local/temp buffer hits, reads, dirtied, and written blocks (requires `log_analyze = on`).                                             |
| `auto_explain.log_io`                   | `off`           | Includes I/O timing and usage statistics (requires `log_analyze = on`).                                                                               |
| `auto_explain.log_wal`                  | `off`           | Includes WAL record, FPI, and byte statistics (requires `log_analyze = on`).                                                                          |
| `auto_explain.log_triggers`             | `off`           | Includes trigger execution counts and times (requires `log_analyze = on`).                                                                            |
| `auto_explain.log_verbose`              | `off`           | Equivalent to `EXPLAIN (VERBOSE)` (output column lists, schema-qualified names).                                                                      |
| `auto_explain.log_settings`             | `off`           | Prints planner-relevant GUCs modified from built-in defaults.                                                                                         |
| `auto_explain.log_format`               | `text`          | Output format: `text`, `xml`, `json`, or `yaml` (`json` aids automated log ingestion).                                                                |
| `auto_explain.log_level`                | `LOG`           | Severity level (`DEBUG5`..`DEBUG1`, `INFO`, `NOTICE`, `WARNING`, `LOG`).                                                                              |
| `auto_explain.log_nested_statements`    | `off`           | Also evaluates SQL statements executed inside functions/procedures.                                                                                   |
| `auto_explain.log_parameter_max_length` | `-1` (full)     | Max bytes logged per bind parameter (`0` omits values; `> 0` truncates).                                                                              |
| `auto_explain.sample_rate`              | `1` (100%)      | Fraction (`0.0`-`1.0`) of statements sampled per session; nested statements are sampled all-or-none with their parent.                                |

## 3. Instrumentation Overhead and Production Guardrails

- **Why `log_analyze` is expensive**: Because PostgreSQL does not know in advance whether a query will exceed `log_min_duration`, enabling `log_analyze = on` instruments **every** sampled query's executor nodes with timing hooks even if it finishes in microseconds and is never logged.
- **Mitigating overhead**:
  1. Combine `log_analyze = on` with `log_timing = off` when row-estimate vs. actual-row skew (`rows` vs. `actual rows`) is sufficient without per-node clock reads.
  2. Set `auto_explain.sample_rate` (for example `0.05` or `0.10`) on high-QPS OLTP primaries so only a small fraction of statements incur executor instrumentation.
  3. Keep `log_min_duration` well above p99 fast-path latency (e.g., `250ms`-`1s`) to prevent log-volume amplification.
- **PII / Parameter Hygiene**: Set `auto_explain.log_parameter_max_length = 0` (or a small byte cap) in regulated environments to avoid logging sensitive bind literals into centralized log sinks.

## 4. Operational Workflow

1. Enable `auto_explain` in `session_preload_libraries` with `log_format = 'json'`, `log_min_duration = '500ms'`, `log_analyze = on`, `log_buffers = on`, `log_timing = off`, and `sample_rate = 0.1`.
2. Pair `auto_explain` with `pg_stat_statements`: use `pg_stat_statements` to identify high-total-time normalized query shapes, then inspect `auto_explain` JSON plans to diagnose index choice, sort spills, and buffer-read spikes.
3. Enable `log_settings = on` when diagnosing plan regressions caused by session-level `work_mem` or `enable_*` overrides.

## 5. Primary Sources

- PostgreSQL Documentation, Appendix F.3 `auto_explain`: https://www.postgresql.org/docs/current/auto-explain.html
  | Parameter | Default | Semantics and Dependencies |
  | --- | --- | --- |
  | `auto_explain.log_min_duration` | `-1` (disabled) | Minimum execution time (ms) to log a plan; `0` logs every statement. |
  | `auto_explain.log_analyze` | `off` | Logs `EXPLAIN ANALYZE` actual row counts and runtime stats instead of planner estimates only. |
  | `auto_explain.log_timing` | `on` | Records per-node wall-clock timing; active only when `log_analyze = on`. Turning `off` cuts instrumentation overhead while keeping actual row counts. |
  | `auto_explain.log_buffers` | `off` | Includes shared/local/temp buffer hits, reads, dirtied, and written blocks (requires `log_analyze = on`). |
  | `auto_explain.log_io` | `off` | Includes I/O timing and usage statistics (requires `log_analyze = on`). |
  | `auto_explain.log_wal` | `off` | Includes WAL record, FPI, and byte statistics (requires `log_analyze = on`). |
  | `auto_explain.log_triggers` | `off` | Includes trigger execution counts and times (requires `log_analyze = on`). |
  | `auto_explain.log_verbose` | `off` | Equivalent to `EXPLAIN (VERBOSE)` (output column lists, schema-qualified names). |
  | `auto_explain.log_settings` | `off` | Prints planner-relevant GUCs modified from built-in defaults. |
  | `auto_explain.log_format` | `text` | Output format: `text`, `xml`, `json`, or `yaml` (`json` aids automated log ingestion). |
  | `auto_explain.log_level` | `LOG` | Severity level (`DEBUG5`..`DEBUG1`, `INFO`, `NOTICE`, `WARNING`, `LOG`). |
  | `auto_explain.log_nested_statements` | `off` | Also evaluates SQL statements executed inside functions/procedures. |
  | `auto_explain.log_parameter_max_length` | `-1` (full) | Max bytes logged per bind parameter (`0` omits values; `> 0` truncates). |
  | `auto_explain.sample_rate` | `1` (100%) | Fraction (`0.0`-`1.0`) of statements sampled per session; nested statements are sampled all-or-none with their parent. |
