# Research Supplement: OpenTelemetry Collector `memcachedreceiver`

- Track: Track G (`G511-G513`)
- Batch: `21513-b386`
- Primary Source: OpenTelemetry Collector Contrib, `receiver/memcachedreceiver` (`github.com/open-telemetry/opentelemetry-collector-contrib`).
- Component Explorer: https://explorer.opentelemetry.io/collector/components/contrib/memcachedreceiver?type=receiver&version=0.160.0
- Module Reference: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib

## 1. Purpose and Collection Model

`memcachedreceiver` is a metrics scraper receiver in `opentelemetry-collector-contrib` built on the Collector's `scraperhelper` framework. It connects periodically to a Memcached instance over TCP, queries Memcached runtime statistics, and emits OpenTelemetry metrics covering memory usage, connections, cache operations, evictions, and network throughput.

## 2. Configuration Structure

Minimal receiver configuration:

```yaml
receivers:
  memcached:
    endpoint: localhost:11211
    collection_interval: 60s
```

- `endpoint`: Host and port of the target Memcached server (standard Memcached TCP port `11211`).
- `collection_interval`: Scrape interval controlling how frequently the receiver polls Memcached stats.

## 3. Operational Considerations

- **Metric Stability and Upgrades**: Historical contrib releases renamed metrics and adjusted metric units/value types (e.g., aligning units and gauge vs. sum types), so dashboards and alert rules should pin collector versions and verify metric schema changes on upgrade.
- **Network Scope**: Because Memcached's text protocol typically lacks built-in authentication on local ports, run `memcachedreceiver` as a sidecar or host-local collector over loopback or a private VPC network.
