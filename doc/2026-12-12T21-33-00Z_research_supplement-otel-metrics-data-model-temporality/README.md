# Track G Supplement (G103-G105): OpenTelemetry Metrics Data Model, Aggregation Temporality & ExponentialHistograms

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry & Diagnostics) -- `G103`, `G104`, `G105`
- **Created**: 2026-12-12T21:33:00Z

## 1. Scope & Motivation

Unlike Prometheus (which natively models pull-based cumulative counters),
OpenTelemetry OTLP metrics must interoperate with both cumulative backends
(Prometheus, Mimir, Thanos) and delta-oriented push backends (Datadog,
CloudWatch, Dynatrace). Choosing the wrong **Aggregation Temporality** (`Delta`
vs `Cumulative`) or histogram representation causes memory bloat in stateless
collectors, silent loss of `min`/`max` statistics during conversion, or
inaccurate tail-latency quantiles.

## 2. Core OTLP Metric Types & Aggregation Temporality (`G103`)

| Metric Data Type           | Key Attributes                                                                              | Temporality & Semantics                                                                                                         |
| -------------------------- | ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| **`Sum`**                  | `aggregation_temporality` (`Delta` or `Cumulative`), `is_monotonic` (`true`/`false`)        | Monotonic `Sum` represents counters (only increasing between resets); non-monotonic `Sum` represents `UpDownCounter` quantities |
| **`Gauge`**                | Instantaneous sampled value (no aggregation temporality)                                    | Represents point-in-time state (e.g., queue depth, temperature)                                                                 |
| **`Histogram`**            | Explicit bucket boundaries, `sum`, `count`, optional `min`/`max`, optional buckets          | A `Histogram` without bucket counts conveys `sum` and `count` only (equivalent to a single `(-Inf, +Inf)` bucket)               |
| **`ExponentialHistogram`** | Status: **Stable**; compressed exponential bucket boundaries + `sum`, `count`, `min`, `max` | Captures high dynamic range with small relative error and zero manual bucket tuning                                             |

## 3. `Delta` vs `Cumulative` Trade-Offs & Conversion Asymmetry (`G104`)

- **Memory & Statelessness**: `Delta` temporality resets each aggregation
  interval at export time, keeping SDK memory bounded for short-lived or
  high-cardinality serverless jobs and allowing stateless collector routing.
  `Cumulative` temporality retains running totals since `start_time_unix_nano`,
  making it naturally resilient to dropped intermediate scrapes or packets
  because each point encodes the full total.
- **Asymmetric `min`/`max` Conversion Rule**: Per the OpenTelemetry Metrics
  Data Model specification, it is mathematically valid to convert `min` and
  `max` from **Delta to Cumulative** (by taking running min/max across
  intervals), but **impossible** to convert `min` and `max` from **Cumulative
  to Delta**. Collectors performing Cumulative-to-Delta conversion must either
  drop `min`/`max` or export them separately (for example, as a Gauge).

## 4. Operational Guidance (`G105`)

- **Align Temporality at the SDK Edge**: Configure each OpenTelemetry SDK's
  `OTEL_EXPORTER_OTLP_METRICS_TEMPORALITY_PREFERENCE` (`cumulative`, `delta`,
  or `lowmemory`) to match the primary downstream backend rather than relying
  on stateful collector-side temporality conversion, which requires sticky
  routing by series identity and loses `min`/`max` on Cumulative-to-Delta
  paths.
- **Prefer `ExponentialHistogram` for Latency SLOs**: When backends support
  OTLP `ExponentialHistogram` (or Prometheus native histograms), prefer it over
  fixed-boundary `Histogram` buckets to avoid blind spots when service latency
  shifts by an order of magnitude.

## 5. Primary References

- OpenTelemetry Specification -- Metrics Data Model (`Sum`, `Histogram`, `ExponentialHistogram`, Aggregation Temporality):
  https://opentelemetry.io/docs/specs/otel/metrics/data-model/
  | Metric Data Type | Key Attributes | Temporality & Semantics |
  | --- | --- | --- |
  | **`Sum`** | `aggregation_temporality` (`Delta` or `Cumulative`), `is_monotonic` (`true`/`false`) | Monotonic `Sum` represents counters (only increasing between resets); non-monotonic `Sum` represents `UpDownCounter` quantities |
  | **`Gauge`** | Instantaneous sampled value (no aggregation temporality) | Represents point-in-time state (e.g., queue depth, temperature) |
  | **`Histogram`** | Explicit bucket boundaries, `sum`, `count`, optional `min`/`max`, optional buckets | A `Histogram` without bucket counts conveys `sum` and `count` only (equivalent to a single `(-Inf, +Inf)` bucket) |
  | **`ExponentialHistogram`** | Status: **Stable**; compressed exponential bucket boundaries + `sum`, `count`, `min`, `max` | Captures high dynamic range with small relative error and zero manual bucket tuning |
