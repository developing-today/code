# OpenTelemetry Collector: OTLP/HTTP Exporter (`otlp_http` / `otlphttp`)

- **Track / Cells**: Track G (`G406`, `G407`, `G408`)
- **Batch**: `21513-b308`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - https://github.com/open-telemetry/opentelemetry-collector/blob/main/exporter/otlphttpexporter/README.md
  - https://pkg.go.dev/github.com/rmn-mann/opentelemetry-collector/exporter/otlphttpexporter

## Component Identity and Stability

- **Component Name**: `otlp_http` (the legacy alias `otlphttp` is deprecated and slated for removal in a future Collector release).
- **Signal Stability**: `stable` for traces, metrics, and logs; `alpha` / `development` for profiles.
- **Distributions**: Included in `core`, `contrib`, `k8s`, and `otlp` Collector distributions.

## Endpoint Resolution

- **`endpoint` (required if per-signal endpoints are omitted)**: Base OTLP/HTTP URL (e.g., `https://example.com:4318`). The exporter automatically appends standard OTLP signal paths:
  - Traces: `<endpoint>/v1/traces`
  - Metrics: `<endpoint>/v1/metrics`
  - Logs: `<endpoint>/v1/logs`
  - Profiles: `<endpoint>/v1development/profiles`
- **Per-signal overrides**: `traces_endpoint`, `metrics_endpoint`, `logs_endpoint`, and `profiles_endpoint` override `endpoint` completely for their respective signals (the exporter uses the verbatim URL without appending a default path).

## Wire Encoding, Buffers, and Compression

- **`encoding`**: `proto` (default, binary protobuf) or `json` (OTLP JSON serialization).
- **`compression`**: Supports HTTP body compression (e.g., `gzip`, `zstd`, `snappy`, `zlib`, `deflate`, `lz4`, or `none` to disable).
- **HTTP Client Tuning**:
  - `timeout`: Default `30s` per HTTP request.
  - `read_buffer_size`: Default `0` (uses Go `net/http` default).
  - `write_buffer_size`: Default `512 * 1024` bytes (512 KiB).
- **Authentication Headers**: Inject API tokens via environment expansion (e.g., `headers: { authorization: "Bearer ${env:OTEL_API_TOKEN}" }`) rather than hardcoding tokens in YAML.

## Reliability and Backpressure

- **`retry_on_failure`**: Exponential backoff on transient network errors, timeouts, and retryable `5xx` responses (`initial_interval`, `max_interval`, `max_elapsed_time`).
- **`sending_queue`**: Bounded in-memory or persistent queue buffering batches ahead of HTTP workers; pair with `memory_limiter` processor and monitor `otelcol_exporter_sent_spans`, `otelcol_exporter_send_failed_spans`, and `otelcol_exporter_queue_size`.
