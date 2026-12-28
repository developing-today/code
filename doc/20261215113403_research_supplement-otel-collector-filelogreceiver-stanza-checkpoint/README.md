# Track G Research Supplement: OpenTelemetry Collector `filelogreceiver`

- **Cells**: `G268`, `G269`, `G270`
- **Batch**: `21513-b204` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. File Discovery and `start_at` Semantics (G268)

The OpenTelemetry Collector Contrib `filelogreceiver` tails and parses log files on disk using the Stanza log-processing framework and emits OpenTelemetry log records into Collector pipelines.

- **Path Matching**: `include` and `exclude` glob patterns select target files (for example, container stdout/stderr logs under `/var/log/pods/.../*.log`).
- **`start_at` Mode**:
  - `end` (default): Tails only newly appended lines after Collector startup, preventing duplicate replay of historical logs on initial deployment.
  - `beginning`: Reads existing file contents from byte offset `0` on first discovery, useful for one-shot backfill or short-lived batch jobs.
- **Compression Support**: Setting `compression` (e.g., `gzip`) allows transparent on-the-fly decompression of rotated or archived `.gz` files before operator parsing.

## 2. Stanza Operator Pipeline Chaining (G269)

Raw lines flow through an ordered `operators` list that transforms unstructured text into structured OpenTelemetry log records:

- **Parsers**: `json_parser`, `regex_parser` (named capture groups), `key_value_parser`, and `csv_parser` extract fields into attributes and promote `timestamp` and `severity` into top-level OpenTelemetry log fields.
- **Multiline and Header Handling**: `multiline` recombines stack traces across line boundaries via `line_start_pattern` / `line_end_pattern`; `header` + `metadata_operators` parse file header lines (such as `#`-prefixed metadata) and attach resulting attributes to every subsequent log entry.
- **Conditional Routing**: Operators can chain conditionally (for example, running a secondary parser only when a message contains `trace_id`), keeping heterogeneous log formats isolated or routed cleanly.

## 3. Persistent Checkpointing and Log Rotation (G270)

- **Offset Checkpointing**: Without a storage extension, read offsets live only in memory and are lost on restart. Attaching `storage: file_storage` persists per-file fingerprints and byte offsets to disk (e.g., `/var/otelcol/storage`), resuming cleanly across restarts, upgrades, and crashes without losing or duplicating lines.
- **Log Rotation Resilience**: The receiver tracks file identity by fingerprint/inode rather than path alone; when a file is renamed during rotation, it finishes draining the rotated file and starts reading the newly created file from offset `0`.
- **Backpressure and Retries**: Pairing `filelogreceiver` with exporter `retry_on_failure` and bounded sending queues prevents data loss during transient downstream outages while bounding Collector memory usage.

## Sources

- OpenTelemetry Collector Contrib, _Filelog Receiver_: https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/filelogreceiver
- Dash0 Guide, _OpenTelemetry Filelog Receiver: Ingesting Log Files_: https://www.dash0.com/guides/opentelemetry-filelog-receiver
- OpenTelemetry Collector Contrib, _Filelog Receiver_: https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/filelogreceiver
- Dash0 Guide, _OpenTelemetry Filelog Receiver: Ingesting Log Files_: https://www.dash0.com/guides/opentelemetry-filelog-receiver
