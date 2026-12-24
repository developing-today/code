# OpenTelemetry Collector `fluentforwardreceiver` (Fluent Forward Receiver)

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track G (`G814-G816`)
- Batch: `21513-b617` (`code-producer-seat`)

## Overview

The `fluentforwardreceiver` component in `opentelemetry-collector-contrib` accepts log events over the Fluent Forward protocol (used by Fluentd and Fluent Bit) and converts them into OpenTelemetry logs. Its stability status is **Beta** for logs. The component type has been renamed from `fluentforward` to `fluent_forward` to match `snake_case` conventions (with `fluentforward` retained as a deprecated alias that logs a startup warning).

## Transport, Backpressure & Protocol Boundaries

1. **Transport Modes**:
   - Listens on a TCP address (for example, `endpoint: 0.0.0.0:8006`) or a Unix domain socket (`unix://<path to socket>`).
   - When configured on TCP, the receiver automatically starts a UDP listener on the same port to answer Fluent Forward heartbeat echo probes.
   - **Security Limitation**: The receiver does **not** support TLS or the authentication handshake portion of the Fluent Forward protocol; wrap cross-host traffic in an encrypted tunnel or service mesh.
2. **Connection Limits & Backpressure**:
   - `max_connections` (default: `100`, `0` disables the cap): Bounds simultaneously accepted connections via `netutil.LimitListener`. Because each connection acknowledges chunks serially (blocking on downstream pipeline response with a `30s` `defaultACKWaitTimeout` before reading the next event), capping connections bounds in-flight chunk acknowledgments and memory usage.
   - `refuse_over_limit` (default: `false`): When `true` (requiring `max_connections > 0`), closes connections over the limit on accept instead of queueing them in the backlog -- useful for long-lived clients behind a load balancer so they reconnect to another collector instance. Clients MUST enable acknowledgments (`require_ack_response true` in Fluentd `out_forward` or `Require_ack_response On` in Fluent Bit), otherwise chunks written prior to connection refusal are silently lost.

## Fluentd-to-OTLP Log Conversion

- Each Fluentd event becomes an OpenTelemetry log record inside a `LogRecordSlice`, preserving the Fluentd event timestamp and storing the Fluentd tag under the `fluent.tag` attribute.
- The `message` or `log` field becomes the log record body (if both appear, whichever appears last in the message stream wins).
- Remaining fields map to typed OTLP attributes: `bool` -> boolean, `string`/`[]byte` -> string, `int64` -> int64, `uint64` -> int64 (falling back to string if exceeding max `int64`), `float32`/`float64` -> double, `map[string]any` -> nested map, `[]any` -> array, and `nil` -> empty attribute.

## Primary Sources

- OpenTelemetry Collector Contrib -- `receiver/fluentforwardreceiver/README.md`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/fluentforwardreceiver/README.md
- OpenTelemetry Collector Contrib -- `receiver/fluentforwardreceiver/receiver.go`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/fluentforwardreceiver/receiver.go
