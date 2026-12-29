# Research Supplement: OpenTelemetry Collector `sumconnector` -- Attribute Summation & Multi-Dimension Pitfall

- **Batch**: `21513-b179` (`code-producer-seat`)
- **Track / Cells**: Track G (`G235`-`G237`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the OpenTelemetry Collector Contrib implementation and issue history for `sumconnector` ([`connector/sumconnector/sum.go`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/sumconnector/sum.go), [Proposal Issue #32669](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/32669), and [Multi-Dimension Bug Report #48776](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/48776)), detailing its signal-to-metric aggregation model, output metric temporality, and a critical multi-dimension summation pitfall.

## 2. Signal-to-Metric Attribute Summation (`G235`)

- **Core design (`#32669`)**: Configured under `connectors: sum:`, `sumconnector` consumes telemetry pipelines (for example, `traces` or `logs`), extracts a numeric value from a configured `source_attribute` (e.g., `app.value`), optionally filters records using OTTL `conditions`, and emits summed metrics grouped by configured dimension `attributes` (falling back to `default_value` when an attribute is absent).
- **Pipeline wiring**: Like other OTel connectors, `sum` acts as an exporter on the ingress pipeline (e.g., `traces`) and as a receiver on the egress `metrics` pipeline.

## 3. Output Metric Shape & Temporality (`G236`)

- **Monotonic Delta `Sum` metrics**: In `connector/sumconnector/sum.go`, each non-empty metric accumulator builds a `pmetric` `Sum` metric with `SetIsMonotonic(true)` and **`pmetric.AggregationTemporalityDelta`**, recording each unique attribute-set hash (`xhash`) as a `NumberDataPoint` with `SetDoubleValue(dpSum.sum)` and the batch timestamp.
- **Downstream backend compatibility**: Because `sumconnector` emits **Delta** temporality rather than Cumulative, pipelines exporting to Prometheus or other cumulative-only backends must insert `deltatocumulativeprocessor` (or use a backend that natively ingests OTLP Delta sums).

## 4. Critical Multi-Dimension Multiplication Pitfall (`G237`)

- **Issue `#48776` (`sum.go` `increment()` loop)**: In `otelcol-contrib` v0.150.1, `increment()` iterates over `c.sums[metricName][key].attrs.AsRaw()` and executes `c.sums[metricName][key].sum += sumVal` once per present dimension attribute (with a separate `if attrs.Len() == 0` branch for zero-dimension metrics).
- **Operational impact**: A single span carrying `app.value: 1.0` and `N = 5` configured dimension attributes produces a data point value of **`5.0` (`sumVal * N`)** instead of `1.0`, while `0` or `1` dimensions appear correct. Any deployment configuring `>= 2` dimension attributes on affected versions silently inflates totals by `N`.

## 5. Actionable Engineering Takeaways

1. **Always verify `sumconnector` multi-dimension outputs with the `debug` exporter before production rollout**: Specifically test with `>= 2` dimension attributes to confirm your Collector version is not affected by Issue `#48776`.
2. **Account for `AggregationTemporalityDelta` in downstream metric pipelines**: Add `deltatocumulativeprocessor` when exporting to Prometheus or other cumulative-expecting sinks.
3. **Bound dimension cardinality in `attributes:`**: High-cardinality keys multiply unique `xhash` buckets per flush interval inside the Collector process.

## 6. References

- [GitHub: `opentelemetry-collector-contrib/connector/sumconnector/sum.go`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/sumconnector/sum.go)
- [GitHub Issue #32669: New component -- Sum Connector](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/32669)
- [GitHub Issue #48776: `[connector/sumconnector]` Sum value multiplied by N when N dimension attributes are configured](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/48776)
