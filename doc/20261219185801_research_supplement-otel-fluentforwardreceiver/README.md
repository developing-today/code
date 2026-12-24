# Research Supplement: OpenTelemetry Collector Contrib `fluentforwardreceiver` (G538-G540)

- **Batch**: `21513-b407` (`offset-producer-seat`)
- **Track**: Track G (`G538-G540`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `ca5c4c043eddb3e0bc8ce1591fc29586c9536c2a`
- **Primary Source**:
  - OpenTelemetry Collector Contrib `fluentforwardreceiver` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/fluentforwardreceiver/README.md

## 1. Component Overview and Naming

The **Fluent Forward Receiver** (`receiver/fluentforwardreceiver`, stability **beta** for **logs**) runs a TCP (or Unix domain socket via `unix://<path>`) server accepting events via the **Fluent Forward** protocol and converting them into OpenTelemetry log records (`plog.LogRecord` / `LogRecordSlice`). Its component type was renamed from `fluentforward` to **`fluent_forward`** to follow snake_case naming (with `fluentforward` retained as a deprecated alias logging a startup warning).

## 2. Protocol Support, Connection Limits, and Data Conversion

1. **Transport & Protocol Scope**:
   - Does **not** support TLS or the handshake portion of the Fluent Forward protocol.
   - Supports chunk acknowledgments (`chunk` option) per the Fluent Forward specification.
   - When listening on TCP, starts a companion UDP server on the same port to echo heartbeats per the spec.
2. **Connection Admission Controls**:
   - `endpoint` (e.g., `0.0.0.0:8006`).
   - `max_connections` (default `100`, `0` = unlimited): caps simultaneously open connections; excess connections wait in the accept backlog unless `refuse_over_limit` is enabled.
   - `refuse_over_limit` (default `false`): immediately closes connections over `max_connections` on accept so long-lived load-balanced clients reconnect to another instance. Requires `max_connections > 0`, and clients should enable `require_ack_response` (Fluentd `out_forward` / Fluent Bit) to avoid silently losing chunks written before refusal.
3. **Fluentd-to-OTLP Log Conversion**:
   - Fluent tag is mapped to attribute `fluent.tag`, and event timestamp becomes the log record timestamp.
   - The `message` or `log` field maps to the log record body (if both are present, the last one in the stream wins).
   - Remaining fields map to typed attributes (`bool`, `string`, `int64`, `uint64` stored as `int64` or `string` when exceeding max `int64`, `[]byte` as string, `float32`/`float64` as double, `map[string]any` as nested map, `[]any` as array, `nil` as empty attribute).

## 3. Relevance to `developing-today/code`

- **Log Ingestion & Backpressure Design**: `fluent_forward`'s `max_connections` + `refuse_over_limit` + mandatory client `require_ack_response` trade-off illustrates a key distributed ingestion rule: failing fast for load-balancer shedding is only lossless when paired with explicit chunk acknowledgments.
- **Trust-Boundary Hardening**: Because `fluent_forward` decodes MessagePack frames without built-in TLS or handshake authentication, deployments should bind it to loopback, Unix domain sockets, or an isolated internal network perimeter.
