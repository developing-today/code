# Research Supplement: OpenTelemetry Collector -- `wavefrontreceiver`

- **Batch**: `21513-b501` (`offset-producer-seat`, Track G `G664-G666`)
- **Primary Source**: Go Package Documentation, `github.com/open-telemetry/opentelemetry-collector-contrib/receiver/wavefrontreceiver` ([pkg.go.dev](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/wavefrontreceiver)).
- **Related Component**: `carbonreceiver` (shares TCP transport and default port `2003`).

## 1. Component Overview and Lifecycle Status

`wavefrontreceiver` is a TCP-based metrics receiver in OpenTelemetry Collector Contrib that accepts Wavefront line-format metrics and converts them into OpenTelemetry metrics. It reuses the transport and protocol scaffolding of `carbonreceiver`, differing primarily in the textual wire format parsed per line.

**Deprecation notice**: As of **2026-02-13**, metrics support in `wavefrontreceiver` was formally **deprecated** with no direct drop-in replacement noted, and the component was removed from later versions of `opentelemetry-collector-contrib` (last published in the `v0.161.0` module snapshot on `pkg.go.dev`). Teams running legacy Wavefront emitters should plan migrations to OTLP or an intermediary proxy before upgrading past pinned collector builds.

## 2. Wire Format

Each newline-delimited TCP line represents one Wavefront metric data point:

```text
<metricName> <metricValue> [<timestamp>] source=<source> [pointTags]
```

Where `<timestamp>` is optional (Unix epoch seconds), `source=<source>` identifies the emitting host/entity, and `[pointTags]` are space-separated `key=value` tags.

## 3. Configuration Surface

- `endpoint` (required, default `0.0.0.0:2003`): TCP listen address and port.
- `tcp_idle_timeout` (optional, default `30s`): Maximum duration an idle TCP connection waits for new data before closing.
- `extract_collectd_tags` (optional, default `false`): Attempts to parse CollectD-style tags embedded inside the incoming metric name.

Example configuration:

```yaml
receivers:
  wavefront:
    endpoint: localhost:8080
    tcp_idle_timeout: 5s
    extract_collectd_tags: true
```

## 4. Operational Caveats

- **Default port collision with `carbonreceiver`**: Because `wavefrontreceiver` builds on `carbonreceiver`, both default to `0.0.0.0:2003`. Enabling both receivers in the same Collector instance requires overriding `endpoint` on at least one of them.
- **No built-in TLS on raw TCP**: Raw line-protocol receivers should be bound to loopback/private interfaces or fronted by a TLS-terminating proxy/sidecar.
- **Upgrade planning**: Because `wavefrontreceiver` is deprecated and removed in newer collector-contrib releases, pin Collector Builder (`ocb`) manifests carefully and migrate producers toward native OTLP (`otlpreceiver`).

## 5. References

1. _Go Package Docs -- `wavefrontreceiver`_: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/wavefrontreceiver
2. _opentelemetry-collector-contrib Module Index_: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib
