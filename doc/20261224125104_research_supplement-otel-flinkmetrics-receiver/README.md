# Research Supplement: OpenTelemetry Collector `flinkmetricsreceiver`

- **Track / Cells**: Track G (`G835-G837`)
- **Batch**: `21513-b632` (`offset-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/flinkmetricsreceiver

## Overview

The OpenTelemetry Collector Contrib `flinkmetricsreceiver` scrapes Apache Flink's REST API to collect metrics across JobManager, TaskManager, Job, Task, and Operator scopes. Its stability level is `alpha` for metrics, and the receiver type identifier was renamed from `flinkmetrics` to `flink_metrics` (the legacy name remains accepted with a deprecation warning). Upstream compatibility testing covers Apache Flink 1.20.5 and 2.3.0.

## Configuration Model

The Go `Config` struct composes three squashed sub-configurations:

- `scraperhelper.ControllerConfig`: controls polling cadence via `collection_interval` (default `10s`; valid units `ns`, `us`, `ms`, `s`, `m`, `h`) and startup delay via `initial_delay` (default `1s`).
- `confighttp.ClientConfig`: configures the target Flink REST endpoint (`endpoint`, default `http://localhost:8081`) and `tls` settings from `configtls` (certificate verification is enabled and insecure configurations are rejected by default).
- `metadata.MetricsBuilderConfig`: controls enablement and resource attribute overrides for generated metrics defined in `metadata.yaml`.

```yaml
receivers:
  flink_metrics:
    endpoint: http://localhost:8081
    collection_interval: 10s
```

## Security and Deployment Guidance

- Flink's REST API does not require authentication by default. For production clusters, Flink recommends binding the REST endpoint to the loopback interface and placing an authenticating sidecar REST proxy in front of it, or enabling TLS with verified certificates for external collector connectivity.
- `Config.Validate()` enforces configuration integrity before the scraper starts, rejecting missing or invalid client/controller parameters.
