# OpenTelemetry Collector `cumulativetodeltaprocessor`: Temporality Conversion, Filtering, and Initial Value Policy

- **Batch**: `21513-b319` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G421`-`G423`)
- **Primary Source**: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/cumulativetodeltaprocessor/README.md
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Conversion Rules

The `cumulativetodeltaprocessor` (stability: `beta` for metrics) converts cumulative-temporality metrics into delta-temporality metrics inside an OpenTelemetry Collector metrics pipeline:

- **Converted types**: Monotonic `sum`, `histogram`, and `exponentialhistogram` metrics with cumulative aggregation temporality.
- **Excluded / pass-through types**: Non-monotonic sums are excluded from conversion. Metrics that already have delta temporality are forwarded unchanged.
- **Default behavior**: If neither `include` nor `exclude` is configured, all eligible cumulative sum and histogram metrics are converted to delta.
- **NaN histogram sums**: When a cumulative histogram data point has a `NaN` sum, the data point preserves its `NaN` sum while the last non-`NaN` sum remains as the baseline so subsequent numeric data points diff cleanly against it.

## 2. Configuration Surface

| Setting         | Default         | Semantics                                                                                                                     |
| --------------- | --------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `include`       | (all eligible)  | Metric names, patterns, or case-insensitive metric types (`sum`, `histogram`, `exponentialhistogram`) to convert              |
| `exclude`       | (none)          | Metric names, patterns, or metric types to skip; if a metric matches both `include` and `exclude`, `exclude` takes precedence |
| `max_staleness` | `1h` (`1 hour`) | Duration a tracked metric identity stays in memory after last observation; `0` retains state indefinitely                     |
| `initial_value` | `auto`          | Policy for the first observed data point of a metric identity after collector start or state eviction                         |

## 3. `initial_value` Modes

When the Collector starts or restarts, it has no prior baseline for how much of a cumulative counter was already exported as delta values. `initial_value` controls how the first observed data point is handled:

1. **`auto` (default)**: Emits the first point if and only if `StartTimestamp` is set, is later than the processor start time, and differs from the data point timestamp. Suitable for gateway deployments because it behaves like `drop` for pre-existing counters while preserving counts for newly started counters.
2. **`keep`**: Emits the first observed value directly as the initial delta value. Suitable for sidecar deployments where the Collector lifecycle is coupled to the metric producer and metrics have not been observed previously.
3. **`drop`**: Stores the first observed value as the baseline without emitting it. Guarantees all emitted deltas represent post-observation increments, at the cost of losing counts between the counter start and the first two observations.

## 4. Stateful Deployment Constraints

Because delta computation diffs consecutive observations of the same metric identity in memory, `cumulativetodeltaprocessor` is **stateful**. Deploying multiple Collector instances behind a non-sticky load balancer causes consecutive points for the same series to land on different instances, breaking delta accuracy. Producers or upstream routing must send all data points for a given metric series to a single Collector instance.

## 5. Verification Checklist (Static Audit)

- Confirm converted types are monotonic `sum`, `histogram`, and `exponentialhistogram` (non-monotonic sums excluded, existing delta metrics forwarded unchanged).
- Confirm `exclude` takes precedence over `include`, `max_staleness` defaults to `1 hour` (`0` = indefinite), and `initial_value` documents `auto`, `keep`, and `drop`.
- Confirm stateful single-instance affinity requirement is explicitly documented.
