# Research Supplement: OpenTelemetry Collector Contrib `sapmreceiver`

- **Batch / Cell**: `21513-b506` / Track G (`G670-G672`)
- **Primary Reference**: OpenTelemetry Collector Contrib -- `sapmreceiver` (`https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/sapmreceiver`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Role and Wire Protocol

`sapmreceiver` ingests distributed traces encoded in the **Splunk APM (SAPM)** protocol over HTTP and translates them into OpenTelemetry Collector internal `ptrace.Traces` (`pdata`) for downstream processing and export.

- **Default endpoint**: `localhost:7276` on path `/v2/trace` (configurable via standard `confighttp.ServerConfig`).
- **Payload format**: `application/x-protobuf` containing a SAPM `PostSpansRequest` message wrapping one or more Jaeger-model `Batch` messages (process metadata + span lists).
- **Compression**: Supports `Content-Encoding: gzip` for bandwidth-efficient collector-to-collector or agent-to-gateway trace forwarding.

## 2. Translation to OTLP `ptrace`

- Each Jaeger-model `Batch.Process` maps to an OTLP `Resource` (`service.name` plus process tags as resource attributes).
- Spans preserve 128-bit `TraceID`, 64-bit `SpanID`, `ParentSpanID`, start/end timestamps, span references (`CHILD_OF`, `FOLLOWS_FROM` -> OTLP `SpanLinks`), tags (attributes), and logs (span events).
- Span status codes and error tags (`error=true`, `otel.status_code`) are normalized into OTLP `pcommon` / `ptrace.Status`.

## 3. Token Passthrough and Configuration

- **`access_token_passthrough`** (boolean, default `false`): Captures the `X-SF-Token` HTTP header from incoming SAPM requests and stores it as the resource attribute `com.splunk.signalfx.access_token`, enabling multi-tenant gateway collectors to forward per-tenant tokens to `sapmexporter` or `otlphttpexporter`.
- **HTTP server hardening**: Supports `tls`, `max_request_body_size`, and `include_metadata` via `confighttp.ServerConfig`.

## 4. Lifecycle and Migration Guidance

- SAPM was originally created as a high-throughput collector-to-collector bridge before OTLP reached general availability.
- Upstream OpenTelemetry Collector Contrib deprecated SAPM in favor of native **OTLP (`otlpreceiver` / `otlpexporter`)**; new deployments should use OTLP directly, keeping `sapmreceiver` only for legacy Splunk/SignalFx collector fleets during phased migration.
