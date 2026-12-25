# Research Supplement: OpenTelemetry Collector `nginxreceiver`

- Track: Track G (`G508-G510`)
- Batch: `21513-b384`
- Primary Source: OpenTelemetry Collector Contrib, `receiver/nginxreceiver` README (`open-telemetry/opentelemetry-collector-contrib`).
- Reference URL: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/nginxreceiver/README.md
- Go Package Reference: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/nginxreceiver

## 1. Purpose and Stability

`nginxreceiver` is a metrics scraper receiver (stability: `beta` for metrics) in `opentelemetry-collector-contrib` that polls an NGINX instance's HTTP status endpoint exposed by `ngx_http_stub_status_module` and converts the plain-text counters and connection gauges into OpenTelemetry metrics.

## 2. NGINX Prerequisite and Receiver Configuration

NGINX must explicitly expose a `stub_status` location in its server configuration before the collector can scrape it.

Core configuration fields:

- `endpoint` (required; default `http://localhost:80/status`): URL of the NGINX `ngx_http_stub_status_module` status endpoint.
- `collection_interval` (optional; default `10s`): Polling cadence parsed via Go's `time.ParseDuration` (valid units: `ns`, `us`, `ms`, `s`, `m`, `h`).
- `initial_delay` (optional; default `1s`): Startup delay before the first scrape begins.

Example receiver block:

```yaml
receivers:
  nginx:
    endpoint: "http://localhost:80/status"
    collection_interval: 10s
```

## 3. Operational Considerations

- **Endpoint Exposure Hygiene**: Because `stub_status` exposes live connection and request throughput counters, operators typically bind the status server block to loopback (`127.0.0.1`) or an internal management interface and run the collector as a sidecar or host agent.
- **Scrape Cadence vs. Cardinality**: Keep `collection_interval` aligned with downstream metric-backend scrape expectations so cumulative counters and active-connection gauges remain comparable across ingress replicas.
