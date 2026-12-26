# Research Supplement: OpenTelemetry Collector `deltatocumulativeprocessor`

- **Track / Cells**: Track G (`G427`-`G429`)
- **Batch**: `21513-b323`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [deltatocumulativeprocessor README - opentelemetry-collector-contrib](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/deltatocumulativeprocessor/README.md)
  - [deltatocumulativeprocessor Go package documentation](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/processor/deltatocumulativeprocessor)

## 1. Component Overview

The **Delta to Cumulative Processor** (`deltatocumulativeprocessor`, YAML component name `deltatocumulative` / `delta_to_cumulative`, stability: `alpha` for metrics) converts delta-temporality metrics into cumulative-temporality metrics inside an OpenTelemetry Collector metrics pipeline.

This complements the reverse `cumulativetodeltaprocessor` and is required when delta-emitting SDKs or receivers (such as OTLP push pipelines configured for delta temporality) feed backends that only accept cumulative series (such as Prometheus remote write or Prometheus scrape endpoints).

## 2. Supported Metric Aggregation Types

The processor maintains in-memory running state per unique metric stream (identified by metric identity and attribute set) and accumulates incoming delta data points into cumulative totals across:

- **Sums** (monotonic and non-monotonic delta sums)
- **Histograms** (explicit-bucket delta histograms)
- **Exponential Histograms** (delta exponential histograms)

## 3. Configuration Parameters (`Config`)

The processor exposes two primary memory-bounding controls in its `Config` struct:

| Parameter     | Type            | Default                         | Behavior                                                                                                                            |
| :------------ | :-------------- | :------------------------------ | :---------------------------------------------------------------------------------------------------------------------------------- |
| `max_stale`   | `time.Duration` | `5m`                            | Duration after which an inactive stream receiving no new samples is evicted from in-memory state.                                   |
| `max_streams` | `int`           | `9223372036854775807` (max int) | Upper bound on concurrently tracked metric streams; newly observed streams beyond this cap are dropped to protect Collector memory. |

Example pipeline snippet:

```yaml
processors:
  deltatocumulative:
    max_stale: 5m
    max_streams: 100000
```

## 4. Operational Constraints and Scaling

1. **Stateful Stream Affinity**: Because cumulative totals are accumulated in process memory, all delta data points belonging to a given metric stream **must route to the same Collector instance**. Horizontal scaling requires consistent-hash routing (e.g., via a load-balancing exporter keyed on metric/resource attributes) rather than round-robin load balancing.
2. **Memory Sizing**: Leaving `max_streams` at its default max-int value on high-cardinality workloads risks unbounded memory growth; production deployments should set explicit `max_streams` and `max_stale` thresholds alongside a `memory_limiter` processor.
3. **Restart Resets**: Restarting a Collector instance clears in-memory accumulators, causing downstream cumulative series to reset their start timestamps and counters from zero.
   | Parameter | Type | Default | Behavior |
   | :--- | :--- | :--- | :--- |
   | `max_stale` | `time.Duration` | `5m` | Duration after which an inactive stream receiving no new samples is evicted from in-memory state. |
   | `max_streams` | `int` | `9223372036854775807` (max int) | Upper bound on concurrently tracked metric streams; newly observed streams beyond this cap are dropped to protect Collector memory. |
