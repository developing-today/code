# Research Supplement: OpenTelemetry Collector `zipkinreceiver`

- **Batch**: `21513-b368` (`code-producer-seat`)
- **Track / Cells**: Track G (`G487`-`G489`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _Zipkin Receiver (`zipkinreceiver`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/zipkinreceiver/README.md

## 1. Ingestion Endpoint, Wire Formats, and HTTP Configuration (G487)

`zipkinreceiver` ingests distributed traces from Zipkin-instrumented clients and proxies into OpenTelemetry Collector trace pipelines (`ptrace.Traces`):

- **Default Listener**: Binds `endpoint` at `localhost:9411` (inheriting Collector `confighttp.ServerConfig` for TLS, CORS, authentication extensions, and max request body limits).
- **Supported Zipkin Payload Formats**:
  - Zipkin v2 JSON (`/api/v2/spans`, `Content-Type: application/json`)
  - Zipkin v2 Protobuf (`/api/v2/spans`, `Content-Type: application/x-protobuf`)
  - Zipkin v1 JSON and Thrift (`/api/v1/spans`) for legacy instrumentation compatibility.
- **Span Translation**: Maps Zipkin `traceId` (64-bit left-padded to 128-bit or native 128-bit), `id`, `parentId`, `timestamp`/`duration` (microseconds to nanoseconds), `kind` (`CLIENT`, `SERVER`, `PRODUCER`, `CONSUMER`), `localEndpoint.serviceName` (to `service.name` resource attribute), `remoteEndpoint`, `annotations` (to span events), and `tags` (to span attributes).

## 2. Tag Parsing and Semantic Normalization (G488)

- **`parse_string_tags` Option**: Because Zipkin v2 tags are strictly string-to-string maps, enabling `parse_string_tags` attempts to convert string tag values into native OpenTelemetry primitive types (`bool`, `int64`, `float64`) instead of preserving every value as a string.
- **Error Status & Dropped Fields**: Maps Zipkin `error` tags to OTel span status `STATUS_CODE_ERROR` and converts missing/zero timestamps gracefully without failing the entire batch.
- **HTTP Response Semantics**: Returns `202 Accepted` on valid span batches and `400 Bad Request` on malformed JSON/Protobuf/Thrift payloads.

## 3. Spec-Gen Invariants and Test Targets (G489)

- **Zipkin Receiver Translation Test Targets**:
  1. Verify 64-bit Zipkin `traceId` values are deterministically left-padded with zeros to 128-bit OTel `TraceID` values, while 128-bit trace IDs pass through bit-for-bit.
  2. Verify `localEndpoint.serviceName` groups spans into distinct OTel `ResourceSpans` with `service.name` set accurately.
  3. Verify `parse_string_tags: true` converts `"true"`/`"42"`/`"3.14"` to bool/int/float attributes while `parse_string_tags: false` preserves all tag values as strings.
  4. Verify invalid JSON/Protobuf payloads return HTTP `400` without crashing or poisoning subsequent valid requests on the same listener.
- **Primary Source**: OpenTelemetry Collector Contrib, _Zipkin Receiver (`zipkinreceiver`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/zipkinreceiver/README.md
