# OpenTelemetry Collector `fileexporter`

- **Batch**: `21513-b222` (`offset-producer-seat`, Track G `G292`-`G294`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _File Exporter README_ (`https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/exporter/fileexporter/README.md`)

## 1. Purpose and Signal Support

`fileexporter` writes OpenTelemetry traces, metrics, and logs directly to local filesystem files in OTLP wire formats. It is commonly used for local debugging, air-gapped telemetry archival, replay testing, and decoupling collector pipelines from downstream network availability. By default, telemetry is appended to a single file as uncompressed, newline-delimited OTLP JSON (`format: json`).

## 2. Encoding Formats and Compression

- **`format`**:
  - `json` (default): Newline-delimited OTLP JSON records; directly readable by line-oriented tools and compatible with JSON-based replay readers when uncompressed.
  - `proto`: Length-delimited binary OTLP protobuf messages (`uint32` size prefix followed by serialized protobuf payload), offering smaller disk footprint and lower CPU serialization overhead.
- **`compression`**: Optional native stream compression (such as `zstd`). Note that enabling compression or switching to `proto` changes reader compatibility: line-oriented JSON consumers only read uncompressed newline-delimited JSON.

## 3. Size-Based Rotation Semantics

File rotation is disabled unless the `rotation:` block is explicitly configured. When enabled:

- **`max_megabytes`**: Size threshold triggering rotation. When writing the next batch would cause the active file to exceed `max_megabytes`, `fileexporter` rotates the file before writing.
- **`max_days`** and **`max_backups`**: Control retention and pruning of already-rotated backup files only; rotation itself is strictly size-based, not time-based.
- **`localtime`**: Controls whether timestamps embedded in rotated filenames use local time instead of UTC.

## 4. Dynamic Partitioning (`group_by`) and Flushing

- **`group_by`**: Allows routing telemetry into separate output files keyed by a `resource_attribute` value, substituting a wildcard placeholder in `path`. When using dynamic file grouping, configure `max_open_files` carefully to bound file-descriptor consumption under high-cardinality resource attributes.
- **`flush_interval` & `append`**: Tune periodic flushing to disk and whether restarts append to an existing file rather than truncating it.

## 5. Failure Modes and Operational Hardening

- Monitor disk exhaustion and write errors closely when combining native `compression` (e.g., `zstd`) with `rotation`, as broken writer state after a failed disk write can stall subsequent exports until recovery or collector restart.
- Enforce bounded cardinality on `group_by.resource_attribute` before `fileexporter` (e.g., via `transformprocessor` or `filterprocessor`) to prevent file-descriptor exhaustion and excessive small-file churn.
- Pair `fileexporter` with host-level log/disk quotas because `max_days` alone does not rotate low-volume active files.
- **Primary Source**: OpenTelemetry Collector Contrib, _File Exporter README_ (`https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/exporter/fileexporter/README.md`)
