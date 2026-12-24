# Research Supplement: OpenTelemetry Collector -- `opencensusreceiver`

- **Primary source**: OpenTelemetry Collector Contrib `receiver/opencensusreceiver` documentation and configuration schema.
- **Canonical URL**: `https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/opencensusreceiver`
- **Track / Batch**: Track G (`G676-G678`) / `21513-b510`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Role in OpenTelemetry Pipelines

The `opencensusreceiver` ingests distributed traces and metrics encoded in the legacy **OpenCensus** wire protocol (gRPC and HTTP/JSON) and translates them into the OpenTelemetry Collector's internal `pdata` representation (`ptrace.Traces` and `pmetric.Metrics`). It serves primarily as a **migration bridge** allowing services still instrumented with OpenCensus SDKs or OpenCensus Agents to emit telemetry into a unified OpenTelemetry Collector pipeline without immediate code rewrites.

## 2. Supported Protocols, Endpoints, and Configuration

By default, `opencensusreceiver` listens on a single multiplexed TCP endpoint (`localhost:55678`) using `cmux` to serve both gRPC (`opencensus.proto.agent.trace.v1.TraceService`, `MetricService`) and HTTP/JSON (`POST /v1/trace`, `POST /v1/metrics`) over the same port.

Key configuration fields:

```yaml
receivers:
  opencensus:
    endpoint: 0.0.0.0:55678
    transport: tcp
    cors_allowed_origins:
      - "https://*.example.com"
    max_recv_msg_size_mib: 4
    keepalive:
      server_parameters:
        max_connection_age: 60s
        max_connection_age_grace: 30s
    tls:
      cert_file: /etc/otel/tls.crt
      key_file: /etc/otel/tls.key
```

- **`endpoint` / `transport`**: Defaults to `localhost:55678` over `tcp`; supports Unix domain sockets where needed.
- **`cors_allowed_origins`**: Controls Cross-Origin Resource Sharing headers for browser-based HTTP/JSON trace ingestion.
- **`keepalive`**: Standard Collector gRPC server keepalive parameters, critical behind L4 load balancers so long-lived OpenCensus gRPC streams rebalance across Collector replicas.
- **`tls`**: Configures TLS/mTLS termination on the listener; when enabled, both gRPC and HTTP/JSON traffic are served over TLS.

## 3. Data Model Translation Details

- **Traces**: OpenCensus `Node` metadata (process PID, library language, host, service name) maps to OTel `Resource` attributes (`service.name`, `host.name`, `telemetry.sdk.*`, `process.pid`). OpenCensus `Span` annotations map to OTel span events; status codes map from canonical gRPC status codes to OTel `StatusCode` (`Ok`, `Error`, `Unset`).
- **Metrics**: OpenCensus `MetricDescriptor` types (`GAUGE_INT64`, `GAUGE_DOUBLE`, `CUMULATIVE_INT64`, `CUMULATIVE_DOUBLE`, `CUMULATIVE_DISTRIBUTION`, `SUMMARY`) translate to OTel `Gauge`, `Sum` (monotonic cumulative), `Histogram`, and `Summary` data points.

## 4. Operational Caveats and Sunset Path

- **OpenCensus EOL**: The OpenCensus project was formally sunset in favor of OpenTelemetry. `opencensusreceiver` is maintained as a transitional compatibility bridge rather than a target protocol for new services.
- **No logs signal**: OpenCensus never standardized a logs signal; pipelines requiring traces + metrics + logs should migrate producers to native OTLP (`otlpreceiver` on ports `4317`/`4318`).
- **Load-balancer stickiness**: Because OpenCensus exporters use persistent bidirectional gRPC streams, failing to configure `keepalive.server_parameters.max_connection_age` causes uneven fan-in across newly scaled Collector pods.
