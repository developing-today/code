# Research Supplement: OpenTelemetry Collector Contrib -- `kafkaexporter`

- **Batch**: `21513-b362` (`code-producer-seat`)
- **Track / Cells**: Track G (`G478`-`G480`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _Kafka Exporter (`exporter/kafkaexporter`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/exporter/kafkaexporter/README.md

## 1. Synchronous Producer Model, Client Library, and Per-Signal Topics (G478)

`kafkaexporter` exports OpenTelemetry logs, metrics, and traces to Apache Kafka using the `franz-go` Kafka client library (default broker `localhost:9092`):

- **Synchronous Non-Batching Producer**: The exporter uses a synchronous producer that blocks until broker acknowledgment and does not internally batch across separate exporter calls. For production throughput and resiliency, pipelines should place a `batch` processor upstream and configure `sending_queue` / queued retry on the exporter.
- **Per-Signal Defaults**:
  - Logs: default `topic = otlp_logs`, default `encoding = otlp_proto`.
  - Traces: default `topic = otlp_spans`, default `encoding = otlp_proto`.
  - Metrics: default `topic = otlp_metrics`, default `encoding = otlp_proto`.
- **Dynamic Topic Routing Precedence**: When configured, `topic_from_metadata_key` extracts the destination Kafka topic from request metadata and takes strict precedence over `topic_from_attribute`, which in turn overrides the static `topic` default.

## 2. Record Key Selection, Partitioning Mutual Exclusions, and SASL Auth (G479)

- **Message Key & Partitioning Mutual Exclusions**:
  - `message_key_from_metadata_key` sets the Kafka record key from request metadata (leaving the record key `nil` if the metadata key is absent or empty).
  - For traces, `message_key_from_metadata_key` is **mutually exclusive** with `partition_traces_by_id`.
  - For logs, `message_key_from_metadata_key` is **mutually exclusive** with `partition_logs_by_resource_attributes` and `partition_logs_by_trace_id`.
- **SASL Authentication Mechanisms**:
  - Supports `SCRAM-SHA-256`, `SCRAM-SHA-512`, `AWS_MSK_IAM_OAUTHBEARER` (with `aws_msk.region`), `OAUTHBEARER`, and `PLAIN`, plus configurable `sasl.version` (`0` or `1`, default `0`).
  - When `sasl.mechanism` is `OAUTHBEARER`, `sasl.oauthbearer_token_source` is required and must reference an authenticator extension (e.g., `oauth2client`, `azure_auth`, or `bearertokenauth`) registered under `service.extensions`.

## 3. Spec-Gen Invariants and Test Targets (G480)

- **Configuration Validation Invariants**:
  1. Verify combining `message_key_from_metadata_key` with `partition_traces_by_id` (traces) or `partition_logs_by_trace_id` / `partition_logs_by_resource_attributes` (logs) fails config validation at startup.
  2. Verify `topic_from_metadata_key` overrides both `topic_from_attribute` and static `topic` when the metadata key is present and non-empty, and falls back cleanly when absent.
  3. Verify `sasl.mechanism: OAUTHBEARER` without `sasl.oauthbearer_token_source` (or referencing an extension omitted from `service.extensions`) is rejected during validation.
  4. Verify an absent or empty metadata value for `message_key_from_metadata_key` produces a Kafka record with a `nil` key rather than an empty-byte key or runtime error.
- **Primary Source**: OpenTelemetry Collector Contrib, *Kafka Exporter (`exporter/kafkaexporter`)* -- https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/exporter/kafkaexporter/README.md
