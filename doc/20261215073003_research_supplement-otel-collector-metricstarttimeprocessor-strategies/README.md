# OpenTelemetry Collector `metricstarttimeprocessor`

- **Track / Cells**: Track G (`G256`, `G257`, `G258`)
- **Batch**: `21513-b195` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Configuration

The Metric Start Time Processor (`metric_start_time`, stability: **beta** for metrics in `opentelemetry-collector-contrib`) assigns `StartTimestamp` values to metric points with **cumulative aggregation temporality** -- most commonly after the `prometheus` receiver, which typically emits cumulative points without a start timestamp.

Supported configuration options:

- **`strategy`** (default: `true_reset_point`): Selects the start-time inference strategy (`true_reset_point`, `subtract_initial_point`, or `start_time_metric`).
- **`gc_interval`** (default: `10m`): Periodically evicts resources from the in-memory cache if they have not emitted data since the last check; subsequent data from an evicted resource receives a new start time.
- **`start_time_metric_regex`**: Optional regex matching a metric name that carries a resource's start time (supported only when `strategy: start_time_metric`; defaults to `process_start_time` when unset).

## 2. Strategy Comparison and Trade-Offs

1. **`true_reset_point` (default)**:
   - Sets the initial observed point's start timestamp equal to its end timestamp (a zero-duration "true reset point") and reuses that start timestamp on subsequent points.
   - **Pros**: Preserves the absolute cumulative value and allows accurate rate calculation between any two points without modifying values.
   - **Cons**: Stateful; a zero-duration point with a non-zero value is rejected by many backends, which can cause the next point to appear as a large artificial rate spike.
2. **`subtract_initial_point`**:
   - Drops the first observed point and subtracts its initial value from all subsequent points using the first point's timestamp as the start time.
   - **Pros**: Preserves strict `[start, end]` cumulative semantics so rates remain accurate even if downstream points are lost.
   - **Cons**: Modifies absolute counter values and drops the initial observation.
3. **`start_time_metric`**:
   - Sets start time from a dedicated start-time metric (default `process_start_time` or `start_time_metric_regex`).
   - **Placement caveat**: Must run **before batching** so each metric batch originates from a single application. Because process start time may precede individual instrument initialization, initial computed rates can appear lower than actual activity.

## 3. Primary Sources

- OpenTelemetry Collector Contrib `metricstarttimeprocessor` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/metricstarttimeprocessor/README.md
