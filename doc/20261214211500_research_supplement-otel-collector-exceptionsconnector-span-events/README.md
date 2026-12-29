# Research Supplement: OpenTelemetry Collector `exceptionsconnector` -- Span-to-Metric & Log Extraction

- **Batch**: `21513-b175` (`code-producer-seat`)
- **Track / Cells**: Track G (`G229`-`G231`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the OpenTelemetry Collector Contrib design and maintenance history for `exceptionsconnector` ([Issue #17272](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/17272), [Issue #34603](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/34603), and [`versions.yaml`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/versions.yaml)), explaining how the connector consumes trace pipelines and emits aggregated exception metrics and structured log records without duplicating application instrumentation.

## 2. Connector Architecture & Signal Bridging (`G229`)

- **Dual exporter/receiver role**: Following the Collector `connector` architecture, `exceptionsconnector` acts as an exporter at the end of a `traces` pipeline and as a receiver at the start of downstream `metrics` and/or `logs` pipelines.
- **Unified traces-to-metrics and traces-to-logs**: Originally proposed as separate exception metric and log processors, the component was unified into a single `exceptionsconnector` (merged in `opentelemetry-collector-contrib` PR #21090) so trace span exception events can fan out to Prometheus/OTLP metrics and Loki/OTLP log backends simultaneously.

## 3. Metric Aggregation, Log Attributes & Dimensions (`G230`)

- **Default metric output**: Generates a counter (e.g., `exceptions_total`) aggregated by default across exception type (`exception.type`) and exception message (`exception.message`), alongside core span metadata such as `service_name`, `span_kind`, and `status_code`.
- **Structured log emission**: Emits `ERROR`-severity log records carrying `exception.message`, `exception.stacktrace`, and configured dimensions extracted from span exception events.
- **Resource-attribute dimension support**: Configurable `dimensions` allow operators to promote infrastructure context (such as `k8s.namespace.name`) into emitted exception metrics and logs. Early versions omitted resource-level attributes when building log/metric dimensions (tracked and fixed in Issue #34603), aligning `exceptionsconnector` with `spanmetricsconnector` lookup behavior.

## 4. Cardinality & Pipeline Placement Guardrails (`G231`)

- **Watch `exception.message` cardinality**: Because raw exception messages frequently embed request IDs, UUIDs, or dynamic values, aggregating metrics directly on unbounded `exception.message` strings can explode time-series cardinality in downstream metric stores.
- **Pipeline wiring**: Wire `exceptions` in `service.pipelines.traces.exporters` alongside the primary trace exporter (`[otlp, exceptions]`), and reference `exceptions` in `service.pipelines.metrics.receivers` and/or `service.pipelines.logs.receivers`.

## 5. Actionable Engineering Takeaways

1. **Extract exception metrics and logs at the Collector tier**: Keeps application SDKs focused on recording span exceptions while centralizing alerting metrics and error logs.
2. **Sanitize or restrict `exception.message` in metric `dimensions`**: Keep high-cardinality stack traces and dynamic messages in the derived `logs` pipeline while restricting `metrics` dimensions to bounded labels (`exception.type`, `service.name`, `k8s.namespace.name`).
3. **Run a post-fix Collector Contrib release (after Issue #34603)**: Ensures `dimensions` correctly resolve resource attributes like `k8s.namespace.name` in addition to span/event attributes.

## 6. References

- [GitHub: `open-telemetry/opentelemetry-collector-contrib` Issue #17272 (`exceptionsconnector` proposal)](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/17272)
- [GitHub: `open-telemetry/opentelemetry-collector-contrib` Issue #34603 (Resource Attribute Dimensions Fix)](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/34603)
- [GitHub: `open-telemetry/opentelemetry-collector-contrib` `versions.yaml`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/versions.yaml)
