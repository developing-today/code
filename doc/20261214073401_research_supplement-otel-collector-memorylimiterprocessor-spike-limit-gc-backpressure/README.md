# Research Supplement: OpenTelemetry Collector `memorylimiterprocessor`

- **Batch**: `21513-b148` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G193`-`G195`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the OpenTelemetry Collector [Memory Limiter Processor (`memorylimiterprocessor`)](https://github.com/open-telemetry/opentelemetry-collector/blob/main/processor/memorylimiterprocessor/README.md) and [Collector Processor Ordering Guidelines](https://github.com/open-telemetry/opentelemetry-collector/blob/main/processor/README.md), focusing on soft/hard limit math, receiver retry backpressure, forced GC controls, and pipeline placement invariants.

## 2. Soft and Hard Memory Limit Semantics (`G193`)

`memorylimiterprocessor` periodically samples Collector heap/process memory at `check_interval` (default `0s`, recommended `1s`; setting `0s` disables periodic checks and is invalid in practice) and enforces two thresholds:

- **Hard limit**: Configured via either `limit_mib` (absolute MiB) or `limit_percentage` (percentage of total container/host memory, e.g., cgroup limit). Exactly one of `limit_mib` or `limit_percentage` must be set. Note that actual process RSS is typically ~50 MiB higher than the targeted heap limit.
- **Soft limit**: Computed as `hard_limit - spike_limit`:
  - With `limit_mib`: `soft_limit = limit_mib - spike_limit_mib` (`spike_limit_mib` defaults to 20% of `limit_mib` and must be strictly less than `limit_mib`).
  - With `limit_percentage`: `soft_limit = total * (limit_percentage - spike_limit_percentage) / 100` (for example, on 1000 MiB total memory, `limit_percentage: 80` and `spike_limit_percentage: 15` yield an 800 MiB hard limit and 650 MiB soft limit).
- **Soft-limited mode (`usage > soft_limit`)**: The processor refuses incoming telemetry by returning a non-permanent error from `ConsumeTraces`/`ConsumeMetrics`/`ConsumeLogs` to the preceding component.
- **Hard-limited mode (`usage > hard_limit`)**: In addition to refusing data, the processor triggers forced Go garbage collection (unless `garbage_collector.enabled: false`), throttled by `max_gc_interval_when_hard_limited` (default `30s`, `0` disables).

## 3. Backpressure, Data Loss Hazards, and Pipeline Ordering (`G194`)

- **Mandatory first processor**: Per [processor/README.md](https://github.com/open-telemetry/opentelemetry-collector/blob/main/processor/README.md), `memory_limiter` **must be the first processor** in every pipeline (`memory_limiter` -> sampling/filtering -> context-dependent enrichment such as `k8sattributes` -> transform -> `batch`). Placing `batch` or `transform` ahead of `memory_limiter` allows unbounded accumulation upstream before load shedding can engage.
- **Receiver retry requirement**: The error returned in memory-limited mode is non-permanent, signaling receivers to retry and propagate backpressure to upstream producers. If a preceding component does not retry on non-permanent errors, refused data is **permanently dropped**.
- **Pre-refusal allocation**: Non-OTLP receivers that unmarshal large payloads before calling `Consume*` can allocate memory before `memory_limiter` observes the call; operators must size `spike_limit_mib` (or `spike_limit_percentage`) with headroom for peak burst payloads.

## 4. Telemetry and Operational Verification (`G195`)

Per [memorylimiterprocessor/documentation.md](https://github.com/open-telemetry/opentelemetry-collector/blob/main/processor/memorylimiterprocessor/documentation.md), internal Collector metrics track accepted vs. refused spans, metric points, and log records (for example `otelcol_processor_memory_limiter_accepted_metric_points` and corresponding refused counters). Sustained non-zero refused rates indicate undersized memory limits, exporter stalls, or misconfigured retry/queue budgets downstream.

## 5. Actionable Engineering & Lint Takeaways

1. **Enforce `memory_limiter` as index 0 in every active pipeline**: Static Collector config validation should reject pipelines that omit `memory_limiter` or place it after `batch`, `transform`, or `k8sattributes`.
2. **Validate `check_interval` and `spike_limit` invariants**: Reject `check_interval: 0s`, missing `limit_mib`/`limit_percentage`, or `spike_limit >= limit`.
3. **Alert on sustained `memory_limiter` refusals**: Pair `memory_limiter` with exporter `sending_queue` bounds so backpressure propagates cleanly without silent drops.

## 6. References

- [OpenTelemetry Collector: memorylimiterprocessor README](https://github.com/open-telemetry/opentelemetry-collector/blob/main/processor/memorylimiterprocessor/README.md)
- [OpenTelemetry Collector: Processor Ordering Guidelines](https://github.com/open-telemetry/opentelemetry-collector/blob/main/processor/README.md)
- [OpenTelemetry Collector: memorylimiterprocessor Telemetry Documentation](https://github.com/open-telemetry/opentelemetry-collector/blob/main/processor/memorylimiterprocessor/documentation.md)
