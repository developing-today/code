# Research Supplement: OpenTelemetry Collector Contrib -- `cloudfoundryreceiver`

- **Batch / Seat**: `21513-b452` (`code-producer-seat`)
- **Cells**: `G598-G600` (Track G -- OpenTelemetry Collector Receivers)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [cloudfoundryreceiver package documentation](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/cloudfoundryreceiver)

## 1. Architecture & Stream Ingestion

`cloudfoundryreceiver` connects over HTTP to the Cloud Foundry Reverse Log Proxy (RLP) Gateway (typically `https://log-stream.<cf-system-domain>`) using the `go-loggregator` client to ingest JSON-protobuf-encoded Loggregator v2 `Envelope` messages.

- **Authentication**: Authenticates against the UAA endpoint (`uaa.endpoint`, typically `https://uaa.<cf-system-domain>`) using a UAA client granted `client_credentials` and `refresh_token` grant types plus the `logs.admin` authority.
- **Sharding & Load Balancing**: `rlp_gateway.shard_id` (default `opentelemetry`) is used as a prefix to form signal-specific shard IDs (`<shard_id>_logs`, `<shard_id>_metrics`). Receivers sharing a shard ID load-balance envelopes across instances, while distinct shard IDs receive full copies.

## 2. Telemetry Mapping & Feature Gates

1. **Metrics (`otelcol/cloudfoundry`)**:
   - Metric names are prefixed with `<origin>.` and emitted as either `Gauge` or `Sum`.
   - Common attributes include `origin`, `source_id`, and (for BOSH-deployed Cloud Foundry / Tanzu Application Service) `deployment`, `index`, `ip`, and `job`. Application metrics from `rep` additionally attach `instance_id`, `process_id`, `process_instance_id`, and `process_type`.
   - The `cloudfoundry.resourceAttributes.allow` feature gate (default `false`) shifts `org.cloudfoundry.*` envelope tags from datapoint attributes to resource attributes.
2. **Logs**:
   - Loggregator `OUT` envelopes map to OpenTelemetry severity text `info` (severity number `9`), and `ERR` envelopes map to `error` (severity number `17`). Unknown log types are discarded with an internal collector error log.

## 3. Engineering Takeaways for `developing-today/code`

- Partition streaming consumers with **signal-scoped shard prefixes** (`_logs`, `_metrics`) so horizontal scaling splits load per signal without cross-signal interference.
- Gate schema-affecting attribute migrations (datapoint-level to resource-level attributes) behind explicit opt-in feature gates with safe defaults.
