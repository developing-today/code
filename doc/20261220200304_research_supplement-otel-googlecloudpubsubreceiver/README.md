# Research Supplement: OpenTelemetry Collector Contrib -- `googlecloudpubsubreceiver`

- **Track / Cells**: Track G (`G607-G609`)
- **Batch**: `21513-b458` (`code-producer-seat`)
- **Primary Source**: OpenTelemetry Collector Contrib `receiver/googlecloudpubsubreceiver` Go package ([pkg.go.dev](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/googlecloudpubsubreceiver))
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Component Role and Message Decoding

`googlecloudpubsubreceiver` (`github.com/open-telemetry/opentelemetry-collector-contrib/receiver/googlecloudpubsubreceiver`) pulls OpenTelemetry telemetry messages from a Google Cloud Pub/Sub subscription (using streaming pull) and feeds them into Collector trace, metric, and log pipelines.

- **Subscription targeting**: Requires `subscription` as a fully qualified resource name (e.g., `projects/otel-project/subscriptions/otlp`), with optional `project`, `endpoint` (for regional endpoints or local Pub/Sub emulators), and `insecure` (applies only when `endpoint` is non-empty).
- **Encoding & compression discovery**:
  - Automatically inspects Pub/Sub message attributes (`ce-type`, `ce-datacontenttype`, `content-type`, `content-encoding`, as emitted by `googlepubsubexporter`).
  - Optional fallback `encoding` accepts `otlp_proto_trace`, `otlp_proto_metric`, `otlp_proto_log`, or a configured encoding extension when `content-type` is absent.
  - Optional fallback `compression` supports `gzip` when `content-encoding` is absent.
  - Optional `ignore_encoding_error` drops undecodable messages (tracked via the `receiver.googlecloudpubsub.encoding_error` metric) instead of stalling subscription consumption.

## 2. Streaming Pull Flow Control

The `flow_control` block tunes backpressure and acknowledgment timing on the Pub/Sub streaming pull client:

- `trigger_ack_batch_duration`: Interval between batched message acknowledgments in the control loop.
- `stream_ack_deadline`: Per-stream acknowledgment deadline, bounded between **10 seconds** (minimum) and **600 seconds** (10 minutes, maximum).
- `max_outstanding_messages`: Upper bound on unacked/unnacked in-flight messages before the server pauses delivery (`<= 0` means unlimited).
- `max_outstanding_bytes`: Upper bound on unacked/unnacked in-flight bytes before the server pauses delivery (`<= 0` means unlimited).

## 3. Verification Checklist for Integrator Review

- Verify that `https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/googlecloudpubsubreceiver` resolves to the upstream package documentation.
- Confirm configuration keys (`subscription`, `encoding`, `compression`, `ignore_encoding_error`, `flow_control` bounds) match the package documentation.
