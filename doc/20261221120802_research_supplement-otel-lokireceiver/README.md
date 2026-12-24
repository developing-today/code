# Research Supplement: OpenTelemetry Collector Contrib -- `lokireceiver`

- **Track / Cells**: Track G (`G649-G651`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - `receiver/lokireceiver/loki.go`, <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/lokireceiver/loki.go>
  - `receiver/lokireceiver/testdata/config.yaml`, <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/lokireceiver/testdata/config.yaml>
  - Component proposal issue #18635, <https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/18635>

## 1. Architecture & Purpose

`lokireceiver` implements the Grafana Loki **Push API** inside the OpenTelemetry Collector so log shippers such as Promtail or Grafana Alloy can point their `lokiAddress` directly at the Collector without requiring pull-side Loki dependencies (which previously led to the removal of the older `promtail` receiver).

- **Telemetry Signal**: Logs only.
- **Supported Transports (`protocols`)**:
  - **HTTP**: Registers `POST /loki/api/v1/push` via `confighttp` (default port `3500` in standard examples; returns `405 Method Not Allowed` for non-POST requests and `415 Unsupported Media Type` for unsupported `Content-Type` headers). Registers a pass-through `snappy` decoder hook (`confighttp.WithDecoder("snappy", ...)`) because Loki protobuf push payloads use Snappy framing handled during request parsing (`internal.ParseRequest`).
  - **gRPC**: Serves Loki's `Push(ctx, *push.PushRequest)` RPC via `configgrpc`, forwarding errors mapped through `errorutil.GrpcError`.

## 2. Translation & Observability Pipeline

1. **Payload Parsing**: HTTP requests accept JSON or Snappy-compressed Protobuf push payloads; gRPC requests receive decoded `push.PushRequest` structs directly.
2. **OTLP Log Conversion**: Both transports invoke `pkg/translator/loki.PushRequestToLogs(pushRequest, r.conf.KeepTimestamp)` to convert Loki stream labels and log entries into `plog.Logs`.
3. **Timestamp Handling (`use_incoming_timestamp` / `KeepTimestamp`)**: Controls whether incoming Loki entry timestamps are preserved on emitted OTLP `LogRecord`s or replaced by ingestion time.
4. **Receiver Telemetry (`obsreport`)**: Wraps `nextConsumer.ConsumeLogs(ctx, logs)` with `StartLogsOp` / `EndLogsOp` tagged by transport format (`"json"` or `"protobuf"`) and `logs.LogRecordCount()`.
5. **Lifecycle & Shutdown**: Starts HTTP and gRPC listeners on separate goroutines tracked by `shutdownWG`, reports fatal serve errors via `componentstatus.ReportStatus`, and performs graceful shutdown (`serverHTTP.Shutdown` and `serverGRPC.GracefulStop`).
