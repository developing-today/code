# Research Supplement: OpenTelemetry Collector `googlecloudpubsubreceiver`

- **Batch**: `21513-b641` (`code-producer-seat`)
- **Track / Cells**: Track G (`G847-G849`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - OpenTelemetry Collector Contrib -- `receiver/googlecloudpubsubreceiver/README.md`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/googlecloudpubsubreceiver/README.md

## Overview

The `googlecloudpubsubreceiver` ingests OpenTelemetry signals (traces, logs, and metrics -- stability: `beta` across all three signal types) from a pre-existing Google Cloud Pub/Sub **Pull** subscription. It is a community-provided collector-contrib module (originally developed and tested at Collibra, not officially supported by GCP).

## Key Configuration Parameters

- **`subscription` (Required)**: Fully qualified Pub/Sub subscription resource name (for example, `projects/otel-project/subscriptions/otlp`). The receiver does not auto-create subscriptions; the subscription must exist upfront with delivery type `Pull` and a collector service account granted Pub/Sub Subscriber permission.
- **`project` (Optional)**: Google Cloud project ID for the client connection.
- **`encoding` (Optional)**: Fallback decoder when no `content-type` / CloudEvents (`ce-type`, `ce-datacontenttype`) message attributes are present. Supports built-in native OTLP Protobuf encodings (`otlp_proto_trace`, `otlp_proto_metric`, `otlp_proto_log`) or an external encoding extension (e.g., `googlecloudlogentry` or `text` encoding extensions for non-OTLP payloads).
- **`compression` (Optional)**: Fallback compression when `content-encoding` is absent; when set, only `gzip` is supported.
- **`endpoint` / `insecure` (Optional)**: Override the default Pub/Sub endpoint (useful for regional endpoints or a local Pub/Sub emulator; `insecure` only takes effect when `endpoint` is non-empty).
- **`ignore_encoding_error` (Optional)**: When `true`, drops messages that fail decoding instead of nacking/retrying indefinitely; recommended for custom encoders alongside monitoring the `receiver.googlecloudpubsub.encoding_error` metric.

## Streaming Pull Flow Control (`flow_control`)

- **`trigger_ack_batch_duration` (Optional)**: Interval between batched message acknowledgements in the control loop.
- **`stream_ack_deadline` (Optional)**: Streaming pull acknowledgement deadline, bounded between `10` seconds (minimum) and `600` seconds (10 minutes maximum).
- **`max_outstanding_messages` (Optional)**: Caps in-flight unacked/unnacked messages delivered to the streaming pull client (values `<= 0` disable the cap).

## Applicability to `developing-today/code`

When configuring asynchronous OTLP ingestion pipelines over Google Cloud Pub/Sub in `developing-today/code`, provision the `Pull` subscription ahead of deployment, rely on `ce-type` / `content-type` attributes when paired with `googlepubsubexporter`, and tune `stream_ack_deadline` (10--600s) and `max_outstanding_messages` to prevent duplicate redeliveries under backpressure.
