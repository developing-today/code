# OpenTelemetry Collector `cumulativetodeltaprocessor` Temporality Conversion

- **Track / Cells**: Track G (`G250`, `G251`, `G252`)
- **Batch**: `21513-b191` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Conversion Semantics

The OpenTelemetry Collector Contrib `cumulativetodeltaprocessor` converts monotonic `Sum`, `Histogram`, and `ExponentialHistogram` metrics from **cumulative** aggregation temporality to **delta** aggregation temporality for backends that expect rate-based or delta-ingested telemetry.

- **Excluded types**: Non-monotonic sums (such as up-down counters) are excluded from conversion. Metrics that already carry delta temporality are forwarded unchanged without state tracking.
- **Metric selection**: Optional `include` and `exclude` match blocks filter by metric names, patterns, or case-insensitive metric types (`sum`, `histogram`, `exponentialhistogram`). When a metric matches both `include` and `exclude`, `exclude` takes precedence.

## 2. State Retention, `initial_value`, and NaN Histogram Baselines

Because cumulative-to-delta conversion computes differences between consecutive observations of each metric identity, the processor maintains an in-memory per-series state table:

- **`max_staleness`**: Controls how long a state entry survives after its last observed data point (default `1h`; `0` retains state indefinitely). Bounding staleness prevents unbounded memory growth under high-cardinality label churn.
- **`initial_value` handling**: When a collector starts or restarts, prior cumulative baselines are absent. Three policies govern the first observed point for a metric identity:
  - `auto` (default): Emits the first point if and only if `StartTimestamp` is set, occurs after the processor started, and differs from the point's `Timestamp`. Suitable for gateway collectors because newly created counters keep their initial counts while pre-existing counters avoid double-counting spikes.
  - `keep`: Emits the first observed value directly as a delta. Suitable for sidecar deployments whose lifecycle matches the metric producer.
  - `drop`: Stores the first observed value as a baseline without emitting it, guaranteeing no prior-count double-counting at the cost of losing counts accrued before the second observation.
- **NaN histogram sums**: If an incoming histogram data point carries a `NaN` sum, the emitted delta preserves `NaN` while retaining the last non-`NaN` sum as the baseline so subsequent numeric points diff accurately and delta sums still add up to cumulative growth.

## 3. Deployment Topology and Operational Caveats

- **Single-collector affinity**: Because diff state is held strictly in local collector memory, load-balancing the same metric series across multiple stateless gateway replicas corrupts delta calculations and triggers spurious resets. Producers should route each series consistently to a single collector instance (for example via sidecar deployment or sticky routing).
- **Counter resets and clock skew**: Application restarts reset cumulative counters; operators should monitor processor self-telemetry (opt-in via `service.telemetry.metrics`) and ensure stable attribute sets and synchronized clocks so `auto` start-time heuristics do not misclassify restarts.

## 4. Primary Sources

- OpenTelemetry Collector Contrib `cumulativetodeltaprocessor` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/cumulativetodeltaprocessor/README.md
- Go Package Reference (`cumulativetodeltaprocessor`): https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/processor/cumulativetodeltaprocessor
