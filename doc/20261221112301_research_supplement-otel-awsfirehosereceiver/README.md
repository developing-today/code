# Research Supplement: OpenTelemetry Collector Contrib -- AWS Kinesis Data Firehose Receiver (`awsfirehosereceiver`)

- **Track / Slice**: Track G (G646-G648)
- **Batch**: `21513-b488` (`code-producer-seat`)
- **Base Commit**: `7e2bab0bca66e0c573155eb82582f36f86a46d5c`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _AWS Kinesis Data Firehose Receiver_ ([README.md](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/awsfirehosereceiver/README.md))

## 1. Component Role and Transport Constraints

The **AWS Kinesis Data Firehose Receiver** (`awsfirehose`, stability: `alpha` for `metrics` and `logs` in the `contrib` distribution) ingests Amazon Data Firehose delivery stream HTTP POST batches and decodes each record into OpenTelemetry metrics or logs using a configured encoding.

- **HTTPS port 443 requirement**: Amazon Data Firehose delivery streams only send to **HTTPS endpoints on port 443**. The receiver binds `endpoint` (default `localhost:4433`) with required `tls` (`cert_file`, `key_file`), so production deployments typically terminate or forward port 443 through a Load Balancer in front of the Collector.
- **Request authentication (`access_key`)**: Optional shared secret configured on both the Firehose delivery stream and the receiver; checked on every incoming request.

## 2. Encoding Extensions vs. Deprecated Built-In Encodings

The `record_type` option is deprecated as an alias for **`encoding`**, and all legacy built-in encodings are deprecated in favor of explicit Collector encoding extensions:

| Deprecated Built-In Encoding      | Recommended Replacement Extension                                     | Notes                                                                                                                                                |
| --------------------------------- | --------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cwmetrics` (default for metrics) | `awscloudwatchmetricstreams_encoding` with `format: json`             | Decodes CloudWatch Metric Streams JSON payloads.                                                                                                     |
| `otlp_v1`                         | `awscloudwatchmetricstreams_encoding` with `format: opentelemetry1.0` | Decodes CloudWatch Metric Streams OTLP v1.0 payloads.                                                                                                |
| `cwlogs` (default for logs)       | `aws_logs_encoding` with `format: cloudwatch`                         | The receiver automatically detects and decompresses **gzip-compressed** Firehose log records before invoking the configured logs encoding extension. |

## 3. Operational Takeaways

1. **Migrate off implicit default encodings**: Because built-in `cwmetrics`, `cwlogs`, and `otlp_v1` defaults are slated for removal, always declare an explicit `extensions:` block and reference it via `encoding:` in `awsfirehose`.
2. **Enforce `access_key` and TLS**: Treat the Firehose ingest endpoint as internet-facing when exposed behind an ALB/NLB; always set `access_key` and keep `tls` enabled end-to-end.
