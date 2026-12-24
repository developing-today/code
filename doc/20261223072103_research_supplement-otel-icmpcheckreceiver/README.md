# OpenTelemetry Collector Contrib: `icmpcheckreceiver` (`icmp_check`)

## Scope and Context

- **Batch / Track**: `21513-b573` / Track G (`G760-G762`)
- **Go Package Docs**: [opentelemetry-collector-contrib receiver/icmpcheckreceiver](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/icmpcheckreceiver)
- **Component Rename Tracking**: [opentelemetry-collector-contrib#45339](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/45339) and [CHANGELOG.md](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/CHANGELOG.md)

## Architecture and Naming Migration

The ICMP check receiver executes periodic ICMP echo (`ping`) probes against configured network targets and exports reachability, latency, and packet-loss metrics into OpenTelemetry pipelines. Under the Collector Contrib component naming alignment (`#45339`), the receiver type was renamed from `icmpcheckreceiver` to `icmp_check`, retaining `icmpcheckreceiver` as a deprecated alias for backward compatibility.

## Configuration Surface

A typical `icmp_check` configuration declares scrape cadence, optional metric toggles, and probe targets:

- `collection_interval`: Interval between probe cycles (e.g., `30s`).
- `metrics`: Per-metric enable/disable controls (e.g., `ping.rtt.min: { enabled: false }`).
- `targets`: List of probe entries specifying `host` (IP address or hostname), `ping_count` (number of ICMP echo requests per cycle), and `ping_timeout` (maximum wait duration, e.g., `5s`; probing stops early if `ping_count` replies are not received within the timeout).

## Emitted Metrics and Error Handling

- **Latency Metrics (milliseconds)**: Round-trip time (`ping_rtt`) plus summary statistics (`ping_rtt_min`, `ping_rtt_max`, `ping_rtt_avg`, `ping_rtt_stddev`).
- **Loss Metric**: `ping_loss_ratio`, reported as a ratio between `0` and `1`.
- **Transient DNS Failures**: Name resolution errors are logged as warnings rather than crashing the collector, and the target is retried on the next scrape interval.
