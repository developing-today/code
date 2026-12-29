# Research Supplement: Prometheus `histogram_quantile()` -- `rate()` Aggregation & Interpolation

- **Batch**: `21513-b112` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G145`-`G147`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes correct PromQL quantile calculation, classic vs native histogram aggregation rules, and linear bucket interpolation from [Prometheus Query Functions (`histogram_quantile`)](https://prometheus.io/docs/prometheus/latest/querying/functions/) and [Prometheus Histograms and Summaries Best Practices](https://prometheus.io/docs/practices/histograms/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `rate()` Inside `sum()`, Preserving `le` for Classic Histograms

Because classic Prometheus histogram buckets (`<metric>_bucket`) are cumulative counters labeled with `le` (less than or equal), computing a phi-quantile (such as p90 or p95) over a time window requires applying `rate()` first and preserving `le` during aggregation:

- **Per-job Classic Histogram**: `histogram_quantile(0.9, sum by (job, le) (rate(http_request_duration_seconds_bucket[10m])))`
- **Global Classic Histogram**: `histogram_quantile(0.9, sum by (le) (rate(http_request_duration_seconds_bucket[10m])))`
- **Native Histogram Simplification**: Native histograms encode all buckets in a single time series without `le` labels, simplifying the query to `histogram_quantile(0.9, sum by (job) (rate(http_request_duration_seconds[10m])))` (or `sum(rate(...))` globally).

### 2.2 Within-Bucket Linear Interpolation

When the target quantile rank does not fall exactly on a bucket boundary, `histogram_quantile()` estimates the value inside the enclosing bucket:

- For classic histograms, native histograms with custom bucket boundaries (NHCB), and the zero bucket of standard native histograms, Prometheus assumes a **uniform distribution of observations within the bucket** (linear interpolation).
- Accuracy therefore depends directly on placing bucket boundaries near the service's actual SLO latency thresholds.

### 2.3 Why Summary Quantiles Cannot Be Aggregated

Pre-calculated client-side summary quantiles (e.g., `avg(http_request_duration_seconds{quantile="0.95"})`) are **statistically nonsensical** when averaged across instances or endpoints; histograms must be used whenever quantiles need cross-instance aggregation.

## 3. Architecture & Operational Guardrails

| Hazard                                                | Root Cause                                                                               | Guardrail                                                                                                              |
| ----------------------------------------------------- | ---------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `histogram_quantile()` returns `NaN` or broken output | Dropping the `le` label inside `sum by (job)` on a classic `_bucket` metric              | Always include `le` in `sum by (..., le)` for classic histograms (or migrate to native histograms)                     |
| Statistically invalid fleet-wide p95/p99              | Averaging client-side Summary `{quantile="0.95"}` series across pods                     | Instrument latency with Histograms and compute fleet quantiles via `histogram_quantile(0.95, sum by (le) (rate(...)))` |
| Misleading SLO latency readings                       | Coarse bucket boundaries straddling the SLO target cause wide linear-interpolation error | Place explicit bucket boundaries around target SLO thresholds or adopt exponential native histograms                   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Query Functions (`histogram_quantile`) -- Prometheus Documentation](https://prometheus.io/docs/prometheus/latest/querying/functions/)
- [Histograms and Summaries -- Prometheus Documentation](https://prometheus.io/docs/practices/histograms/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | `histogram_quantile()` returns `NaN` or broken output | Dropping the `le` label inside `sum by (job)` on a classic `_bucket` metric | Always include `le` in `sum by (..., le)` for classic histograms (or migrate to native histograms) |
  | Statistically invalid fleet-wide p95/p99 | Averaging client-side Summary `{quantile="0.95"}` series across pods | Instrument latency with Histograms and compute fleet quantiles via `histogram_quantile(0.95, sum by (le) (rate(...)))` |
  | Misleading SLO latency readings | Coarse bucket boundaries straddling the SLO target cause wide linear-interpolation error | Place explicit bucket boundaries around target SLO thresholds or adopt exponential native histograms |
