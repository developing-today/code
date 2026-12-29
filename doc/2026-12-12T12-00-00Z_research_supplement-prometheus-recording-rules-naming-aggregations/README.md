# Track G Supplement (G76-G78): Prometheus Recording Rules -- level:metric:operations Naming & Ratio Aggregations

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry, Tracing, Logging & Reliability) -- `G76`, `G77`, `G78`
- **Created**: 2026-12-12T12:00:00Z

## 1. Scope & Motivation

Dashboards and multi-window SLO alerting rules frequently evaluate heavy
PromQL expressions (e.g., `sum by (...) (rate(...[5m]))` over thousands of pod
series) repeatedly on every refresh or evaluation tick. Prometheus recording
rules precompute these expressions on a fixed schedule and persist the results
as new time series, making queries orders of magnitude faster -- provided rule
names and statistical aggregations follow disciplined conventions.

## 2. Naming & Aggregation Rules (`G76`)

| Convention                     | Rule (Prometheus Official Best Practices)                                                                                       | Example                                                  |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| **Three-Part Structure**       | `level:metric:operations` (`level` = remaining output labels; `metric` = original metric name; `operations` = newest-first ops) | `job_path:http_requests:rate5m`                          |
| **Counter `_total` Stripping** | Strip `_total` suffix from counters once `rate()` or `irate()` is applied                                                       | `http_requests_total` -> `http_requests:rate5m`          |
| **Ratios (`_per_` + `ratio`)** | Aggregate numerator and denominator **separately**, then divide; join names with `_per_` and end with `ratio`                   | `job:http_errors_per_requests:ratio_rate5m`              |
| **Summary `mean`**             | Divide aggregated `_sum` by aggregated `_count`; drop `_sum`/`_count` and use `mean`                                            | `job:request_duration_seconds:mean5m`                    |
| **`without` vs. `by`**         | Prefer `without (instance, pod)` so unexpected/new labels like `job` or `cluster` are preserved cleanly                         | `sum without (instance) (rate(http_requests_total[5m]))` |

Primary references:

- Prometheus Official Documentation -- Recording Rules Best Practices (`level:metric:operations`, Ratios, `without`): https://prometheus.io/docs/practices/rules/

## 3. Common PromQL & Recording-Rule Pitfalls (`G77`)

- **Averaging Ratios or Averages**: Recording per-instance error ratios and
  later computing `avg(...)` across instances produces statistically invalid
  results whenever traffic volume varies across instances. Always record the
  numerator and denominator rates separately and divide at the final level.
- **Dropping Identifying Labels With Narrow `by (...)`**: Using `sum by (path)`
  strips `job` and `cluster`, causing label collisions when multiple services
  expose the same path; `without (...)` avoids silent series collisions.
- **Unbounded Cardinality in Recorded Series**: Recording high-cardinality
  labels (user IDs, raw URLs, pod UIDs) multiplies TSDB active-series memory
  without delivering aggregation speedup.

## 4. Recording-Rule Guidelines for ID (`G78`)

1. **Follow `level:metric:operations` Strictly Across All Rule Files**: Keep
   the base metric name intact (stripping `_total` after `rate()`) so engineers
   can grep from dashboard back to instrumentation instantly.
2. **Precompute Numerator & Denominator Rates Separately for Every SLO Ratio**:
   Never average pre-divided ratios or pre-computed quantiles across pods.
3. **Lint Recording Rules With `promtool check rules` and Unit Tests in CI**:
   Validate rule syntax, label preservation, and zero duplicate series before
   reloading Prometheus.
   | Convention | Rule (Prometheus Official Best Practices) | Example |
   | --- | --- | --- |
   | **Three-Part Structure** | `level:metric:operations` (`level` = remaining output labels; `metric` = original metric name; `operations` = newest-first ops) | `job_path:http_requests:rate5m` |
   | **Counter `_total` Stripping** | Strip `_total` suffix from counters once `rate()` or `irate()` is applied | `http_requests_total` -> `http_requests:rate5m` |
   | **Ratios (`_per_` + `ratio`)** | Aggregate numerator and denominator **separately**, then divide; join names with `_per_` and end with `ratio` | `job:http_errors_per_requests:ratio_rate5m` |
   | **Summary `mean`** | Divide aggregated `_sum` by aggregated `_count`; drop `_sum`/`_count` and use `mean` | `job:request_duration_seconds:mean5m` |
   | **`without` vs. `by`** | Prefer `without (instance, pod)` so unexpected/new labels like `job` or `cluster` are preserved cleanly | `sum without (instance) (rate(http_requests_total[5m]))` |
