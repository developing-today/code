# Research Supplement: OpenTelemetry Collector `intervalprocessor` -- Metric Downsampling

- **Batch**: `21513-b173` (`code-producer-seat`)
- **Track / Cells**: Track G (`G226`-`G228`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [`intervalprocessor` (`opentelemetry-collector-contrib`)](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/processor/intervalprocessor) and the [OpenTelemetry Ecosystem Explorer: Interval Processor](https://explorer.opentelemetry.io/collector/components/contrib/intervalprocessor?type=processor&version=0.155.0), covering how `intervalprocessor` downsamples high-frequency metrics into lower data-points-per-minute (DPM) streams, which metric types it aggregates vs passes through, and how to size Collector memory for stateful retention.

## 2. Supported Metric Types & Periodic Forwarding (`G226`)

- **Latest-value periodic forwarding**: `intervalprocessor` holds incoming metric streams in memory over a configured `interval` (`time.Duration`) and periodically emits the latest accumulated values to the next pipeline component, cutting downstream ingestion volume and DPM billing without dropping active series.
- **Supported metric types**:
  - Monotonically increasing, cumulative sums
  - Monotonically increasing, cumulative histograms
  - Monotonically increasing, cumulative exponential histograms
  - Gauges
  - Summaries

## 3. Selective `pass_through` Configuration (`G227`)

- **`pass_through` controls**: The `Config` struct exposes `interval` (`mapstructure:"interval"`) and `pass_through` (`mapstructure:"pass_through"`), allowing operators to pass **gauge** and **summary** metrics straight through without waiting for the aggregation interval while still downsampling monotonic cumulative counters and histograms. This preserves instantaneous spike visibility for gauges while throttling high-frequency counter emissions.

## 4. Memory Sizing & Operational Monitoring (`G228`)

- **Memory vs interval & cardinality**: Because `intervalprocessor` retains the latest data points for every active supported series in memory for the duration of `interval`, Collector RAM usage scales directly with `(active metric cardinality * interval duration)`.
- **Key operational signals**: Track Collector process RSS alongside `otelcol_processor_incoming_items` vs `otelcol_processor_outgoing_items` to verify effective downsampling ratios and detect export backpressure early. Note that `intervalprocessor` is shipped in `opentelemetry-collector-contrib` (not the core distribution).

## 5. Actionable Engineering Takeaways

1. **Align `interval` with downstream backend scrape/query resolution (e.g., `60s` for 1 DPM)**: Cuts redundant 10s-15s emissions by 4x-6x right at the Collector tier.
2. **Enable `pass_through` for latency-sensitive gauges when short spikes matter**: Prevents peak gauge excursions from being overwritten by quieter end-of-interval samples.
3. **Monitor Collector RSS when lengthening `interval` on high-cardinality pipelines**: Pair `intervalprocessor` with `memory_limiter` to guard against OOM during label-cardinality bursts.

## 6. References

- [OpenTelemetry Collector Contrib: `intervalprocessor` Package Documentation (`pkg.go.dev`)](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/processor/intervalprocessor)
- [OpenTelemetry Ecosystem Explorer: Interval Processor](https://explorer.opentelemetry.io/collector/components/contrib/intervalprocessor?type=processor&version=0.155.0)
