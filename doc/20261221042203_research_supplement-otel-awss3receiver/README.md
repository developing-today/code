# Research Supplement: OpenTelemetry Collector Contrib -- AWS S3 Receiver (`awss3receiver`)

- **Batch**: `21513-b474` (`code-producer-seat`, Track G, cells `G628-G630`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - OpenTelemetry Collector Contrib, _AWS S3 Receiver (`receiver/awss3receiver/README.md`)_ (`https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/awss3receiver/README.md`)
  - Go Package Documentation, `awss3receiver` (`https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/awss3receiver`)

## 1. Purpose and Supported Signals

The OpenTelemetry Collector Contrib **AWS S3 Receiver** (`awss3`) retrieves historical or archived OpenTelemetry telemetry data -- **traces, metrics, and logs** -- stored in Amazon S3 (commonly written by `awss3exporter` or compatible pipelines) and re-emits them into Collector pipelines.

It supports OTLP JSON (`.json`), OTLP Protocol Buffers (`.binpb`), and custom formats via OpenTelemetry encoding extensions, along with `gzip` (`.gz`) and `zstd` (`.zst`) decompression.

## 2. Two Mutually Exclusive Retrieval Modes

`awss3receiver` operates in exactly one of two mutually exclusive modes (**time-based `starttime`/`endtime` configuration and `sqs` configuration cannot be used together**):

1. **Time Range Mode (`starttime` / `endtime`)**:
   - Lists and downloads S3 objects whose keys match `s3downloader.s3_bucket`, `s3_prefix`, and `s3_partition_format` (e.g., `year=%Y/month=%m/day=%d/hour=%H` with optional `s3_partition_timezone`) within `[starttime, endtime]`.
   - Accepted timestamp formats: RFC3339, `YYYY-MM-DD HH:MM`, or `YYYY-MM-DD` (assumed `00:00`).
2. **Event-Driven SQS Mode (`sqs`)**:
   - Subscribes to an Amazon SQS queue receiving S3 object-created notifications and downloads referenced objects as they arrive.
   - Supports `sqs.visibility_timeout_seconds` to renew SQS message visibility during long downloads or downstream pipeline processing.

## 3. Memory Safety, Decompression, Checkpointing, and Notifications

- **`s3downloader.max_unmarshal_size`** (default: `256 MiB`, measured **after decompression**): Rejects oversized objects to prevent OOM; rejected objects are neither tagged as ingested nor deleted from SQS.
- **`s3downloader.decompression`** (`none` default, `gzip`, `zstd`): Sets explicit decompression for objects stored without `.gz`/`.zst` filename suffixes.
- **Idempotent checkpointing**: `tag_object_after_ingestion` paired with `skip_ingesting_tagged_objects` (requiring `s3:GetObjectTagging`) skips previously ingested objects on reruns.
- **Status notifications**: Emits Protobuf-formatted OTLP log records reporting `ingest_status` (`completed` or `failed`), `start_time`/`end_time` (Int64 Unix nanoseconds), and `failure_message`.

## 4. Relevance to Telemetry Config Validation

For Collector pipeline config validators (`developing-today/code`):

- Enforce mutual exclusion between (`starttime`, `endtime`) and `sqs` configuration blocks.
- Require `s3downloader.s3_bucket`, validate timestamp formats for `starttime`/`endtime`, and bound `max_unmarshal_size` against available Collector memory limits.
