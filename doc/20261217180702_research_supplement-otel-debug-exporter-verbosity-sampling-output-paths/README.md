# OpenTelemetry Collector debugexporter: Verbosity, Sampling, and Output Paths

- **Batch**: `21513-b310` (`Track G`, cells `G409`-`G411`)
- **Primary Source**: https://github.com/open-telemetry/opentelemetry-collector/blob/main/exporter/debugexporter/README.md
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Component Scope and Distribution Availability

The OpenTelemetry Collector `debug` exporter (`debugexporter`) writes received telemetry directly to the console or configured output streams for local development, pipeline validation, and troubleshooting. It is bundled in the `core`, `contrib`, and `k8s` Collector distributions and supports traces, metrics, logs, and profiles pipelines.

## 2. Verbosity Levels

The optional `verbosity` setting controls how much telemetry structure is emitted per batch (default: `basic`):

- **`basic`**: Emits a single-line summary reporting the count of telemetry records in each batch (for example, span, metric, or log record counts).
- **`normal`**: Emits roughly one concise line per telemetry record, balancing readability and payload volume.
- **`detailed`**: Emits a full hierarchical dump (`Resource` -> `Scope` -> `Signal`) including attributes, timestamps, and record fields. High-throughput pipelines should avoid `detailed` in production unless aggressively sampled.

## 3. Exporter Output Sampling

To prevent console log floods without altering downstream exporters in the same pipeline, `debugexporter` provides two rate-limiting parameters that sample only the debug exporter's own log output (never the telemetry passed to other exporters):

- **`sampling_initial`** (default: `2`): Number of messages logged per second before throttling engages.
- **`sampling_thereafter`** (default: `1`): Sampling interval applied after `sampling_initial` messages in the same second. A value of `1` disables thereafter sampling (all messages are logged); values greater than `1` (say, `M`) log every `M`-th message.

## 4. Logger Routing (`use_internal_logger` and `output_paths`) and Queueing

- **`use_internal_logger`** (default: `true`): Routes debug exporter output through the Collector's internal logger.
- **`output_paths`** (default: `["stdout"]`): Specifies destination paths (such as `stdout`, `stderr`, or file paths) for exporter output. Configuring `output_paths` is valid **only** when `use_internal_logger: false`; specifying `output_paths` while `use_internal_logger` remains `true` results in a configuration validation error at startup.
- **`sending_queue`**: Supported as an optional exporter setting, but disabled by default to keep local debugging synchronous and low-overhead.

## 5. Operational Invariants for Spec-Gen Tooling

- Validate that generated Collector configs never set `output_paths` alongside `use_internal_logger: true` (or omitted `use_internal_logger`, since `true` is the default).
- Treat `sampling_thereafter: 1` as unthrottled output; when generating noisy troubleshooting configs with `verbosity: detailed`, pair with `sampling_thereafter > 1` or narrow processor filters to avoid saturating container log drivers.
