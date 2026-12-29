# Research Supplement: OpenTelemetry Collector `otlpjsonfilereceiver` (G493-G495)

- **Batch**: `21513-b373` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _OTLP JSON File Receiver_ (`receiver/otlpjsonfilereceiver/README.md`), https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/otlpjsonfilereceiver/README.md

## 1. Purpose and Input Format

`otlpjsonfilereceiver` reads OpenTelemetry pipeline telemetry (traces, metrics, and logs) from local files encoded in **Protobuf JSON** format conforming to `opentelemetry-proto` (the same format emitted by `fileexporter`). It enables air-gapped replay, batch file ingestion, and decoupled disk-spooled telemetry pipelines.

## 2. Core Configuration Controls

| Setting                                      | Default                  | Semantics and Constraints                                                                                                                   |
| -------------------------------------------- | ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `include` / `exclude` / `exclude_older_than` | --                       | Glob selection with exclusion filters and mtime age cutoff.                                                                                 |
| `fingerprint_size`                           | `>= 16` bytes            | Leading bytes hashed to identify a file across renames; decreasing it triggers re-ingestion of files larger than the new fingerprint size.  |
| `initial_buffer_size` / `max_log_size`       | `16KiB` / `1MiB`         | Read buffer starting size and maximum single-record bound (`max_log_size_behavior`: `split` default, or `truncate`).                        |
| `max_concurrent_files` / `max_batches`       | `1024` / `0` (unlimited) | Caps simultaneous open file readers and limits batches processed per poll cycle when matched files exceed `max_concurrent_files`.           |
| `storage`                                    | `none`                   | Storage extension ID (e.g., `file_storage`) for persisting file offsets across collector restarts; without it, offsets live only in memory. |
| `compression`                                | `""`                     | Supports `""`, `gzip`, or `auto` (detects RFC 1952 gzip headers for mixed compressed/uncompressed directories).                             |
| `on_truncate`                                | `ignore`                 | Handling for `copytruncate` rotation (same fingerprint, smaller size): `ignore`, `read_whole_file`, or `read_new`.                          |
| `file_cache_advise`                          | `false`                  | Linux-only `posix_fadvise` hint to drop read pages from OS page cache on large sequential scans.                                            |

## 3. Feature-Gated Capabilities and Gotchas

- **`delete_after_read`**: Immediately deletes each file after reading; requires enabling the `filelog.allowFileDeletion` feature gate and **must be `false` when `start_at: end`**.
- **`header` Parsing**: Requires `filelog.allowHeaderMetadataParsing` and must not be set with `start_at: end`. Because `otlpjsonfilereceiver` does not execute a Stanza operator pipeline, attributes produced by `header.metadata_operators` are **not** propagated to emitted OTLP records; `header` exists strictly to skip non-OTLP header lines safely.
- **`polls_to_archive`** (experimental, default `0`): Retains reader records on disk across poll cycles rather than purging after 3 generations.

## 4. Operational Takeaways

1. **Always pair with a `file_storage` extension in production** so collector restarts resume from persisted byte offsets instead of re-ingesting or skipping spooled OTLP files.
2. **Set `max_log_size_behavior: truncate` only if dropping oversized OTLP JSON lines is acceptable**, because `split` on a single JSON document produces malformed fragments that fail Protobuf JSON unmarshaling.
3. **Enable `file_cache_advise: true` on Linux replay nodes** when scanning multi-gigabyte archived OTLP JSON exports to prevent evicting active workload pages from the kernel page cache.

- **Primary Source**: OpenTelemetry Collector Contrib, _OTLP JSON File Receiver_ (`receiver/otlpjsonfilereceiver/README.md`), https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/otlpjsonfilereceiver/README.md
  | Setting | Default | Semantics and Constraints |
  | --- | --- | --- |
  | `include` / `exclude` / `exclude_older_than` | -- | Glob selection with exclusion filters and mtime age cutoff. |
  | `fingerprint_size` | `>= 16` bytes | Leading bytes hashed to identify a file across renames; decreasing it triggers re-ingestion of files larger than the new fingerprint size. |
  | `initial_buffer_size` / `max_log_size` | `16KiB` / `1MiB` | Read buffer starting size and maximum single-record bound (`max_log_size_behavior`: `split` default, or `truncate`). |
  | `max_concurrent_files` / `max_batches` | `1024` / `0` (unlimited) | Caps simultaneous open file readers and limits batches processed per poll cycle when matched files exceed `max_concurrent_files`. |
  | `storage` | `none` | Storage extension ID (e.g., `file_storage`) for persisting file offsets across collector restarts; without it, offsets live only in memory. |
  | `compression` | `""` | Supports `""`, `gzip`, or `auto` (detects RFC 1952 gzip headers for mixed compressed/uncompressed directories). |
  | `on_truncate` | `ignore` | Handling for `copytruncate` rotation (same fingerprint, smaller size): `ignore`, `read_whole_file`, or `read_new`. |
  | `file_cache_advise` | `false` | Linux-only `posix_fadvise` hint to drop read pages from OS page cache on large sequential scans. |
