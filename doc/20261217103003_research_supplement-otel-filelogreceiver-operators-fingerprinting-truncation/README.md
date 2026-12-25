# OpenTelemetry Collector `filelogreceiver`: Operators, Fingerprinting, and Truncation

- **Batch**: `21513-b294` (`Track G`, cells `G388`-`G390`)
- **Primary Source**:
  - [opentelemetry-collector-contrib/receiver/filelogreceiver/README.md](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/filelogreceiver/README.md)

## 1. Operator Pipeline Architecture (G388)

`filelogreceiver` tails files matching `include` globs and transforms raw log lines into structured entries through a chained `operators` pipeline:

- **Identity & routing**: Every operator declares a `type` and optional unique `id` (mandatory whenever the same operator `type` appears more than once in a pipeline). By default, each operator forwards to the next operator in sequence; the `output` parameter enables explicit branching/routing to another operator `id`.
- **Header metadata parsing**: When the `filelog.allowHeaderMetadataParsing` feature gate is enabled and `start_at: beginning` is set, leading lines matching `header.pattern` can be parsed by dedicated header operators to attach file-level metadata to subsequent entries.
- **Oversized log entries**: Oversized lines are handled via `split` (default, emitting multiple log entries) or `truncate` (dropping the remainder).

## 2. File Tracking, Concurrency, and Archiving (G389)

- **Concurrency bounding**: `max_concurrent_files` defaults to `1024`; if matched files exceed this limit, the receiver processes them in batches.
- **Reader lifecycle & checkpointing**: Without a storage extension, tracked-file reader records are purged after 3 poll generations. Combining `polls_to_archive` with a persistent storage extension (such as `file_storage`) retains offsets on disk across longer idle windows to prevent duplicate re-ingestion when older files receive new writes.
- **Backpressure retries**: `retry_on_failure.enabled` (default `false`, `initial_interval: 1s`) pauses file reading and retries the current batch when downstream components return errors.

## 3. Truncation Modes (`on_truncate`) & Rotation Safety (G390)

`on_truncate` defines behavior when a tracked file shrinks below its stored offset:

- `ignore` (default): Preserves the prior offset and waits until the file grows past it, avoiding duplicates on certain copy-truncate rotations.
- `read_whole_file`: Resets the offset to `0` and re-reads from the start -- preferred when zero data loss is critical and downstream deduplication exists.
- `read_new`: Moves the offset to the current post-truncation file size so only newly appended data is read without re-ingesting existing bytes.
- **Engineering takeaways for `developing-today/code`**:
  - Pair `filelogreceiver` with a persistent storage extension whenever deploying collector restarts or `exclude_older_than` windows to avoid silent offset loss after 3 poll cycles.
  - Explicitly choose `on_truncate` to match the log rotation strategy (copy-truncate vs. rename-create) rather than relying on defaults.

Refs #21513
Refs #18437
Refs #20785
