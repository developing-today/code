# Research Supplement: OpenTelemetry SDK `BatchSpanProcessor` Queue & Export Tuning

- **Batch**: `21513-b103` (`code-producer-seat`)
- **Track / Cells**: Track G (`G133`-`G135`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the OpenTelemetry Tracing SDK `BatchSpanProcessor` queueing, batching, export synchronization, and backpressure parameters from the official [OpenTelemetry Tracing SDK Specification](https://opentelemetry.io/docs/specs/otel/trace/sdk/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Core Configuration Parameters & Specification Defaults

The `BatchSpanProcessor` decouples application hot paths from network I/O by buffering finished spans in a bounded in-memory queue and dispatching batches to a `SpanExporter`:

- **`maxQueueSize`** (default **`2048`**): Maximum number of finished spans buffered in memory. When the queue is full, newly finished spans are **dropped** rather than blocking application threads.
- **`scheduledDelayMillis`** (default **`5000`** ms): Maximum interval between two consecutive batch exports.
- **`maxExportBatchSize`** (default **`512`**): Maximum number of spans sent in a single `Export` call. If the queue reaches `maxExportBatchSize`, the processor triggers an export immediately without waiting for `scheduledDelayMillis` to elapse (provided the previous export call has returned).
- **`exportTimeoutMillis`**: Upper bound on how long a single `SpanExporter::Export` invocation may run before cancellation.

### 2.2 Strictly Serialized Export Calls & Backpressure Coupling

- **No Concurrent `Export` Calls**: The specification mandates that the `BatchSpanProcessor` **must synchronize calls to `SpanExporter::Export`** so they are never invoked concurrently.
- **Throughput Ceiling**: Because exports run one at a time, effective sustained span throughput is bounded by `maxExportBatchSize / export_latency`. If downstream collector latency spikes (e.g., to 2 seconds per batch), a default `maxExportBatchSize = 512` caps throughput at ~256 spans/sec and rapidly fills the `2048`-span queue, causing silent span drops.

## 3. Architecture & Operational Guardrails

| Hazard                                                        | Root Cause                                                                                 | Guardrail                                                                                                    |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------ |
| Silent span loss during traffic bursts                        | Default `maxQueueSize` (2048) fills while a slow serialized `Export` is in flight          | Size `maxQueueSize` >= `4 * maxExportBatchSize` and monitor SDK dropped-span metrics                         |
| Missing tail spans on short-lived jobs / serverless functions | Process exits before `scheduledDelayMillis` (5000ms) fires                                 | Explicitly invoke `ForceFlush` and `Shutdown` on the `TracerProvider` before process termination             |
| Exporter stalls block subsequent batches indefinitely         | Unbounded or overly long `exportTimeoutMillis` prevents serialized `Export` from returning | Pair a bounded `exportTimeoutMillis` with local sidecar/DaemonSet OTel Collector hops to keep export RTT low |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Tracing SDK Specification (`Batching processor`) -- OpenTelemetry](https://opentelemetry.io/docs/specs/otel/trace/sdk/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent span loss during traffic bursts | Default `maxQueueSize` (2048) fills while a slow serialized `Export` is in flight | Size `maxQueueSize` >= `4 * maxExportBatchSize` and monitor SDK dropped-span metrics |
  | Missing tail spans on short-lived jobs / serverless functions | Process exits before `scheduledDelayMillis` (5000ms) fires | Explicitly invoke `ForceFlush` and `Shutdown` on the `TracerProvider` before process termination |
  | Exporter stalls block subsequent batches indefinitely | Unbounded or overly long `exportTimeoutMillis` prevents serialized `Export` from returning | Pair a bounded `exportTimeoutMillis` with local sidecar/DaemonSet OTel Collector hops to keep export RTT low |
