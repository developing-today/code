# Track G Supplement (G97-G99): OpenTelemetry Logs Data Model & Trace-Log Correlation

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry & Metrics) -- `G97`, `G98`, `G99`
- **Created**: 2026-12-12T19:31:00Z

## 1. Scope & Motivation

Unlike traces and metrics, application logs originate across heterogeneous
legacy libraries, stdout streams, and OS daemons. The OpenTelemetry Logs Data
Model defines a canonical structured `LogRecord` schema so existing logging
frameworks can bridge into OTLP pipelines with first-class `Resource`
attribution and exact trace-context correlation (`TraceId`, `SpanId`,
`TraceFlags`).

## 2. Canonical `LogRecord` Fields (`G97`)

| Field                                 | Type / Format                            | Semantic Role                                                                                                          |
| ------------------------------------- | ---------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| **`Timestamp`**                       | Unix nanoseconds                         | Time when the event actually occurred at the source (may be absent if unparsed)                                        |
| **`ObservedTimestamp`**               | Unix nanoseconds                         | Time when the log record was observed by the collection system (used as fallback ordering when `Timestamp` is missing) |
| **`TraceId` / `SpanId`**              | 16-byte / 8-byte identifiers             | Links the log record directly to the active distributed trace and specific span                                        |
| **`TraceFlags`**                      | 1-byte W3C bitmask (`0x01` = sampled)    | Indicates whether the correlated trace was sampled                                                                     |
| **`SeverityNumber` / `SeverityText`** | Canonical numeric enum + original string | Normalizes disparate log levels (`INFO`, `WARN`, `ERROR`, `DEBUG`) for cross-service filtering                         |
| **`Body` / `Attributes`**             | Structured `AnyValue` + key-value map    | Carries the message payload plus indexed foreign keys (e.g., `order.id`, `request.id`)                                 |

- **Resource & Scope Envelope**: Every batch of log records shares a
  `Resource` (service name, host, container, deployment environment) and
  `InstrumentationScope` (emitting logger/library identity), eliminating
  repeated per-line metadata parsing downstream.

## 3. Trace-Log Correlation & Ingestion Patterns (`G98`)

- **In-Process Log Appender / Bridge**: Wiring an OpenTelemetry Logs Bridge
  into an existing logger (`tracing`, `slog`, Log4j, Zap) automatically injects
  the active `SpanContext` (`TraceId`, `SpanId`, `TraceFlags`) into every
  emitted `LogRecord` without changing application log call sites.
- **Handling Unsampled Traces**: Even when `TraceFlags` marks a trace unsampled
  (not exported to the trace backend), retaining `TraceId` on error logs lets
  engineers group all log lines emitted by a single failing request across
  microservices.

## 4. Operational Best Practices (`G99`)

- **Always Populate `ObservedTimestamp`**: When tailing files or container
  stdout where application timestamps may be missing or skewed, record
  `ObservedTimestamp` at ingestion time to preserve deterministic ordering.
- **Keep High-Cardinality Keys in `Attributes`, Not `Resource`**: Place
  per-request identifiers in `Attributes` while keeping `Resource` attributes
  bounded to service/deployment identity so Collector batching remains
  efficient.

## 5. Primary References

- OpenTelemetry Specification -- Logs Data Model:
  https://opentelemetry.io/docs/specs/otel/logs/data-model/
- OpenTelemetry Specification -- Architecture Overview (`SpanContext`, Signals):
  https://opentelemetry.io/docs/specs/otel/overview/
  | Field | Type / Format | Semantic Role |
  | --- | --- | --- |
  | **`Timestamp`** | Unix nanoseconds | Time when the event actually occurred at the source (may be absent if unparsed) |
  | **`ObservedTimestamp`** | Unix nanoseconds | Time when the log record was observed by the collection system (used as fallback ordering when `Timestamp` is missing) |
  | **`TraceId` / `SpanId`** | 16-byte / 8-byte identifiers | Links the log record directly to the active distributed trace and specific span |
  | **`TraceFlags`** | 1-byte W3C bitmask (`0x01` = sampled) | Indicates whether the correlated trace was sampled |
  | **`SeverityNumber` / `SeverityText`** | Canonical numeric enum + original string | Normalizes disparate log levels (`INFO`, `WARN`, `ERROR`, `DEBUG`) for cross-service filtering |
  | **`Body` / `Attributes`** | Structured `AnyValue` + key-value map | Carries the message payload plus indexed foreign keys (e.g., `order.id`, `request.id`) |
