# OpenTelemetry Collector: OTLP Receiver (`otlpreceiver`)

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b215` / Track G (`G283`-`G285`)
- **Primary References**:
  - OpenTelemetry Collector: `receiver/otlpreceiver/README.md` (`https://github.com/open-telemetry/opentelemetry-collector/blob/main/receiver/otlpreceiver/README.md`).
  - OpenTelemetry Collector: `receiver/otlpreceiver/config.go` (`https://github.com/open-telemetry/opentelemetry-collector/blob/main/receiver/otlpreceiver/config.go`).

## 1. Protocol Configuration (`protocols.grpc` and `protocols.http`)

The core `otlpreceiver` (`otlp`) ingests traces, metrics, and logs in OpenTelemetry Protocol (OTLP) format over gRPC and/or HTTP (supporting both Protobuf and JSON encodings). In `config.go`, `Config.Protocols` exposes two optional protocol blocks (`configoptional.Optional`):

1. **`protocols.grpc` (`configgrpc.ServerConfig`)**:
   - Default `endpoint`: `localhost:4317` (loopback-only by default for safety; containerized deployments bind `0.0.0.0:4317` explicitly).
2. **`protocols.http` (`HTTPConfig` embedding `confighttp.ServerConfig`)**:
   - Default `endpoint`: `localhost:4318`.
   - Configurable signal URL paths (validated via `SanitizedURLPath` using `url.Parse`):
     - `traces_url_path` (default `"/v1/traces"`)
     - `metrics_url_path` (default `"/v1/metrics"`)
     - `logs_url_path` (default `"/v1/logs"`)

## 2. HTTP Server Security, Timeouts, and CORS

Because `HTTPConfig` embeds `confighttp.ServerConfig` (and `grpc` uses `configgrpc.ServerConfig`), `otlpreceiver` inherits standard collector transport controls:

- **CORS (`cors`)**: Required when browser-based OpenTelemetry Web SDKs export OTLP/HTTP JSON directly to the collector.
- **TLS & Request Limits**: Supports TLS server configuration (`tls`), `max_request_body_size`, `read_timeout`, and `read_header_timeout` to bound resource consumption under untrusted or bursty traffic.

## 3. Spec-Gen and Verification Implications

- Collector ingestion specs should verify that at least one protocol (`grpc` or `http`) is explicitly enabled under `protocols`, validate custom `*_url_path` overrides against `SanitizedURLPath` rules, and distinguish loopback defaults (`localhost:4317`/`4318`) from explicit network binds in containerized topologies.
