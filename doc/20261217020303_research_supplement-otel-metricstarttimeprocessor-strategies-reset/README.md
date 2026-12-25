# Research Supplement: OpenTelemetry Collector `metricstarttimeprocessor`

- **Batch**: `21513-b278`
- **Track / Cells**: Track G (`G367`-`G369`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Placement

The OpenTelemetry Collector Contrib `metricstarttimeprocessor` (configured as `metric_start_time`, Beta for metrics) populates missing `StartTimestamp` values on **cumulative** metric points -- most commonly when scraping metrics via the `prometheus` receiver, which emits cumulative counters/histograms without start timestamps.

Place `metric_start_time` **before any batching processor** in the pipeline so each batch originates from a single resource/application when approximating process start time.

## 2. Strategy Comparison (`strategy` Option)

| Strategy                     | Mechanism                                                                                                                           | Pros                                                                                                        | Cons / Caveats                                                                                                                                             |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `true_reset_point` (default) | Sets the first observed point's `StartTimestamp = Timestamp` (zero duration), and reuses that start timestamp on subsequent points. | Preserves absolute cumulative values and exact inter-point rates.                                           | Stateful; zero-duration initial point with non-zero value is rejected by many backends (causing an artificially huge rate on the second point if dropped). |
| `subtract_initial_point`     | Drops the first observed point as a baseline reference and subtracts its value from subsequent points.                              | Preserves strict `[start, end]` cumulative semantics; accurate rates even if points are dropped downstream. | Mutates absolute counter values and drops the initial observation.                                                                                         |
| `start_time_metric`          | Uses a resource start-time metric (default `process_start_time`, customizable via `start_time_metric_regex`).                       | Avoids dropping initial points or emitting zero-duration points.                                            | Process start time may precede individual instrument creation, potentially understating early rates.                                                       |

## 3. Memory Management and Reset Edge Cases

- **Cache Garbage Collection (`gc_interval`, default `10m`)**: Evicts cached resources that have not emitted data since the prior GC tick; subsequent points from evicted resources receive a fresh start timestamp.
- **Exponential Histogram Scale Changes**: Upstream tracking (`opentelemetry-collector-contrib#53271`) notes an important cumulative-reset nuance for exponential histograms: a scale **decrease** (`current.Scale < ref.Scale`) represents normal dynamic bucket coarsening under cumulative growth rather than a counter reset, whereas a scale **increase** indicates a reset.

## 4. Primary Sources

- [OpenTelemetry Collector Contrib: metricstarttimeprocessor README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/metricstarttimeprocessor/README.md)
- [OpenTelemetry Collector Contrib Issue #53271: Exponential Histogram Scale Downscales](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/53271)
