# Research Supplement: OpenTelemetry Collector `batchprocessor` and Exporter `sending_queue` Batching (G316-G318)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track G (`G316`-`G318`)
- **Batch / Seat**: `21513-b240` (`code-producer-seat`)
- **Primary Sources**:
  - OpenTelemetry Collector `batchprocessor` README: https://github.com/open-telemetry/opentelemetry-collector/blob/main/processor/batchprocessor/README.md
  - OpenTelemetry Blog (Nov 2026) -- Deprecating the Collector Batch Processor: https://opentelemetry.io/blog/2026/collector-batching-migration/

## 1. Classic `batchprocessor` Mechanics and Placement

`batchprocessor` combines and splits telemetry batches by item count (spans, metric data points, or log records) and elapsed timeout to improve compression ratios and amortize exporter network round trips:

- **Pipeline placement**: Must be placed **after** `memory_limiter` and any sampling/filtering processors so batching never buffers telemetry that is about to be dropped or refused.
- **Size and timeout controls**: `send_batch_size` triggers emission when accumulated items reach the threshold; `send_batch_max_size` (default `0`, meaning unbounded; must be `>= send_batch_size`) splits oversized incoming batches into smaller units; setting `timeout` to `0` sends immediately subject only to `send_batch_max_size`.
- **Metadata partitioning**: When `metadata_keys` is configured (e.g., multi-tenant headers), distinct metadata combinations spawn separate batchers tracked via `otelcol_processor_batch_metadata_cardinality`; operators should pair `metadata_keys` with an Auth extension to prevent unbounded cardinality.

## 2. 2026 Migration to Exporter `sending_queue` Batching

Because `batchprocessor` operates on in-memory item counts rather than serialized payload bytes and cannot coordinate directly with exporter concurrency limits, OpenTelemetry introduced exporter-level `sending_queue` batching (and `queue_batch` processor) to supersede standalone `batchprocessor`:

- **Byte- and item-aware sizing**: `sending_queue` supports `sizer` (`items` or `bytes`), `min_size`, `max_size`, and `flush_timeout`, preventing oversized payloads from breaching downstream gRPC/HTTP size caps.
- **Queue backpressure and durability**: Configurable `queue_size`, `block_on_overflow` (`false` fail-fast vs. `true` wait until deadline), `wait_for_result`, and optional persistent `storage` extension.
- **Avoid double-batching**: When `sending_queue` batching is enabled (or tested via `pkg.exporterhelper.queueBatchEnabled`), Collector startup warns if a legacy `batch` processor is also active in the same pipeline; remove the redundant `batch` processor.

## 3. Spec-Gen Design Implications

1. **Prefer exporter `sending_queue` batching on modern Collectors**: New Collector pipeline specs should configure byte-bounded `sending_queue` batching on exporters rather than stacking a legacy `batch` processor with exporter queues.
2. **Always bound `send_batch_max_size` if retaining `batchprocessor`**: Leaving `send_batch_max_size: 0` allows single large incoming requests to exceed downstream OTLP/gRPC max message sizes.
