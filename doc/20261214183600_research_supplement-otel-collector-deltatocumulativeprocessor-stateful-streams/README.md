# Research Supplement: OpenTelemetry Collector `deltatocumulativeprocessor`

- **Batch**: `21513-b170` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G223`-`G225`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Delta to Cumulative Processor (`deltatocumulativeprocessor`) README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/deltatocumulativeprocessor/README.md) and [Internal Telemetry Documentation (`documentation.md`)](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/deltatocumulativeprocessor/documentation.md) in `opentelemetry-collector-contrib` (status: `alpha: metrics`, component key `delta_to_cumulative`), covering stateful in-memory temporality conversion, stream staleness and cardinality bounds, and operational observability.

## 2. Stateful Delta-to-Cumulative Conversion (`G223`)

- **In-memory accumulation**: `deltatocumulativeprocessor` (`delta_to_cumulative`) converts metrics emitted with **delta** aggregation temporality into **cumulative** temporality by maintaining running per-stream state in Collector memory (handling sums, histograms, and exponential histograms).
- **Zero-config baseline**: Once added to a metrics pipeline, all incoming delta samples are automatically converted to cumulative samples with no additional mandatory settings; cumulative metrics pass through unchanged.

## 3. Bounding State with `max_stale` and `max_streams` (`G224`)

- **`max_stale` (default `5m`)**: Controls how long an inactive metric stream (one not receiving new samples) is retained in memory before being evicted. Evicting a stream resets its cumulative baseline if the series later resumes.
- **`max_streams` (default `9223372036854775807`, i.e., `max int`)**: Sets an upper cap on the total number of distinct metric streams tracked concurrently. New streams arriving once `max_streams` is reached are dropped rather than growing Collector memory without bound.

## 4. Internal Telemetry & Deployment Constraints (`G225`)

- **Built-in observability**: When Collector internal telemetry is enabled, the processor exports four dedicated diagnostic metrics to monitor saturation and drop behavior:
  - `otelcol_deltatocumulative_datapoints`
  - `otelcol_deltatocumulative_streams_tracked`
  - `otelcol_deltatocumulative_streams_limit`
  - `otelcol_deltatocumulative_streams_max_stale`
- **Stateful routing implication**: Because accumulation lives in process memory, horizontally scaled Collector fleets must route all delta points for a given metric stream consistently to the same Collector replica (e.g., via load-balancing exporter or host-local agent deployment) to avoid split cumulative counters.

## 5. Actionable Engineering Takeaways

1. **Always set a finite `max_streams` in production**: The default `max int` cap offers no OOM protection against high-cardinality attribute explosions.
2. **Alert when `otelcol_deltatocumulative_streams_tracked` approaches `otelcol_deltatocumulative_streams_limit`**: Detects silent stream dropping early.
3. **Tune `max_stale` above the slowest expected scrape/flush interval**: Prevents premature state eviction that would cause artificial counter resets in downstream Prometheus or cumulative backends.

## 6. References

- [Delta to Cumulative Processor (`deltatocumulativeprocessor`) README - `opentelemetry-collector-contrib`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/deltatocumulativeprocessor/README.md)
- [Delta to Cumulative Processor Internal Telemetry (`documentation.md`) - `opentelemetry-collector-contrib`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/deltatocumulativeprocessor/documentation.md)
