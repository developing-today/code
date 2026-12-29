# Track G Supplement (G91-G93): Prometheus Native Histograms, Exponential Buckets & NHCB

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Metrics & Telemetry) -- `G91`, `G92`, `G93`
- **Created**: 2026-12-12T17:04:00Z

## 1. Scope & Motivation

Classic Prometheus histograms require upfront manual bucket boundaries (`le`)
and create a separate time series for every bucket plus `_sum` and `_count`,
multiplying cardinality across labels and producing inaccurate quantiles
whenever latencies drift outside preconfigured buckets. Prometheus Native
Histograms solve both problems with a single composite time series and
dynamic exponential buckets.

## 2. Classic vs Native Histograms vs Summaries (`G91`)

| Property                       | Native Histogram                                                                    | Classic Histogram                                                  | Summary                                      |
| ------------------------------ | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------ | -------------------------------------------- |
| **Time Series per Label Set**  | **1** (single composite histogram sample)                                           | `N_buckets + 2` (`_bucket`, `_sum`, `_count`)                      | `N_quantiles + 2`                            |
| **Bucket Configuration**       | Dynamic exponential buckets defined by resolution schema (no upfront `le` guessing) | Static manual `le` boundaries required at instrumentation time     | Preconfigured phi-quantiles & sliding window |
| **Cross-Instance Aggregation** | Always aggregatable in PromQL (schemas align automatically)                         | Aggregatable only if every instance uses identical `le` boundaries | **Not aggregatable**                         |
| **Quantile Error Bound**       | Bounded by configured exponential schema resolution                                 | Bounded by width of the bucket containing the quantile             | Low, but fixed to preconfigured quantiles    |

## 3. PromQL Querying Differences (`G92`)

- **Quantile Calculation**:
  - Native: `histogram_quantile(0.95, sum(rate(http_request_duration_seconds[5m])))`
    (note: no `by (le)` clause and no `_bucket` suffix).
  - Classic: `histogram_quantile(0.95, sum by (le) (rate(http_request_duration_seconds_bucket[5m])))`.
- **Average Latency via `histogram_sum` / `histogram_count`**:
  - Native histograms extract sum and count directly from the composite sample:
    `sum by (job) (histogram_sum(rate(http_request_duration_seconds[5m]))) / sum by (job) (histogram_count(rate(http_request_duration_seconds[5m])))`.
- **Float-Only Function Caveat**: Functions that inspect scalar sample values
  skip native histogram samples unless histogram-aware; metadata/presence
  functions (`absent()`, `count_over_time()`, `last_over_time()`,
  `label_replace()`, `timestamp()`) operate identically on native histograms.

## 4. OTLP Compatibility & Native Histograms with Custom Buckets (NHCB) (`G93`)

- **OTLP Exponential Histogram Mapping**: Prometheus's built-in OTLP receiver
  maps OpenTelemetry exponential histograms directly to Prometheus native
  histograms. OTel scales greater than `8` are downscaled to Prometheus schema
  `8`, while scales smaller than `-4` fail ingestion.
- **Migrating Explicit/Classic Histograms via NHCB**: Prometheus optionally
  converts classic Prometheus histograms and explicit OTel histograms into
  _Native Histograms with Custom Buckets (NHCB)_ on ingestion, capturing the
  single-series storage and cardinality benefits before instrumenting services
  with full exponential native histograms.

## 5. Primary References

- Prometheus Documentation -- Native Histograms Specification:
  https://prometheus.io/docs/specs/native_histograms/
- Prometheus Best Practices -- Histograms and Summaries:
  https://prometheus.io/docs/practices/histograms/
  | Property | Native Histogram | Classic Histogram | Summary |
  | --- | --- | --- | --- |
  | **Time Series per Label Set** | **1** (single composite histogram sample) | `N_buckets + 2` (`_bucket`, `_sum`, `_count`) | `N_quantiles + 2` |
  | **Bucket Configuration** | Dynamic exponential buckets defined by resolution schema (no upfront `le` guessing) | Static manual `le` boundaries required at instrumentation time | Preconfigured phi-quantiles & sliding window |
  | **Cross-Instance Aggregation** | Always aggregatable in PromQL (schemas align automatically) | Aggregatable only if every instance uses identical `le` boundaries | **Not aggregatable** |
  | **Quantile Error Bound** | Bounded by configured exponential schema resolution | Bounded by width of the bucket containing the quantile | Low, but fixed to preconfigured quantiles |
  _Native Histograms with Custom Buckets (NHCB)_ on ingestion, capturing the
