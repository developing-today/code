# Research Supplement: OpenTelemetry Collector `statsdreceiver`

- **Batch**: `21513-b357` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G472`-`G474`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _StatsD Receiver (`statsdreceiver`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/statsdreceiver

## 1. Protocol Parsing and Metric Type Mapping (G472)

The `statsdreceiver` ingests StatsD wire-protocol datagrams (UDP by default on `:8125`, or TCP when configured) and aggregates them into OpenTelemetry (`pmetric`) metrics on a periodic `aggregation_interval` (default `60s`):

- **Wire Format**: `<metric_name>:<value>|<type>[|@<sample_rate>][|#<tag_k>:<tag_v>,...]`
- **StatsD-to-OTLP Type Mapping**:
  - **Counter (`c`)**: Mapped to OTLP **Sum** (delta or cumulative depending on `enable_metric_type` / observer config); values are scaled by `1 / sample_rate` when `@<sample_rate>` is present.
  - **Gauge (`g`)**: Mapped to OTLP **Gauge**; supports absolute values (`foo:42|g`) as well as signed relative delta updates (`foo:+5|g`, `foo:-3|g`) tracked across intervals while state is retained.
  - **Timer (`ms`) and Histogram (`h`)**: Mapped to either OTLP **Summary** (quantile observer) or OTLP **Histogram** (`timer_histogram_mapping` / `observer_type: histogram` or `gauge`), with configurable explicit buckets or summary quantiles.
- **Tag Extensions**: Supports DogStatsD (`|#key:val,baretag`), InfluxDB (`metric,k=v:val|c`), and Librato/SignalFx tag syntax, converting tags into OTLP datapoint attributes.

## 2. Aggregation Interval, State Retention, and Memory Bounding (G473)

- **`aggregation_interval`** (default `60s`): Controls how frequently buffered StatsD packets are flushed downstream as OTLP metric batches; setting it to `0` is invalid.
- **Stateful Gauge & Counter Continuity**: `is_monotonic_counter` (default `false` for counters that can receive negative increments, or `true` for monotonic sums) and `enable_ip_only_aggregation` affect how series are keyed and whether zero/stale series persist across flush intervals.
- **Timer/Histogram Mapping (`timer_histogram_mapping`)**: Allows per-type selection of `observer_type` (`gauge`, `summary`, or `histogram`) and `histogram.max_size` (for DDSketch/exponential or explicit buckets) so high-cardinality timers do not exhaust Collector memory.

## 3. Spec-Gen Invariants and Test Targets (G474)

- **Sample-Rate Scaling Accuracy**: Counter packet `req.count:10|c|@0.1` MUST scale to `100` (not `10`); invalid sample rates (`<= 0` or `> 1`) MUST be dropped or rejected without crashing the UDP listener.
- **Config & Ingestion Test Targets**:
  1. Verify `req.count:5|c|@0.5|#env:prod` produces a Sum datapoint with value `10` and attribute `env="prod"` after one `aggregation_interval`.
  2. Verify gauge sequence `queue.depth:10|g` followed by `queue.depth:+4|g` and `queue.depth:-2|g` emits Gauge value `12`.
  3. Verify `timer_histogram_mapping` with `statsd_type: timing` and `observer_type: histogram` emits an OTLP Histogram metric rather than Summary.
  4. Verify malformed UDP packets (missing `|` type delimiter or non-numeric value) are safely discarded while valid packets in the same datagram batch still flush cleanly.
- **Primary Source**: OpenTelemetry Collector Contrib, _StatsD Receiver (`statsdreceiver`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/statsdreceiver
