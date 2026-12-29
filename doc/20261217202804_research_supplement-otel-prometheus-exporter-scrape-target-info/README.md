# OpenTelemetry Collector: Prometheus Exporter Scrape Format and target_info Mapping

- **Track / Cells**: Track G (`G415`-`G417`)
- **Batch**: `21513-b314` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/exporter/prometheusexporter/README.md>
- **Companion Source**: <https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/exporter/prometheusexporter>

## 1. Role and Pull-Based Exposition Model

The OpenTelemetry Collector `prometheusexporter` exposes collected OTel metrics over an HTTP endpoint (configured via `endpoint`, such as `0.0.0.0:9090`) in Prometheus text exposition format (or OpenMetrics format when enabled) so Prometheus servers can scrape the Collector:

- **In-memory accumulation**: Because OTel pipelines push metrics while Prometheus scrapes asynchronously, the exporter accumulates the latest metric data points in memory and serves snapshots on HTTP scrape requests.
- **Name normalization**: OpenTelemetry metric names and attribute keys are normalized to Prometheus naming conventions (replacing unsupported punctuation with underscores and optionally appending unit/type suffixes).

## 2. Configuration Surface and Defaults

Key configuration parameters documented in `opentelemetry-collector-contrib/exporter/prometheusexporter`:

1. **`endpoint`**: Required HTTP listen address (host:port) exposing the `/metrics` scrape endpoint.
2. **`metric_expiration`** (default: `5m`): Duration that metrics and metric family metadata remain exposed in memory without receiving new updates before expiring and being evicted.
3. **`namespace`**: Optional string prefix prepended to all exported metric names.
4. **`const_labels`** (no default): Key/value map of static labels appended to every exported metric except `target_info`.
5. **`send_timestamps`**: Controls whether original OTel data-point timestamps are emitted in the scrape output (rather than letting Prometheus assign the scrape timestamp).
6. **`enable_open_metrics`**: When `true`, exports metrics using the OpenMetrics exposition format. Exemplars are only exported when OpenMetrics format is enabled, and only for histogram and monotonic sum (counter) metrics.
7. **`add_metric_suffixes`**: Controls whether Prometheus unit and type suffixes (such as `_total`, `_seconds`) are appended to translated metric names.

## 3. Resource Attribute Mapping (`target_info` vs. Promotion)

OpenTelemetry separates **Resource** attributes (identifying the emitting service/host) from per-point **Metric** attributes:

- **Default `target_info` emission**: By default, resource attributes are exported as labels on a dedicated `target_info` gauge metric (value `1`), keyed alongside identifying `job` and `instance` labels so PromQL queries can join resource metadata via `on (job, instance) group_left(...)`.
- **Direct label promotion**: Setting `resource_to_telemetry_conversion: enabled: true` copies resource attributes directly onto every exported metric data point as Prometheus labels, avoiding PromQL joins at the cost of higher label cardinality per series.

## 4. Relevance to Spec-Gen and Telemetry Pipelines

Specifying `prometheusexporter` behavior highlights key invariants for Collector configuration validation and metric-pipeline tests:

- Scrape intervals should be strictly shorter than `metric_expiration` (default `5m`) to avoid missed series or staleness gaps.
- Enabling exemplars requires `enable_open_metrics: true` and applies exclusively to histograms and monotonic sums.
- Choosing between `target_info` joins and `resource_to_telemetry_conversion` directly governs cardinality bounds and whether `const_labels` applies (`const_labels` excludes `target_info`).
