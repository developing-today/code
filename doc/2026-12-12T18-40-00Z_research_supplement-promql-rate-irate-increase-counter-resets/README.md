# Track G Supplement (G94-G96): PromQL rate(), irate(), and increase() Counter Resets & Extrapolation

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry & Metrics) -- `G94`, `G95`, `G96`
- **Created**: 2026-12-12T18:40:00Z

## 1. Scope & Motivation

Prometheus counters are monotonically increasing cumulative totals that reset
to zero whenever a target process restarts. Raw counter values are rarely
meaningful directly; operators rely on `rate()`, `irate()`, and `increase()`
over a range vector to compute throughput and total event counts. Misreading
their reset-adjustment and boundary-extrapolation rules leads to noisy alerts,
fractional integer counts, and missed scrape-gap anomalies.

## 2. Function Semantics & Trade-Offs (`G94`)

| Function             | Samples Used in Window                                                | Output Unit                       | Primary Use Case                                                                         |
| -------------------- | --------------------------------------------------------------------- | --------------------------------- | ---------------------------------------------------------------------------------------- |
| **`rate(v[d])`**     | All samples in range `d` (first-to-last delta plus reset adjustments) | Per-second average rate           | Throughput charts, SLO alerting, recording rules                                         |
| **`irate(v[d])`**    | Only the **last two** samples within range `d`                        | Per-second instantaneous rate     | Zoomed-in volatile graphs of fast-moving counters (avoid in alerts or long-range graphs) |
| **`increase(v[d])`** | All samples in range `d` (equivalent to `rate(v[d]) * d_seconds`)     | Estimated total increase over `d` | Total request/error counts over an interval (e.g., `[1h]`, `[24h]`)                      |

- **Counters Only**: Never apply `rate()`, `irate()`, or `increase()` to
  gauges; a legitimate downward drop in a gauge is misinterpreted as a counter
  reset. Use `delta()` or `deriv()` for gauges instead.
- **Native Histograms & Type Consistency**: `irate()` and `rate()` support
  both float and native-histogram counters, but if one of the two samples in
  `irate()` is a float and the other is a histogram, Prometheus omits the
  element and emits a warn-level annotation.

## 3. Counter Reset Handling & Boundary Extrapolation (`G95`)

- **Automatic Reset Adjustment**: Whenever a sample value is lower than its
  immediate predecessor in the range window, PromQL treats the decrease as a
  process restart (counter reset) and adds the previous value to the cumulative
  delta rather than producing a negative spike.
- **Boundary Extrapolation & Fractional Counts**: Because scrape timestamps
  rarely align exactly with the start and end of the requested range window,
  `rate()` and `increase()` extrapolate the observed slope out to the window
  boundaries (capped when a series starts or ends well inside the window or
  approaches zero). Consequently, `increase()` frequently returns fractional
  values (e.g., `1.33`) even for integer-only counters.
- **No Extrapolation in `irate()`**: `irate()` simply divides the reset-adjusted
  delta between the last two samples by the exact elapsed seconds between those
  two timestamps; any spike earlier in the `[d]` window is ignored.

## 4. Operational Best Practices (`G96`)

- **Range Window Sizing**: Size the range selector to at least `2x` the scrape
  interval (minimum 2 samples to return a value), and preferably `4x` the scrape
  interval to tolerate a missed scrape without dropping series.
- **Apply Before Aggregating**: Always compute `rate()` or `increase()` on the
  raw counter series _before_ calling `sum()` or `avg()` (`sum(rate(x[5m]))`,
  never `rate(sum(x)[5m])`), because summing first masks individual pod resets.
- **Error-Ratio Consistency**: Compute ratios by dividing matching `rate()` or
  matching `increase()` expressions over identical range windows.

## 5. Primary References

- Prometheus Official Documentation -- Query Functions (`rate`, `irate`, `increase`):
  https://prometheus.io/docs/prometheus/latest/querying/functions/
- PromLabs -- How Exactly Does PromQL Calculate Rates? (Jan 2021):
  https://promlabs.com/blog/2021/01/29/how-exactly-does-promql-calculate-rates/
  | Function | Samples Used in Window | Output Unit | Primary Use Case |
  | --- | --- | --- | --- |
  | **`rate(v[d])`** | All samples in range `d` (first-to-last delta plus reset adjustments) | Per-second average rate | Throughput charts, SLO alerting, recording rules |
  | **`irate(v[d])`** | Only the **last two** samples within range `d` | Per-second instantaneous rate | Zoomed-in volatile graphs of fast-moving counters (avoid in alerts or long-range graphs) |
  | **`increase(v[d])`** | All samples in range `d` (equivalent to `rate(v[d]) * d_seconds`) | Estimated total increase over `d` | Total request/error counts over an interval (e.g., `[1h]`, `[24h]`) |
  raw counter series _before_ calling `sum()` or `avg()` (`sum(rate(x[5m]))`,
