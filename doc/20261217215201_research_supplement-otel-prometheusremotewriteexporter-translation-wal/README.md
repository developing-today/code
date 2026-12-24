# OpenTelemetry Collector: prometheusremotewriteexporter Translation, Queue, and WAL

- **Track / Cells**: Track G (`G418`-`G420`)
- **Batch**: `21513-b317` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/exporter/prometheusremotewriteexporter/README.md>
- **Companion Reference**: <https://pkg.go.dev/github.com/ydessouky/enms-OTel-collector/exporter/prometheusremotewriteexporter>

## 1. Role and Metric-Type Constraints

The OpenTelemetry Collector `prometheusremotewriteexporter` pushes OTLP metrics to Prometheus Remote Write (PRW) compatible endpoints (`endpoint` is required, TLS is enabled by default unless `tls.insecure: true`):

- **Cumulative-only requirement**: Non-cumulative monotonic sums, histograms, and summaries are dropped by this exporter; delta-temporality pipelines must convert to cumulative temporality upstream (for example, via `deltatocumulativeprocessor`) before exporting.
- **Protected HTTP headers**: Custom outbound headers may be configured via `http.headers` or `include_metadata_keys`, but protocol-required headers (`Content-Encoding`, `Content-Type`, `X-Prometheus-Remote-Write-Version`, and `User-Agent`) cannot be overridden; listing any of them in `include_metadata_keys` causes case-insensitive configuration validation failure.

## 2. Translation Strategy and Resource Label Mapping

Key configuration options governing OTLP-to-Prometheus conversion:

1. **`translation_strategy`** (supersedes deprecated `add_metric_suffixes`): Controls metric and attribute name normalization across four modes -- `UnderscoreEscapingWithSuffixes` (default), `UnderscoreEscapingWithoutSuffixes`, `NoUTF8EscapingWithSuffixes`, and `NoTranslation`.
2. **`external_labels`** and **`namespace`**: Attach static labels to every exported data point and prepend a metric-name prefix respectively.
3. **`resource_constant_labels`** (supersedes deprecated `resource_to_telemetry_conversion`): Accepts `included` and `excluded` wildcard patterns (such as `service*`, `k8s.pod.*`) to selectively promote resource attributes onto exported metrics. `excluded` overrides `included`; if `included` is empty and `excluded` is non-empty, all non-excluded resource attributes are promoted.
4. **`send_metadata`** (default: `false`): Emits Prometheus metric metadata in PRW 1.0 (ignored in PRW 2.0, which always includes metadata).

## 3. Queuing, WAL Persistence, and Out-of-Order Trade-Offs

- **`remote_write_queue`** (replaces standard `sending_queue`): Configurable via `enabled` (default `true`), `queue_size` (default `10000` OTLP metric batches), and `num_consumers` (default `5`, or `1` under `EnableMultipleWorkersFeatureGate`).
- **`wal` (Write-Ahead Log)**: Optional on-disk durability configured with `directory`, `buffer_size` (default `300` elements read before truncating), and `truncate_frequency` (default `1m`). Because the WAL serializes raw protobuf write requests rather than originating `client.Info` context, enabling `wal` causes `include_metadata_keys` to have no effect.
- **Receiver out-of-order window**: When queuing or WAL replay delays batches, downstream Prometheus servers should configure `tsdb.out_of_order_time_window` wide enough to absorb worst-case sender queue buildup.

## 4. Relevance to Spec-Gen and Collector Config Audits

Configuration validators for OTel Collector pipelines using `prometheusremotewriteexporter` should verify:

- Rejection of reserved PRW headers in `http.headers` and `include_metadata_keys` (case-insensitive).
- Mutual awareness between `wal` enablement and `include_metadata_keys` (warn that per-request client metadata is dropped when WAL is active).
- Precedence of `translation_strategy` over `add_metric_suffixes` and `resource_constant_labels` over `resource_to_telemetry_conversion`.
