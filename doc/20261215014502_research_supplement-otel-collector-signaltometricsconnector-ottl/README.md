# Research Supplement: OpenTelemetry Collector `signaltometricsconnector` -- OTTL Metric Synthesis

- **Batch**: `21513-b184` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G241`-`G243`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [OpenTelemetry Collector Contrib: `signaltometricsconnector` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/signaltometricsconnector/README.md), [Issue #38640: OTTL configuration syntax in `signaltometricsconnector` docs](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/38640), and [Buildkite OTel Collector `signaltometrics` pipeline example](https://github.com/buildkite/opentelemetry-notification-service-examples/blob/main/collector-config/bearer-token-auth-signal-to-metrics-otlp.yml), covering stateless OTTL-based metric synthesis across spans, logs, and datapoints.

## 2. Stateless Per-Batch Aggregation Model (`G241`)

- **Cross-signal synthesis**: `signaltometricsconnector` derives metrics from incoming spans, logs, and metric datapoints using a uniform OTTL-based configuration schema (at least one metric definition for one signal type must be configured).
- **No stateful time-windowing**: The connector does NOT perform stateful or time-based aggregations across separate calls; it aggregates only within the payload delivered to each `Consume*` invocation and forwards the resulting delta metrics downstream.
- **Supported metric types**: Supports `gauge` (aggregates the last numeric value returned by an OTTL `value` expression), `sum`, and `histogram` (defaults to buckets `[2, 4, 6, 8, 10, 50, 100, 200, 400, 800, 1000, 1400, 2000, 5000, 10_000, 15_000]`, optional OTTL `count` with a span `adjusted_count` converter, and required OTTL `value`).

## 3. Attribute Filtering & `include_resource_attributes` (`G242`)

- **Strict attribute matching**: Each configured metric attribute entry requires exactly one of `key` or `keys_expression`. When an attribute is specified without `optional` or `default_value`, only signals containing that attribute are processed; signals missing the attribute are skipped.
- **Resource attribute include list**: `include_resource_attributes` copies matching resource attributes onto emitted metrics, supports `default_value` fallback, and supports dynamic `keys_expression` OTTL expressions returning `[]string` (scoped strictly to resource/context paths such as `resource.attributes` or `otelcol.client.metadata`, never signal-specific paths like `span.*` or `log.*`).

## 4. Downstream Prometheus / Cumulative Compatibility (`G243`)

- **Pairing with `deltatocumulativeprocessor`**: Because `signaltometricsconnector` emits stateless per-batch results without holding cumulative counters in memory, pipelines targeting cumulative backends (such as Prometheus) pair it with `deltatocumulativeprocessor` downstream to maintain monotonic cumulative time series.

## 5. Actionable Engineering Takeaways

1. **Insert `deltatocumulativeprocessor` after `signaltometrics` when exporting to Prometheus**: Bridges stateless per-batch aggregation to cumulative PromQL counters and histograms.
2. **Bound cardinality explicitly via `attributes` and `include_resource_attributes`**: Avoid passing high-cardinality span/log keys into `keys_expression`, since every unique attribute value tuple generates a distinct metric series.
3. **Validate OTTL expressions against the exact Collector version**: Keep expressions aligned with current OTTL path syntax (avoiding deprecated examples flagged in `#38640`).

## 6. References

- [OpenTelemetry Collector Contrib: `signaltometricsconnector` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/signaltometricsconnector/README.md)
- [GitHub Issue #38640: `signaltometricsconnector` OTTL documentation alignment](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/38640)
- [Buildkite OTel Collector Example: `signaltometrics` + `deltatocumulative`](https://github.com/buildkite/opentelemetry-notification-service-examples/blob/main/collector-config/bearer-token-auth-signal-to-metrics-otlp.yml)
