# Research Supplement: OpenTelemetry Collector Contrib -- Riak Receiver (`riakreceiver`)

- **Batch**: `21513-b579` (`code-producer-seat`, backfill of released `21513-b578` cells)
- **Track / Items**: Track G (`G766-G768`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `riakreceiver` README -- https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/riakreceiver/README.md
  - Go Package Documentation (`riakreceiver`) -- https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/riakreceiver
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. Component Overview and Scrape Model

`riakreceiver` is an OpenTelemetry Collector Contrib metrics receiver that polls a Riak KV node's HTTP statistics endpoint (`/stats`) on a periodic schedule and emits OpenTelemetry metrics into the configured Collector pipeline.

Unlike push-based agents or custom Erlang hooks, `riakreceiver` operates out-of-band over standard HTTP, making it straightforward to deploy as a sidecar or central scraper without modifying the Riak node runtime.

## 2. Core Configuration Surface

- **`endpoint`** (default: `http://localhost:8098`): Target URL of the Riak HTTP interface from which `/stats` metrics are scraped.
- **`collection_interval`** (default: `60s`): Scrape interval controlling how frequently the receiver queries `/stats` and emits metric batches to the next consumer in the pipeline.
- **HTTP Client & TLS Controls**: Inherits standard OpenTelemetry Collector HTTP client configuration (`tls`, authentication extensions, timeouts) when scraping over HTTPS or across non-loopback cluster networks.

## 3. Telemetry & Fleet Integration Takeaways

1. **Loopback Default vs. Multi-Node Clusters**: Because `endpoint` defaults to `http://localhost:8098`, distributed Riak rings should either run `riakreceiver` locally per node (preserving per-node locality and avoiding unencrypted cross-host HTTP) or explicitly enable HTTPS/TLS client settings for remote scraping.
2. **Scrape Cadence Alignment**: Keeping `collection_interval` aligned with Riak's internal `/stats` rolling-window update cadence avoids aliasing or redundant JSON parsing overhead on busy nodes.
3. **Read-Only Endpoint Isolation**: Network-policy specs should restrict access to the Riak HTTP `/stats` port to the Collector scrape identity so diagnostic telemetry endpoints are never exposed publicly.
