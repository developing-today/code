# Research Supplement: OpenTelemetry Collector -- `collectdreceiver`

- **Batch**: `21513-b499` (`offset-producer-seat`, Track G `G661-G663`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib, `receiver/collectdreceiver/collectd.go` ([GitHub](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/collectdreceiver/collectd.go)).
  - Go Package Reference, `github.com/open-telemetry/opentelemetry-collector-contrib/receiver/collectdreceiver` ([pkg.go.dev](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/collectdreceiver)).

## 1. Component Overview

`collectdreceiver` is an OpenTelemetry Collector Contrib metrics receiver that ingests JSON payloads posted by the `collectd` `write_http` plugin and translates them into OpenTelemetry `pmetric` data points. It enables fleets with legacy `collectd` daemons to forward host and service telemetry into modern OTLP pipelines without immediately replacing the host agent.

## 2. Configuration Surface

`collectdreceiver` embeds the Collector's standard `confighttp` server configuration, exposing TLS, CORS, authentication, and connection tuning alongside receiver-specific options:

- `endpoint` (required, default `localhost:8081`): HTTP listen address where `collectd`'s `write_http` plugin posts JSON batches.
- `timeout` (optional, default `30s`): Applied as both `read_timeout` and `write_timeout` on the HTTP listener.
- `attributes_prefix` (optional, no default): Prefix used to extract HTTP query parameters (`key=value`) and attach them as metric attributes on all ingested data points (useful for injecting environment, cluster, or host role tags from the `write_http` URL).

Example Collector snippet:

```yaml
receivers:
  collectd:
    endpoint: 0.0.0.0:8081
    timeout: 30s
    attributes_prefix: "sfxdim_"
```

## 3. Data Model Translation (`collectd.go`)

Incoming `collectd` JSON records are converted into `pmetric.ScopeMetrics` with the following semantics:

- **Event filtering**: If an incoming `collectdRecord` represents a notification/log event (`cdr.isEvent()`) rather than a metric data point, the receiver logs it at `Debug` level (`ignoring log event`) and drops it rather than emitting malformed metrics.
- **Metric naming (`getReasonableMetricName`)**: Constructs metric names by joining non-empty `type` and `type_instance` fields (`type.typeinstance`). When a record contains multiple `dsnames`, `.dsname` is appended to disambiguate each value stream; when only a single `dsname` is present, it is recorded as an attribute/dimension instead of extending the metric name.
- **Timestamp handling (`startTimestamp`)**: For cumulative metric types, the receiver computes `StartTimestamp` from `(*cdr.Time - *cdr.Interval) * time.Second`; for non-cumulative (gauge) records, start timestamp defaults to Unix epoch `0`.
- **Default labels**: Query-parameter attributes matching `attributes_prefix` are merged into the metric's attribute map via `setAttributes(labels)`.

## 4. Operational Considerations

- **Payload format**: Ensure `collectd`'s `write_http` plugin is configured with `Format "JSON"` (not `Command` or `Graphite`).
- **Cardinality control**: Because `type_instance` and `attributes_prefix` query parameters flow into metric names and attributes, keep `type_instance` bounded and avoid encoding high-cardinality ephemeral IDs in `write_http` URL parameters.
- **Security**: Always bind `endpoint` to loopback or a private network interface, or enable TLS and auth extensions via `confighttp` when receiving across untrusted segments.

## 5. References

1. _opentelemetry-collector-contrib `receiver/collectdreceiver/collectd.go`_: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/collectdreceiver/collectd.go
2. _Go Package Docs -- `collectdreceiver`_: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/collectdreceiver
