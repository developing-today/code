# OpenTelemetry Collector `statsdreceiver` (StatsD Receiver)

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track G (`G811-G813`)
- Batch: `21513-b614` (`offset-producer-seat`)

## Overview

The `statsdreceiver` component in `opentelemetry-collector-contrib` ingests StatsD protocol metric datagrams and converts them into OpenTelemetry Protocol (OTLP) metrics. Its stability status is **Beta** for metrics. Because aggregation state is maintained in memory per receiver instance, `statsdreceiver` does not support horizontally scaled collector deployments and is designed to run in **agent mode** (for example, as a host agent or sidecar) where a single collector instance receives a workload's StatsD traffic.

## Transport & Socket Configuration

- **`transport`** (default: `udp`): Supports `udp`, `tcp`, and `unixgram` transports.
- **`endpoint`**: Defaults to `localhost:8125` for `udp` and `tcp`, or `/var/run/statsd-receiver.sock` for `unixgram`. Note that a UDP listener binds to either IPv4 or IPv6 depending on the configured address.
- **`socket_buffer_size`** (default: `0`, OS default): Configures `SO_RCVBUF` on the listening socket for `unixgram` transport to prevent dropped datagrams under bursty workloads, capped by OS limits (`net.core.rmem_max` on Linux, `kern.ipc.maxsockbuf` on macOS).

## Metric Parsing, Aggregation & OTLP Mapping

1. **Aggregation Interval**:
   - Aggregation is performed inside `statsdreceiver` over `aggregation_interval` (default `60s`), grouping metrics that share identical metric name, metric type, label keys, and label values.
2. **Supported StatsD Metric Types & Sample Rates**:
   - **Counters** (`<name>:<value>|c|@<sample-rate>|#<tags>`): Increments are summed across the aggregation window. When a sample rate in `(0, 1]` is provided, the receiver divides the value by the sample rate during aggregation to estimate the true count (for example, `20|c|@0.25` adds `80` to the aggregated count).
   - **Gauges** (`<name>:<value>|g|@<sample-rate>|#<tags>`): Track point-in-time values; `is_monotonic_counter` (default `false`) and `enable_metric_type` (default `false`) control counter monotonicity and metric-type metadata tags.
   - **Timers & Histograms** (`<name>:<value>|ms|...`, `<name>:<value>|h|...`): Also support sample rates and are mapped via `timer_histogram_mapping`.
3. **`timer_histogram_mapping`**:
   - Maps incoming `statsd_type` (`"timing"`, `"timer"`, `"histogram"`, `"distribution"`) to an OTLP `observer_type` (`"gauge"`, `"summary"`, or `"histogram"`).
   - `"gauge"` performs no aggregation; `"summary"` aggregates into a single OTLP summary per metric description (name + tags); `"histogram"` supports configuring `max_size` and `explicit_buckets` (with optional `matcher_pattern` rules).

## Operational Guidance

- Deploy `statsdreceiver` co-located with emitting applications (loopback UDP or `unixgram` socket) rather than behind a load balancer across multiple stateless gateway replicas, which would split counter/summary aggregation windows.
- For high-rate `unixgram` emitters, tune both `socket_buffer_size` and kernel `net.core.rmem_max` together so the kernel does not silently clamp the requested buffer size.
- Validate explicit bucket boundaries and `observer_type: "histogram"` mappings before migrating legacy StatsD timers to OTLP backends that prefer histograms over summaries.

## Primary Sources

- OpenTelemetry Collector Contrib -- `receiver/statsdreceiver/README.md`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/statsdreceiver/README.md
