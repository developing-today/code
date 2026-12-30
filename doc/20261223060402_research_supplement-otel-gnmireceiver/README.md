# OpenTelemetry Collector Contrib: `gnmireceiver`

## Scope and Context

- **Batch / Track**: `21513-b571` / Track G (`G757-G759`)
- **Component README**: [opentelemetry-collector-contrib receiver/gnmireceiver](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/gnmireceiver/README.md)
- **Donation Issue**: [opentelemetry-collector-contrib#50848](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/50848)
- **Origin Handling Changelog**: [splunk-otel-collector CHANGELOG.md](https://github.com/signalfx/splunk-otel-collector/blob/main/CHANGELOG.md)

## Architecture and Telemetry Scope

`gnmireceiver` ingests push-based streaming network telemetry from network devices via the gNMI `Subscribe` RPC and translates streamed updates into OpenTelemetry **metrics** (`metrics` pipeline signal). The component was donated from `signalfx/splunk-otel-collector` (`internal/receiver/gnmireceiver`) to `opentelemetry-collector-contrib`.

## Configuration Model

A `gnmi` receiver configuration pairs device connection `targets` with YANG path `subscriptions`:

- **Targets**: Specify `endpoint`, authentication (`username`, `password`, e.g., `${env:GNMI_PASSWORD}`), wire `encoding` (`proto` default, `json`, or `json_ietf`), `redial` reconnect delay (e.g., `30s`), and `tls` settings (`insecure: true` for lab environments only; omit for TLS).
- **Subscriptions**: Define gNMI `path` prefixes (such as `/interfaces/interface/state/counters` or `/interfaces/interface/state/oper-status`) and subscription `mode` (such as `on_change`).
- **Metric Typing and Overrides**: A subscription's `default` block sets the fallback metric type (`sum` monotonic or `gauge`) and UCUM `unit` (e.g., `"1"`). Per-leaf `overrides` refine specific leaves -- for example, mapping `in-octets` and `out-octets` to monotonic `sum` with unit `By`, or mapping `oper-status` to `gauge` for discrete operational state values.

## Origin Normalization and Migration Pitfalls

- **Omitted gNMI Origin (`#8474`)**: Devices that emit updates with an empty gNMI origin can be silently dropped if subscriptions require `origin: openconfig`. Treating an omitted origin as `openconfig` aligns matching behavior, but also prefixes resulting metric names with `openconfig.` (for example, `interfaces.interface.state.counters.in-octets` becomes `openconfig.interfaces.interface.state.counters.in-octets`), requiring downstream dashboards and alert rules to be updated.
- **Credential Hygiene**: Keep device passwords in environment variable references or secret providers rather than plaintext collector configs, and enforce TLS in production network deployments.
