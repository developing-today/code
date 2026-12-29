# Research Supplement: OpenTelemetry Collector `memorylimiterprocessor` (G313-G315)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track G (`G313`-`G315`)
- **Batch / Seat**: `21513-b238` (`code-producer-seat`)
- **Primary Sources**:
  - OpenTelemetry Collector `memorylimiterprocessor` README: https://github.com/open-telemetry/opentelemetry-collector/blob/main/processor/memorylimiterprocessor/README.md
  - Canonical Observability Collector Memory Limits Guide: https://canonical.com/observability/docs/track-3.1/how-to/configure-and-tune/configure-memory-limits-otelcol/

## 1. Two-Threshold Backpressure Model

`memorylimiterprocessor` protects the OpenTelemetry Collector from out-of-memory (OOM) crashes by periodically sampling process heap allocation and enforcing two thresholds:

- **Soft limit** (`limit - spike_limit`): When heap usage exceeds the soft limit, `ConsumeTraces`, `ConsumeMetrics`, and `ConsumeLogs` refuse incoming batches with a non-permanent error, signaling upstream receivers (such as OTLP) to apply backpressure and retry rather than buffering unbounded telemetry.
- **Hard limit** (`limit`): When heap usage exceeds the hard limit, the processor continues refusing data and additionally triggers forced Go garbage collection (unless `garbage_collector.enabled: false`).

Total process RSS is typically ~50 MiB higher than the targeted heap limit, so container memory limits should leave headroom above `limit_mib`.

## 2. Core Configuration Parameters

Both `check_interval` and either `limit_mib` or `limit_percentage` must be configured:

- **`check_interval`** (no default, must be `> 0`, recommended `1s`): Polling interval for heap measurements. Spiky workloads require a shorter `check_interval` or a larger `spike_limit` buffer.
- **`limit_mib`** (default `0`): Fixed hard heap limit in MiB; takes precedence over `limit_percentage` when both are set.
- **`spike_limit_mib`** (default `20%` of `limit_mib`, must be `< limit_mib`): Expected memory surge between checks; defines `soft_limit = limit_mib - spike_limit_mib`.
- **`limit_percentage` / `spike_limit_percentage`** (Linux cgroups): Percentage-based hard limit and spike buffer calculated dynamically from container/host total memory (for example, `limit_percentage: 80` and `spike_limit_percentage: 15` yield an `80%` hard limit and a `65%` soft limit).
- **Forced GC throttling**: `min_gc_interval_when_soft_limited` (default `10s`), `min_gc_interval_when_hard_limited` (default `0s`), `max_gc_interval_when_soft_limited` (default `30s`), and `max_gc_interval_when_hard_limited` (default `30s`) apply exponential backoff when consecutive forced GCs fail to reclaim memory, preventing GC thrashing from starving recovery.

## 3. Pipeline Placement and Observability Signals

- **First processor in pipeline**: Place `memory_limiter` before `batch` and other memory-accumulating processors (`processors: [memory_limiter, batch]`) so backpressure reaches receivers immediately before batches buffer in memory.
- **Monitoring refused telemetry**: Because transient Go heap spikes can trigger the limiter and get garbage-collected between metric scrapes, monitor `otelcol_processor_refused_*` counters and `memorylimiter` warning logs rather than relying solely on `go_memstats_alloc_bytes`.

## 4. Spec-Gen Design Implications

1. **Mandatory first-stage guard**: Any generated production Collector pipeline should place `memory_limiter` first in `processors` and size `limit_mib` (or `limit_percentage: 80` on cgroups) below the container memory limit with a `20%` spike buffer.
2. **Capacity signal, not a sizing substitute**: Sustained increments in `otelcol_processor_refused_*` indicate under-provisioned Collector replicas and should trigger horizontal scaling rather than disabling backpressure.
