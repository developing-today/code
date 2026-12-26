# Research Supplement: OpenTelemetry Collector `batchprocessor` -- Sizing, Splitting & Multi-Tenant Metadata

- **Batch**: `21513-b141` (`code-producer-seat`)
- **Track / Cells**: Track G (`G184`-`G186`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes OpenTelemetry Collector `batchprocessor` configuration semantics -- pipeline ordering, the distinction between `send_batch_size` and `send_batch_max_size`, `timeout: 0` behavior, and multi-tenant `metadata_keys` cardinality bounds -- from the official [OpenTelemetry Collector `batchprocessor` README](https://github.com/open-telemetry/opentelemetry-collector/blob/main/processor/batchprocessor/README.md) and [Go package documentation](https://pkg.go.dev/go.opentelemetry.io/collector/processor/batchprocessor).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Pipeline Placement & Size/Time Trigger Semantics

- **Recommended Pipeline Order**: The `batch` processor should be placed **after** `memory_limiter` and **after** any sampling processors so batching compresses and amortizes outgoing connections strictly on telemetry that survives drops/sampling. (Upstream also notes exporter-level batching / `queue_batch` as the newer migration path.)
- **`send_batch_size` (default `8192`)**: Acts strictly as a **flush trigger** (number of spans, metric data points, or log records) regardless of `timeout`; it does **not** cap or split an incoming oversized batch.
- **`send_batch_max_size` (default `0`, unlimited)**: Enforces a hard **upper limit** by splitting larger batches into smaller units before forwarding downstream. When non-zero, it must be greater than or equal to `send_batch_size`.
- **`timeout` (default `200ms`)**: Maximum wait duration before flushing regardless of batch size. Setting `timeout: 0` ignores `send_batch_size` and flushes immediately, subject only to `send_batch_max_size` splitting.

### 2.2 Multi-Tenant Batching (`metadata_keys` & `metadata_cardinality_limit`)

- **`metadata_keys` (default empty)**: Creates a distinct batcher instance for each unique combination of values for the listed case-insensitive `client.Metadata` keys (treating empty value and unset metadata as distinct cases; duplicate keys fail config validation).
- **`metadata_cardinality_limit` (default `1000`)**: Caps the total number of distinct `metadata_keys` combinations processed over the Collector process lifetime (monitored via `otelcol_processor_batch_metadata_cardinality`). Upstream advises pairing `metadata_keys` with an Auth extension to validate incoming metadata values.

## 3. Architecture & Operational Guardrails

| Hazard                                                         | Root Cause                                                                                                          | Guardrail                                                                                                                                        |
| -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| Downstream gRPC/HTTP 413 payload-too-large rejections          | Setting `send_batch_size: 8192` while leaving `send_batch_max_size: 0` (no splitting of oversized incoming batches) | Set an explicit `send_batch_max_size` (`>= send_batch_size`) aligned with exporter payload limits                                                |
| Batcher exhaustion or memory bloat from spoofed tenant headers | Enabling `metadata_keys` on untrusted ingress without validating header values                                      | Pair `metadata_keys` with an Auth extension and alert on `otelcol_processor_batch_metadata_cardinality` approaching `metadata_cardinality_limit` |
| Wasted batching work on dropped spans                          | Placing `batch` before `memory_limiter` or sampling processors                                                      | Always order pipelines `memory_limiter` -> sampling/filtering -> `batch` (or exporter `queue_batch`)                                             |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [OpenTelemetry Collector Batch Processor (`batchprocessor/README.md`) -- GitHub](https://github.com/open-telemetry/opentelemetry-collector/blob/main/processor/batchprocessor/README.md)
- [`batchprocessor` Package Documentation -- Go Packages](https://pkg.go.dev/go.opentelemetry.io/collector/processor/batchprocessor)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Downstream gRPC/HTTP 413 payload-too-large rejections | Setting `send_batch_size: 8192` while leaving `send_batch_max_size: 0` (no splitting of oversized incoming batches) | Set an explicit `send_batch_max_size` (`>= send_batch_size`) aligned with exporter payload limits |
  | Batcher exhaustion or memory bloat from spoofed tenant headers | Enabling `metadata_keys` on untrusted ingress without validating header values | Pair `metadata_keys` with an Auth extension and alert on `otelcol_processor_batch_metadata_cardinality` approaching `metadata_cardinality_limit` |
  | Wasted batching work on dropped spans | Placing `batch` before `memory_limiter` or sampling processors | Always order pipelines `memory_limiter` -> sampling/filtering -> `batch` (or exporter `queue_batch`) |
