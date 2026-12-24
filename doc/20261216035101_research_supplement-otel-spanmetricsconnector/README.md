# Research Supplement: OpenTelemetry Collector `spanmetricsconnector` (G310-G312)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track G (`G310`-`G312`)
- **Batch / Seat**: `21513-b236` (`offset-producer-seat`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `spanmetricsconnector` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/spanmetricsconnector/README.md
  - Deprecated `spanmetricsprocessor` package reference: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/processor/spanmetricsprocessor

## 1. Architecture and Migration from `spanmetricsprocessor`

The OpenTelemetry Collector `spanmetricsconnector` aggregates Request, Error, and Duration (R.E.D.) metrics directly from incoming trace spans, replacing the deprecated `spanmetricsprocessor`. As a Collector connector, it acts simultaneously as an exporter at the end of a `traces` pipeline and a receiver at the start of a `metrics` pipeline, allowing trace-to-metric derivation without coupling metric export configuration inside a trace processor.

### Emitted Metrics

- `traces.span.metrics.calls`: monotonic counter of span calls grouped by service, span name, span kind, status code, and configured dimensions.
- `traces.span.metrics.duration`: histogram of span durations (unit defaults to `ms`; configurable to `s`).
- `traces.span.metrics.duration_self_time`: optional self-time histogram enabled when `self_time: true`; requires complete traces to be assembled upstream (for example via `groupbytrace`) so child span durations can be subtracted accurately.
- `traces.span.metrics.events`: optional counter for span events when event metrics are enabled.

## 2. Dimensions, Flush Interval, and Temporality

- **Default dimensions**: `service.name`, `span.name`, `span.kind`, `status.code` (or `otel.status_code` when the feature gate `spanmetrics.statusCodeConvention.useOtelPrefix` is enabled), and `collector.instance.id`.
- **Custom and excluded dimensions**: Operators can append span or resource attributes via `dimensions` (with optional defaults) and strip unwanted default labels via `exclude_dimensions`.
- **Dimension cache**: `dimensions_cache_size` bounds the LRU cache tracking distinct dimension combinations.
- **Flush and temporality**: `metrics_flush_interval` controls how frequently aggregated metrics are emitted downstream, while `aggregation_temporality` selects `AGGREGATION_TEMPORALITY_CUMULATIVE` or `AGGREGATION_TEMPORALITY_DELTA` depending on the downstream metrics backend.

## 3. Histograms, Exemplars, and Cardinality Protection

- **Histogram modes**:
  - `explicit`: uses explicit latency buckets (default buckets: `[2ms, 4ms, 6ms, 8ms, 10ms, 50ms, 100ms, 200ms, 400ms, 800ms, 1s, 1400ms, 2s, 5s, 10s, 15s]`).
  - `exponential`: uses OpenTelemetry exponential histograms with configurable `max_size` (default `160`), reducing manual bucket tuning across wide latency ranges.
  - `disable: true`: suppresses duration histograms when only call counts are required.
- **Exemplars**: Disabled by default (`exemplars.enabled: false`). When enabled, `max_per_data_point` (default `5`) caps trace-linked exemplars retained per metric data point, and exemplars are kept for a single flush interval.
- **Cardinality circuit breaker**: `aggregation_cardinality_limit` (disabled by default) caps the number of unique metric series accumulated per flush cycle, protecting Collector memory and downstream TSDBs from high-cardinality `span.name` or attribute explosions.

## 4. Spec-Gen Design Implications

1. **Pipeline boundary modeling**: Model `spanmetricsconnector` as a typed cross-signal edge (`traces -> metrics`) rather than a pure trace processor.
2. **Cardinality guardrails**: Any generated Collector pipeline config using `spanmetricsconnector` should explicitly document `dimensions_cache_size`, `exclude_dimensions`, and `aggregation_cardinality_limit` when untrusted or dynamic span attributes are present.
3. **Self-time precondition**: Never enable `self_time: true` unless an upstream trace-grouping stage guarantees complete parent-child span assembly within the same Collector instance.
