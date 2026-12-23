# Research Supplement: OpenTelemetry Collector `prometheusremotewriteexporter`

- **Batch**: `21513-b220` (`offset-producer-seat`)
- **Track / Tasks**: Track G (`G289`, `G290`, `G291`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - OpenTelemetry Collector Contrib, `exporter/prometheusremotewriteexporter/README.md`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/exporter/prometheusremotewriteexporter/README.md
  - Uptrace OpenTelemetry Collector Prometheus Integration Reference: https://uptrace.dev/opentelemetry/collector/prometheus

## 1. OTLP-to-Prometheus Mapping and `target_info` (G289)

The `prometheusremotewriteexporter` pushes OTLP metrics to Prometheus-compatible Remote Write backends (Prometheus, Cortex, Mimir, Thanos). By default it preserves low series cardinality by separating OpenTelemetry resource attributes from per-series metric labels:

- **`target_info.enabled` (default `true`)**: Generates a `target_info` metric per resource metric (per OpenTelemetry specification #2381) so PromQL queries can join resource attributes without multiplying time-series cardinality.
- **Core identity mapping**: `service.name` and `service.instance.id` populate the Prometheus `job` and `instance` labels.
- **Suffixes and metadata**: `add_metric_suffixes` (default `true`) appends unit and type suffixes such as `_total` and `_bucket`; `send_metadata` (default `false`) toggles sending Prometheus metric metadata; `external_labels` attaches static labels to every exported series.

## 2. `resource_to_telemetry_conversion` and `resource_constant_labels` (G290)

When downstream queries cannot perform `target_info` joins, resource attributes can be promoted directly onto metric labels:

| Option                                                        | Default | Behavior                                                                                                                                                                                                              |
| :------------------------------------------------------------ | :------ | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `resource_to_telemetry_conversion.enabled`                    | `false` | Copies all resource attributes onto metric labels (deprecated in favor of `resource_constant_labels` with `included: ["*"]`).                                                                                         |
| `resource_to_telemetry_conversion.exclude_service_attributes` | `false` | Excludes `service.name`, `service.instance.id`, and `service.namespace` from duplicated label promotion since they already map to `job`/`instance` (deprecated in favor of `excluded` in `resource_constant_labels`). |

## 3. Queuing, WAL Durability, and Out-of-Order Ingestion (G291)

- **Queue & WAL**: `remote_write_queue` buffers outbound write requests in memory; queued data is lost on Collector restart unless a Write-Ahead Log (`wal`) is configured. When `remote_write_queue.enabled` is `false`, retries block the caller for up to `retry_on_failure.max_elapsed_time`, so callers should lower that timeout or disable `retry_on_failure` accordingly.
- **Out-of-order samples**: Concurrent consumers exporting via `remote_write_queue` can deliver samples out of timestamp order. Standard Prometheus rejects unordered samples unless out-of-order ingestion is explicitly enabled (for example, `tsdb.out_of_order_time_window: 10m`).
- **Temporality**: Prometheus Remote Write expects cumulative counters and histograms; SDKs or upstream Collector processors (`deltatocumulativeprocessor`) should normalize delta temporality before export.

## 4. Implementation Checklist for Spec-Gen Tooling

- Keep `target_info.enabled: true` and `resource_to_telemetry_conversion.enabled: false` by default to prevent cardinality explosions.
- Enable `tsdb.out_of_order_time_window` on Prometheus targets whenever `remote_write_queue` uses multiple consumers.
- Ensure cumulative temporality upstream of `prometheusremotewriteexporter` and configure a WAL when restart durability is required.
