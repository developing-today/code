# Research Supplement: OpenTelemetry Collector `kafkareceiver`

- **Batch**: `21513-b359` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G475`-`G477`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _Kafka Receiver (`kafkareceiver`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/kafkareceiver

## 1. Signal Support, Encodings, and Consumer-Group Architecture (G475)

The `kafkareceiver` consumes traces, metrics, and logs from Apache Kafka topics as part of a Kafka consumer group (`group_id`, default `otel-collector`) and unmarshals each Kafka record into OpenTelemetry `pdata` pipelines:

- **Default Topics & Encodings**:
  - **Traces**: default topic `otlp_spans`, default encoding `otlp_proto` (also supports `otlp_json`, `jaeger_proto`, `jaeger_json`, `zipkin_proto`, `zipkin_json`, `zipkin_thrift`).
  - **Metrics**: default topic `otlp_metrics`, default encoding `otlp_proto` (`otlp_json`).
  - **Logs**: default topic `otlp_logs`, default encoding `otlp_proto` (`otlp_json`, `raw`, `text`, `azure_resource_logs`).
  - Supports custom encoding extensions (`encoding: <extension_id>`) via the Collector `xextension` encoding registry.
- **Initial Offset Policy (`initial_offset`)**: Configurable as `"latest"` (default -- start at tail for new consumer groups) or `"earliest"` (replay from beginning of topic partition when no committed offset exists).

## 2. Offset Commit Semantics, Error Handling, and Header Extraction (G476)

- **Auto-Commit & Backpressure (`autocommit`)**:
  - `autocommit.enable` (default `true`) commits offsets periodically (`autocommit.interval`, default `1s`) after `ConsumeTraces`/`ConsumeMetrics`/`ConsumeLogs` returns.
  - **`error_backoff`** (when enabled) retries failed downstream pipeline consumption with exponential backoff before marking a message processed, preventing silent data loss when an exporter experiences transient unavailability; permanent unmarshal errors are logged/dropped or routed according to `message_marking` (`after`, `on_error`).
- **`message_marking` (`after: true` / `on_error: false`)**:
  - Setting `message_marking.after: true` ensures Kafka offsets are ONLY marked after the downstream pipeline succeeds (at-least-once delivery); `on_error: false` halts offset advancement on downstream errors instead of skipping failed batches.
- **Kafka Header Propagation (`header_extraction`)**: When `header_extraction.extract_headers: true` is configured, listed Kafka record headers (`headers: [...]`) are copied into resource attributes (`kafka.header.<name>`) for downstream routing or tenant tagging.

## 3. Spec-Gen Invariants and Test Targets (G477)

- **Protocol Version & Auth Validation**: `protocol_version` (e.g., `"2.0.0"`) must be valid for the Kafka client (Sarama / franz-go); TLS and SASL (`PLAIN`, `SCRAM-SHA-256`, `SCRAM-SHA-512`, `AWS_MSK_IAM`, Kerberos) credentials must be validated at startup without leaking secrets in error logs.
- **Config & Ingestion Test Targets**:
  1. Verify `otlp_proto` trace/metric/log records published to Kafka unmarshal cleanly into matching `pdata` batches with zero attribute loss.
  2. Verify `message_marking.after: true` with `on_error: false` does NOT commit the Kafka offset when the downstream consumer returns an error.
  3. Verify `header_extraction.extract_headers: true` attaches matching Kafka record headers as `kafka.header.<key>` resource attributes.
  4. Verify invalid `initial_offset` (not `"earliest"` or `"latest"`) or empty `brokers` list fails Collector configuration validation at startup.
- **Primary Source**: OpenTelemetry Collector Contrib, _Kafka Receiver (`kafkareceiver`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/kafkareceiver
