# OpenTelemetry Collector `otlpexporter` (gRPC): TLS Defaults, Compression, Queuing, and Retries

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track G (`G403`-`G405`)
- **Primary Source**:
  - OpenTelemetry Collector, _OTLP gRPC Exporter (`otlpexporter`)_: https://github.com/open-telemetry/opentelemetry-collector/blob/main/exporter/otlpexporter/README.md

## 1. Stability & Core Transport Semantics

`otlpexporter` is the core OpenTelemetry Collector exporter for transmitting telemetry over **gRPC using OTLP** (default port `4317`):

- **Signal stability**: **Stable** for `traces`, `metrics`, and `logs`; **Alpha** for `profiles`.
- **`endpoint`** (required, no default): Target `host:port` for the OTLP gRPC receiver. If an `https://` scheme is specified, client transport security is enabled and overrides `tls.insecure: true`.
- **TLS by default**: Unlike legacy plain-text exporters, `otlpexporter` requires TLS by default (`tls.cert_file`, `tls.key_file`, `tls.ca_file` for TLS/mTLS). Explicit `tls: { insecure: true }` is required for unencrypted intra-cluster or local testing links.

## 2. Compression, Timeout, Queuing, and Retry Controls

- **`compression`** (default `gzip`): `gzip` compression is enabled by default to reduce network bandwidth for verbose OTLP payloads. Set `compression: none` explicitly when exporting over localhost/loopback where CPU overhead outweighs bandwidth savings.
- **`timeout`** (default `5s`): Maximum duration to wait for a single export attempt to complete before timing out and triggering retry logic.
- **`sending_queue`**: Leverages the Collector's standard `exporterhelper` bounded queue (supporting optional persistent storage extensions such as `file_storage`) to absorb downstream stalls and decouple upstream receivers from backend latency.
- **`retry_on_failure`**: Exponential backoff retry policy for transient gRPC status errors (e.g., `Unavailable`, `DeadlineExceeded`, `ResourceExhausted`), preventing immediate telemetry loss during collector upgrades or backend restarts.

## 3. Profiles Development Version Metadata

For the alpha `profiles` signal, `otlpexporter` always sends exactly one `otlp-profiles-development-version` gRPC metadata value populated from its compiled-in `pprofileotlp.DevelopmentVersion` schema identifier. Any user-configured value for that metadata key is overridden, and the exporter neither forwards incoming version metadata nor negotiates a different version.

## 4. Verification Checklist for Collector Pipeline Reviews

- Confirm `tls.insecure: true` is restricted to trusted loopback or mesh-encrypted links and never used over untrusted networks.
- Size `sending_queue` capacity and `timeout` against peak span/log burst rates and memory-limiter budgets to avoid OOM kills during backend outages.
- Evaluate `compression: gzip` vs. `none` based on CPU vs. egress cost for high-volume intra-VPC hops.
  - OpenTelemetry Collector, _OTLP gRPC Exporter (`otlpexporter`)_: https://github.com/open-telemetry/opentelemetry-collector/blob/main/exporter/otlpexporter/README.md
