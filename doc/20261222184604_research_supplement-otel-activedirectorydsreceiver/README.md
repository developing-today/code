# OpenTelemetry Collector Contrib: Active Directory DS Receiver (`activedirectorydsreceiver`)

- **Batch**: `21513-b548` (`offset-producer-seat`, Track G: `G727-G729`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Source

This supplement documents the component stability, collection mechanism, and configuration surface of the OpenTelemetry Collector Contrib Active Directory Domain Services receiver:

- OpenTelemetry Collector Contrib `activedirectorydsreceiver` Go package documentation: `https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/activedirectorydsreceiver`.

## Component Profile

- **Package path**: `github.com/open-telemetry/opentelemetry-collector-contrib/receiver/activedirectorydsreceiver`
- **License**: Apache-2.0
- **Signal and stability**: `beta: metrics`
- **Component metadata namespace**: `receiver/active_directory_ds`
- **Collection mechanism**: Scrapes Active Directory Domain Services (AD DS) domain controller metrics directly via Windows Performance Counters.

## Configuration Surface

All top-level configuration fields are optional and fall back to receiver defaults when omitted:

| Setting               | Default                  | Purpose                                                                        |
| --------------------- | ------------------------ | ------------------------------------------------------------------------------ |
| `collection_interval` | `10s`                    | Interval between consecutive Windows Performance Counter scrapes.              |
| `initial_delay`       | `1s`                     | Delay after receiver startup before the first scrape executes.                 |
| `metrics`             | `DefaultMetricsSettings` | Per-metric toggle map controlling which AD DS metrics are enabled or disabled. |

## Operational Considerations

- **Platform dependency**: Because metrics are sourced from Windows Performance Counters, the receiver runs on Windows hosts (typically co-located on AD DS domain controllers) with permissions sufficient to query performance counter objects.
- **Cardinality and overhead tuning**: Operators can adjust `collection_interval` and selectively disable unused counters under `metrics` to balance telemetry fidelity against domain controller scrape overhead.
