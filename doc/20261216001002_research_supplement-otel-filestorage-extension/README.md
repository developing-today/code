# OpenTelemetry Collector `filestorage` Extension: Persistent Queues and Checkpoints

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track G (`G301`-`G303`)
- **Batch**: `21513-b229` (`code-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Architecture

The OpenTelemetry Collector Contrib `file_storage` (`filestorage`) extension persists component state to the local filesystem using **bbolt** (an embedded key-value database). It serves two primary roles:

1. **Receiver Checkpoints**: Components such as `filelogreceiver` store file fingerprints and byte offsets so log tailing resumes at the exact position after a Collector restart.
2. **Exporter Persistent Queues**: Exporters with `sending_queue.storage: file_storage` buffer unsent batches on disk to survive backend outages and Collector restarts without dropping telemetry.

## 2. Core Configuration Options

| Setting            | Default                                | Behavior                                                                                                                                              |
| ------------------ | -------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `directory`        | `/var/lib/otelcol/file_storage` (Unix) | Dedicated directory for bbolt files; must exist unless `create_directory: true`.                                                                      |
| `create_directory` | `false`                                | Creates data and compaction directories (`0750` minus process umask).                                                                                 |
| `timeout`          | `1s`                                   | Maximum wait time to acquire the exclusive OS file lock on a bbolt file.                                                                              |
| `max_size`         | `0` (unlimited)                        | Per-file on-disk byte cap; writes requiring file growth past `max_size` fail with storage-full (writes fitting in existing free pages still succeed). |
| `fsync`            | `false`                                | Forces `fsync` after every bbolt write for crash durability at the cost of write throughput (maps to `bbolt` `NoSync`).                               |

## 3. Compaction Modes (`on_start` and `on_rebound`)

Because bbolt does not automatically shrink files after queued data drains, `filestorage` provides two composable compaction strategies:

- **`compaction.on_start`** (default `false`): Compacts database files during Collector startup; reclaims disk immediately but adds startup latency.
- **`compaction.on_rebound`** (default `false`): Online compaction triggered when allocated data first exceeds `rebound_needed_threshold_mib` (default `100` MiB) and later drops below `rebound_trigger_threshold_mib` (default `10` MiB), polled every `check_interval` (default `5s`).
  - When `max_size` is non-zero, `max_size` must be `>=` both rebound thresholds converted to bytes.
- **`compaction.directory`**, **`compaction.max_transaction_size`** (default `65536`), and **`compaction.cleanup_on_start`** control scratch space, transaction batching, and leftover temporary files.

## 4. Corruption Recovery and Operational Hazards

- **Automatic Corruption Recovery**: If opening a bbolt file triggers a corruption panic, `filestorage` renames it to `{filename}.{ISO-8601}.backup` and initializes a fresh database so the Collector remains available (at the cost of potential duplicate or lost buffered state).
- **Single-Writer Lock**: Only one Collector process may mount a given storage directory; sharing a volume across replicas causes startup lock failures.
- **Memory & Permissions**: Large bbolt files use memory-mapped I/O; pair `file_storage` with `memory_limiter` and set Kubernetes `securityContext.fsGroup` to match the container UID/GID.

## 5. Primary Sources

- OpenTelemetry Collector Contrib `filestorage` Extension README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/extension/storage/filestorage/README.md
  | Setting | Default | Behavior |
  | --- | --- | --- |
  | `directory` | `/var/lib/otelcol/file_storage` (Unix) | Dedicated directory for bbolt files; must exist unless `create_directory: true`. |
  | `create_directory` | `false` | Creates data and compaction directories (`0750` minus process umask). |
  | `timeout` | `1s` | Maximum wait time to acquire the exclusive OS file lock on a bbolt file. |
  | `max_size` | `0` (unlimited) | Per-file on-disk byte cap; writes requiring file growth past `max_size` fail with storage-full (writes fitting in existing free pages still succeed). |
  | `fsync` | `false` | Forces `fsync` after every bbolt write for crash durability at the cost of write throughput (maps to `bbolt` `NoSync`). |
